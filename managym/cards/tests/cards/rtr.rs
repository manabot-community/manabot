//! Tests for cards filed in `src/rtr.rs`, in card order.

use crate::support::{
    game::{clear_summoning_sickness, five_color_unfunded_setup, force_new_card_in_hand},
    inspect::{offered_targets, top_spell},
    play::{
        activate, cast_profile, cast_profiles, choose_mode, settle,
        tapped_dual_land_pays_either_color,
    },
};
use managym::agent::action::ActionSpaceKind;
use managym::state::{
    card::{SpellProfile, TextSwap},
    game_object::{PlayerId, Target},
    mana::Mana,
};

/// Return to Ravnica's five Guildgates enter tapped, do nothing else as they
/// enter, are Gates and pay either of their two colors, and no other.
#[test]
fn guildgates_enter_tapped_and_supply_either_color() {
    for (name, colors) in [
        ("Azorius Guildgate", "WU"),
        ("Golgari Guildgate", "BG"),
        ("Izzet Guildgate", "UR"),
        ("Rakdos Guildgate", "BR"),
        ("Selesnya Guildgate", "GW"),
    ] {
        tapped_dual_land_pays_either_color(name, colors, |s, land| {
            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
            assert!(s.game().state.stack_objects.is_empty());
            assert_eq!(s.game().characteristics(land).subtypes.as_slice(), ["Gate"]);
        });
    }
}

#[test]
fn foundations_permanent_guttersnipe() {
    use crate::support::game::five_color_setup;
    use crate::support::play::play_and_settle;
    let mut s = five_color_setup(&["Guttersnipe", "Gray Ogre", "Sol Ring", "Scout's Warning"]);
    s.force_permanent_on_battlefield(0, "Guttersnipe");
    play_and_settle(&mut s, "Gray Ogre");
    s.assert_life(1, 20);
    play_and_settle(&mut s, "Sol Ring");
    s.assert_life(1, 20);
    play_and_settle(&mut s, "Scout's Warning");
    s.assert_life(1, 18);
    s.assert_life(0, 20);
}

#[test]
fn foundations_permanent_rogues_passage() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{activate, settle};
    use managym::flow::turn::StepKind;
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Rogue's Passage", "Gray Ogre", "Sol Ring"]);
    let source = s.force_permanent_on_battlefield(0, "Rogue's Passage");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let mut mana = s.clone();
    mana.set_player_mana_pool(0, "");
    crate::support::play::play_and_settle(&mut mana, "Sol Ring");
    assert!(crate::support::inspect::tapped(&mana, source));
    assert_eq!(mana.battlefield_permanents_named(0, "Sol Ring").len(), 1);
    s.set_player_mana_pool(0, "4");
    activate(&mut s, source, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(s.game().cant_be_blocked(ogre));
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!s.game().cant_be_blocked(ogre));
}

#[test]
fn desecration_demon_combat_trigger_taps_and_grows_only_if_opponent_sacrifices() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, counters, tapped, zone_of},
        play::{choose, pass_until, select_card, settle},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{game_object::PlayerId, zone::ZoneType},
    };

    for sacrifice in [true, false] {
        let mut s = five_color_setup(&["Desecration Demon", "Gray Ogre"]);
        let demon = s.force_permanent_on_battlefield(0, "Desecration Demon");
        let fodder = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let fodder_card = card_of(&s, fodder);
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        assert_eq!(s.current_step(), StepKind::BeginningOfCombat);
        assert_eq!(s.game().state.combat.as_ref().unwrap().attackers().len(), 0);
        if sacrifice {
            select_card(&mut s, fodder_card);
        } else {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        settle(&mut s);
        assert_eq!(tapped(&s, demon), sacrifice);
        assert_eq!(counters(&s, demon), i32::from(sacrifice));
        assert_eq!(
            zone_of(&s, fodder_card),
            Some(if sacrifice {
                ZoneType::Graveyard
            } else {
                ZoneType::Battlefield
            })
        );
    }
}

/// Fencing Ace's double strike deals its damage twice in one combat.
#[test]
fn fencing_ace_deals_double_strike_damage() {
    crate::printed_creature_combat(
        "Fencing Ace",
        1,
        1,
        &[managym::state::card::Keyword::DoubleStrike],
    );
}

#[test]
fn guttersnipe_hits_before_the_triggering_spell_and_when_it_is_countered() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::zone_of,
        play::{cast_card, resolve_top, settle},
    };
    use managym::state::{player::ManaPayment, zone::ZoneType};

    let mut s = five_color_setup(&["Guttersnipe", "Day of Judgment", "Counterspell"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, "Guttersnipe");
    let day = force_new_card_in_hand(&mut s, 0, "Day of Judgment");
    cast_card(&mut s, day);
    let mut uncountered = s.clone();
    resolve_top(&mut uncountered);
    uncountered.assert_life(1, 18);
    assert_eq!(zone_of(&uncountered, day), Some(ZoneType::Stack));

    crate::counter_pending_spell(&mut s, day, 1);
    s.assert_life(1, 20);
    settle(&mut s);
    s.assert_life(1, 18);
}

#[test]
fn rogues_passage_cannot_undo_an_already_declared_block() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        play::{activate, attack_with, settle, spend_colorless},
    };
    use managym::{flow::turn::StepKind, state::game_object::Target};

    let mut s = combat_priority_setup(&["Rogue's Passage", "Hill Giant", "Gray Ogre"]);
    let passage = s.force_permanent_on_battlefield(0, "Rogue's Passage");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, giant);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, giant);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    s.declare_block();
    s.set_player_mana_pool(0, "4");
    activate(&mut s, passage, 0);
    assert!(s.choose_target(Target::Permanent(giant)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.game().cant_be_blocked(giant));
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    s.assert_life(1, 20);
    assert!(s.game().state.permanents[ogre].is_none());
}

