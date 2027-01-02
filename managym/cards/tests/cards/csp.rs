//! Tests for cards filed in `src/csp.rs`, in card order.

use crate::support::game::move_card;
use crate::support::inspect::{permanent_of, zone_of};
use crate::support::{
    game::{five_color_setup, set_counters},
    inspect::{counters_of, keywords, permanent_named},
    play::{activate, settle},
};
use managym::state::{card::Keyword, permanent::CounterKind, zone::ZoneType};

/// Dark Depths enters with ten ice counters; removing the last one triggers
/// once, sacrificing it for Marit Lage.
#[test]
fn dark_depths_becomes_marit_lage_when_its_last_ice_counter_is_removed() {
    let mut s = five_color_setup(&["Dark Depths"]);
    let object = crate::support::inspect::library_card(&s, 0, "Dark Depths");
    let object = move_card(&mut s, object, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    let depths = permanent_of(&s, object).unwrap();
    assert_eq!(counters_of(&s, depths, CounterKind::Ice), 10);
    assert!(s.game().characteristics(depths).mana_abilities.is_empty());
    activate(&mut s, depths, 0);
    settle(&mut s);
    assert_eq!(counters_of(&s, depths, CounterKind::Ice), 9);
    set_counters(&mut s, depths, CounterKind::Ice, 1);
    activate(&mut s, depths, 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, object), Some(ZoneType::Graveyard));
    let lage = permanent_named(&s, "Marit Lage");
    let view = s.game().characteristics(lage);
    assert_eq!(view.pt(), (20, 20));
    assert!(keywords(&s, lage).has(Keyword::Flying));
    assert!(keywords(&s, lage).has(Keyword::Indestructible));
    assert_eq!(s.battlefield_permanents_named(0, "Marit Lage").len(), 1);
}

#[test]
fn foundations_spell_flashfreeze() {
    crate::check_counterspell("Flashfreeze", "Gray Ogre", "Bonesplitter");
}

