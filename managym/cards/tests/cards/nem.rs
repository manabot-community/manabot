//! Nemesis card behavior.

use crate::support::{
    game::{
        clear_hand, enters_battlefield_with_triggers, five_color_setup, force_new_card_in_hand,
        move_card, set_counters, Scenario,
    },
    inspect::{
        can_activate, can_play_land, card_of, counters_of, now, permanent, permanent_of, tapped,
        zone_of,
    },
    play::{
        activate, cast, choose, enter_and_settle, move_and_settle, pass_until, resolve_top,
        select_card, settle, spend_colorless,
    },
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
    state::{
        card::StaticAbility,
        effect::{Affected, EffectDuration, Modification},
        game_object::{PermanentId, PlayerId, Target},
        permanent::CounterKind,
        zone::ZoneType,
    },
};

/// 2004-10-04 and 2007-05-01 rulings: putting the land is optional and is not
/// the turn's land play.
#[test]
fn terrain_generator_puts_a_basic_land_without_using_the_land_play() {
    for take in [true, false] {
        let mut s = five_color_setup(&["Terrain Generator"]);
        clear_hand(&mut s, 0);
        let generator = s.force_permanent_on_battlefield(0, "Terrain Generator");
        let forest = force_new_card_in_hand(&mut s, 0, "Forest");
        let island = force_new_card_in_hand(&mut s, 0, "Island");
        s.set_player_mana_pool(0, "2");
        activate(&mut s, generator, 0);
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        if take {
            select_card(&mut s, forest);
        } else {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        settle(&mut s);
        let forests = s.battlefield_permanents_named(0, "Forest");
        assert_eq!(forests.len(), usize::from(take));
        assert!(forests
            .iter()
            .all(|&land| s.game().state.permanents[land].as_ref().unwrap().tapped));
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_play_land(&s, island));
    }
}

/// Daze may be cast by returning an Island instead of paying its mana cost.
#[test]
fn daze_returns_an_island_instead_of_paying_and_counters_unless_one_is_paid() {
    let mut s = five_color_setup(&["Craw Wurm", "Daze"]);
    let wurm = cast(&mut s, "Craw Wurm");
    spend_colorless(&mut s);
    s.force_card_in_hand(1, "Daze");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    s.force_permanent_on_battlefield(1, "Island");
    let islands = s.battlefield_permanents_named(1, "Island").len();
    crate::support::play::cast_only(&mut s);
    let labels = crate::support::inspect::offer_labels(&s);
    let alternative = labels.iter().position(|l| l.contains("instead")).unwrap();
    s.step_action(alternative);
    assert!(s.choose_target(Target::StackSpell(wurm)));
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(1, "Island").len(),
        islands - 1
    );
    assert_eq!(zone_of(&s, wurm), Some(ZoneType::Graveyard));
}

#[test]
fn parallax_wave_survives_its_last_fade_counter() {
    let mut s = five_color_setup(&["Parallax Wave"]);
    let card = enter_and_settle(&mut s, "Parallax Wave");
    let wave = permanent_of(&s, card).unwrap();
    for before in (1..=5).rev() {
        s.advance_to_active_step(1, StepKind::Upkeep);
        settle(&mut s);
        assert_eq!(counters_of(&s, wave, CounterKind::Fade), before);
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(&mut s);
        assert_eq!(permanent_of(&s, card), Some(wave));
        assert_eq!(counters_of(&s, wave, CounterKind::Fade), before - 1);
    }
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

fn activate_wave(s: &mut Scenario, wave: PermanentId, creature: PermanentId) {
    let before = counters_of(s, wave, CounterKind::Fade);
    activate(s, wave, 0);
    assert!(s.choose_target(Target::Permanent(creature)));
    assert_eq!(counters_of(s, wave, CounterKind::Fade), before - 1);
}

#[test]
fn parallax_wave_returns_cards_to_owners_when_fading_fails() {
    let mut s = five_color_setup(&["Parallax Wave", "Gray Ogre", "Agent of Treachery"]);
    let card = enter_and_settle(&mut s, "Parallax Wave");
    let wave = permanent_of(&s, card).unwrap();
    let creatures = [0, 0, 1, 1].map(|owner| s.force_permanent_on_battlefield(owner, "Gray Ogre"));
    let cards = creatures.map(|id| card_of(&s, id));
    enters_battlefield_with_triggers(&mut s, 1, "Agent of Treachery");
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(creatures[0])));
    settle(&mut s);
    assert_eq!(permanent(&s, creatures[0]).controller, PlayerId(1));
    let token = s
        .game_mut()
        .create_token("token.knight_3_3_w", PlayerId(0))
        .unwrap();
    for id in creatures.into_iter().chain([token]) {
        activate_wave(&mut s, wave, id);
        settle(&mut s);
    }
    assert_eq!(permanent_of(&s, card), Some(wave));
    assert!(!can_activate(&s, wave));
    for id in cards {
        assert_eq!(zone_of(&s, id), Some(ZoneType::Exile));
    }
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    for (id, owner) in cards.into_iter().zip([0, 0, 1, 1]) {
        assert_eq!(
            permanent(&s, permanent_of(&s, id).unwrap()).controller,
            PlayerId(owner)
        );
    }
    assert!(s.battlefield_permanents_named(0, "Knight").is_empty());
}