/// Chromatic Lantern taps for any color itself and gives each land you
/// control the same ability, but not the opponent's lands.
#[test]
fn chromatic_lantern_gives_you_and_your_lands_any_color() {
    let mut s = five_color_unfunded_setup(&["Chromatic Lantern", "Mountain"]);
    s.allow_priority_floats();
    let lantern = s.force_permanent_on_battlefield(0, "Chromatic Lantern");
    let mountain = s.force_permanent_on_battlefield(0, "Mountain");
    clear_summoning_sickness(&mut s, lantern);
    activate(&mut s, mountain, 0);
    choose_mode(&mut s, 1);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("U"));
    activate(&mut s, lantern, 0);
    choose_mode(&mut s, 2);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("UB"));
    // Give the opponent priority so their land's own ability is really
    // offered, then check it is still only Forest's {G}.
    let theirs = s.force_permanent_on_battlefield(1, "Forest");
    s.pass_priority();
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    crate::support::play::tap_for_mana(&mut s, theirs);
    assert_eq!(s.game().state.players[1].mana_pool, Mana::parse("G"));
}

/// Without the Lantern a land keeps its own mana ability and loses the grant.
#[test]
fn chromatic_lantern_leaving_removes_only_the_granted_ability() {
    use crate::support::{game::move_card, inspect::card_of};
    use managym::state::zone::ZoneType;
    let mut s = five_color_unfunded_setup(&["Chromatic Lantern", "Mountain"]);
    s.allow_priority_floats();
    let lantern = s.force_permanent_on_battlefield(0, "Chromatic Lantern");
    let mountain = s.force_permanent_on_battlefield(0, "Mountain");
    let public = s.game().state.permanents[mountain].as_ref().unwrap().id.0;
    let details = s.game().permanent_details(PlayerId(1));
    let land = &details[&public];
    assert!(land.remaining_activated_abilities.is_empty());
    let [grant] = land.granted_mana_abilities.as_slice() else {
        panic!("expected only the granted mana ability: {land:?}");
    };
    assert_eq!(grant.label, "{T}: Add one mana of any color");
    assert!(grant.granted);
    assert_eq!(grant.source.as_deref(), Some("Chromatic Lantern"));

    let object = card_of(&s, lantern);
    move_card(&mut s, object, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    let details = s.game().permanent_details(PlayerId(1));
    assert!(details[&public].granted_mana_abilities.is_empty());
    crate::support::play::tap_for_mana(&mut s, mountain);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("R"));
}

/// Chromatic Lantern adds an ability to lands but changes neither their land
/// types nor their own mana abilities.
#[test]
fn chromatic_lantern_leaves_land_types_alone() {
    let mut s = five_color_unfunded_setup(&["Chromatic Lantern", "Mountain"]);
    s.force_permanent_on_battlefield(0, "Chromatic Lantern");
    let mountain = s.force_permanent_on_battlefield(0, "Mountain");
    let subtypes = s.game().characteristics(mountain).subtypes.clone();
    assert_eq!(subtypes.as_slice(), ["Mountain"]);
}

/// CR 702.96a: the printed text returns one opposing nonland permanent; the
/// overload cost changes "target" to "each", so hexproof doesn't help.
#[test]
fn cyclonic_rift_overload_returns_each_opposing_nonland_permanent() {
    for profile in [
        SpellProfile::Front,
        SpellProfile::Swapped(TextSwap::Overload),
    ] {
        let mut s = five_color_unfunded_setup(&[
            "Cyclonic Rift",
            "The Terror of Serpent's Pass",
            "Sol Ring",
            "Bear Cub",
            "Island",
        ]);
        let scout = s.force_permanent_on_battlefield(1, "The Terror of Serpent's Pass");
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let island = s.force_permanent_on_battlefield(1, "Island");
        let own = s.force_permanent_on_battlefield(0, "Bear Cub");
        let rift = force_new_card_in_hand(&mut s, 0, "Cyclonic Rift");
        s.set_player_mana_pool(0, "6U");
        cast_profile(&mut s, rift, profile);
        if !profile.is_front() {
            let spell = top_spell(&s).object;
            assert_eq!(s.game().state[spell].mana_value_with_x(0), 2);
            assert!(top_spell(&s).answers.chosen.is_empty());
        } else {
            assert_eq!(offered_targets(&s), [Target::Permanent(ring)]);
            assert!(s.choose_target(Target::Permanent(ring)));
        }
        settle(&mut s);
        let overloaded = !profile.is_front();
        assert!(s.game().state.permanents[ring].is_none());
        assert_eq!(s.game().state.permanents[scout].is_none(), overloaded);
        assert!(s.game().state.permanents[island].is_some());
        assert!(s.game().state.permanents[own].is_some());
    }
}

/// CR 702.96b: an overloaded spell needs no target, so it is offered when the
/// printed text has none.
#[test]
fn cyclonic_rift_overload_is_castable_with_no_legal_target() {
    let mut s = five_color_unfunded_setup(&["Cyclonic Rift"]);
    let rift = force_new_card_in_hand(&mut s, 0, "Cyclonic Rift");
    s.set_player_mana_pool(0, "6U");
    assert_eq!(
        cast_profiles(&mut s, rift),
        [SpellProfile::Swapped(TextSwap::Overload)]
    );
}

