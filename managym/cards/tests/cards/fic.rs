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

/// Gau's Rage puts a +1/+1 counter on it each time it attacks.
#[test]
fn gau_feral_youth_grows_each_time_it_attacks() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::counters,
        play::{attack_with, settle},
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Gau, Feral Youth"]);
    let gau = s.force_permanent_on_battlefield(0, "Gau, Feral Youth");
    clear_summoning_sickness(&mut s, gau);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, gau);
    settle(&mut s);
    assert_eq!(counters(&s, gau), 1);
    assert_eq!(s.game().characteristics(gau).power, 3);
}
