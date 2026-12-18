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
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Vindicate", "Gray Ogre", "Forest"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let forest = s.force_permanent_on_battlefield(1, "Forest");
    let victims = [card_of(&s, ogre), card_of(&s, forest)];
    for (i, victim) in victims.into_iter().enumerate() {
        let _ = i;
        cast(&mut s, "Vindicate");
        s.choose_target_named(if i == 0 { "Gray Ogre" } else { "Forest" });
        settle(&mut s);
        assert_eq!(zone_of(&s, victim), Some(ZoneType::Graveyard));
        s.force_card_in_hand(0, "Vindicate");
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
        inspect::{now, top_spell},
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
    let _ = now(&s, card);
}
