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
