//! Tests for cards filed in `src/bng.rs`, in card order.

use crate::support::{
    game::five_color_setup,
    play::{cast, settle},
};
use managym::state::game_object::Target;

#[test]
fn searing_blood_hits_the_controller_only_when_the_creature_dies() {
    for (victim, life) in [("Gray Ogre", 17), ("Agent of Treachery", 20)] {
        let mut s = five_color_setup(&["Searing Blood", victim]);
        let creature = s.force_permanent_on_battlefield(1, victim);
        cast(&mut s, "Searing Blood");
        assert!(s.choose_target(Target::Permanent(creature)));
        settle(&mut s);
        s.assert_life(1, life);
        s.assert_life(0, 20);
    }
}

#[test]
fn searing_blood_uses_the_controller_at_death_not_at_resolution() {
    use crate::support::play::spend_colorless;

    let mut s = five_color_setup(&[
        "Searing Blood",
        "Agent of Treachery",
        "Insurrection",
        "Lightning Bolt",
    ]);
    let creature = s.force_permanent_on_battlefield(1, "Agent of Treachery");
    cast(&mut s, "Searing Blood");
    assert!(s.choose_target(Target::Permanent(creature)));
    settle(&mut s);
    s.assert_life(1, 20);
    s.set_player_mana_pool(0, "5RRRR");
    cast(&mut s, "Insurrection");
    spend_colorless(&mut s);
    settle(&mut s);
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(creature)));
    settle(&mut s);
    s.assert_life(0, 17);
    s.assert_life(1, 20);
}

/// Born of the Gods' three Temples enter tapped, scry 1 as they enter (the
/// top card stays or goes to the bottom, as chosen) and pay either of their
/// two colors, and no other.
#[test]
fn temples_enter_tapped_scry_one_and_supply_either_color() {
    for (name, colors) in [
        ("Temple of Enlightenment", "WU"),
        ("Temple of Malice", "BR"),
        ("Temple of Plenty", "GW"),
    ] {
        crate::support::play::temple_scries_one_and_pays_either_color(name, colors);
    }
}

#[test]
fn cr_611_2e_arbiter_entrant_triggers_an_enchantment_entry() {
    use crate::support::{
        game::{inject_ability, pin_top},
        inspect::{card_of, counters_of, library_top, permanent_of, zone_of},
        play::{choose_mode, resolve_top, spend_colorless},
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            ability::{Effect, ObjectSelector, TriggerSubject, TriggeredAbility},
            card::CardType,
            permanent::CounterKind,
            predicate::CardPredicate,
            zone::ZoneType,
        },
    };

    let mut s = five_color_setup(&[
        "Arbiter of the Ideal",
        "Gray Ogre",
        "Hill Giant",
        "Heartless Act",
    ]);
    let arbiter = s.force_permanent_on_battlefield(0, "Arbiter of the Ideal");
    let watcher = s.force_permanent_on_battlefield(0, "Hill Giant");
    let source = card_of(&s, watcher);
    inject_ability(
        &mut s,
        source,
        TriggeredAbility::when_enters(
            TriggerSubject::any(CardPredicate::card_type(CardType::Enchantment)),
            vec![Effect::put_counters(
                ObjectSelector::This,
                CounterKind::PlusOnePlusOne,
                1,
            )],
        ),
    );
    s.game_mut().state.permanents[arbiter]
        .as_mut()
        .unwrap()
        .tapped = true;
    s.advance_to_active_step(1, StepKind::Main);
    let mut ineligible = s.clone();
    let instant = pin_top(&mut ineligible, &["Heartless Act"])[0];
    ineligible.advance_to_active_step(0, StepKind::Upkeep);
    resolve_top(&mut ineligible);
    assert!(ineligible.game().state.stack_objects.is_empty());
    assert_eq!(library_top(&ineligible, 0), instant);

    let top = pin_top(&mut s, &["Gray Ogre"])[0];
    let definition = s.game().state[top].definition_id;
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert!(matches!(
        s.game().state.stack_objects.as_slice(),
        [managym::state::stack_object::StackObject::TriggeredAbility(
            _
        )]
    ));
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, top), Some(ZoneType::Library));
    assert!(s.drain_events().iter().any(|event| matches!(
        event, managym::flow::event::GameEvent::CardRevealed { definition: shown, .. } if *shown == definition
    )));

    let mut declined = s.clone();
    choose_mode(&mut declined, 1);
    assert_eq!(zone_of(&declined, top), Some(ZoneType::Library));
    assert_eq!(library_top(&declined, 0), top);
    assert_eq!(
        counters_of(&declined, watcher, CounterKind::PlusOnePlusOne),
        0
    );

    choose_mode(&mut s, 0);
    settle(&mut s);
    let ogre = permanent_of(&s, top).unwrap();
    let view = s.game().characteristics(ogre);
    assert!(view.types.types.contains(&CardType::Enchantment));
    assert!(view.is_creature());
    assert_eq!(counters_of(&s, ogre, CounterKind::Manifestation), 1);
    assert_eq!(counters_of(&s, watcher, CounterKind::PlusOnePlusOne), 1);

    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "1B");
    cast(&mut s, "Heartless Act");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    if s.action_space().kind == managym::agent::action::ActionSpaceKind::Modal {
        choose_mode(&mut s, 0);
    }
    settle(&mut s);
    assert_eq!(counters_of(&s, ogre, CounterKind::Manifestation), 0);
    assert!(s.game().characteristics(ogre).types.is_enchantment());
}