/// Sundering Growth: destroy target artifact or enchantment, then populate
/// (CR 701.36). Returns the scenario after the spell has been cast at `target`
/// and resolved, with `tokens` Goblin tokens already controlled.
fn sundering_growth_against(artifact: &str, tokens: bool) -> crate::support::game::Scenario {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, settle},
    };
    let mut s =
        five_color_unfunded_setup(&["Sundering Growth", "Dragon Fodder", "Bear Cub", artifact]);
    s.force_permanent_on_battlefield(0, "Bear Cub");
    let target = s.force_permanent_on_battlefield(1, artifact);
    if tokens {
        let fodder = force_new_card_in_hand(&mut s, 0, "Dragon Fodder");
        s.set_player_mana_pool(0, "1R");
        cast_card(&mut s, fodder);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Goblin Token").len(), 2);
    }
    let growth = force_new_card_in_hand(&mut s, 0, "Sundering Growth");
    s.set_player_mana_pool(0, "GW");
    cast_card(&mut s, growth);
    assert!(s.choose_target(Target::Permanent(target)));
    settle(&mut s);
    s
}

/// The populated token copies only the original's copiable values: it enters
/// untapped, without counters, and is not enlarged by the original's
/// non-copy effects (CR 707.2, CR 701.36a).
#[test]
fn sundering_growth_populate_copies_only_copiable_values_of_the_token() {
    use crate::support::inspect::counters_of;
    use managym::state::permanent::CounterKind;
    let mut s = five_color_unfunded_setup(&["Sundering Growth", "Dragon Fodder", "Sol Ring"]);
    let fodder = force_new_card_in_hand(&mut s, 0, "Dragon Fodder");
    s.set_player_mana_pool(0, "1R");
    crate::support::play::cast_card(&mut s, fodder);
    settle(&mut s);
    let originals = s.battlefield_permanents_named(0, "Goblin Token");
    for &id in &originals {
        let p = s.game_mut().state.permanents[id].as_mut().unwrap();
        p.tapped = true;
        p.change_counters(CounterKind::PlusOnePlusOne, 2);
    }
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let growth = force_new_card_in_hand(&mut s, 0, "Sundering Growth");
    s.set_player_mana_pool(0, "GW");
    crate::support::play::cast_card(&mut s, growth);
    assert!(s.choose_target(Target::Permanent(ring)));
    settle(&mut s);
    let all = s.battlefield_permanents_named(0, "Goblin Token");
    let copies: Vec<_> = all.iter().filter(|id| !originals.contains(id)).collect();
    assert_eq!(copies.len(), 1);
    let copy = *copies[0];
    assert!(!s.game().state.permanents[copy].as_ref().unwrap().tapped);
    assert_eq!(counters_of(&s, copy, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(s.game().characteristics(copy).pt(), (1, 1));
    assert_eq!(s.game().characteristics(originals[0]).pt(), (3, 3));
}

/// A legal but indestructible target is not destroyed, and the spell still
/// populates: the copy is another Goblin token, not the Bear Cub.
#[test]
fn sundering_growth_populates_when_the_target_survives_destruction() {
    let s = sundering_growth_against("Nutrient Block", true);
    assert_eq!(s.battlefield_permanents_named(1, "Nutrient Block").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Goblin Token").len(), 3);
    assert_eq!(s.battlefield_permanents_named(0, "Bear Cub").len(), 1);
}

#[test]
fn sundering_growth_destroys_target_then_populates() {
    let s = sundering_growth_against("Sol Ring", true);
    assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Goblin Token").len(), 3);
}

/// With no creature token (a nontoken creature is not one), populate does
/// nothing after the destruction.
#[test]
fn sundering_growth_without_a_creature_token_only_destroys() {
    let s = sundering_growth_against("Sol Ring", false);
    assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Bear Cub").len(), 1);
    assert_eq!(s.game().state.permanents.iter().flatten().count(), 1);
}

/// CR 608.2b: with its only target gone, the spell fizzles without populating.
#[test]
fn sundering_growth_fizzles_without_populating_when_its_target_is_illegal() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, move_card},
        inspect::card_of,
        play::{cast_card, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_unfunded_setup(&["Sundering Growth", "Dragon Fodder", "Sol Ring"]);
    let fodder = force_new_card_in_hand(&mut s, 0, "Dragon Fodder");
    s.set_player_mana_pool(0, "1R");
    cast_card(&mut s, fodder);
    settle(&mut s);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let growth = force_new_card_in_hand(&mut s, 0, "Sundering Growth");
    s.set_player_mana_pool(0, "GW");
    cast_card(&mut s, growth);
    assert!(s.choose_target(Target::Permanent(ring)));
    let ring_card = card_of(&s, ring);
    move_card(&mut s, ring_card, ZoneType::Exile);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Goblin Token").len(), 2);
}

/// Populating a token that is itself a copy of another creature copies that
/// creature (CR 707.2), and the new token's "enters with" counters and enters
/// trigger work as for any permanent that enters (CR 614.1c, CR 603.6a).
#[test]
fn sundering_growth_populates_a_token_copy_of_a_creature_and_it_enters_normally() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::counters_of,
        play::{cast_card, choose_mode, settle},
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&[
        "Sundering Growth",
        "Devastating Onslaught",
        "Dockworker Drone",
        "Sol Ring",
    ]);
    let drone = s.force_permanent_on_battlefield(0, "Dockworker Drone");
    let onslaught = force_new_card_in_hand(&mut s, 0, "Devastating Onslaught");
    cast_card(&mut s, onslaught);
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Permanent(drone)));
    settle(&mut s);
    let drones = s.battlefield_permanents_named(0, "Dockworker Drone");
    assert_eq!(drones.len(), 2);
    let token = *drones.iter().find(|&&id| id != drone).unwrap();
    let token_counters = counters_of(&s, token, CounterKind::PlusOnePlusOne);
    assert!(token_counters >= 1);

    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let growth = force_new_card_in_hand(&mut s, 0, "Sundering Growth");
    cast_card(&mut s, growth);
    assert!(s.choose_target(Target::Permanent(ring)));
    settle(&mut s);
    let drones = s.battlefield_permanents_named(0, "Dockworker Drone");
    assert_eq!(drones.len(), 3);
    let populated = *drones
        .iter()
        .find(|&&id| id != drone && id != token)
        .unwrap();
    assert!(!s.game().state[crate::support::inspect::card_of(&s, populated)].is_card());
    assert_eq!(
        counters_of(&s, populated, CounterKind::PlusOnePlusOne),
        token_counters
    );
}