/// CR 607.2a, 400.7. Each Wave returns itself before its older activation resolves.
#[test]
fn parallax_wave_self_exile_strands_each_pending_target() {
    use crate::support::game::until_end_of_turn;

    let mut s = five_color_setup(&["Parallax Wave", "Gray Ogre"]);
    let card = enter_and_settle(&mut s, "Parallax Wave");
    let mut stranded = Vec::new();
    for _ in 0..2 {
        let wave = permanent_of(&s, now(&s, card)).unwrap();
        // Apply Opalescence's animation to each new appearance.
        until_end_of_turn(
            &mut s,
            wave,
            Modification::SetBasePt {
                power: Some(4),
                toughness: Some(4),
            },
        );
        until_end_of_turn(&mut s, wave, Modification::BecomeCreature);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        stranded.push(card_of(&s, ogre));
        activate_wave(&mut s, wave, ogre);
        activate_wave(&mut s, wave, wave);
        settle(&mut s);
        let fresh = permanent_of(&s, now(&s, card)).unwrap();
        assert_eq!(counters_of(&s, fresh, CounterKind::Fade), 5);
        for &target in &stranded {
            assert_eq!(zone_of(&s, target), Some(ZoneType::Exile));
        }
    }
}

/// CR 400.7 and 607.2a. The old return resolves before the second activation.
/// Neither the old upkeep nor the new return can act on a different appearance.
#[test]
fn parallax_wave_blink_separates_links_and_pending_abilities() {
    let mut s = five_color_setup(&["Parallax Wave", "Gray Ogre"]);
    let card = enter_and_settle(&mut s, "Parallax Wave");
    let wave = permanent_of(&s, card).unwrap();
    let [first, late] = [0, 1].map(|p| s.force_permanent_on_battlefield(p, "Gray Ogre"));
    let [returned, stranded] = [first, late].map(|id| card_of(&s, id));
    activate_wave(&mut s, wave, first);
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    activate_wave(&mut s, wave, late);
    move_card(&mut s, card, ZoneType::Exile);
    let fresh = move_and_settle(&mut s, card, ZoneType::Battlefield);
    assert_ne!(fresh, card);
    let new_wave = permanent_of(&s, fresh).unwrap();
    assert_eq!(counters_of(&s, new_wave, CounterKind::Fade), 5);
    assert_ne!(now(&s, returned), returned);
    assert_eq!(zone_of(&s, stranded), Some(ZoneType::Exile));
    let again = permanent_of(&s, returned).unwrap();
    activate_wave(&mut s, new_wave, again);
    settle(&mut s);
    assert_eq!(zone_of(&s, returned), Some(ZoneType::Exile));
    move_and_settle(&mut s, fresh, ZoneType::Graveyard);
    assert_eq!(zone_of(&s, returned), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, stranded), Some(ZoneType::Exile));
}

fn wire_setup() -> (Scenario, PermanentId) {
    let mut s = five_color_setup(&[
        "Tangle Wire",
        "Gray Ogre",
        "Sol Ring",
        "Parallax Wave",
        "Yawgmoth, Thran Physician",
    ]);
    let card = enter_and_settle(&mut s, "Tangle Wire");
    let wire = permanent_of(&s, card).unwrap();
    assert_eq!(counters_of(&s, wire, CounterKind::Fade), 4);
    (s, wire)
}

