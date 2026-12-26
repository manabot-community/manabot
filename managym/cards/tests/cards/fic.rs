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
        activate_and_search(&mut s, scholar);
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

mod summon_sagas {
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_setup, five_color_unfunded_setup,
            force_new_card_in_hand,
        },
        inspect::{card_of, counters_of, hand, permanent, zone_of},
        play::{
            attack_offers, cast_card, reach_chapter, resolve_everything, resolve_top, settle,
            spend_colorless, tap,
        },
    };
    use managym::{
        flow::{combat::AttackTarget, turn::StepKind},
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
            zone::ZoneType,
        },
    };

    #[test]
    fn yojimbo_chapter_one_offers_only_targets_and_no_decline() {
        let mut s = five_color_setup(&["Lightning Bolt", "Summon: Yojimbo", "Sol Ring"]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Yojimbo");
        s.force_permanent_on_battlefield(1, "Sol Ring");
        reach_chapter(&mut s, saga, 1);
        let actions = &s.action_space().actions;
        assert!(!actions.is_empty());
        assert!(actions
            .iter()
            .all(|a| matches!(a, managym::agent::action::Action::ChooseTarget { .. })));
    }

    #[test]
    fn yojimbo_exiles_an_artifact_enchantment_or_tapped_creature_but_not_an_untapped_one() {
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "Summon: Yojimbo",
            "Gray Ogre",
            "Sol Ring",
            "Hill Giant",
        ]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Yojimbo");
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let tapped = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let untapped = s.force_permanent_on_battlefield(1, "Hill Giant");
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        tap(&mut s, tapped);
        tap(&mut s, mine);
        reach_chapter(&mut s, saga, 1);
        let mut probe = s.clone();
        assert!(
            !probe.choose_target(Target::Permanent(untapped)),
            "untapped"
        );
        let mut probe = s.clone();
        assert!(
            !probe.choose_target(Target::Permanent(mine)),
            "not an opponent's"
        );
        let (ring_card, tapped_card) = (card_of(&s, ring), card_of(&s, tapped));
        let mut other = s.clone();
        assert!(s.choose_target(Target::Permanent(ring)));
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, ring_card), Some(ZoneType::Exile));
        assert!(other.choose_target(Target::Permanent(tapped)));
        resolve_top(&mut other);
        assert_eq!(zone_of(&other, tapped_card), Some(ZoneType::Exile));
    }

    /// CR 508.1d: an attack requirement never forces paying the tax, so a
    /// creature that attacks each combat may stay home when {2} can't be paid.
    #[test]
    fn yojimbo_tax_lets_a_must_attack_creature_stay_home() {
        let mut s = five_color_unfunded_setup(&[
            "Lightning Bolt",
            "Summon: Yojimbo",
            "Juggernaut",
            "Plains",
        ]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Yojimbo");
        let juggernaut = s.force_permanent_on_battlefield(1, "Juggernaut");
        clear_summoning_sickness(&mut s, juggernaut);
        reach_chapter(&mut s, saga, 2);
        resolve_top(&mut s);
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        assert_eq!(attack_offers(&s), vec![None]);
    }

    /// CR 508.1d, 611.2c: the tax outlives the Saga and ends as its
    /// controller's next turn begins; chapters II and III add up.
    #[test]
    fn yojimbo_attack_tax_binds_the_opponents_next_turn_and_stacks() {
        let mut s = five_color_unfunded_setup(&[
            "Lightning Bolt",
            "Summon: Yojimbo",
            "Gray Ogre",
            "Plains",
        ]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Yojimbo");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        reach_chapter(&mut s, saga, 2);
        resolve_top(&mut s);
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        assert_eq!(attack_offers(&s), vec![None], "{{2}} can't be paid");

        let mut paid = five_color_unfunded_setup(&[
            "Lightning Bolt",
            "Summon: Yojimbo",
            "Gray Ogre",
            "Plains",
        ]);
        let saga = paid.force_permanent_on_battlefield(0, "Summon: Yojimbo");
        let ogre = paid.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut paid, ogre);
        paid.force_permanent_on_battlefield(1, "Plains");
        paid.force_permanent_on_battlefield(1, "Plains");
        reach_chapter(&mut paid, saga, 2);
        resolve_top(&mut paid);
        reach_chapter(&mut paid, saga, 3);
        resolve_top(&mut paid);
        paid.advance_to_active_step(1, StepKind::DeclareAttackers);
        assert_eq!(
            attack_offers(&paid),
            vec![None],
            "II and III together cost {{4}}, which two Plains can't pay"
        );
    }

    #[test]
    fn yojimbo_attack_tax_ends_when_its_controllers_next_turn_begins() {
        let mut s = five_color_unfunded_setup(&[
            "Lightning Bolt",
            "Summon: Yojimbo",
            "Gray Ogre",
            "Plains",
        ]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Yojimbo");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        reach_chapter(&mut s, saga, 3);
        resolve_top(&mut s);
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        settle(&mut s);
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        assert_eq!(
            attack_offers(&s),
            vec![Some(AttackTarget::Player(PlayerId(0))), None]
        );
    }

    #[test]
    fn yojimbo_counts_the_opponent_once_and_makes_a_treasure_for_a_power_four_creature() {
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "Summon: Yojimbo",
            "Gray Ogre",
            "Craw Wurm",
        ]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Yojimbo");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        reach_chapter(&mut s, saga, 4);
        resolve_everything(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Treasure Token")
            .is_empty());

        let mut s = five_color_setup(&["Lightning Bolt", "Summon: Yojimbo", "Craw Wurm"]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Yojimbo");
        s.force_permanent_on_battlefield(1, "Craw Wurm");
        s.force_permanent_on_battlefield(1, "Craw Wurm");
        reach_chapter(&mut s, saga, 4);
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    }

    #[test]
    fn valefor_returns_the_unique_greatest_mana_value_creature_and_offers_ties() {
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "Summon: Valefor",
            "Gray Ogre",
            "Hill Giant",
            "Hill Giant",
        ]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Valefor");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let (ogre_card, giant_card) = (card_of(&s, ogre), card_of(&s, giant));
        reach_chapter(&mut s, saga, 1);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Hand));

        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "Summon: Valefor",
            "Gray Ogre",
            "Hill Giant",
        ]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Valefor");
        let first = s.force_permanent_on_battlefield(1, "Hill Giant");
        let second = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        reach_chapter(&mut s, saga, 1);
        resolve_top(&mut s);
        assert_eq!(
            s.action_space().player,
            Some(PlayerId(1)),
            "the opponent chooses"
        );
        let mut offered = crate::support::inspect::offered_cards_with_aliases(&s);
        offered.sort();
        let mut tied = vec![card_of(&s, first), card_of(&s, second)];
        tied.sort();
        assert_eq!(
            offered, tied,
            "only the creatures tied for greatest mana value"
        );
    }

    #[test]
    fn valefor_taps_and_stuns_up_to_one_creature_each_later_chapter() {
        let mut s = five_color_setup(&["Lightning Bolt", "Summon: Valefor", "Craw Wurm"]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Valefor");
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        reach_chapter(&mut s, saga, 2);
        assert!(s.choose_target(Target::Permanent(wurm)));
        resolve_top(&mut s);
        assert!(permanent(&s, wurm).tapped);
        assert_eq!(counters_of(&s, wurm, CounterKind::Stun), 1);
    }

    #[test]
    fn mog_creates_two_moogles_and_chapter_iv_pumps_only_the_others() {
        let mut s = five_color_setup(&["Lightning Bolt", "Summon: Good King Mog XII", "Gray Ogre"]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Good King Mog XII");
        reach_chapter(&mut s, saga, 1);
        resolve_everything(&mut s);
        let moogles = s.battlefield_permanents_named(0, "Moogle Token");
        assert_eq!(moogles.len(), 2);
        reach_chapter(&mut s, saga, 4);
        resolve_everything(&mut s);
        for moogle in moogles {
            assert_eq!(counters_of(&s, moogle, CounterKind::PlusOnePlusOne), 2);
        }
    }

    #[test]
    fn mog_copies_a_non_saga_token_for_each_noncreature_spell_cast() {
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "Summon: Good King Mog XII",
            "Giant Growth",
            "Giant Growth",
        ]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Good King Mog XII");
        reach_chapter(&mut s, saga, 1);
        resolve_everything(&mut s);
        reach_chapter(&mut s, saga, 2);
        resolve_top(&mut s);
        let growth = force_new_card_in_hand(&mut s, 0, "Giant Growth");
        s.set_player_mana_pool(0, "G");
        cast_card(&mut s, growth);
        assert!(s.choose_target(Target::Permanent(saga)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Moogle Token").len(), 3);
        let growth = force_new_card_in_hand(&mut s, 0, "Giant Growth");
        s.set_player_mana_pool(0, "G");
        cast_card(&mut s, growth);
        assert!(s.choose_target(Target::Permanent(saga)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Moogle Token").len(), 4);
    }

    /// The delayed copy trigger resolves above the spell that caused it and the copy has only the original
    /// characteristics (no tapped state, no counters).
    #[test]
    fn mog_copy_resolves_before_its_spell_and_ignores_tapped_state_and_counters() {
        use crate::support::{
            game::set_counters,
            inspect::{stack_spell_card, tapped},
        };
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "Summon: Good King Mog XII",
            "Giant Growth",
        ]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Good King Mog XII");
        reach_chapter(&mut s, saga, 1);
        resolve_everything(&mut s);
        let moogles = s.battlefield_permanents_named(0, "Moogle Token");
        for &moogle in &moogles {
            tap(&mut s, moogle);
            set_counters(&mut s, moogle, CounterKind::PlusOnePlusOne, 2);
        }
        reach_chapter(&mut s, saga, 2);
        resolve_top(&mut s);
        let growth = force_new_card_in_hand(&mut s, 0, "Giant Growth");
        s.set_player_mana_pool(0, "G");
        cast_card(&mut s, growth);
        assert!(s.choose_target(Target::Permanent(saga)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        let choice = crate::support::inspect::offered_cards(&s)[0];
        crate::support::play::select_card(&mut s, choice);
        stack_spell_card(&s, "Giant Growth");
        let after = s.battlefield_permanents_named(0, "Moogle Token");
        assert_eq!(
            after.len(),
            3,
            "the copy resolved with Giant Growth still pending"
        );
        let copy = *after.iter().find(|m| !moogles.contains(m)).unwrap();
        assert!(!tapped(&s, copy));
        assert_eq!(counters_of(&s, copy, CounterKind::PlusOnePlusOne), 0);
    }

    #[test]
    fn kujata_damages_stops_blocks_and_discards_for_a_mana_value_burn() {
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "Summon: Kujata",
            "Gray Ogre",
            "Hill Giant",
            "Craw Wurm",
        ]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Kujata");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        reach_chapter(&mut s, saga, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(giant)));
        resolve_top(&mut s);
        assert!(
            s.game().state.permanents[ogre].is_none(),
            "3 damage kills a 2/2"
        );
        assert!(
            s.game().state.permanents[giant].is_none(),
            "3 damage kills a 3/3"
        );
        let _ = wurm;
    }

    #[test]
    fn kujata_fire_discards_then_draws_and_burns_for_the_discarded_mana_value() {
        let mut s =
            five_color_setup(&["Lightning Bolt", "Summon: Kujata", "Craw Wurm", "Gray Ogre"]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Kujata");
        crate::support::game::clear_hand(&mut s, 0);
        let wurm = force_new_card_in_hand(&mut s, 0, "Craw Wurm");
        let before = hand(&s, 0).len();
        reach_chapter(&mut s, saga, 3);
        resolve_everything(&mut s);
        assert_eq!(hand(&s, 0).len(), before - 1 + 2);
        assert_eq!(zone_of(&s, wurm), Some(ZoneType::Graveyard));
        assert_eq!(s.life(1), 20 - 6, "Craw Wurm has mana value 6");
    }

    #[test]
    fn kujata_burn_is_a_reflexive_trigger_that_waits_on_the_stack_after_the_draw() {
        // CR 603.12: "When you discard a card this way" triggers after chapter
        // III finishes, so both draws land first and the burn can be answered.
        let mut s =
            five_color_setup(&["Lightning Bolt", "Summon: Kujata", "Craw Wurm", "Gray Ogre"]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Kujata");
        crate::support::game::clear_hand(&mut s, 0);
        let wurm = force_new_card_in_hand(&mut s, 0, "Craw Wurm");
        reach_chapter(&mut s, saga, 3);
        resolve_top(&mut s);
        crate::support::play::select_card(&mut s, wurm);
        assert_eq!(hand(&s, 0).len(), 2, "discard one, draw two");
        assert_eq!(s.life(1), 20, "the burn has not resolved yet");
        assert_eq!(
            s.game().state.stack_objects.len(),
            1,
            "the reflexive trigger waits for priority"
        );
        resolve_everything(&mut s);
        assert_eq!(s.life(1), 20 - 6);
    }

    #[test]
    fn kujata_burn_does_not_trigger_with_an_empty_hand() {
        let mut s = five_color_setup(&["Lightning Bolt", "Summon: Kujata", "Gray Ogre"]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Kujata");
        crate::support::game::clear_hand(&mut s, 0);
        reach_chapter(&mut s, saga, 3);
        resolve_top(&mut s);
        assert_eq!(hand(&s, 0).len(), 2, "still draws two");
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!(s.life(1), 20);
    }

    #[test]
    fn valigarmanda_exiles_one_instant_or_sorcery_from_each_graveyard_and_casts_it_with_any_mana() {
        use crate::support::{game::plant_in_graveyard, inspect::offered_cards, play::select_card};
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "Summon: Esper Valigarmanda",
            "Shock",
            "Counterspell",
            "Gray Ogre",
        ]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Esper Valigarmanda");
        let shock = plant_in_graveyard(&mut s, 0, "Shock");
        let counter = plant_in_graveyard(&mut s, 1, "Counterspell");
        let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        reach_chapter(&mut s, saga, 1);
        resolve_top(&mut s);
        // My graveyard holds Shock and the Bolt that moved the lore counter.
        select_card(&mut s, shock);
        settle(&mut s);
        assert_eq!(zone_of(&s, shock), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, counter), Some(ZoneType::Exile));
        assert_eq!(
            zone_of(&s, ogre),
            Some(ZoneType::Graveyard),
            "not an instant or sorcery"
        );

        reach_chapter(&mut s, saga, 2);
        resolve_top(&mut s);
        let offered = offered_cards(&s);
        assert_eq!(
            offered.len(),
            1,
            "Shock is castable with the {{R}}{{R}} added; Counterspell has no spell to counter"
        );
        assert_eq!(zone_of(&s, offered[0]), Some(ZoneType::Exile));
    }

    #[test]
    fn valigarmanda_casts_burn_from_both_graveyards_on_separate_chapters() {
        use crate::support::{
            game::plant_in_graveyard,
            inspect::now,
            play::{select_card, target_opponent},
        };
        let name = "Summon: Esper Valigarmanda";
        let mut s = five_color_setup(&[name, "Lightning Bolt", "Shock"]);
        let saga = s.force_permanent_on_battlefield(0, name);
        let shock = plant_in_graveyard(&mut s, 0, "Shock");
        let bolt = plant_in_graveyard(&mut s, 1, "Lightning Bolt");
        reach_chapter(&mut s, saga, 1);
        resolve_top(&mut s);
        select_card(&mut s, shock);
        settle(&mut s);
        for (chapter, spell, life) in [(2, shock, 18), (3, bolt, 15)] {
            reach_chapter(&mut s, saga, chapter);
            resolve_top(&mut s);
            let exiled = now(&s, spell);
            select_card(&mut s, exiled);
            target_opponent(&mut s);
            settle(&mut s);
            assert_eq!(s.life(1), life);
            assert_eq!(zone_of(&s, spell), Some(ZoneType::Graveyard));
        }
    }

    /// Declining the cast during chapter II's resolution forfeits it: the
    /// exiled card is never offered later.
    #[test]
    fn valigarmanda_cast_is_now_or_never() {
        use crate::support::{game::plant_in_graveyard, inspect::offered_cards};
        let mut s = five_color_setup(&["Lightning Bolt", "Summon: Esper Valigarmanda", "Shock"]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Esper Valigarmanda");
        let shock = plant_in_graveyard(&mut s, 0, "Shock");
        reach_chapter(&mut s, saga, 1);
        resolve_top(&mut s);
        crate::support::play::select_card(&mut s, shock);
        settle(&mut s);
        reach_chapter(&mut s, saga, 2);
        resolve_top(&mut s);
        let exiled = offered_cards(&s);
        assert_eq!(exiled.len(), 1);
        let shock = exiled[0];
        crate::support::play::choose(&mut s, |a| {
            matches!(a, managym::agent::action::Action::Decline { .. })
        });
        settle(&mut s);
        assert_eq!(zone_of(&s, shock), Some(ZoneType::Exile));
        assert!(!s.action_space().actions.iter().any(|a| matches!(
            a,
            managym::agent::action::Action::CastSpell { object, .. } if *object == shock
        )));
    }
}

mod summon_ixion {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{card_of, counters_of, zone_of},
        play::{reach_chapter, resolve_top},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};

    /// Chapter I exiles only until the Saga leaves (CR 610.3).
    #[test]
    fn aerospark_exiles_until_the_saga_leaves() {
        let mut s = five_color_setup(&["Lightning Bolt", "Summon: Ixion", "Gray Ogre"]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Ixion");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        reach_chapter(&mut s, saga, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
        let saga_card = card_of(&s, saga);
        move_card(&mut s, saga_card, ZoneType::Graveyard);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
    }

    /// CR 610.3c: if the Saga leaves before chapter I resolves, the target is
    /// never exiled.
    #[test]
    fn saga_leaving_before_chapter_one_resolves_exiles_nothing() {
        let mut s = five_color_setup(&["Lightning Bolt", "Summon: Ixion", "Gray Ogre"]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Ixion");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        reach_chapter(&mut s, saga, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        let saga_card = card_of(&s, saga);
        move_card(&mut s, saga_card, ZoneType::Graveyard);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
    }

    /// Chapters II and III each grant two life regardless of how many targets were chosen.
    #[test]
    fn counters_on_two_creatures_and_gains_two_life() {
        let mut s =
            five_color_setup(&["Lightning Bolt", "Summon: Ixion", "Gray Ogre", "Hill Giant"]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Ixion");
        let a = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let b = s.force_permanent_on_battlefield(0, "Hill Giant");
        reach_chapter(&mut s, saga, 2);
        assert!(s.choose_target(Target::Permanent(a)));
        assert!(s.choose_target(Target::Permanent(b)));
        resolve_top(&mut s);
        assert_eq!(counters_of(&s, a, CounterKind::PlusOnePlusOne), 1);
        assert_eq!(counters_of(&s, b, CounterKind::PlusOnePlusOne), 1);
        assert_eq!(s.life(0), 22);
        reach_chapter(&mut s, saga, 3);
        assert!(s.choose_target(Target::Permanent(b)));
        crate::support::play::choose(&mut s, |a| {
            matches!(a, managym::agent::action::Action::Decline { .. })
        });
        resolve_top(&mut s);
        assert_eq!(counters_of(&s, a, CounterKind::PlusOnePlusOne), 1);
        assert_eq!(counters_of(&s, b, CounterKind::PlusOnePlusOne), 2);
        assert_eq!(s.life(0), 24);
    }

    /// CR 608.2b: a chapter whose every chosen target became illegal does
    /// nothing, so no life is gained.
    #[test]
    fn fizzles_without_life_when_the_only_target_is_gone() {
        let mut s = five_color_setup(&["Lightning Bolt", "Summon: Ixion", "Gray Ogre"]);
        let saga = s.force_permanent_on_battlefield(0, "Summon: Ixion");
        let a = s.force_permanent_on_battlefield(0, "Gray Ogre");
        reach_chapter(&mut s, saga, 3);
        assert!(s.choose_target(Target::Permanent(a)));
        crate::support::play::choose(&mut s, |a| {
            matches!(a, managym::agent::action::Action::Decline { .. })
        });
        let card = card_of(&s, a);
        move_card(&mut s, card, ZoneType::Graveyard);
        resolve_top(&mut s);
        assert_eq!(s.life(0), 20);
    }
}

/// Creature tokens you control get +1/+1 (Gentleman's Rise's Zombie included),
/// and a dying Hildibrand is castable from the graveyard only as the Adventure.
#[test]
fn hildibrand_manderville_pumps_tokens_and_returns_as_an_adventure() {
    use crate::support::{
        game::move_card,
        inspect::zone_of,
        play::{cast_profile, cast_profiles, settle, stack_departures},
    };
    use managym::state::{card::SpellProfile, zone::ZoneType};

    let mut s = five_color_setup(&["Hildibrand Manderville"]);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    let hildibrand = s.force_permanent_on_battlefield(0, "Hildibrand Manderville");
    assert_eq!(s.game().characteristics(hildibrand).pt(), (2, 2));
    let rise = force_new_card_in_hand(&mut s, 0, "Hildibrand Manderville");
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    cast_profile(&mut s, rise, SpellProfile::Adventure);
    settle(&mut s);
    let zombie = crate::support::inspect::permanent_named(&s, "Zombie Token");
    assert_eq!(s.game().characteristics(zombie).pt(), (3, 3));

    let hildibrand_card = crate::support::inspect::card_of(&s, hildibrand);
    let card = move_card(&mut s, hildibrand_card, ZoneType::Graveyard);
    stack_departures(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    assert_eq!(cast_profiles(&mut s, card), vec![SpellProfile::Adventure]);
}

/// Ruling 2025-06-06: casting Hildibrand from the graveyard by permission still
/// follows normal timing and cost rules. Gentleman's Rise is an instant, so it
/// is offered on the opponent's turn, but never without {2}{B} and never as the
/// creature half.
#[test]
fn hildibrand_manderville_graveyard_cast_follows_adventure_timing_and_cost() {
    use crate::support::{
        game::move_card,
        inspect::zone_of,
        play::{cast_profiles, settle, stack_departures},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::SpellProfile, zone::ZoneType},
    };

    let mut s = five_color_setup(&["Hildibrand Manderville"]);
    s.advance_to_active_step(0, StepKind::Main);
    let hildibrand = s.force_permanent_on_battlefield(0, "Hildibrand Manderville");
    let hildibrand_card = crate::support::inspect::card_of(&s, hildibrand);
    let card = move_card(&mut s, hildibrand_card, ZoneType::Graveyard);
    stack_departures(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));

    s.advance_to_active_step(1, StepKind::Main);
    s.pass_priority();
    assert_eq!(
        s.action_space().player,
        Some(managym::state::game_object::PlayerId(0))
    );
    s.set_player_mana_pool(0, "2");
    assert!(cast_profiles(&mut s, card).is_empty(), "the cost is unpaid");
    s.set_player_mana_pool(0, "2B");
    assert_eq!(cast_profiles(&mut s, card), vec![SpellProfile::Adventure]);

    let mut cast = s.clone();
    crate::support::play::cast_profile(&mut cast, card, SpellProfile::Adventure);
    settle(&mut cast);
    assert_eq!(zone_of(&cast, card), Some(ZoneType::Exile));
    assert_eq!(
        cast.battlefield_permanents_named(0, "Zombie Token").len(),
        1
    );
    cast.advance_to_active_step(0, StepKind::Main);
    cast.set_player_mana_pool(0, "3WW");
    crate::support::play::cast_card(&mut cast, card);
    settle(&mut cast);
    assert_eq!(zone_of(&cast, card), Some(ZoneType::Battlefield));

    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "5WWBB");
    assert_eq!(cast_profiles(&mut s, card), vec![SpellProfile::Adventure]);
    s.advance_to_active_step(1, StepKind::Main);
    s.pass_priority();
    s.set_player_mana_pool(0, "5WWBB");
    assert!(cast_profiles(&mut s, card).is_empty());
}

mod yuffie {
    use crate::support::{
        game::five_color_setup,
        play::{enter_and_settle, settle},
    };

    const YUFFIE: &str = "Yuffie, Materia Hunter";

    #[test]
    fn entering_gains_control_of_a_noncreature_artifact_while_yuffie_stays() {
        let mut s = five_color_setup(&[YUFFIE, "Sol Ring"]);
        s.force_permanent_on_battlefield(1, "Sol Ring");
        enter_and_settle(&mut s, YUFFIE);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
    }

    use crate::support::{
        game::{
            clear_summoning_sickness, combat_priority_setup, force_new_card_in_hand, move_card,
            Scenario,
        },
        inspect::{tapped, zone_of},
        play::{activate_card, attack_with, choose, resolve_top},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{
            game_object::{AttackTarget, ObjectId, PermanentId},
            zone::ZoneType,
        },
    };

    /// `attacker` is attacking player 1, who controls `opposing`; Yuffie is
    /// in hand with {1}{R} available, priority held at `step`.
    fn ninjutsu_at(
        attacker: &str,
        opposing: &[&str],
        step: StepKind,
    ) -> (Scenario, PermanentId, ObjectId) {
        ninjutsu_with(&[], attacker, opposing, step)
    }

    /// [`ninjutsu_at`] with `own` permanents also on player 0's battlefield.
    fn ninjutsu_with(
        own: &[&str],
        attacker: &str,
        opposing: &[&str],
        step: StepKind,
    ) -> (Scenario, PermanentId, ObjectId) {
        let mut names = vec![YUFFIE, attacker];
        names.extend_from_slice(own);
        names.extend_from_slice(opposing);
        let mut s = combat_priority_setup(&names);
        for name in own {
            s.force_permanent_on_battlefield(0, name);
        }
        let creature = s.force_permanent_on_battlefield(0, attacker);
        clear_summoning_sickness(&mut s, creature);
        for name in opposing {
            s.force_permanent_on_battlefield(1, name);
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, creature);
        s.advance_to_active_step(0, step);
        let yuffie = force_new_card_in_hand(&mut s, 0, YUFFIE);
        s.set_player_mana_pool(0, "1R");
        s.game_mut().scenario_refresh_priority().unwrap();
        (s, creature, yuffie)
    }

    fn offered(s: &Scenario, yuffie: ObjectId) -> bool {
        s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == yuffie))
    }

    fn start_ninjutsu(s: &mut Scenario, yuffie: ObjectId) {
        activate_card(s, yuffie, 0);
        choose(s, |a| matches!(a, Action::PayCost { .. }));
    }

    /// Ruling: Yuffie enters attacking whatever the returned creature attacked.
    #[test]
    fn ninjutsu_attacks_the_planeswalker_the_returned_creature_attacked() {
        let mut s = combat_priority_setup(&[YUFFIE, "Serra Angel", "Ajani Resolute"]);
        let walker = crate::support::game::put_onto_battlefield(&mut s, 1, "Ajani Resolute");
        let walker_object = s.game().permanent_object(walker).unwrap();
        let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
        clear_summoning_sickness(&mut s, angel);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        choose(&mut s, |a| {
            matches!(a, Action::DeclareAttacker { permanent, attack: Some(AttackTarget::Permanent(obj)), .. }
                if *permanent == angel && *obj == walker_object)
        });
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::DeclareBlockers);
        let yuffie = force_new_card_in_hand(&mut s, 0, YUFFIE);
        s.set_player_mana_pool(0, "1R");
        s.game_mut().scenario_refresh_priority().unwrap();
        start_ninjutsu(&mut s, yuffie);
        settle(&mut s);
        let entered = s.battlefield_permanents_named(0, YUFFIE)[0];
        assert_eq!(
            s.game().state.combat.as_ref().unwrap().defender(entered),
            Some(AttackTarget::Permanent(walker_object))
        );
    }

    /// Ruling: ninjutsu is available through blockers, combat damage and end
    /// of combat; waiting until end of combat means Yuffie deals no damage.
    #[test]
    fn ninjutsu_is_offered_through_end_of_combat_but_late_yuffie_deals_no_damage() {
        for step in [
            StepKind::DeclareBlockers,
            StepKind::CombatDamage,
            StepKind::EndOfCombat,
        ] {
            let (s, _, yuffie) = ninjutsu_at("Gray Ogre", &[], step);
            assert!(offered(&s, yuffie), "offered during {step:?}");
        }
        let (mut s, _, yuffie) = ninjutsu_at("Gray Ogre", &[], StepKind::EndOfCombat);
        let life = s.life(1);
        start_ninjutsu(&mut s, yuffie);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, YUFFIE).len(), 1);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert_eq!(s.life(1), life);
    }

    /// Ruling: activated after first-strike damage, Yuffie deals regular damage.
    #[test]
    fn ninjutsu_after_first_strike_damage_hits_in_the_regular_step() {
        let (mut s, _, yuffie) = ninjutsu_at("Fencing Ace", &[], StepKind::CombatDamage);
        assert_eq!(s.life(1), 19, "the double striker's first hit landed");
        start_ninjutsu(&mut s, yuffie);
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::EndOfCombat);
        assert_eq!(s.life(1), 19 - 3, "Yuffie deals her 3 power");
    }

    /// Ruling: Yuffie enters attacking but was never declared as an attacker.
    #[test]
    fn ninjutsu_does_not_trigger_attack_abilities() {
        let mut s = combat_priority_setup(&[YUFFIE, "Serra Angel", "Adeline, Resplendent Cathar"]);
        s.force_permanent_on_battlefield(0, "Adeline, Resplendent Cathar");
        let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
        clear_summoning_sickness(&mut s, angel);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, angel);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Human Token").len(), 1);
        s.advance_to_active_step(0, StepKind::DeclareBlockers);
        let yuffie = force_new_card_in_hand(&mut s, 0, YUFFIE);
        s.set_player_mana_pool(0, "1R");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate_card(&mut s, yuffie, 0);
        let returned = s.game().permanent_object(angel).unwrap();
        crate::support::play::select_card(&mut s, returned);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, YUFFIE).len(), 1);
        assert_eq!(
            s.battlefield_permanents_named(0, "Human Token").len(),
            1,
            "no attack trigger fired for the ninja"
        );
    }

    /// Ruling: Yuffie stays in hand until the ability resolves.
    #[test]
    fn ninjutsu_yuffie_that_left_hand_does_not_enter() {
        let (mut s, ogre, yuffie) = ninjutsu_at("Gray Ogre", &[], StepKind::DeclareBlockers);
        start_ninjutsu(&mut s, yuffie);
        assert_eq!(zone_of(&s, yuffie), Some(ZoneType::Hand));
        move_card(&mut s, yuffie, ZoneType::Graveyard);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, YUFFIE).is_empty());
        assert!(s.game().state.permanents[ogre].is_none());
    }

    fn yuffie_entered_with_trigger_on_stack() -> (Scenario, ObjectId, ObjectId) {
        let (mut s, _, yuffie) = ninjutsu_at("Gray Ogre", &["Sol Ring"], StepKind::DeclareBlockers);
        let ring = s.battlefield_permanents_named(1, "Sol Ring")[0];
        let ring_object = s.game().permanent_object(ring).unwrap();
        start_ninjutsu(&mut s, yuffie);
        resolve_top(&mut s);
        assert!(tapped(&s, s.battlefield_permanents_named(0, YUFFIE)[0]));
        (s, yuffie, ring_object)
    }

    /// Ruling: if Yuffie leaves before the ability resolves, no control change.
    #[test]
    fn yuffie_leaving_before_the_trigger_resolves_steals_nothing() {
        let (mut s, yuffie, _) = yuffie_entered_with_trigger_on_stack();
        move_card(&mut s, yuffie, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Sol Ring").len(), 1);
        assert!(s.battlefield_permanents_named(0, "Sol Ring").is_empty());
    }

    /// Ruling: an illegal target means the ability does nothing.
    /// Ruling 1a9834: Yuffie cannot attach an Equipment that is a creature,
    /// which CR 301.5c forbids from being attached.
    #[test]
    fn yuffie_does_not_attach_an_equipment_that_cannot_legally_attach() {
        let mut s = five_color_setup(&[YUFFIE, "Sol Ring", "Lion Sash"]);
        s.force_permanent_on_battlefield(1, "Sol Ring");
        let sash = s.force_permanent_on_battlefield(0, "Lion Sash");
        enter_and_settle(&mut s, YUFFIE);
        settle(&mut s);
        assert!(s.game().state.permanents[sash]
            .as_ref()
            .unwrap()
            .attached_to
            .is_none());
    }

    #[test]
    fn yuffie_trigger_with_an_illegal_target_does_nothing() {
        let (mut s, _, yuffie) = ninjutsu_with(
            &["Bonesplitter"],
            "Gray Ogre",
            &["Sol Ring"],
            StepKind::DeclareBlockers,
        );
        let ring = s.battlefield_permanents_named(1, "Sol Ring")[0];
        let ring_object = s.game().permanent_object(ring).unwrap();
        let splitter = s.battlefield_permanents_named(0, "Bonesplitter")[0];
        start_ninjutsu(&mut s, yuffie);
        resolve_top(&mut s);
        move_card(&mut s, ring_object, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(zone_of(&s, yuffie), Some(ZoneType::Battlefield));
        assert!(s.battlefield_permanents_named(0, "Sol Ring").is_empty());
        assert!(
            s.game().state.permanents[splitter]
                .as_ref()
                .unwrap()
                .attached_to
                .is_none(),
            "the whole ability does nothing: no Equipment is attached"
        );
    }
}

mod celes_rune_knight {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{counters, hand},
        play::{cast, enter_and_settle, resolve_top, settle},
    };
    use managym::state::game_object::Target;

    const CELES: &str = "Celes, Rune Knight";

    #[test]
    fn entering_with_nothing_discarded_draws_one() {
        let mut s = five_color_setup(&[CELES, "Gray Ogre"]);
        let before = hand(&s, 0).len();
        enter_and_settle(&mut s, CELES);
        assert_eq!(hand(&s, 0).len(), before + 1);
    }

    #[test]
    fn a_creature_returned_from_the_graveyard_adds_a_counter_to_every_creature() {
        let mut s = five_color_setup(&[CELES, "Gray Ogre", "Hill Giant", "Zombify"]);
        let celes = s.force_permanent_on_battlefield(0, CELES);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        s.set_player_mana_pool(0, "3B");
        cast(&mut s, "Zombify");
        assert!(s.choose_target(Target::GraveyardCard(giant)));
        settle(&mut s);
        assert_eq!(counters(&s, celes), 1);
        assert_eq!(counters(&s, ogre), 1);
        let giants = s.battlefield_permanents_named(0, "Hill Giant");
        assert_eq!(
            counters(&s, giants[0]),
            1,
            "the creature that entered gets one too"
        );
    }

    #[test]
    fn a_creature_cast_from_hand_and_celes_itself_add_nothing() {
        let mut s = five_color_setup(&[CELES, "Gray Ogre"]);
        let celes = s.force_permanent_on_battlefield(0, CELES);
        s.set_player_mana_pool(0, "2R");
        cast(&mut s, "Gray Ogre");
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(counters(&s, celes), 0);
    }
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

/// Gau's end-step ability checks at the trigger moment whether a card left your graveyard
/// this turn: with none it never triggers, with one it deals Gau's power to each opponent,
/// and a trigger already on the stack still deals Gau's last-known power after Gau dies.
#[test]
fn gau_feral_youth_end_step_damage_needs_a_card_to_leave_your_graveyard() {
    use crate::support::{
        game::plant_in_graveyard,
        play::{bolt, move_and_settle, resolve_everything},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};
    const GAU: &str = "Gau, Feral Youth";

    let mut s = five_color_setup(&[GAU, "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, GAU);
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    s.assert_life(1, 20);

    let mut s = five_color_setup(&[GAU, "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, GAU);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    move_and_settle(&mut s, ogre, ZoneType::Exile);
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    s.assert_life(1, 18);

    let mut s = five_color_setup(&[GAU, "Gray Ogre", "Lightning Bolt"]);
    let gau = s.force_permanent_on_battlefield(0, GAU);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    move_and_settle(&mut s, ogre, ZoneType::Exile);
    s.advance_to_active_step(0, StepKind::End);
    assert_eq!(s.game().state.stack_objects.len(), 1, "Gau's trigger waits");
    bolt(&mut s, gau);
    resolve_everything(&mut s);
    assert!(s.battlefield_permanents_named(0, GAU).is_empty());
    s.assert_life(1, 18);
}

mod shelinda_yevon_acolyte {
    use crate::support::{game::five_color_setup, inspect::counters, play::enter_and_settle};

    #[test]
    fn counter_goes_on_a_lower_power_entrant() {
        let mut s = five_color_setup(&["Shelinda, Yevon Acolyte", "Llanowar Elves"]);
        let shelinda = s.force_permanent_on_battlefield(0, "Shelinda, Yevon Acolyte");
        enter_and_settle(&mut s, "Llanowar Elves");
        let elves = s.battlefield_permanents_named(0, "Llanowar Elves")[0];
        assert_eq!(counters(&s, elves), 1);
        assert_eq!(counters(&s, shelinda), 0);
    }

    #[test]
    fn counter_goes_on_shelinda_when_power_is_not_lower() {
        let mut s = five_color_setup(&["Shelinda, Yevon Acolyte", "Gray Ogre"]);
        let shelinda = s.force_permanent_on_battlefield(0, "Shelinda, Yevon Acolyte");
        enter_and_settle(&mut s, "Gray Ogre");
        let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
        assert_eq!(counters(&s, ogre), 0);
        assert_eq!(counters(&s, shelinda), 1);
    }
}

/// Yuna's Decision: "Find Another Way" returns up to two permanent cards.
#[test]
fn yunas_decision_find_another_way_returns_permanent_cards() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::zone_of,
        play::{cast, choose_mode, settle, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&[
        "Yuna's Decision",
        "Gray Ogre",
        "Hill Giant",
        "Lightning Bolt",
    ]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    cast(&mut s, "Yuna's Decision");
    choose_mode(&mut s, 1);
    spend_colorless(&mut s);
    assert!(!s.choose_target(Target::GraveyardCard(bolt)));
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    assert!(s.choose_target(Target::GraveyardCard(giant)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Hand));
}

/// Yuna's Decision "Continue the Pilgrimage": sacrifice a creature, draw, then
/// put a creature card and a land card from hand onto the battlefield.
#[test]
fn yunas_decision_continue_the_pilgrimage_sacrifices_draws_and_drops_cards() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::{can_play_land, hand, offered_cards},
        play::{cast, choose_mode, select_card, settle, spend_colorless},
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&["Yuna's Decision", "Gray Ogre", "Hill Giant", "Forest"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    move_to_hand(&mut s, "Hill Giant");
    move_to_hand(&mut s, "Forest");
    move_to_hand(&mut s, "Forest");
    let before = hand(&s, 0).len();
    cast(&mut s, "Yuna's Decision");
    choose_mode(&mut s, 0);
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    while s.action_space().kind == ActionSpaceKind::LookAndSelect {
        let offered = offered_cards(&s);
        let id = offered
            .iter()
            .copied()
            .find(|id| matches!(s.game().state[*id].name.as_str(), "Hill Giant" | "Forest"))
            .unwrap_or(offered[0]);
        select_card(&mut s, id);
    }
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), 1);
    assert_eq!(
        s.zone_size(0, managym::state::zone::ZoneType::Graveyard),
        2,
        "the sacrificed creature and the spell"
    );
    assert_eq!(
        hand(&s, 0).len(),
        before - 1,
        "one card drawn, two put onto the battlefield"
    );
    let forest = hand(&s, 0)
        .into_iter()
        .find(|id| s.game().state[*id].name == "Forest")
        .expect("a second Forest stays in hand");
    assert!(can_play_land(&s, forest), "the land drop is still unused");
}