#[test]
fn rest_in_peace_exiles_both_graveyards_and_itself_before_the_destroy_spell() {
    use crate::support::{
        game::{five_color_setup, move_from_library},
        inspect::permanent_of,
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Rest in Peace", "Disenchant", "Gray Ogre"]);
    for seat in 0..2 {
        move_from_library(&mut s, seat, "Gray Ogre", ZoneType::Graveyard);
    }
    s.set_player_mana_pool(0, "1W");
    let spell = cast(&mut s, "Rest in Peace");
    settle(&mut s);
    for seat in 0..2 {
        s.assert_zone_size(seat, ZoneType::Graveyard, 0);
        s.assert_zone_size(seat, ZoneType::Exile, 1);
    }
    let rip = permanent_of(&s, spell).unwrap();
    s.set_player_mana_pool(0, "1W");
    cast(&mut s, "Disenchant");
    assert!(s.choose_target(Target::Permanent(rip)));
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Exile, 2);
    s.assert_zone_size(0, ZoneType::Graveyard, 1);
}

#[test]
fn rest_in_peace_replaces_token_death_and_card_death() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle},
    };
    use managym::state::{game_object::PlayerId, zone::ZoneType};
    let mut s = five_color_setup(&["Rest in Peace", "Day of Judgment", "Solemn Simulacrum"]);
    s.force_permanent_on_battlefield(0, "Solemn Simulacrum");
    let token = s
        .game_mut()
        .create_token("token.goblin_1_1_r", PlayerId(1))
        .unwrap();
    let token_object = s.game().permanent_object(token).unwrap();
    s.force_permanent_on_battlefield(0, "Rest in Peace");
    s.set_player_mana_pool(0, "2WW");
    cast(&mut s, "Day of Judgment");
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, 0);
    s.assert_zone_size(0, ZoneType::Graveyard, 0);
    s.assert_zone_size(0, ZoneType::Exile, 2);
    s.assert_zone_size(1, ZoneType::Graveyard, 0);
    s.assert_zone_size(1, ZoneType::Exile, 0);
    assert!(s.drain_events().iter().any(|event| matches!(
        event,
        managym::flow::event::GameEvent::CardMoved {
            departed: Some(object), from: Some(ZoneType::Battlefield), to: ZoneType::Exile, ..
        } if *object == token_object
    )));
}

#[test]
fn rest_in_peace_preserves_discard_triggers_and_card_characteristics() {
    use crate::support::{
        game::{five_color_setup, move_from_library},
        play::{cast, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&[
        "Rest in Peace",
        "Thrill of Possibility",
        "Gray Ogre",
        "Bone Miser",
    ]);
    s.force_permanent_on_battlefield(1, "Rest in Peace");
    s.force_permanent_on_battlefield(0, "Bone Miser");
    move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Hand);
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "Thrill of Possibility");
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Zombie Token").len(), 1);
    s.assert_zone_size(0, ZoneType::Hand, 2);
    s.assert_zone_size(0, ZoneType::Graveyard, 0);
    s.assert_zone_size(0, ZoneType::Exile, 2);
}

/// CR 702.96b: overload reaches each opposing spell on the stack.
#[test]
fn counterflux_overload_counters_each_opposing_spell() {
    use crate::support::{
        inspect::{now, zone_of},
        play::{cast_card, resolve_top},
    };
    use managym::state::{player::ManaPayment, zone::ZoneType};

    let mut s = five_color_unfunded_setup(&[
        "Counterflux",
        "Lightning Bolt",
        "Guttersnipe",
        "Thalia, Guardian of Thraben",
    ]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, "Thalia, Guardian of Thraben");
    s.force_permanent_on_battlefield(1, "Guttersnipe");
    let own = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    let first = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    let second = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    let flux = force_new_card_in_hand(&mut s, 0, "Counterflux");
    let opposing_flux = force_new_card_in_hand(&mut s, 1, "Counterflux");
    for (seat, bolt) in [(0, own), (1, first), (1, second)] {
        if bolt == first {
            s.pass_priority();
        }
        s.set_player_mana_pool(seat, "1R");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
    }
    s.set_player_mana_pool(1, "1UUR");
    cast_card(&mut s, opposing_flux);
    assert!(s.choose_target(Target::StackSpell(now(&s, own))));
    s.pass_priority();
    s.set_player_mana_pool(0, "2UUR");

    for profile in [
        SpellProfile::Front,
        SpellProfile::Swapped(TextSwap::Overload),
    ] {
        let mut branch = s.clone();
        cast_profile(&mut branch, flux, profile);
        if profile.is_front() {
            let targets = offered_targets(&branch);
            assert_eq!(targets.len(), 3);
            assert!(targets.contains(&Target::StackSpell(now(&branch, opposing_flux))));
            assert!(targets.contains(&Target::StackSpell(now(&branch, first))));
            assert!(targets.contains(&Target::StackSpell(now(&branch, second))));
            assert!(branch.choose_target(Target::StackSpell(now(&branch, second))));
        } else {
            let spell = top_spell(&branch);
            assert!(spell.answers.chosen.is_empty());
        }
        let spell = top_spell(&branch);
        assert_eq!(branch.game().state[spell.object].mana_value_with_x(0), 3);
        assert_eq!(
            spell.spent.mana().len(),
            if profile.is_front() { 4 } else { 5 }
        );
        resolve_top(&mut branch);
        assert_eq!(zone_of(&branch, own), Some(ZoneType::Stack));
        assert_eq!(zone_of(&branch, opposing_flux), Some(ZoneType::Stack));
        assert_eq!(zone_of(&branch, second), Some(ZoneType::Graveyard));
        assert_eq!(
            zone_of(&branch, first),
            Some(if profile.is_front() {
                ZoneType::Stack
            } else {
                ZoneType::Graveyard
            })
        );
        assert_eq!(
            branch
                .game()
                .state
                .stack_objects
                .iter()
                .filter(|item| item.ability_kind().is_some())
                .count(),
            3
        );
    }
}

