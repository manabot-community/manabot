//! Tests for cards filed in `src/fic.rs`, in card order.

use crate::support::{
    game::{five_color_setup, force_new_card_in_hand, until_end_of_turn},
    play::{cast_card, choose_mode, resolve_everything, spend_colorless},
};
use managym::state::{
    card::CardType,
    effect::Modification,
    game_object::{PlayerId, Target},
    permanent::CounterKind,
};

/// Give the White Mage's controller 3 life through Verdant Command and report
/// the +1/+1 counters the Mage puts on itself, with Gray Ogres re-typed to
/// the listed party roles (CR 700.8).
fn counters_with_party(roles: &[&[&str]]) -> i32 {
    let mut s = five_color_setup(&["The Destined White Mage", "Gray Ogre", "Verdant Command"]);
    let mage = s.force_permanent_on_battlefield(0, "The Destined White Mage");
    for subtypes in roles {
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        until_end_of_turn(
            &mut s,
            ogre,
            Modification::SetTypes {
                types: vec![CardType::Creature],
                subtypes: subtypes.iter().map(|s| s.to_string()).collect(),
            },
        );
    }
    let card = force_new_card_in_hand(&mut s, 0, "Verdant Command");
    cast_card(&mut s, card);
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 3);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::Permanent(mage)));
    }
    resolve_everything(&mut s);
    s.game().state.permanents[mage]
        .as_ref()
        .unwrap()
        .counter_count(CounterKind::PlusOnePlusOne)
}

/// CR 700.8: the Mage is a Cleric; one Rogue, Warrior and Wizard make a full
/// party, and three counters go on the target.
#[test]
fn the_destined_white_mage_puts_three_counters_with_a_full_party() {
    assert_eq!(
        counters_with_party(&[&["Rogue"], &["Warrior"], &["Wizard"]]),
        3
    );
}

/// Short of four roles it is one counter; a second Cleric adds nothing.
#[test]
fn the_destined_white_mage_puts_one_counter_without_a_full_party() {
    assert_eq!(counters_with_party(&[]), 1);
    assert_eq!(counters_with_party(&[&["Rogue"], &["Warrior"]]), 1);
    assert_eq!(
        counters_with_party(&[&["Cleric"], &["Rogue"], &["Warrior"]]),
        1
    );
}

/// CR 700.8b: creatures with several party types are assigned to maximize the
/// party, whatever the battlefield order.
#[test]
fn party_size_assigns_multi_type_creatures_to_fill_every_role() {
    assert_eq!(
        counters_with_party(&[
            &["Cleric", "Wizard"],
            &["Wizard", "Rogue"],
            &["Rogue", "Warrior"]
        ]),
        3
    );
    assert_eq!(
        counters_with_party(&[
            &["Rogue", "Warrior"],
            &["Wizard", "Rogue"],
            &["Cleric", "Wizard"]
        ]),
        3
    );
}

/// Three creatures sharing the same two types are a bottleneck, not a party.
#[test]
fn party_size_counts_each_creature_once() {
    assert_eq!(
        counters_with_party(&[
            &["Cleric", "Wizard"],
            &["Cleric", "Wizard"],
            &["Rogue", "Warrior"]
        ]),
        1
    );
}

/// The Destined White Mage [2025-10-02]: a creature dealt lethal damage at the
/// same time you gain life dies to state-based actions (CR 704.3) before the
/// counter trigger can resolve (CR 603.3), so the trigger cannot save it.
#[test]
fn the_destined_white_mage_counter_cannot_save_a_lifelink_creature_dealt_lethal_damage() {
    use crate::support::{
        inspect::{card_of, zone_of},
        play::{attack_with, pass_until, resolve_everything},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind, state::zone::ZoneType};

    let mut s = five_color_setup(&["The Destined White Mage", "Gray Ogre", "Craw Wurm"]);
    let mage = s.force_permanent_on_battlefield(0, "The Destined White Mage");
    let nighthawk = s.force_permanent_on_battlefield(0, "Gray Ogre");
    until_end_of_turn(
        &mut s,
        nighthawk,
        Modification::AddKeywords(managym::state::card::Keywords::of(&[
            managym::state::card::Keyword::Lifelink,
        ])),
    );
    s.force_permanent_on_battlefield(1, "Craw Wurm");
    crate::support::game::clear_summoning_sickness(&mut s, nighthawk);
    let nighthawk_card = card_of(&s, nighthawk);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, nighthawk);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    s.advance_to_active_step(0, StepKind::CombatDamage);
    for _ in 0..4 {
        match s.action_space().kind {
            ActionSpaceKind::ChooseTarget => assert!(s.choose_target(Target::Permanent(mage))),
            _ => break,
        }
    }
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, nighthawk_card), Some(ZoneType::Graveyard));
    s.assert_life(0, 22);
    assert_eq!(
        s.game().state.permanents[mage]
            .as_ref()
            .unwrap()
            .counter_count(CounterKind::PlusOnePlusOne),
        1
    );
}

