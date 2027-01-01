//! Apocalypse card behavior.

#[test]
fn foundations_permanent_phyrexian_arena() {
    use crate::support::game::five_color_setup;
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Phyrexian Arena"]);
    s.force_permanent_on_battlefield(0, "Phyrexian Arena");
    s.advance_to_active_step(1, StepKind::Main);
    s.assert_life(0, 20);
    let hand = s.zone_size(0, ZoneType::Hand);
    s.advance_to_active_step(0, StepKind::Main);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
    s.assert_life(0, 19);
}

/// Mystic Snake has flash and counters the targeted spell when it enters.
#[test]
fn mystic_snake_counters_target_spell() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{now, zone_of},
        play::{cast, cast_card, resolve_everything, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Mystic Snake", "Gray Ogre"]);
    let ogre = cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    let snake = force_new_card_in_hand(&mut s, 0, "Mystic Snake");
    cast_card(&mut s, snake);
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert!(s.choose_target(Target::StackSpell(now(&s, ogre))));
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    assert_eq!(s.battlefield_permanents_named(0, "Mystic Snake").len(), 1);
}

#[test]
fn vindicate_destroys_any_permanent_including_a_land() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Vindicate", "Gray Ogre", "Forest"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let forest = s.force_permanent_on_battlefield(1, "Forest");
    for target in [ogre, forest] {
        let victim = card_of(&s, target);
        cast(&mut s, "Vindicate");
        assert!(s.choose_target(Target::Permanent(target)));
        settle(&mut s);
        assert_eq!(zone_of(&s, victim), Some(ZoneType::Graveyard));
    }
}

#[test]
fn life_animates_each_land_you_control_as_a_one_one_creature_until_end_of_turn() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        play::{cast_profile, settle},
    };
    use managym::state::card::SpellProfile;
    let mut s = five_color_setup(&["Life // Death", "Forest", "Swamp"]);
    let card = move_to_hand(&mut s, "Life // Death");
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    let theirs = s.force_permanent_on_battlefield(1, "Swamp");
    cast_profile(&mut s, card, SpellProfile::SplitLeft);
    settle(&mut s);
    for (land, creature) in [(forest, true), (theirs, false)] {
        let view = s.game().characteristics(land);
        assert!(view.is_land());
        assert_eq!(view.is_creature(), creature);
        if creature {
            assert_eq!(view.pt(), (1, 1));
        }
    }
}

#[test]
fn death_returns_a_creature_card_and_loses_life_equal_to_its_mana_value() {
    use crate::support::{
        game::{five_color_setup, move_to_hand, plant_in_graveyard},
        play::{cast_profile, resolve_top},
    };
    use managym::state::{card::SpellProfile, game_object::Target};
    let mut s = five_color_setup(&["Life // Death", "Craw Wurm"]);
    let card = move_to_hand(&mut s, "Life // Death");
    let wurm = plant_in_graveyard(&mut s, 0, "Craw Wurm");
    cast_profile(&mut s, card, SpellProfile::SplitRight);
    assert!(s.choose_target(Target::GraveyardCard(wurm)));
    crate::support::play::pay_rest(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Craw Wurm").len(), 1);
    s.assert_life(0, 20 - 6);
}

#[test]
fn life_death_is_one_combined_card_and_only_the_chosen_half_is_cast() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::top_spell,
        play::{cast_profile, cast_profiles},
    };
    use managym::state::card::{CardType, SpellProfile};
    use managym::state::mana::Color;
    let mut s = five_color_setup(&["Life // Death"]);
    let card = move_to_hand(&mut s, "Life // Death");
    let combined = &s.game().state[card];
    assert_eq!(combined.mana_value_with_x(0), 3);
    assert_eq!(combined.colors(), [Color::Green, Color::Black].into());
    assert!(combined.types.types.contains(&CardType::Sorcery));
    let names = managym::cards::content_pack::default_content_pack().name_candidates();
    let has_name = |name| names.iter().any(|candidate| candidate.name == name);
    assert!(has_name("Life") && has_name("Death"));
    assert!(!has_name("Life // Death"));
    let profiles = cast_profiles(&mut s, card);
    assert!(profiles.contains(&SpellProfile::SplitLeft));
    cast_profile(&mut s, card, SpellProfile::SplitLeft);
    let spell = &s.game().state[top_spell(&s).object];
    assert_eq!(spell.name, "Life");
    assert_eq!(spell.mana_value_with_x(0), 1);
    assert_eq!(spell.colors(), [Color::Green].into());
}