#[test]
fn arbiter_reveals_on_untapping_by_a_spell_not_on_entry() {
    use crate::support::{
        game::pin_top,
        inspect::{library_top, permanent_named, tapped, zone_of},
        play::{enter_and_settle, resolve_top, spend_colorless},
    };
    use managym::{
        flow::event::GameEvent,
        state::{player::ManaPayment, zone::ZoneType},
    };

    let mut s = five_color_setup(&["Arbiter of the Ideal", "Witch's Web", "Searing Blood"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let top = pin_top(&mut s, &["Searing Blood"])[0];
    let definition = s.game().state[top].definition_id;
    enter_and_settle(&mut s, "Arbiter of the Ideal");
    let arbiter = permanent_named(&s, "Arbiter of the Ideal");
    let revealed = |event: &GameEvent| {
        matches!(
            event, GameEvent::CardRevealed { definition: shown, .. } if *shown == definition
        )
    };
    assert!(!s.drain_events().iter().any(revealed));

    s.game_mut().state.permanents[arbiter]
        .as_mut()
        .unwrap()
        .tapped = true;
    cast(&mut s, "Witch's Web");
    assert!(s.choose_target(Target::Permanent(arbiter)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(!tapped(&s, arbiter));
    resolve_top(&mut s);
    assert!(s.drain_events().iter().any(revealed));
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(zone_of(&s, top), Some(ZoneType::Library));
    assert_eq!(library_top(&s, 0), top);

    s.game_mut().state.permanents[arbiter]
        .as_mut()
        .unwrap()
        .tapped = true;
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Upkeep);
    assert!(!tapped(&s, arbiter));
    resolve_top(&mut s);
    assert!(s.drain_events().iter().any(revealed));
    assert_eq!(library_top(&s, 0), top);
}

/// Mogis, God of Slaughter rulings [2014-02-01]: with devotion below seven it
/// is not a creature; each opponent upkeep it deals 2 damage unless they
/// sacrifice a creature.
#[test]
fn mogis_damages_the_opponent_each_upkeep_when_no_creature_is_sacrificed() {
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Mogis, God of Slaughter"]);
    s.force_permanent_on_battlefield(0, "Mogis, God of Slaughter");
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(s.life(1), 18);
}

/// Mogis, God of Slaughter [2020-01-24]: devotion to two colors counts a
/// hybrid symbol of those colors once.
#[test]
fn mogis_devotion_counts_a_hybrid_symbol_once() {
    let mut s = five_color_setup(&["Mogis, God of Slaughter", "Eclipsed Boggart"]);
    let god = s.force_permanent_on_battlefield(0, "Mogis, God of Slaughter");
    // Mogis {2}{B}{R} is 2; each Boggart {B/R}{B/R}{B/R} adds 3, not 6.
    s.force_permanent_on_battlefield(0, "Eclipsed Boggart");
    assert!(
        !s.game().characteristics(god).is_creature(),
        "2 + 3 = 5 < 7"
    );
    s.force_permanent_on_battlefield(1, "Eclipsed Boggart");
    assert!(
        !s.game().characteristics(god).is_creature(),
        "opponent's permanents do not count"
    );
    s.force_permanent_on_battlefield(0, "Eclipsed Boggart");
    assert!(s.game().characteristics(god).is_creature(), "2 + 3 + 3 = 8");
}

/// Satyr Wayfinder reveals four, may take a land into hand and puts the rest
/// into the graveyard; with no land among them everything is milled.
#[test]
fn satyr_wayfinder_takes_a_land_and_mills_the_rest() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup, pin_top},
        inspect::zone_of,
        play::{pass_until, resolve_everything, select_card, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    let mut s = five_color_setup(&["Satyr Wayfinder", "Gray Ogre"]);
    let top = pin_top(&mut s, &["Gray Ogre", "Mountain", "Forest", "Gray Ogre"]);
    enter_battlefield(&mut s, "Satyr Wayfinder");
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, top[1]);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Hand));
    for rest in [top[0], top[2], top[3]] {
        assert_eq!(zone_of(&s, rest), Some(ZoneType::Graveyard));
    }

    let mut s = five_color_setup(&["Satyr Wayfinder", "Gray Ogre"]);
    let top = pin_top(
        &mut s,
        &["Gray Ogre", "Gray Ogre", "Gray Ogre", "Gray Ogre"],
    );
    enter_battlefield(&mut s, "Satyr Wayfinder");
    resolve_everything(&mut s);
    for card in top {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }
}