#[test]
fn foundations_5e_deathmark() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{card_of, offered_targets, zone_of};
    use crate::support::play::{cast, settle};
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&[
        "Deathmark",
        "Savannah Lions",
        "Llanowar Elves",
        "Gray Ogre",
        "Lathril, Blade of the Elves",
    ]);
    let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
    let elves = s.force_permanent_on_battlefield(1, "Llanowar Elves");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let lathril = s.force_permanent_on_battlefield(1, "Lathril, Blade of the Elves");
    let card = card_of(&s, lathril);
    cast(&mut s, "Deathmark");
    let offers = offered_targets(&s);
    assert!(offers.contains(&Target::Permanent(lions)));
    assert!(offers.contains(&Target::Permanent(elves)));
    assert!(!offers.contains(&Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(lathril)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

#[test]
fn dark_depths_retriggers_after_a_counter_but_cannot_sacrifice_a_departed_land() {
    use crate::support::{
        game::{force_new_card_in_hand, move_card},
        inspect::card_of,
        play::{cast_card, choose_mode, resolve_top},
    };
    use managym::state::{game_object::Target, stack_object::StackObject};

    let mut s = five_color_setup(&["Dark Depths", "Consign to Memory"]);
    let depths = s.force_permanent_on_battlefield(0, "Dark Depths");
    let object = card_of(&s, depths);
    set_counters(&mut s, depths, CounterKind::Ice, 1);
    activate(&mut s, depths, 0);
    crate::support::play::spend_colorless(&mut s);
    resolve_top(&mut s);
    let stack = &s.game().state.stack_objects;
    assert!(matches!(
        stack.as_slice(),
        [StackObject::TriggeredAbility(_)]
    ));
    let first = stack[0].id();

    let consign = force_new_card_in_hand(&mut s, 1, "Consign to Memory");
    s.pass_priority();
    cast_card(&mut s, consign);
    choose_mode(&mut s, 0);
    assert!(s.choose_target(Target::StackAbility(first)));
    resolve_top(&mut s);
    let stack = &s.game().state.stack_objects;
    assert!(matches!(
        stack.as_slice(),
        [StackObject::TriggeredAbility(_)]
    ));
    assert_ne!(stack[0].id(), first);

    let mut stays = s.clone();
    settle(&mut stays);
    assert_eq!(stays.battlefield_permanents_named(0, "Marit Lage").len(), 1);
    move_card(&mut s, object, ZoneType::Exile);
    s.game_mut().scenario_refresh_priority().unwrap();
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Marit Lage").is_empty());
}

/// Arcum Dagsson: only artifact creatures are legal targets, and their
/// controller sacrifices the target.
#[test]
fn arcum_dagsson_makes_controller_sacrifice_artifact_creature() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::offered_targets,
        play::{activate, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Arcum Dagsson", "Juggernaut", "Gray Ogre", "Bonesplitter"]);
    let arcum = s.force_permanent_on_battlefield(0, "Arcum Dagsson");
    clear_summoning_sickness(&mut s, arcum);
    let jug = s.force_permanent_on_battlefield(1, "Juggernaut");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    activate(&mut s, arcum, 0);
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::Permanent(jug)));
    assert!(!offered.contains(&Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(jug)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Juggernaut").is_empty());
}

/// Arcum Dagsson [2020-08-07]: if the target is an illegal target on
/// resolution the ability does nothing and nobody searches; a legal target is
/// sacrificed and its controller gets the search.
#[test]
fn arcum_dagsson_does_nothing_when_its_target_is_gone() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{activate, resolve_top, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::game_object::Target};
    for target_leaves in [true, false] {
        let mut s = five_color_setup(&["Arcum Dagsson", "Juggernaut", "Bonesplitter"]);
        let arcum = s.force_permanent_on_battlefield(0, "Arcum Dagsson");
        clear_summoning_sickness(&mut s, arcum);
        let jug = s.force_permanent_on_battlefield(1, "Juggernaut");
        activate(&mut s, arcum, 0);
        assert!(s.choose_target(Target::Permanent(jug)));
        if target_leaves {
            let object = s.game().state.permanents[jug].as_ref().unwrap().object;
            move_card(&mut s, object, ZoneType::Graveyard);
        }
        resolve_top(&mut s);
        let searching = !matches!(
            s.action_space().kind,
            ActionSpaceKind::Priority | ActionSpaceKind::GameOver
        );
        assert_eq!(
            searching, !target_leaves,
            "only a legal target earns the search"
        );
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Juggernaut").is_empty());
    }
}

/// Fury of the Horde pitches two red cards (CR 118.9) and adds an additional
/// combat followed by a main phase after this main phase (CR 500.8).
#[test]
fn fury_of_the_horde_exiles_two_red_cards_for_an_extra_combat() {
    use crate::support::game::{clear_hand, five_color_unfunded_setup, move_to_hand};
    use crate::support::inspect::{offer_labels, zone_of};
    use crate::support::play::{cast_card, choose, select_card, settle};
    use managym::agent::action::Action;
    use managym::state::zone::ZoneType;

    let mut s = five_color_unfunded_setup(&["Fury of the Horde", "Gray Ogre", "Hill Giant"]);
    clear_hand(&mut s, 0);
    let fury = move_to_hand(&mut s, "Fury of the Horde");
    let first = move_to_hand(&mut s, "Gray Ogre");
    let second = move_to_hand(&mut s, "Hill Giant");
    cast_card(&mut s, fury);
    if offer_labels(&s).iter().any(|l| l.contains("exile")) {
        choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
    }
    select_card(&mut s, first);
    select_card(&mut s, second);
    settle(&mut s);
    assert_eq!(zone_of(&s, first), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, second), Some(ZoneType::Exile));
    let combats = s.game().state.turn.additional_combats();
    assert!(combats.map(|combat| combat.followed_by_main).eq([true]));
}

#[test]
fn fury_of_the_horde_untaps_the_first_combat_attackers_for_a_second_attack() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        inspect::tapped,
        play::{attack_with_group, cast, pass_until},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};

    for both in [true, false] {
        let mut s = combat_priority_setup(&["Fury of the Horde", "Craw Wurm", "Hill Giant"]);
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        clear_summoning_sickness(&mut s, wurm);
        clear_summoning_sickness(&mut s, giant);
        let turn = s.game().state.turn.turn_number;
        let attackers = [wurm, giant];
        let attackers = &attackers[..if both { 2 } else { 1 }];
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with_group(&mut s, attackers);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert_eq!(s.life(1), if both { 11 } else { 14 });
        assert!(tapped(&s, wurm));
        assert_eq!(tapped(&s, giant), both);

        s.set_player_mana_pool(0, "5RR");
        cast(&mut s, "Fury of the Horde");
        settle(&mut s);
        assert!(!tapped(&s, wurm));
        assert!(!tapped(&s, giant));
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with_group(&mut s, attackers);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert_eq!(s.game().state.turn.turn_number, turn);
        assert_eq!(s.life(1), if both { 2 } else { 8 });
    }
}