/// CR 709.3a: a permission limited by mana value considers only the half being
/// cast, so Maralen with one Elf Faerie offers Life (mana value 1) from exile
/// and not Death (mana value 2) even though the card's combined value is 3
/// (67e3325698b5).
#[test]
fn maralen_exiled_life_death_is_castable_only_as_the_half_within_its_limit() {
    use crate::support::{
        game::{five_color_setup, pin_library_top},
        inspect::{now, zone_of},
        play::{cast_profiles, enter_until_target, resolve_everything, target_opponent},
    };
    use managym::state::{card::SpellProfile, zone::ZoneType};
    let mut s = five_color_setup(&["Maralen, Fae Ascendant", "Life // Death"]);
    let top = pin_library_top(&mut s, 1, &["Life // Death"]);
    enter_until_target(&mut s, "Maralen, Fae Ascendant");
    target_opponent(&mut s);
    resolve_everything(&mut s);
    let card = now(&s, top[0]);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    let profiles = cast_profiles(&mut s, card);
    assert!(profiles.contains(&SpellProfile::SplitLeft), "{profiles:?}");
    assert!(
        !profiles.contains(&SpellProfile::SplitRight),
        "{profiles:?}"
    );
}

/// CR 302.6: a land animated by Life is a creature, so one played this turn is
/// summoning-sick and can neither tap for mana nor attack, while one controlled
/// since the turn began can (ade5778724f8).
#[test]
fn life_animates_lands_that_obey_summoning_sickness() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup, move_to_hand},
        inspect::can_cast,
        play::{cast_profile, offers_attack, play_land, settle},
    };
    use managym::state::card::SpellProfile;
    for ready in [false, true] {
        let mut s = five_color_unfunded_setup(&["Life // Death", "Sol Ring", "Forest"]);
        let ring = move_to_hand(&mut s, "Sol Ring");
        let land = if ready {
            let land = s.force_permanent_on_battlefield(0, "Forest");
            clear_summoning_sickness(&mut s, land);
            land
        } else {
            let land = play_land(&mut s, "Forest");
            s.game_mut().state.permanents[land].as_mut().unwrap().tapped = false;
            land
        };
        let card = move_to_hand(&mut s, "Life // Death");
        s.set_player_mana_pool(0, "G");
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        settle(&mut s);
        assert!(s.game().characteristics(land).is_creature());
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(can_cast(&s, ring), ready, "tapping for mana");
        assert_eq!(offers_attack(&mut s, land), ready, "attacking");
    }
}

/// CR 707.10 and 709.3b: copying a split half spell copies that half only, so
/// Fork's copy of Life is Life and animates the lands again.
#[test]
fn a_copy_of_a_cast_half_is_that_half() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::top_spell,
        play::{cast, cast_profile},
    };
    use managym::state::{card::SpellProfile, game_object::Target};
    let mut s = five_color_unfunded_setup(&["Life // Death", "Fork"]);
    let card = move_to_hand(&mut s, "Life // Death");
    s.set_player_mana_pool(0, "G");
    cast_profile(&mut s, card, SpellProfile::SplitLeft);
    let life = top_spell(&s).object;
    s.set_player_mana_pool(0, "RR");
    cast(&mut s, "Fork");
    assert!(s.choose_target(Target::StackSpell(life)));
    s.pass_priority();
    s.pass_priority();
    let copy = &s.game().state[top_spell(&s).object];
    assert!(!copy.is_card());
    assert_eq!(copy.name, "Life");
    assert_eq!(copy.mana_value_with_x(0), 1);
    assert!(copy.split_halves().is_none());
}