/// CR 118.9a: a cast without paying the mana cost cannot also use overload.
#[test]
fn counterflux_free_cast_excludes_overload() {
    use crate::support::play::cast_card;
    use managym::state::player::ManaPayment;

    let mut s = five_color_unfunded_setup(&["Counterflux", "Omniscience", "Lightning Bolt"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, "Omniscience");
    let flux = force_new_card_in_hand(&mut s, 0, "Counterflux");
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(1, "R");
    s.pass_priority();
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    s.pass_priority();
    assert_eq!(cast_profiles(&mut s, flux), [SpellProfile::Front]);
}

#[test]
fn crucible_abrupt_decay_excludes_lands_and_expensive_permanents() {
    use crate::support::{
        game::five_color_setup,
        inspect::offered_targets,
        play::{cast, pay_rest, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Abrupt Decay", "Sol Ring", "Hill Giant"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let land = s.force_permanent_on_battlefield(1, "Forest");
    cast(&mut s, "Abrupt Decay");
    assert!(!offered_targets(&s).contains(&Target::Permanent(giant)));
    assert!(!offered_targets(&s).contains(&Target::Permanent(land)));
    assert!(s.choose_target(Target::Permanent(ring)));
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
}

#[test]
fn crucible_uncounterable_removal_survives_ertais_counter_and_declined_ward() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{card_of, zone_of},
        play::{cast, cast_card, choose, choose_mode, pay_rest, resolve_top, settle},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, zone::ZoneType},
    };

    for removal in ["Abrupt Decay", "Void Rend"] {
        let mut s = five_color_setup(&[
            removal,
            "Ertai Resurrected",
            "Nashi, Moon's Legacy",
            "Gray Ogre",
        ]);
        let ward = s.force_permanent_on_battlefield(1, "Nashi, Moon's Legacy");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ward_card = card_of(&s, ward);
        let ertai = force_new_card_in_hand(&mut s, 1, "Ertai Resurrected");
        let spell = cast(&mut s, removal);
        assert!(s.choose_target(Target::Permanent(ward)));
        pay_rest(&mut s);
        resolve_top(&mut s);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        s.pass_priority();
        cast_card(&mut s, ertai);
        pay_rest(&mut s);
        resolve_top(&mut s);
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::StackSpell(spell)));
        let hand = s.zone_size(0, ZoneType::Hand);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert_eq!(zone_of(&s, ward_card), Some(ZoneType::Graveyard));
    }
}

#[test]
fn selesnya_charm_pumps_exiles_a_big_creature_or_makes_a_knight() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, keywords, zone_of},
        play::{cast, choose_mode, resolve_everything, spend_colorless},
    };
    use managym::state::{card::Keyword, game_object::Target, zone::ZoneType};
    // Mode 0: +2/+2 and trample.
    let mut s = five_color_setup(&["Selesnya Charm", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Selesnya Charm");
    choose_mode(&mut s, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));
    assert!(keywords(&s, ogre).has(Keyword::Trample));
    // Mode 1: power 5 or greater only (Gray Ogre is 2/2, Craw Wurm 6/4).
    let mut s = five_color_setup(&["Selesnya Charm", "Gray Ogre", "Craw Wurm"]);
    let small = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let big = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let big_card = card_of(&s, big);
    cast(&mut s, "Selesnya Charm");
    choose_mode(&mut s, 1);
    assert!(!s.choose_target(Target::Permanent(small)));
    assert!(s.choose_target(Target::Permanent(big)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, big_card), Some(ZoneType::Exile));
    // Mode 2: a 2/2 white Knight with vigilance.
    let mut s = five_color_setup(&["Selesnya Charm"]);
    cast(&mut s, "Selesnya Charm");
    choose_mode(&mut s, 2);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    let knights = s.battlefield_permanents_named(0, "Knight Token");
    assert_eq!(knights.len(), 1);
    assert!(keywords(&s, knights[0]).has(Keyword::Vigilance));
}