#[test]
fn tangle_wire_opponent_selects_distinct_untapped_permanents_in_order() {
    let (mut s, wire) = wire_setup();
    let eligible = ["Forest", "Sol Ring", "Gray Ogre", "Island", "Mountain"]
        .map(|name| s.force_permanent_on_battlefield(1, name));
    let enchantment = s.force_permanent_on_battlefield(1, "Parallax Wave");
    let land = s.force_permanent_on_battlefield(1, "Swamp");
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.game_mut().state.permanents[land].as_mut().unwrap().tapped = true;
    resolve_top(&mut s);
    let mut remaining = eligible.map(|id| card_of(&s, id)).to_vec();
    for pick in [1, 2, 0, 1] {
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        let expected: Vec<_> = remaining
            .iter()
            .map(|&object| Action::SelectCard {
                player: PlayerId(1),
                object,
            })
            .collect();
        assert_eq!(s.action_space().actions, expected);
        assert!(eligible.iter().all(|&id| !tapped(&s, id)));
        let object = remaining.remove(pick);
        s.assert_exact_restore(|s| select_card(s, object));
    }
    for id in eligible {
        assert_eq!(tapped(&s, id), !remaining.contains(&card_of(&s, id)));
    }
    assert!(!tapped(&s, enchantment));
    assert!(!tapped(&s, wire));
    assert_eq!(counters_of(&s, wire, CounterKind::Fade), 4);
}

#[test]
fn tangle_wire_controller_orders_fading_and_can_tap_wire_itself() {
    let (mut s, wire) = wire_setup();
    let lands = ["Forest", "Plains", "Island", "Mountain"]
        .map(|name| s.force_permanent_on_battlefield(0, name));
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
    assert_eq!(s.action_space().actions.len(), 2);
    for (order, count) in [(0, 3), (1, 4)] {
        let mut line = s.clone();
        line.step_action(order);
        resolve_top(&mut line);
        if order == 0 {
            resolve_top(&mut line);
        }
        assert_eq!(counters_of(&line, wire, CounterKind::Fade), count);
        let source = card_of(&line, wire);
        select_card(&mut line, source);
        for &land in &lands[..count as usize - 1] {
            let object = card_of(&line, land);
            select_card(&mut line, object);
        }
        settle(&mut line);
        assert!(tapped(&line, wire));
        assert_eq!(
            lands.iter().filter(|&&land| tapped(&line, land)).count(),
            count as usize - 1
        );
        assert_eq!(counters_of(&line, wire, CounterKind::Fade), 3);
    }
}

#[test]
fn tangle_wire_uses_resolving_or_last_known_count_even_if_it_reenters() {
    for blink in [false, true] {
        let (mut s, wire) = wire_setup();
        let source = card_of(&s, wire);
        let yawgmoth = s.force_permanent_on_battlefield(1, "Yawgmoth, Thran Physician");
        set_counters(&mut s, wire, CounterKind::Fade, 1);
        let [a, b] = ["Forest", "Gray Ogre"].map(|name| s.force_permanent_on_battlefield(1, name));
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert_eq!(s.game().state.stack_objects.len(), 1);
        // The trigger sees one at upkeep, two after proliferate, and four on a fresh Wire.
        let discard = force_new_card_in_hand(&mut s, 1, "Mountain");
        s.set_player_mana_pool(1, "BB");
        activate(&mut s, yawgmoth, 1);
        select_card(&mut s, discard);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(wire)));
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        assert_eq!(counters_of(&s, wire, CounterKind::Fade), 2);
        if blink {
            move_card(&mut s, source, ZoneType::Exile);
            move_card(&mut s, source, ZoneType::Battlefield);
            let fresh = permanent_of(&s, source).unwrap();
            assert_eq!(counters_of(&s, fresh, CounterKind::Fade), 4);
        }
        resolve_top(&mut s);
        for id in [b, yawgmoth] {
            let object = card_of(&s, id);
            select_card(&mut s, object);
        }
        assert!(tapped(&s, yawgmoth));
        assert!(!tapped(&s, a));
        assert!(tapped(&s, b));
    }
}

#[test]
fn tangle_wire_taps_only_as_many_as_available_without_a_choice() {
    for (fade, available) in [(4, 0), (4, 2), (0, 2)] {
        let (mut s, wire) = wire_setup();
        set_counters(&mut s, wire, CounterKind::Fade, fade);
        let lands: Vec<_> = ["Forest", "Island"]
            .into_iter()
            .take(available)
            .map(|name| s.force_permanent_on_battlefield(1, name))
            .collect();
        s.advance_to_active_step(1, StepKind::Upkeep);
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert!(lands.iter().all(|&id| tapped(&s, id) == (fade > 0)));
        assert!(!tapped(&s, wire));
    }
}