/// Courser of Kruphix: a land played from the top of the library is the turn's
/// land play, triggers landfall, and is refused once the drop is used.
#[test]
fn courser_of_kruphix_plays_lands_from_the_top_for_the_land_drop() {
    use crate::support::{
        game::pin_top,
        inspect::{can_play_land, now},
        play::settle,
    };
    use managym::agent::action::Action;

    let mut s = five_color_setup(&["Courser of Kruphix", "Forest", "Plains", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Courser of Kruphix");
    let top = pin_top(&mut s, &["Gray Ogre"])[0];
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_play_land(&s, top), "only lands play from the top");
    let top = pin_top(&mut s, &["Forest"])[0];
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_play_land(&s, top));
    let life = s.life(0);
    let id = now(&s, top);
    let i = s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::PlayLand { object, .. } if *object == id))
        .unwrap();
    s.step_action(i);
    settle(&mut s);
    assert_eq!(s.life(0), life + 1, "landfall");
    let next = pin_top(&mut s, &["Plains"])[0];
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_play_land(&s, next), "the land drop is spent");
}

/// Oracle ruling (2021-03-19): Courser adds no land-play timing; the top land
/// is playable only in your main phase with an empty stack.
#[test]
fn courser_of_kruphix_top_land_waits_for_the_main_phase() {
    use crate::support::{game::pin_top, inspect::can_play_land};
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Courser of Kruphix", "Forest"]);
    s.force_permanent_on_battlefield(0, "Courser of Kruphix");
    let top = pin_top(&mut s, &["Forest"])[0];
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_play_land(&s, top));
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_play_land(&s, top));
}