mod deathrite_shaman {
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_unfunded_setup, move_card, plant_in_graveyard,
        },
        inspect::{can_activate, zone_of},
        play::{activate, resolve_top, settle},
    };
    use managym::state::{game_object::Target, mana::Mana, zone::ZoneType};

    fn deathrite(
        extra: &[&str],
    ) -> (
        crate::support::game::Scenario,
        managym::state::game_object::PermanentId,
    ) {
        let mut names = vec!["Deathrite Shaman"];
        names.extend_from_slice(extra);
        let mut s = five_color_unfunded_setup(&names);
        let shaman = s.force_permanent_on_battlefield(0, "Deathrite Shaman");
        clear_summoning_sickness(&mut s, shaman);
        (s, shaman)
    }

    /// Ruling 2013-04-15: the land-exile ability targets, so it is not a mana
    /// ability (CR 605.1a): it waits on the stack and can be responded to.
    #[test]
    fn first_ability_uses_stack_and_adds_mana_on_resolution() {
        let (mut s, shaman) = deathrite(&["Forest"]);
        let land = plant_in_graveyard(&mut s, 1, "Forest");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, shaman, 0);
        assert!(s.choose_target(Target::GraveyardCard(land)));
        assert_eq!(s.game().state.stack_objects.len(), 1);
        assert_eq!(zone_of(&s, land), Some(ZoneType::Graveyard));
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
        resolve_top(&mut s);
        crate::support::play::choose_mode(&mut s, 3);
        assert_eq!(zone_of(&s, land), Some(ZoneType::Exile));
        assert_eq!(
            *s.game().state.players[0].mana_pool.mana(),
            Mana::parse("R")
        );
    }

    /// Ruling 2013-04-15: if the land card leaves the graveyard in response,
    /// the ability is countered on resolution and produces no mana.
    #[test]
    fn first_ability_fizzles_without_mana_when_the_land_leaves() {
        let (mut s, shaman) = deathrite(&["Forest"]);
        let land = plant_in_graveyard(&mut s, 1, "Forest");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, shaman, 0);
        assert!(s.choose_target(Target::GraveyardCard(land)));
        move_card(&mut s, land, ZoneType::Exile);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    }

    /// Oracle: neither the drain nor the life-gain ability has a timing or
    /// condition clause, so both work with no creature having died.
    #[test]
    fn drain_exiles_an_instant_or_sorcery_and_drains_with_no_deaths() {
        let (mut s, shaman) = deathrite(&["Lightning Bolt"]);
        let spell = plant_in_graveyard(&mut s, 1, "Lightning Bolt");
        s.set_player_mana_pool(0, "B");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_activate(&s, shaman));
        activate(&mut s, shaman, 1);
        assert!(s.choose_target(Target::GraveyardCard(spell)));
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, spell), Some(ZoneType::Exile));
        s.assert_life(1, 18);
        s.assert_life(0, 20);
    }

    #[test]
    fn life_gain_exiles_a_creature_card_and_gains_two_with_no_deaths() {
        let (mut s, shaman) = deathrite(&["Gray Ogre"]);
        let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        s.set_player_mana_pool(0, "G");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, shaman, 2);
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
        s.assert_life(0, 22);
        s.assert_life(1, 20);
    }

    /// The drain targets only instant and sorcery cards; the life-gain only
    /// creature cards.
    #[test]
    fn drain_and_life_gain_reject_other_card_types() {
        let (mut s, shaman) = deathrite(&["Lightning Bolt", "Gray Ogre"]);
        let spell = plant_in_graveyard(&mut s, 1, "Lightning Bolt");
        let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        s.set_player_mana_pool(0, "BG");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, shaman, 1);
        assert!(!s.choose_target(Target::GraveyardCard(ogre)));
        assert!(s.choose_target(Target::GraveyardCard(spell)));
        resolve_top(&mut s);
        s.assert_life(1, 18);
    }

    /// If the targeted card leaves the graveyard in response, the ability
    /// is countered on resolution and its life loss does not happen.
    #[test]
    fn drain_fizzles_when_its_target_leaves_the_graveyard() {
        let (mut s, shaman) = deathrite(&["Lightning Bolt"]);
        let spell = plant_in_graveyard(&mut s, 1, "Lightning Bolt");
        s.set_player_mana_pool(0, "B");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, shaman, 1);
        assert!(s.choose_target(Target::GraveyardCard(spell)));
        move_card(&mut s, spell, ZoneType::Exile);
        resolve_top(&mut s);
        settle(&mut s);
        s.assert_life(1, 20);
    }
}

mod worldspine_wurm {
    use super::*;
    use crate::support::{
        game::{five_color_setup, move_card, pin_top, plant_in_graveyard, until_end_of_turn},
        inspect::{card_of, keywords, library, zone_of},
        play::{
            activate, cast, move_and_settle, pass_until, resolve_top, select_card, spend_colorless,
            stack_departures,
        },
    };
    use managym::state::{card::Keyword, effect::Modification, mana::Color, zone::ZoneType};

    const WURM: &str = "Worldspine Wurm";
    const EMRAKUL: &str = "Emrakul, the Aeons Torn";

    #[test]
    fn death_can_resolve_in_either_order_and_leaves_other_copies_alone() {
        let [left, right] = [0, 1].map(|first| {
            let mut s = five_color_setup(&[WURM, "Gray Ogre"]);
            let wurm = s.force_permanent_on_battlefield(0, WURM);
            let other = plant_in_graveyard(&mut s, 0, WURM);
            let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
            assert_eq!(s.game().characteristics(wurm).pt(), (15, 15));
            assert!(keywords(&s, wurm).has(Keyword::Trample));
            let card = card_of(&s, wurm);
            move_card(&mut s, card, ZoneType::Graveyard);
            stack_departures(&mut s);
            assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
            s.step_action(first);
            pass_until(&mut s, ActionSpaceKind::Priority);
            assert_eq!(s.game().state.stack_objects.len(), 2);
            resolve_top(&mut s);
            let shuffled = zone_of(&s, card) == Some(ZoneType::Library);
            assert_eq!(
                s.battlefield_permanents_named(0, "Wurm Token").len(),
                if shuffled { 0 } else { 3 }
            );
            settle(&mut s);
            assert_eq!(zone_of(&s, card), Some(ZoneType::Library));
            for left in [other, ogre] {
                assert_eq!(zone_of(&s, left), Some(ZoneType::Graveyard));
            }
            let tokens = s.battlefield_permanents_named(0, "Wurm Token");
            assert_eq!(tokens.len(), 3);
            for token in tokens {
                let face = s.game().characteristics(token);
                assert_eq!(face.pt(), (5, 5));
                assert_eq!(face.colors, [Color::Green].into());
                assert!(face.keywords.has(Keyword::Trample));
            }
            shuffled
        });
        assert_ne!(left, right);
    }