mod scholar_of_new_horizons {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, put_onto_battlefield},
        inspect::{counters_of, offered_cards, permanent_of, zone_of},
        play::{activate_named, choose_mode, pass_until, select_card, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{permanent::CounterKind, zone::ZoneType},
    };

    /// With no land deficit the Plains goes to hand and the +1/+1 counter pays.
    #[test]
    fn puts_the_plains_in_hand_when_not_behind_on_lands() {
        let mut s = five_color_setup(&["Scholar of New Horizons", "Plains"]);
        let scholar = put_onto_battlefield(&mut s, 0, "Scholar of New Horizons");
        crate::support::game::set_counters(&mut s, scholar, CounterKind::PlusOnePlusOne, 1);
        clear_summoning_sickness(&mut s, scholar);
        s.game_mut().scenario_refresh_priority().unwrap();
        let plains = activate_and_search(&mut s, scholar);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), 1);
        assert!(s.battlefield_permanents_named(0, "Plains").is_empty());
        assert_eq!(counters_of(&s, scholar, CounterKind::PlusOnePlusOne), 0);
    }

    /// Behind on lands, the Plains may enter tapped, or go to hand instead.
    #[test]
    fn behind_on_lands_may_put_the_plains_onto_the_battlefield() {
        for (mode, battlefield) in [(0, true), (1, false)] {
            let mut s = five_color_setup(&["Scholar of New Horizons", "Plains", "Forest"]);
            let scholar = put_onto_battlefield(&mut s, 0, "Scholar of New Horizons");
            crate::support::game::set_counters(&mut s, scholar, CounterKind::PlusOnePlusOne, 1);
            clear_summoning_sickness(&mut s, scholar);
            clear_summoning_sickness(&mut s, scholar);
            s.force_permanent_on_battlefield(1, "Forest");
            s.game_mut().scenario_refresh_priority().unwrap();
            let plains = activate_and_search(&mut s, scholar);
            pass_until(&mut s, ActionSpaceKind::Modal);
            choose_mode(&mut s, mode);
            settle(&mut s);
            let now = crate::support::inspect::now(&s, plains);
            assert_eq!(permanent_of(&s, now).is_some(), battlefield);
            assert_eq!(
                zone_of(&s, now),
                Some(if battlefield {
                    ZoneType::Battlefield
                } else {
                    ZoneType::Hand
                })
            );
        }
    }

    /// The counter may come off any permanent you control, not only the Scholar.
    #[test]
    fn removes_a_counter_from_another_permanent() {
        let mut s = five_color_setup(&["Scholar of New Horizons", "Plains", "Gray Ogre"]);
        let scholar = put_onto_battlefield(&mut s, 0, "Scholar of New Horizons");
        clear_summoning_sickness(&mut s, scholar);
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        crate::support::game::set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
        s.game_mut().scenario_refresh_priority().unwrap();
        activate_named(&mut s, "Scholar of New Horizons", 0);
        let ogre_card = crate::support::inspect::card_of(&s, ogre);
        select_card(&mut s, ogre_card);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let plains = offered_cards(&s)[0];
        select_card(&mut s, plains);
        settle(&mut s);
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 0);
        assert_eq!(s.zone_size(0, ZoneType::Hand), 1);
    }

    /// Activates the ability, pays the counter from the Scholar itself, and
    /// selects the offered Plains; returns it.
    fn activate_and_search(
        s: &mut crate::support::game::Scenario,
        scholar: managym::state::game_object::PermanentId,
    ) -> managym::state::game_object::ObjectId {
        activate_named(s, "Scholar of New Horizons", 0);
        select_card(s, crate::support::inspect::card_of(s, scholar));
        pass_until(s, ActionSpaceKind::LookAndSelect);
        let plains = offered_cards(s)[0];
        select_card(s, plains);
        plains
    }
}