/// CR 608.2h: Death's life loss uses the returned card's mana value as it last
/// existed in the graveyard, so a Clone that copies a six-drop still costs 4.
#[test]
fn death_returning_a_clone_loses_life_equal_to_clones_graveyard_mana_value() {
    use crate::support::{
        game::{five_color_setup, move_to_hand, plant_in_graveyard},
        play::{cast_profile, pay_rest, resolve_top, settle},
    };
    use managym::state::{card::SpellProfile, game_object::Target};
    let mut s = five_color_setup(&["Life // Death", "Clone", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let card = move_to_hand(&mut s, "Life // Death");
    let clone = plant_in_graveyard(&mut s, 0, "Clone");
    cast_profile(&mut s, card, SpellProfile::SplitRight);
    assert!(s.choose_target(Target::GraveyardCard(clone)));
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Craw Wurm").len(), 1);
    s.assert_life(0, 20 - 4);
}

/// Fire divides 2 damage among one or two targets (CR 601.2d); Ice taps a
/// permanent and draws, and the card is one combined card off the stack.
#[test]
fn fire_ice_halves_divide_damage_and_tap_then_draw() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::hand,
        play::{cast_profile, choose, resolve_top, spend_colorless, target_opponent},
    };
    use managym::agent::action::Action;
    use managym::state::{card::SpellProfile, game_object::Target};
    let mut s = five_color_setup(&["Fire // Ice", "Sol Ring"]);
    let card = move_to_hand(&mut s, "Fire // Ice");
    assert_eq!(s.game().state[card].mana_value_with_x(0), 4);
    cast_profile(&mut s, card, SpellProfile::SplitLeft);
    target_opponent(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    s.assert_life(1, 18);

    let mut s = five_color_setup(&["Fire // Ice", "Sol Ring"]);
    let card = move_to_hand(&mut s, "Fire // Ice");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let before = hand(&s, 0).len();
    cast_profile(&mut s, card, SpellProfile::SplitRight);
    assert!(s.choose_target(Target::Permanent(ring)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.game().state.permanents[ring].as_ref().unwrap().tapped);
    assert_eq!(hand(&s, 0).len(), before - 1 + 1);
}

mod pernicious_deed {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{activate, cast, choose_mode, pay_rest, settle},
    };
    use managym::state::zone::ZoneType;

    fn deed_with(
        x: usize,
        names: &[&str],
    ) -> (
        crate::support::game::Scenario,
        Vec<managym::state::game_object::ObjectId>,
    ) {
        let mut all = vec!["Pernicious Deed"];
        all.extend_from_slice(names);
        let mut s = five_color_setup(&all);
        let deed = s.force_permanent_on_battlefield(0, "Pernicious Deed");
        let cards: Vec<_> = names
            .iter()
            .map(|n| {
                let p = s.force_permanent_on_battlefield(1, n);
                card_of(&s, p)
            })
            .collect();
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, deed, 0);
        choose_mode(&mut s, x);
        pay_rest(&mut s);
        settle(&mut s);
        (s, cards)
    }

    /// Destroys each artifact, creature and enchantment with mana value X or
    /// less; lands and larger permanents stay.
    #[test]
    fn destroys_each_nonland_permanent_up_to_x() {
        let (s, c) = deed_with(
            3,
            &[
                "Sol Ring",
                "Selfless Spirit",
                "Gray Ogre",
                "Craw Wurm",
                "Seal of Fire",
                "Opposition",
                "Forest",
            ],
        );
        let dead: Vec<bool> = c
            .iter()
            .map(|&o| zone_of(&s, o) == Some(ZoneType::Graveyard))
            .collect();
        assert_eq!(dead, vec![true, true, true, false, true, false, false]);
    }

    /// X = 0 destroys only mana-value-0 permanents, tokens included.
    #[test]
    fn x_zero_destroys_tokens_only() {
        let mut s = five_color_setup(&["Pernicious Deed", "Dragon Fodder", "Selfless Spirit"]);
        let deed = s.force_permanent_on_battlefield(0, "Pernicious Deed");
        s.force_permanent_on_battlefield(0, "Selfless Spirit");
        cast(&mut s, "Dragon Fodder");
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Goblin Token").len(), 2);
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, deed, 0);
        choose_mode(&mut s, 0);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Goblin Token").len(), 0);
        assert_eq!(
            s.battlefield_permanents_named(0, "Selfless Spirit").len(),
            1
        );
    }
}

/// Painlands tap for {C} freely and ping their controller only for colored mana.
#[test]
fn battlefield_forge_pings_only_for_colored_mana() {
    crate::support::cards::talisman_pings_only_for_colored_mana("Battlefield Forge", ["R", "W"]);
}

#[test]
fn llanowar_wastes_pings_only_for_colored_mana() {
    crate::support::cards::talisman_pings_only_for_colored_mana("Llanowar Wastes", ["B", "G"]);
}

/// Like most lands, a pain land is colorless, so the damage it deals to its
/// controller comes from a colorless source.
#[test]
fn battlefield_forge_damage_comes_from_a_colorless_source() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{activate, choose_mode},
    };
    use managym::flow::event::GameEvent;
    let mut s = five_color_unfunded_setup(&["Battlefield Forge"]);
    s.allow_priority_floats();
    let forge = s.force_permanent_on_battlefield(0, "Battlefield Forge");
    let object = s.game().state.permanents[forge].as_ref().unwrap().object;
    activate(&mut s, forge, 0);
    choose_mode(&mut s, 0);
    assert_eq!(s.life(0), 19);
    assert!(s.game().state.events.iter().any(|e| matches!(
        e,
        GameEvent::DamageDealt { source: Some(source), amount: 1, .. } if *source == object
    )));
    assert!(s.game().state[object].colors().is_empty());
}

#[test]
fn caves_of_koilos_pings_only_for_colored_mana() {
    crate::support::cards::talisman_pings_only_for_colored_mana("Caves of Koilos", ["W", "B"]);
}

#[test]
fn shivan_reef_pings_only_for_colored_mana() {
    crate::support::cards::talisman_pings_only_for_colored_mana("Shivan Reef", ["U", "R"]);
}
