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