    #[test]
    fn two_milled_copies_each_trigger_once_in_an_empty_graveyard() {
        let mut s = five_color_setup(&[WURM, "Crow of Dark Tidings"]);
        let copies = pin_top(&mut s, &[WURM, WURM]);
        cast(&mut s, "Crow of Dark Tidings");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        resolve_top(&mut s);
        pass_until(&mut s, ActionSpaceKind::OrderTriggers);
        s.step_action(0);
        pass_until(&mut s, ActionSpaceKind::Priority);
        assert_eq!(s.game().state.stack_objects.len(), 2);
        resolve_top(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
        settle(&mut s);
        for copy in copies {
            assert_eq!(zone_of(&s, copy), Some(ZoneType::Library));
        }
        assert!(s.battlefield_permanents_named(0, "Wurm Token").is_empty());
    }

    #[test]
    fn countered_spell_shuffles_without_dying() {
        let mut s = five_color_setup(&[WURM, "Counterspell"]);
        s.set_player_mana_pool(0, "8GGG");
        let card = cast(&mut s, WURM);
        let spell = top_spell(&s).object;
        s.set_player_mana_pool(0, "UU");
        cast(&mut s, "Counterspell");
        assert!(s.choose_target(Target::StackSpell(spell)));
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Library));
        assert!(s.battlefield_permanents_named(0, "Wurm Token").is_empty());
    }

    #[test]
    fn discard_shuffles_only_wurm_but_emrakul_the_aeons_torn_includes_the_resolving_spell() {
        for (name, expected) in [(WURM, ZoneType::Graveyard), (EMRAKUL, ZoneType::Library)] {
            let mut s = five_color_setup(&[name, "Romantic Rendezvous"]);
            let card = force_new_card_in_hand(&mut s, 0, name);
            let spell = cast(&mut s, "Romantic Rendezvous");
            spend_colorless(&mut s);
            resolve_top(&mut s);
            select_card(&mut s, card);
            settle(&mut s);
            assert_eq!(zone_of(&s, card), Some(ZoneType::Library));
            assert_eq!(zone_of(&s, spell), Some(expected));
        }
    }

    #[test]
    fn rest_in_peace_prevents_both_arrival_and_death() {
        for name in [WURM, EMRAKUL] {
            let mut s = five_color_setup(&[name, "Rest in Peace"]);
            s.force_permanent_on_battlefield(0, "Rest in Peace");
            let creature = s.force_permanent_on_battlefield(0, name);
            let card = card_of(&s, creature);
            let before = library(&s, 0);
            move_and_settle(&mut s, card, ZoneType::Graveyard);
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
            assert_eq!(library(&s, 0), before);
            assert!(s.battlefield_permanents_named(0, "Wurm Token").is_empty());
        }
    }

    /// CR 701.24c: the specified object has left the graveyard, but its owner still shuffles.
    #[test]
    fn exile_in_response_still_shuffles_and_emrakul_the_aeons_torn_takes_the_rest() {
        for (name, expected) in [(WURM, ZoneType::Graveyard), (EMRAKUL, ZoneType::Library)] {
            let mut s = five_color_setup(&[name, "Scavenging Ooze", "Gray Ogre"]);
            let ooze = s.force_permanent_on_battlefield(1, "Scavenging Ooze");
            let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
            let card = force_new_card_in_hand(&mut s, 0, name);
            let arrival = move_card(&mut s, card, ZoneType::Graveyard);
            stack_departures(&mut s);
            assert_eq!(s.game().state.stack_objects.len(), 1);
            activate(&mut s, ooze, 0);
            assert!(s.choose_target(Target::GraveyardCard(arrival)));
            resolve_top(&mut s);
            let before = library(&s, 0);
            settle(&mut s);
            assert_ne!(library(&s, 0), before);
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
            assert_eq!(zone_of(&s, ogre), Some(expected));
        }
    }

    #[test]
    fn stolen_wurm_gives_tokens_to_the_thief_after_its_owner_shuffles() {
        let mut s = five_color_setup(&[WURM]);
        let wurm = s.force_permanent_on_battlefield(1, WURM);
        until_end_of_turn(&mut s, wurm, Modification::Control);
        let card = card_of(&s, wurm);
        move_card(&mut s, card, ZoneType::Graveyard);
        stack_departures(&mut s);
        let controllers: Vec<_> = s
            .game()
            .state
            .stack_objects
            .iter()
            .map(|entry| entry.controller())
            .collect();
        assert_eq!(controllers, [PlayerId(0), PlayerId(1)]);
        resolve_top(&mut s);
        assert!(library(&s, 1).contains(&crate::support::inspect::now(&s, card)));
        assert!(s.battlefield_permanents_named(0, "Wurm Token").is_empty());
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Wurm Token").len(), 3);
    }
}

/// Mizzium Mortars: 4 damage to a creature you don't control; overloaded, to each.
mod mizzium_mortars {
    use super::*;

    fn setup() -> (
        crate::support::game::Scenario,
        managym::state::game_object::PermanentId,
        managym::state::game_object::PermanentId,
        managym::state::game_object::PermanentId,
    ) {
        let mut s = five_color_unfunded_setup(&["Mizzium Mortars", "Gray Ogre", "Bear Cub"]);
        let foe_a = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let foe_b = s.force_permanent_on_battlefield(1, "Bear Cub");
        let own = s.force_permanent_on_battlefield(0, "Bear Cub");
        (s, foe_a, foe_b, own)
    }