#[test]
fn fury_of_the_horde_cannot_pitch_with_fewer_than_two_other_red_cards() {
    use crate::support::game::{clear_hand, five_color_unfunded_setup, move_to_hand};
    use crate::support::play::castable;

    let mut s = five_color_unfunded_setup(&["Fury of the Horde", "Gray Ogre", "Llanowar Elves"]);
    clear_hand(&mut s, 0);
    let fury = move_to_hand(&mut s, "Fury of the Horde");
    move_to_hand(&mut s, "Gray Ogre");
    move_to_hand(&mut s, "Llanowar Elves");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!castable(&mut s, fury));
}

/// Pitching two red cards changes the cost, not the timing: a sorcery stays
/// uncastable during combat (CR 118.9c, 117.1a).
#[test]
fn fury_of_the_horde_alternative_cost_keeps_sorcery_timing() {
    use crate::support::game::{clear_summoning_sickness, combat_priority_setup, move_to_hand};
    use crate::support::play::{attack_with_group, castable, pass_until};
    use managym::agent::action::ActionSpaceKind;

    let mut s = combat_priority_setup(&["Fury of the Horde", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let fury = move_to_hand(&mut s, "Fury of the Horde");
    move_to_hand(&mut s, "Hill Giant");
    move_to_hand(&mut s, "Hill Giant");
    assert!(castable(&mut s, fury), "main phase with two red cards");
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[ogre]);
    pass_until(&mut s, ActionSpaceKind::Priority);
    assert!(!castable(&mut s, fury), "combat");
}

/// Outside a main phase Fury of the Horde only untaps the creatures that
/// attacked; no combat phase is added (CR 500.8).
#[test]
fn fury_of_the_horde_outside_a_main_phase_only_untaps_attackers() {
    use crate::support::game::{clear_summoning_sickness, combat_priority_setup, move_to_hand};
    use crate::support::inspect::tapped;
    use crate::support::play::{attack_with, cast_card, pass_until};
    use managym::agent::action::ActionSpaceKind;

    let mut s = combat_priority_setup(&["Fury of the Horde", "Gray Ogre", "High Fae Trickster"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let bystander = s.force_permanent_on_battlefield(0, "High Fae Trickster");
    s.game_mut().state.permanents[bystander]
        .as_mut()
        .unwrap()
        .tapped = true;
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, ogre);
    assert!(tapped(&s, ogre));
    s.set_player_mana_pool(0, "5RR");
    let fury = move_to_hand(&mut s, "Fury of the Horde");
    cast_card(&mut s, fury);
    settle(&mut s);
    assert!(!tapped(&s, ogre));
    assert!(tapped(&s, bystander), "only creatures that attacked untap");
    assert!(s.game().state.turn.additional_combats().next().is_none());
}

/// CR 118.9d: an alternative cost does not remove cost increases, so Thalia's
/// {1} tax is still paid when pitching two red cards.
#[test]
fn fury_of_the_horde_still_pays_a_cost_increase_when_pitching() {
    use crate::support::game::{clear_hand, five_color_unfunded_setup, move_to_hand};
    use crate::support::play::castable;

    let mut s = five_color_unfunded_setup(&[
        "Fury of the Horde",
        "Gray Ogre",
        "Hill Giant",
        "Thalia, Guardian of Thraben",
    ]);
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    clear_hand(&mut s, 0);
    let fury = move_to_hand(&mut s, "Fury of the Horde");
    move_to_hand(&mut s, "Gray Ogre");
    move_to_hand(&mut s, "Hill Giant");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!castable(&mut s, fury), "the one-mana tax is unpaid");
    s.set_player_mana_pool(0, "1");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(castable(&mut s, fury));
}

/// CR 401.2, 603.7: the look is private to the activator, and the draw comes at
/// the next turn's upkeep (whoever's turn it is), once.
#[test]
fn mishras_bauble_looks_privately_and_draws_at_the_next_upkeep() {
    use crate::support::{
        game::pin_library_top,
        inspect::hand,
        play::{activate, enter_and_settle},
    };
    use managym::{
        agent::observation::Observation,
        flow::turn::StepKind,
        state::game_object::{PlayerId, Target},
    };

    for target in [1, 0] {
        let mut s = five_color_setup(&["Mishra's Bauble", "Gray Ogre"]);
        enter_and_settle(&mut s, "Mishra's Bauble");
        let bauble = permanent_named(&s, "Mishra's Bauble");
        pin_library_top(&mut s, target, &["Gray Ogre"]);
        activate(&mut s, bauble, 0);
        assert!(s.choose_target(Target::Player(PlayerId(target))));
        settle(&mut s);
        let mine = Observation::for_player(s.game(), PlayerId(0));
        let theirs = Observation::for_player(s.game(), PlayerId(1));
        let (mine, theirs) = if target == 1 {
            (mine.opponent.known_library, theirs.agent.known_library)
        } else {
            (mine.agent.known_library, theirs.opponent.known_library)
        };
        assert_eq!(mine.len(), 1, "the activator knows the top card");
        assert!(theirs.is_empty(), "nobody else learns it");
        let before = hand(&s, 0).len();
        s.advance_until(
            |s| s.active_player() == 1 && s.current_step() == StepKind::Upkeep,
            "opponent upkeep".into(),
        );
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 1, "drawn at the next upkeep");
        s.advance_until(
            |s| s.active_player() == 0 && s.current_step() == StepKind::Upkeep,
            "own upkeep".into(),
        );
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 1, "the delayed draw is spent");
    }
}