mod brimaz {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, choose, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::game_object::PermanentId,
    };

    const BRIMAZ: &str = "Brimaz, King of Oreskos";
    const CAT: &str = "Cat Soldier Token";

    fn attacking(s: &crate::support::game::Scenario, id: PermanentId) -> bool {
        s.game().state.permanents[id].as_ref().unwrap().attacking
    }

    #[test]
    fn brimaz_attacking_makes_an_untapped_attacking_cat_soldier() {
        let mut s = five_color_setup(&[BRIMAZ]);
        let brimaz = s.force_permanent_on_battlefield(0, BRIMAZ);
        clear_summoning_sickness(&mut s, brimaz);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, brimaz);
        settle(&mut s);
        let cats = s.battlefield_permanents_named(0, CAT);
        assert_eq!(cats.len(), 1);
        assert!(attacking(&s, cats[0]));
        assert!(!crate::support::inspect::tapped(&s, cats[0]));
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        s.assert_life(1, 20 - 3 - 1);
    }

    fn block_with(
        s: &mut crate::support::game::Scenario,
        blocker: PermanentId,
        attacker: PermanentId,
    ) {
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::DeclareBlocker,
            "blockers".into(),
        );
        while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
            choose(s, |a| match a {
                Action::DeclareBlocker {
                    blocker: b,
                    attacker: chosen,
                    ..
                } if *b == blocker => *chosen == Some(attacker),
                Action::DeclareBlocker { attacker: None, .. } => true,
                _ => false,
            });
        }
    }

    #[test]
    fn brimaz_blocking_makes_a_cat_soldier_blocking_the_same_attacker() {
        let mut s = five_color_setup(&[BRIMAZ, "Gray Ogre"]);
        let brimaz = s.force_permanent_on_battlefield(0, BRIMAZ);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        block_with(&mut s, brimaz, ogre);
        settle(&mut s);
        let cats = s.battlefield_permanents_named(0, CAT);
        assert_eq!(cats.len(), 1);
        let combat = s.game().state.combat.as_ref().unwrap();
        let blockers = &combat.attacker_to_blockers[&ogre];
        assert!(blockers.contains(&brimaz) && blockers.contains(&cats[0]));
    }
    /// CR 509.3g: the Cat Soldier enters blocking the flyer Brimaz blocks even
    /// though it has neither flying nor reach (entering blocking ignores
    /// blocking restrictions).
    #[test]
    fn the_blocking_cat_soldier_ignores_blocking_restrictions() {
        use crate::support::game::until_end_of_turn;
        use managym::state::{
            card::{Keyword, Keywords},
            effect::Modification,
        };
        let mut s = five_color_setup(&[BRIMAZ, "Wind Drake"]);
        let brimaz = s.force_permanent_on_battlefield(0, BRIMAZ);
        let drake = s.force_permanent_on_battlefield(1, "Wind Drake");
        clear_summoning_sickness(&mut s, drake);
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        attack_with(&mut s, drake);
        until_end_of_turn(
            &mut s,
            brimaz,
            Modification::AddKeywords(Keywords::of(&[Keyword::Reach])),
        );
        block_with(&mut s, brimaz, drake);
        settle(&mut s);
        let cat = s.battlefield_permanents_named(0, CAT)[0];
        let combat = s.game().state.combat.as_ref().unwrap();
        assert!(combat.attacker_to_blockers[&drake].contains(&cat));
    }

    /// CR 509.3g: if the blocked attacker has left combat before the trigger
    /// resolves, the Cat Soldier is still created but blocks nothing.
    #[test]
    fn the_cat_soldier_still_enters_when_the_blocked_attacker_left_combat() {
        let mut s = five_color_setup(&[BRIMAZ, "Gray Ogre"]);
        let brimaz = s.force_permanent_on_battlefield(0, BRIMAZ);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        block_with(&mut s, brimaz, ogre);
        let ogre_object = s.game().permanent_object(ogre).unwrap();
        crate::support::game::move_card(
            &mut s,
            ogre_object,
            managym::state::zone::ZoneType::Graveyard,
        );
        settle(&mut s);
        let cats = s.battlefield_permanents_named(0, CAT);
        assert_eq!(cats.len(), 1);
        let combat = s.game().state.combat.as_ref().unwrap();
        assert!(!combat
            .attacker_to_blockers
            .values()
            .any(|blockers| blockers.contains(&cats[0])));
    }

    /// The Cat Soldier enters attacking but was never declared as an
    /// attacker (CR 508.4), so "whenever a creature attacks" abilities skip it.
    #[test]
    fn the_attacking_cat_soldier_does_not_trigger_attack_abilities() {
        let mut s = five_color_setup(&[BRIMAZ, "Sabotage Strategist"]);
        let brimaz = s.force_permanent_on_battlefield(0, BRIMAZ);
        s.force_permanent_on_battlefield(1, "Sabotage Strategist");
        clear_summoning_sickness(&mut s, brimaz);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, brimaz);
        settle(&mut s);
        let cat = s.battlefield_permanents_named(0, CAT)[0];
        assert!(attacking(&s, cat));
        assert_eq!(
            s.game().characteristics(brimaz).power,
            2,
            "Brimaz was shrunk"
        );
        assert_eq!(s.game().characteristics(cat).power, 1, "the Cat was not");
    }
}

/// Ruling aef171: the Cat Soldier's controller picks its defender as it
/// enters, independent of the player or planeswalker Brimaz attacks.
#[test]
fn brimaz_cat_soldier_chooses_its_own_defender() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, set_counters},
        inspect::offered_targets,
        play::{attack_with, settle},
    };
    use managym::{
        flow::{combat::AttackTarget, turn::StepKind},
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
        },
    };
    let mut s = combat_priority_setup(&["Brimaz, King of Oreskos", "Ajani Resolute"]);
    let brimaz = s.force_permanent_on_battlefield(0, "Brimaz, King of Oreskos");
    clear_summoning_sickness(&mut s, brimaz);
    let walker = s.force_permanent_on_battlefield(1, "Ajani Resolute");
    set_counters(&mut s, walker, CounterKind::Loyalty, 4);
    let walker_object = s.game().permanent_object(walker).unwrap();
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, brimaz);
    s.pass_priority();
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::Player(PlayerId(1))));
    assert!(offered.contains(&Target::Permanent(walker)));
    assert!(s.choose_target(Target::Permanent(walker)));
    settle(&mut s);
    let token = s.battlefield_permanents_named(0, "Cat Soldier Token")[0];
    let combat = s.game().state.combat.as_ref().unwrap();
    assert!(matches!(
        combat.defender(brimaz),
        Some(AttackTarget::Player(_))
    ));
    assert_eq!(
        combat.defender(token),
        Some(AttackTarget::Permanent(walker_object))
    );
}