    #[test]
    fn front_only_targets_opposing_creatures() {
        let (mut s, foe_a, foe_b, own) = setup();
        let spell = force_new_card_in_hand(&mut s, 0, "Mizzium Mortars");
        s.set_player_mana_pool(0, "1R");
        cast_profile(&mut s, spell, SpellProfile::Front);
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Permanent(foe_a)));
        assert!(offered.contains(&Target::Permanent(foe_b)));
        assert!(!offered.contains(&Target::Permanent(own)));
        assert!(s.choose_target(Target::Permanent(foe_a)));
        settle(&mut s);
        assert!(s.game().state.permanents[foe_a].is_none());
        assert!(s.game().state.permanents[foe_b].is_some());
        assert!(s.game().state.permanents[own].is_some());
    }

    #[test]
    fn overloaded_hits_each_opposing_creature_and_spares_own() {
        let (mut s, foe_a, foe_b, own) = setup();
        let spell = force_new_card_in_hand(&mut s, 0, "Mizzium Mortars");
        s.set_player_mana_pool(0, "3RRR");
        cast_profile(&mut s, spell, SpellProfile::Swapped(TextSwap::Overload));
        assert!(top_spell(&s).answers.chosen.is_empty());
        assert_eq!(s.game().state[top_spell(&s).object].mana_value_with_x(0), 2);
        settle(&mut s);
        assert!(s.game().state.permanents[foe_a].is_none());
        assert!(s.game().state.permanents[foe_b].is_none());
        assert!(s.game().state.permanents[own].is_some());
    }

    /// Ruling 2024-01-12: protection from red still stops the overloaded damage.
    #[test]
    fn protection_from_red_stops_overload_damage() {
        use crate::support::game::{protection, until_end_of_turn};
        use managym::state::{card::SourceQuality, mana::Color};
        let (mut s, foe_a, foe_b, _) = setup();
        until_end_of_turn(&mut s, foe_a, protection(SourceQuality::Color(Color::Red)));
        let spell = force_new_card_in_hand(&mut s, 0, "Mizzium Mortars");
        s.set_player_mana_pool(0, "3RRR");
        cast_profile(&mut s, spell, SpellProfile::Swapped(TextSwap::Overload));
        settle(&mut s);
        assert!(s.game().state.permanents[foe_a].is_some());
        assert!(s.game().state.permanents[foe_b].is_none());
    }
}

/// A Counterspell cast at Supreme Verdict does nothing (CR 101.2): the Verdict
/// still resolves and destroys every creature.
#[test]
fn supreme_verdict_survives_a_real_counterspell() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{card_of, top_spell, zone_of},
        play::{cast, cast_card, resolve_top},
    };
    use managym::state::{game_object::Target, player::ManaPayment, zone::ZoneType};
    let mut s = five_color_setup(&["Supreme Verdict", "Gray Ogre", "Craw Wurm", "Counterspell"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let (a, b) = (card_of(&s, mine), card_of(&s, theirs));
    let verdict_card = cast(&mut s, "Supreme Verdict");
    let verdict = top_spell(&s).object;
    s.pass_priority();
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(verdict)));
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, counter), Some(ZoneType::Graveyard));
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, verdict_card), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, a), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, b), Some(ZoneType::Graveyard));
}

/// Ethereal Armor counts every enchantment its controller controls, itself
/// included, and grants first strike.
#[test]
fn ethereal_armor_counts_enchantments_you_control() {
    use crate::support::{game::five_color_setup, play::cast};
    let mut s = five_color_setup(&["Ethereal Armor", "Gray Ogre", "Valgavoth's Lair"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Valgavoth's Lair");
    s.set_player_mana_pool(0, "W");
    cast(&mut s, "Ethereal Armor");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    let c = s.game().characteristics(ogre);
    assert_eq!(c.pt(), (4, 4), "Armor and the Lair are two enchantments");
    assert!(c.keywords.has(managym::state::card::Keyword::FirstStrike));
}

#[test]
fn electrickery_overload_hits_hexproof_but_respects_protection() {
    use crate::support::game::{protection, until_end_of_turn};
    use managym::state::{
        card::{Keyword, Keywords, SourceQuality},
        effect::Modification,
        mana::Color,
    };

    let mut s = five_color_unfunded_setup(&["Electrickery", "Llanowar Elves"]);
    let own = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let normal = s.force_permanent_on_battlefield(1, "Llanowar Elves");
    let hexproof = s.force_permanent_on_battlefield(1, "Llanowar Elves");
    let protected = s.force_permanent_on_battlefield(1, "Llanowar Elves");
    until_end_of_turn(
        &mut s,
        hexproof,
        Modification::AddKeywords(Keywords::of(&[Keyword::Hexproof])),
    );
    until_end_of_turn(
        &mut s,
        protected,
        protection(SourceQuality::Color(Color::Red)),
    );
    let card = force_new_card_in_hand(&mut s, 0, "Electrickery");
    let mut single = s.clone();
    single.set_player_mana_pool(0, "R");
    cast_profile(&mut single, card, SpellProfile::Front);
    assert_eq!(offered_targets(&single), [Target::Permanent(normal)]);
    assert!(single.choose_target(Target::Permanent(normal)));
    settle(&mut single);
    assert!(single.game().state.permanents[normal].is_none());
    assert!(single.game().state.permanents[hexproof].is_some());

    s.set_player_mana_pool(0, "1R");
    cast_profile(&mut s, card, SpellProfile::Swapped(TextSwap::Overload));
    assert!(top_spell(&s).answers.chosen.is_empty());
    assert_eq!(s.game().state[top_spell(&s).object].mana_value_with_x(0), 1);
    settle(&mut s);
    for id in [normal, hexproof] {
        assert!(s.game().state.permanents[id].is_none());
    }
    for id in [own, protected] {
        assert!(s.game().state.permanents[id].is_some());
    }
}