/// Looking at the opponent's top card records it for the activator's known
/// decklist and not the opponent's (viewer privacy).
#[test]
fn mishras_bauble_look_enters_only_the_activators_known_decklist() {
    use crate::support::{
        game::pin_library_top,
        play::{activate, enter_and_settle},
    };
    use managym::state::game_object::{PlayerId, Target};

    let mut s = five_color_setup(&["Mishra's Bauble", "Gray Ogre"]);
    enter_and_settle(&mut s, "Mishra's Bauble");
    let bauble = permanent_named(&s, "Mishra's Bauble");
    pin_library_top(&mut s, 1, &["Gray Ogre"]);
    let mine = s.game().known_decklist(PlayerId(0)).unwrap().known_main;
    let theirs = s.game().known_decklist(PlayerId(1)).unwrap().known_main;
    activate(&mut s, bauble, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    let known_main = |s: &crate::support::game::Scenario, p| {
        s.game().known_decklist(PlayerId(p)).unwrap().known_main
    };
    assert_ne!(known_main(&s, 0), mine);
    assert_eq!(known_main(&s, 1), theirs);
}

/// An additional upkeep step is not "the next turn's upkeep": Bauble
/// activated in the first of two upkeeps draws only at the next turn's.
#[test]
fn mishras_bauble_ignores_an_additional_upkeep_of_the_same_turn() {
    use crate::support::{
        inspect::hand,
        play::{activate, enter_and_settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::game_object::{PlayerId, Target},
    };

    let mut s = five_color_setup(&["Mishra's Bauble", "Gray Ogre"]);
    enter_and_settle(&mut s, "Mishra's Bauble");
    let bauble = permanent_named(&s, "Mishra's Bauble");
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.game_mut().state.turn.additional_upkeep_steps = 1;
    activate(&mut s, bauble, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    let base = hand(&s, 0).len();
    s.advance_until(
        |s| s.current_step() == StepKind::Main && s.active_player() == 0,
        "main of the same turn".into(),
    );
    assert_eq!(hand(&s, 0).len(), base + 1, "only the draw step drew");
    s.advance_until(
        |s| s.active_player() == 1 && s.current_step() == StepKind::Upkeep,
        "next turn's upkeep".into(),
    );
    settle(&mut s);
    assert_eq!(
        hand(&s, 0).len(),
        base + 2,
        "drawn at the next turn's upkeep"
    );
}

/// Commandeer: two blue cards pay its alternative cost (CR 118.9); the spell
/// it steals changes controller before it is retargeted (CR 108.4a, 115.7).
mod commandeer {
    use crate::support::{
        game::{clear_hand, five_color_setup, force_new_card_in_hand, Scenario},
        inspect::{now, offered_targets, stack_spell_card, top_spell, zone_of},
        play::{cast, cast_card, castable, choose, select_card, settle, target_opponent},
    };
    use managym::agent::action::Action;
    use managym::state::{
        game_object::{ObjectId, PlayerId, Target},
        zone::ZoneType,
    };

    /// Player 0 casts Lightning Bolt at player 1; player 1 holds Commandeer
    /// with `blue` Counterspells (and one Giant Growth) in hand.
    fn stolen_bolt(blue: usize) -> (Scenario, ObjectId, ObjectId, Vec<ObjectId>) {
        let mut s = five_color_setup(&[
            "Commandeer",
            "Lightning Bolt",
            "Counterspell",
            "Giant Growth",
        ]);
        let bolt = cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        let bolt = now(&s, bolt);
        s.pass_priority();
        clear_hand(&mut s, 1);
        let pitched = (0..blue)
            .map(|_| force_new_card_in_hand(&mut s, 1, "Counterspell"))
            .collect();
        force_new_card_in_hand(&mut s, 1, "Giant Growth");
        let commandeer = force_new_card_in_hand(&mut s, 1, "Commandeer");
        (s, bolt, commandeer, pitched)
    }

    #[test]
    fn it_needs_two_other_blue_cards() {
        for blue in [0, 1] {
            let (mut s, _, commandeer, _) = stolen_bolt(blue);
            s.set_player_mana_pool(1, "");
            assert!(!castable(&mut s, commandeer), "{blue} blue card(s)");
        }
        let (mut s, _, commandeer, _) = stolen_bolt(2);
        s.set_player_mana_pool(1, "");
        assert!(castable(&mut s, commandeer));
    }

    #[test]
    fn exiling_two_blue_cards_steals_the_spell_and_it_can_be_aimed_back() {
        let (mut s, bolt, commandeer, pitched) = stolen_bolt(2);
        s.set_player_mana_pool(1, "");
        cast_card(&mut s, commandeer);
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. }))
        {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }
        assert!(s.choose_target(Target::StackSpell(bolt)));
        for &card in &pitched {
            select_card(&mut s, card);
        }
        for &card in &pitched {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        }
        s.pass_priority();
        s.pass_priority();
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Player(PlayerId(0))));
        assert_eq!(top_spell(&s).controller, PlayerId(1));
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        assert_eq!((s.life(0), s.life(1)), (17, 20));
        // CR 608.2: the stolen spell goes to its owner's graveyard.
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    }

    /// Player 1 exiles two blue cards to Commandeer the spell on top of the
    /// stack (targeting it, keeping its targets).
    fn commandeer_top_spell(s: &mut Scenario, spell: ObjectId) {
        clear_hand(s, 1);
        let pitched: Vec<ObjectId> = (0..2)
            .map(|_| force_new_card_in_hand(s, 1, "Counterspell"))
            .collect();
        let commandeer = force_new_card_in_hand(s, 1, "Commandeer");
        s.set_player_mana_pool(1, "");
        cast_card(s, commandeer);
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. }))
        {
            choose(s, |a| matches!(a, Action::PayCost { .. }));
        }
        assert!(s.choose_target(Target::StackSpell(spell)));
        for &card in &pitched {
            select_card(s, card);
        }
    }

    /// Ruling 2006-07-15: a copy made by the stolen spell's storm trigger is
    /// controlled by the player who cast the spell (CR 702.40a, 707.10).
    #[test]
    fn storm_copies_are_controlled_by_the_player_who_cast_the_stolen_spell() {
        let mut s =
            five_color_setup(&["Commandeer", "Counterspell", "Lightning Bolt", "Grapeshot"]);
        let bolt = cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        let _ = bolt;
        s.pass_priority();
        settle(&mut s);
        let grapeshot = cast(&mut s, "Grapeshot");
        target_opponent(&mut s);
        crate::support::play::pay_rest(&mut s);
        let grapeshot = now(&s, grapeshot);
        s.pass_priority();
        commandeer_top_spell(&mut s, grapeshot);
        s.pass_priority();
        s.pass_priority();
        // Commandeer resolved: player 1 controls Grapeshot; the storm trigger
        // is next and its copy must belong to player 0.
        assert_eq!(top_spell(&s).controller, PlayerId(1));
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        s.pass_priority();
        s.pass_priority();
        // The copy's controller, not the new owner of Grapeshot, picks its
        // targets.
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        let copy = top_spell(&s);
        assert_eq!(copy.controller, PlayerId(0));
    }

    /// Ruling 2007-02-01: buyback applies to the card, so the new controller's
    /// resolution returns it to its owner's hand.
    #[test]
    fn a_stolen_spell_with_buyback_paid_returns_to_its_owners_hand() {
        let mut s = five_color_setup(&["Commandeer", "Counterspell", "Corpse Dance"]);
        let dance = cast(&mut s, "Corpse Dance");
        let dance = now(&s, dance);
        crate::support::play::pay_or_decline(&mut s, true);
        crate::support::play::spend_colorless(&mut s);
        assert!(top_spell(&s).announced_costs.was_buyback_paid());
        s.pass_priority();
        commandeer_top_spell(&mut s, dance);
        s.pass_priority();
        s.pass_priority();
        settle(&mut s);
        assert_eq!(zone_of(&s, dance), Some(ZoneType::Hand));
    }

    /// Judge Test 4302 q1: Commandeer takes Mana Drain and retargets it at
    /// Commandeer itself. Commandeer has left the stack, so Mana Drain's only
    /// target is illegal and it does not resolve (CR 608.2b): no delayed mana.
    #[test]
    fn commandeer_retargeting_mana_drain_at_itself_fizzles_it() {
        use managym::flow::turn::PhaseKind;
        let mut s = five_color_setup(&["Commandeer", "Counterspell", "Gray Ogre", "Mana Drain"]);
        s.set_player_mana_pool(0, "2R");
        let ogre = cast(&mut s, "Gray Ogre");
        let ogre = now(&s, ogre);
        force_new_card_in_hand(&mut s, 1, "Mana Drain");
        s.set_player_mana_pool(1, "UU");
        s.pass_priority();
        choose(&mut s, |a| {
            matches!(
                a,
                Action::CastSpell {
                    player: PlayerId(1),
                    ..
                }
            )
        });
        assert!(s.choose_target(Target::StackSpell(ogre)));
        let drain = stack_spell_card(&s, "Mana Drain");
        commandeer_top_spell(&mut s, drain);
        s.pass_priority();
        s.pass_priority();
        // Commandeer resolved; the new controller of Mana Drain may retarget.
        let offered = offered_targets(&s);
        let commandeer = offered
            .iter()
            .copied()
            .find(|t| matches!(t, Target::StackSpell(_)))
            .expect("a stack spell is offered as Mana Drain's new target");
        assert!(s.choose_target(commandeer));
        settle(&mut s);
        s.advance_to_phase(PhaseKind::PostcombatMain);
        settle(&mut s);
        assert_eq!(s.game().state.players[1].mana_pool.total(), 0);
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    }

    /// Rulings 2006-07-15: control flips before new targets are chosen, so
    /// "target creature you control" is re-read for the new controller and
    /// only the thief's creatures are offered (CR 108.4a, 115.7).
    #[test]
    fn a_relative_target_is_retargeted_from_the_new_controllers_point_of_view() {
        let mut s = five_color_setup(&[
            "Commandeer",
            "Counterspell",
            "Magic Damper",
            "Gray Ogre",
            "Bear Cub",
        ]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let bear = s.force_permanent_on_battlefield(1, "Bear Cub");
        let damper = cast(&mut s, "Magic Damper");
        assert!(s.choose_target(Target::Permanent(ogre)));
        let damper = now(&s, damper);
        s.pass_priority();
        commandeer_top_spell(&mut s, damper);
        s.pass_priority();
        s.pass_priority();
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Permanent(bear)));
        assert!(!offered.contains(&Target::Permanent(ogre)));
    }

    /// Commandeer takes a noncreature permanent spell and it enters under the
    /// thief's control (CR 108.4a); a creature spell is not a legal target.
    #[test]
    fn a_stolen_noncreature_permanent_spell_enters_under_the_thiefs_control() {
        let mut s = five_color_setup(&["Commandeer", "Counterspell", "Bonesplitter"]);
        let ring = cast(&mut s, "Bonesplitter");
        crate::support::play::pay_rest(&mut s);
        let ring = now(&s, ring);
        s.pass_priority();
        commandeer_top_spell(&mut s, ring);
        s.pass_priority();
        s.pass_priority();
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Bonesplitter").len(), 1);
        assert!(s.battlefield_permanents_named(0, "Bonesplitter").is_empty());
    }

    #[test]
    fn a_creature_spell_is_not_a_legal_commandeer_target() {
        let mut s = five_color_setup(&["Commandeer", "Counterspell", "Gray Ogre"]);
        s.set_player_mana_pool(0, "2R");
        let ogre = cast(&mut s, "Gray Ogre");
        let ogre = now(&s, ogre);
        clear_hand(&mut s, 1);
        for _ in 0..2 {
            force_new_card_in_hand(&mut s, 1, "Counterspell");
        }
        let commandeer = force_new_card_in_hand(&mut s, 1, "Commandeer");
        s.pass_priority();
        s.set_player_mana_pool(1, "");
        let _ = ogre;
        assert!(
            !castable(&mut s, commandeer),
            "no noncreature spell to take"
        );
    }
}