#[test]
fn copying_tangle_wire_uses_printed_fading_not_current_counters() {
    let mut s = five_color_setup(&["Tangle Wire", "Copy Artifact"]);
    let card = enter_and_settle(&mut s, "Tangle Wire");
    let wire = permanent_of(&s, card).unwrap();
    set_counters(&mut s, wire, CounterKind::Fade, 1);
    let copy = cast(&mut s, "Copy Artifact");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(wire)));
    settle(&mut s);
    let copied = permanent_of(&s, copy).unwrap();
    assert_eq!(counters_of(&s, copied, CounterKind::Fade), 4);
    assert_eq!(counters_of(&s, wire, CounterKind::Fade), 1);
}

#[test]
fn each_granted_fading_instance_triggers_until_abilities_are_lost() {
    let mut s = five_color_setup(&["Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let object = card_of(&s, ogre);
    for n in [2, 3] {
        s.game_mut().apply_continuous(
            None,
            PlayerId(0),
            [Affected::Object(object)],
            Modification::GrantStatic(Box::new(StaticAbility::Fading(n))),
            EffectDuration::Indefinite,
        );
    }
    assert_eq!(counters_of(&s, ogre, CounterKind::Fade), 0);
    set_counters(&mut s, ogre, CounterKind::Fade, 2);
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(counters_of(&s, ogre, CounterKind::Fade), 0);
    s.game_mut().apply_continuous(
        None,
        PlayerId(0),
        [Affected::Object(object)],
        Modification::LoseAllAbilities,
        EffectDuration::Indefinite,
    );
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(permanent_of(&s, object), Some(ogre));
}

#[test]
fn tangle_wire_is_ineligible_when_already_tapped() {
    let (mut s, wire) = wire_setup();
    let lands = ["Forest", "Plains", "Island", "Mountain"]
        .map(|name| s.force_permanent_on_battlefield(0, name));
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.step_action(1);
    s.game_mut().state.permanents[wire].as_mut().unwrap().tapped = true;
    resolve_top(&mut s);
    assert!(lands.iter().all(|&land| tapped(&s, land)));
    assert_eq!(counters_of(&s, wire, CounterKind::Fade), 4);
}

mod seal_of_fire {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{activate, settle},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };

    /// Sacrificing Seal of Fire deals 2 damage to a creature.
    #[test]
    fn sacrifice_deals_two_damage_to_a_creature() {
        let mut s = five_color_setup(&["Seal of Fire", "Gray Ogre"]);
        let seal = s.force_permanent_on_battlefield(0, "Seal of Fire");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let (seal_card, ogre_card) = (card_of(&s, seal), card_of(&s, ogre));
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, seal, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(zone_of(&s, seal_card), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Graveyard));
    }

    /// "Any target" includes a player.
    #[test]
    fn sacrifice_deals_two_damage_to_a_player() {
        let mut s = five_color_setup(&["Seal of Fire"]);
        let seal = s.force_permanent_on_battlefield(0, "Seal of Fire");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, seal, 0);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        s.assert_life(1, 18);
        s.assert_life(0, 20);
    }
}

/// Submerge puts a creature on top of its owner's library and is free only
/// when an opponent controls a Forest and you control an Island.
#[test]
fn submerge_is_free_only_with_opposing_forest_and_your_island() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{card_of, top_spell, zone_of},
        play::{cast_card, castable, resolve_top},
    };
    use managym::state::{game_object::Target, player::ManaPayment, zone::ZoneType};
    for (forest, island) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut s = five_color_unfunded_setup(&["Submerge", "Gray Ogre", "Forest", "Island"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        if forest {
            s.force_permanent_on_battlefield(1, "Forest");
        }
        if island {
            s.force_permanent_on_battlefield(0, "Island");
        }
        let spell = force_new_card_in_hand(&mut s, 0, "Submerge");
        assert_eq!(castable(&mut s, spell), forest && island);
        if forest && island {
            let card = card_of(&s, ogre);
            cast_card(&mut s, spell);
            let _ = s.choose_target(Target::Permanent(ogre));
            assert_eq!(top_spell(&s).spent.total(), 0);
            resolve_top(&mut s);
            assert_eq!(zone_of(&s, card), Some(ZoneType::Library));
        }
    }
}
