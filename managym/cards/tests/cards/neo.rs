//! Kamigawa: Neon Dynasty lands and March spells.

use crate::support::{
    game::{
        enter_battlefield, five_color_setup, move_to_hand, put_onto_battlefield, set_counters,
        Scenario,
    },
    inspect::{card_of, counters_of, permanent_named},
    play::{
        activate, castable, castable_with_pool, choose, choose_entry_value, choose_mode,
        offers_ability, settle,
    },
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
    state::{
        card::{CardType, CardTypes},
        game_object::{ObjectId, Target},
        mana::{Mana, SpendingContext, SpendingObject},
        permanent::CounterKind,
        zone::ZoneType,
    },
};

fn play(s: &mut Scenario, name: &str) -> ObjectId {
    let land = move_to_hand(s, name);
    choose(
        s,
        |a| matches!(a,Action::PlayLand {object,..} if *object == land),
    );
    land
}

#[test]
fn entry_choice_uncharted_haven() {
    let mut s = five_color_setup(&["Uncharted Haven"]);
    play(&mut s, "Uncharted Haven");
    assert_eq!(s.action_space().actions.len(), 5);
    choose_entry_value(&mut s, "Blue");
    let id = permanent_named(&s, "Uncharted Haven");
    assert!(s.game().state.permanents[id].as_ref().unwrap().tapped);
    assert_eq!(
        s.game().characteristics(id).activated_abilities[0].mana_choices(),
        Some(vec![Mana::parse("U")])
    );
}

#[test]
fn entry_choice_zhao_suppresses_both_land_choices() {
    for name in ["Uncharted Haven", "Secluded Courtyard"] {
        let mut s = five_color_setup(&[name, "Zhao, the Moon Slayer"]);
        let zhao = s.force_permanent_on_battlefield(1, "Zhao, the Moon Slayer");
        set_counters(&mut s, zhao, CounterKind::Conqueror, 1);
        play(&mut s, name);
        let land = permanent_named(&s, name);
        assert!(s.game().state.permanents[land]
            .as_ref()
            .unwrap()
            .chosen
            .is_none());
        let object = card_of(&s, zhao);
        s.game_mut().move_object(object, ZoneType::Graveyard);
        let choices = s.game().characteristics(land).activated_abilities[0]
            .mana_choices()
            .unwrap();
        if name == "Uncharted Haven" {
            assert_eq!(choices, vec![Mana::default()]);
        } else {
            assert!(choices.iter().all(|m| !m.classes()[0]
                .0
                .restriction
                .as_ref()
                .unwrap()
                .allows(&SpendingContext::cast(["Elf"], [CardType::Creature]))));
        }
    }
}

#[test]
fn entry_choice_secluded_courtyard() {
    let mut s = five_color_setup(&["Secluded Courtyard", "Llanowar Elves"]);
    play(&mut s, "Secluded Courtyard");
    choose_entry_value(&mut s, "Elf");
    let land = permanent_named(&s, "Secluded Courtyard");
    s.set_player_mana_pool(0, "");
    s.allow_priority_floats();
    activate(&mut s, land, 0);
    choose_mode(&mut s, 4);
    let elf = move_to_hand(&mut s, "Llanowar Elves");
    assert!(castable(&mut s, elf));
    let pool = s.game().state.players[0].mana_pool.mana();
    let restriction = pool.classes()[0].0.restriction.as_ref().unwrap();
    assert_eq!(pool.classes()[0].1, [0, 0, 0, 0, 1, 0]);
    assert!(restriction.allows(&SpendingContext::cast(["Elf"], [CardType::Creature])));
    assert!(!restriction.allows(&SpendingContext::cast(
        ["Elf"],
        [CardType::Kindred, CardType::Instant]
    )));
    for zone in [ZoneType::Battlefield, ZoneType::Hand] {
        for creature in [false, true] {
            assert_eq!(
                restriction.allows(&SpendingContext::Activate {
                    zone,
                    source: SpendingObject::new(
                        ["Elf".into()],
                        false,
                        &if creature {
                            CardTypes::new([CardType::Creature])
                        } else {
                            CardTypes::new([CardType::Artifact])
                        },
                        0,
                    ),
                    equip: false,
                }),
                creature
            );
        }
    }
    crate::support::play::cast_card(&mut s, elf);
    assert!(s.game().state.players[0]
        .mana_pool
        .mana()
        .classes()
        .is_empty());
}

#[test]
fn entry_choice_courtyard_prices_the_creature_ability_in_its_zone() {
    use crate::support::{
        inspect::has_action,
        play::{activate_card, offers_ability},
    };
    let mut s = five_color_setup(&["Secluded Courtyard", "Giant Koi"]);
    play(&mut s, "Secluded Courtyard");
    choose_entry_value(&mut s, "Fish");
    let land = permanent_named(&s, "Secluded Courtyard");
    let koi = s.force_permanent_on_battlefield(0, "Giant Koi");
    let hand = move_to_hand(&mut s, "Giant Koi");
    s.game_mut().state.permanents[koi].as_mut().unwrap().tapped = true;
    s.set_player_mana_pool(0, "1");
    s.allow_priority_floats();
    activate(&mut s, land, 0);
    choose_mode(&mut s, 0);
    let mut kindred = s.clone();
    kindred.game_mut().state[hand].types =
        managym::state::card::CardTypes::new([CardType::Kindred]);
    kindred.game_mut().scenario_refresh_priority().unwrap();
    assert!(!has_action(
        &kindred,
        |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == hand)
    ));
    let mut cycling = s.clone();
    activate_card(&mut cycling, hand, 0);
    assert!(cycling.game().state.players[0]
        .mana_pool
        .mana()
        .classes()
        .is_empty());
    assert!(!offers_ability(&mut s, koi, 1));
    s.game_mut().state.permanents[koi].as_mut().unwrap().tapped = false;
    assert!(offers_ability(&mut s, koi, 1));
}

#[test]
fn a_land_with_no_entry_choice_makes_no_spendable_colored_mana() {
    let mut s = five_color_setup(&["Uncharted Haven", "Secluded Courtyard", "Llanowar Elves"]);
    // These appearances have no entry choice, as after the Zhao interaction above.
    let haven = s.force_permanent_on_battlefield(0, "Uncharted Haven");
    let courtyard = s.force_permanent_on_battlefield(0, "Secluded Courtyard");
    let elf = move_to_hand(&mut s, "Llanowar Elves");
    s.set_player_mana_pool(0, "");
    s.allow_priority_floats();
    activate(&mut s, haven, 0);
    choose_mode(&mut s, 0);
    assert_eq!(s.game().state.players[0].mana_pool.mana().total(), 0);
    activate(&mut s, courtyard, 0);
    choose_mode(&mut s, 4);
    assert_eq!(s.game().state.players[0].mana_pool.mana().total(), 1);
    assert!(!castable(&mut s, elf));
    let restriction = s.game().state.players[0].mana_pool.mana().classes()[0]
        .0
        .restriction
        .as_ref()
        .unwrap();
    assert!(!restriction.allows(&SpendingContext::Activate {
        zone: ZoneType::Battlefield,
        source: SpendingObject::new(
            ["Elf".into()],
            false,
            &CardTypes::new([CardType::Creature]),
            0
        ),
        equip: false,
    }));
}

#[test]
fn virus_beetle_gives_the_opponent_a_private_mandatory_discard() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{offered_cards, zone_of},
        play::{cast, fork_selecting, pass_until, pay_rest, settle},
    };
    use managym::{
        agent::{action::ActionSpaceKind, observation::Observation},
        state::game_object::PlayerId,
    };

    let mut s = five_color_setup(&["Virus Beetle", "Gray Ogre", "Sol Ring"]);
    let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    let ring = force_new_card_in_hand(&mut s, 1, "Sol Ring");
    let own_card = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    cast(&mut s, "Virus Beetle");
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::Discard);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    let choices = offered_cards(&s);
    assert_eq!(choices.len(), 2);
    assert!(choices.contains(&ogre) && choices.contains(&ring));
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::Decline { .. })));
    assert!(Observation::for_player(s.game(), PlayerId(0))
        .action_space
        .actions
        .is_empty());
    assert_eq!(
        Observation::for_player(s.game(), PlayerId(1))
            .action_space
            .actions
            .len(),
        2
    );
    for (discard, keep) in [(ogre, ring), (ring, ogre)] {
        let mut branch = fork_selecting(&s, discard);
        settle(&mut branch);
        assert_eq!(zone_of(&branch, discard), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&branch, keep), Some(ZoneType::Hand));
        assert_eq!(zone_of(&branch, own_card), Some(ZoneType::Hand));
    }
}

/// Isshin doubles an attack trigger of another permanent its controller has.
#[test]
fn isshin_makes_an_attack_trigger_trigger_an_additional_time() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        play::{attack_with, pass_until},
    };
    use managym::agent::action::ActionSpaceKind;

    let mut s =
        five_color_unfunded_setup(&["Isshin, Two Heavens as One", "Ancestor Dragon", "Bear Cub"]);
    s.force_permanent_on_battlefield(0, "Isshin, Two Heavens as One");
    s.force_permanent_on_battlefield(0, "Ancestor Dragon");
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    clear_summoning_sickness(&mut s, cub);
    let before = s.life(0);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, cub);
    crate::support::play::settle(&mut s);
    assert_eq!(s.life(0), before + 2);
}

#[test]
fn colossal_skyturtle_channel_needs_a_target_and_discards_before_resolving() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{has_action, now, zone_of},
        play::{activate_card, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Colossal Skyturtle", "Gray Ogre"]);
    let turtle = move_to_hand(&mut s, "Colossal Skyturtle");
    s.set_player_mana_pool(0, "1U");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!has_action(
        &s,
        |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == turtle)
    ));
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, ogre);
    activate_card(&mut s, turtle, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    assert_eq!(zone_of(&s, now(&s, turtle)), Some(ZoneType::Graveyard));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
}

#[test]
fn mirrorshell_crab_channels_to_counter_a_spell_unless_its_controller_pays() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{now, zone_of},
        play::{activate_card, cast_card, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Mirrorshell Crab", "Gray Ogre"]);
    let crab = move_to_hand(&mut s, "Mirrorshell Crab");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    s.set_player_mana_pool(0, "2R");
    cast_card(&mut s, ogre);
    s.set_player_mana_pool(0, "2U");
    activate_card(&mut s, crab, 0);
    assert!(s.choose_target(Target::StackSpell(now(&s, ogre))));
    assert_eq!(zone_of(&s, now(&s, crab)), Some(ZoneType::Graveyard));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Graveyard));
}

#[test]
fn mirrorshell_crab_can_counter_an_ability_and_needs_a_legal_target() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{has_action, tapped},
        play::{activate_card, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Mirrorshell Crab", "Grim Monolith"]);
    let crab = move_to_hand(&mut s, "Mirrorshell Crab");
    let monolith = s.force_permanent_on_battlefield(0, "Grim Monolith");
    s.allow_priority_floats();
    crate::support::play::tap_for_mana(&mut s, monolith);
    s.set_player_mana_pool(0, "6U");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!has_action(
        &s,
        |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == crab)
    ));
    s.set_player_mana_pool(0, "4");
    activate(&mut s, monolith, 1);
    s.set_player_mana_pool(0, "2U");
    activate_card(&mut s, crab, 0);
    let target = crate::support::inspect::offered_targets(&s)
        .into_iter()
        .find(|target| matches!(target, Target::StackAbility(_)))
        .expect("the untap ability is a legal target");
    assert!(s.choose_target(target));
    settle(&mut s);
    assert!(tapped(&s, monolith));
}

#[test]
fn mirrorshell_crabs_ward_independently_when_targeted_together() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{now, zone_of},
        play::{cast_card, resolve_top, settle},
    };
    use managym::{agent::action::ActionType, state::game_object::Target};
    let mut s = five_color_unfunded_setup(&["Mirrorshell Crab", "Arc Trail"]);
    let first = s.force_permanent_on_battlefield(1, "Mirrorshell Crab");
    let second = s.force_permanent_on_battlefield(1, "Mirrorshell Crab");
    let trail = move_to_hand(&mut s, "Arc Trail");
    s.set_player_mana_pool(0, "1R");
    cast_card(&mut s, trail);
    assert!(s.choose_target(Target::Permanent(first)));
    assert!(s.choose_target(Target::Permanent(second)));
    if s.take_action_by_type(ActionType::ChooseTrigger) {
        assert_eq!(s.game().state.stack_objects.len(), 3);
    }
    s.set_player_mana_pool(0, "3");
    resolve_top(&mut s);
    assert!(s.take_action_by_type(ActionType::PayCost));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, trail)), Some(ZoneType::Graveyard));
    for crab in [first, second] {
        assert_eq!(crate::support::inspect::observed(&s, crab).damage, 0);
    }
}

#[test]
fn atsushi_dies_into_three_treasures_or_a_two_card_play_window() {
    use crate::support::{
        game::five_color_setup,
        inspect::zone_of,
        play::{cast, pass_until, pay_rest, settle},
    };
    use managym::state::game_object::Target;

    for (mode, treasures) in [(1, 3usize), (0, 0)] {
        let mut s = five_color_setup(&["Atsushi, the Blazing Sky", "Bake into a Pie"]);
        let atsushi = s.force_permanent_on_battlefield(0, "Atsushi, the Blazing Sky");
        let card = card_of(&s, atsushi);
        let exiled_before = s.zone_size(0, ZoneType::Exile);
        cast(&mut s, "Bake into a Pie");
        assert!(s.choose_target(Target::Permanent(atsushi)));
        pay_rest(&mut s);
        pass_until(&mut s, managym::agent::action::ActionSpaceKind::Modal);
        choose_mode(&mut s, mode);
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        assert_eq!(
            s.battlefield_permanents_named(0, "Treasure Token").len(),
            treasures
        );
        if mode == 0 {
            assert_eq!(s.zone_size(0, ZoneType::Exile), exiled_before + 2);
        }
    }
}

const EMPEROR: &str = "The Wandering Emperor";
const JACE: &str = "The Theorist, Jace Beleren";

// Ruling 2022-02-18: she may be activated at instant speed only the turn
// she entered, and each planeswalker still activates once per turn
// (CR 606.3). The grant is hers alone ("her loyalty abilities").
#[test]
fn wandering_emperor_instant_speed_loyalty_on_entry_turn_once_per_turn() {
    let mut s = five_color_setup(&[EMPEROR, JACE]);
    s.advance_to_active_step(1, StepKind::Main);
    s.pass_priority();
    let emperor = enter_battlefield(&mut s, EMPEROR);
    let jace = enter_battlefield(&mut s, JACE);
    // The -2 needs a tapped creature to target.
    for index in 0..2 {
        assert!(offers_ability(&mut s, emperor, index), "ability {index}");
    }
    assert!(!offers_ability(&mut s, jace, 1));
    activate(&mut s, emperor, 1);
    assert_eq!(counters_of(&s, emperor, CounterKind::Loyalty), 2);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Samurai Token").len(), 1);
    for index in 0..3 {
        assert!(!offers_ability(&mut s, emperor, index));
    }
}

// CR 606.3 plus the printed condition: after the entry turn she is
// sorcery-speed again.
#[test]
fn wandering_emperor_sorcery_speed_on_later_turns() {
    let mut s = five_color_setup(&[EMPEROR]);
    s.advance_to_active_step(1, StepKind::Main);
    s.pass_priority();
    let emperor = enter_battlefield(&mut s, EMPEROR);
    assert!(offers_ability(&mut s, emperor, 0));
    s.advance_to_active_step(0, StepKind::Main);
    assert!(offers_ability(&mut s, emperor, 0));
    s.advance_to_active_step(1, StepKind::Main);
    s.pass_priority();
    for index in 0..3 {
        assert!(!offers_ability(&mut s, emperor, index));
    }
}

// She exiles only a tapped creature; you gain 2 life and its controller
// gains none.
#[test]
fn wandering_emperor_minus_two_exiles_a_tapped_creature_and_gains_two_life() {
    let mut s = five_color_setup(&[EMPEROR, "Gray Ogre"]);
    let ogre = put_onto_battlefield(&mut s, 1, "Gray Ogre");
    let emperor = enter_battlefield(&mut s, EMPEROR);
    assert!(!offers_ability(&mut s, emperor, 2), "no tapped creature");
    s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
    let (mine, theirs) = (s.life(0), s.life(1));
    activate(&mut s, emperor, 2);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_none());
    assert_eq!((s.life(0), s.life(1)), (mine + 2, theirs));
}

// "Up to one target creature": the +1 resolves with no target, and with
// one it gets a +1/+1 counter and first strike until end of turn.
#[test]
fn wandering_emperor_plus_one_allows_zero_targets_or_buffs_one() {
    let mut s = five_color_setup(&[EMPEROR, "Gray Ogre"]);
    let ogre = put_onto_battlefield(&mut s, 1, "Gray Ogre");
    let emperor = enter_battlefield(&mut s, EMPEROR);
    activate(&mut s, emperor, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
    assert!(s
        .game()
        .characteristics(ogre)
        .keywords
        .has(managym::state::card::Keyword::FirstStrike));
    assert_eq!(counters_of(&s, emperor, CounterKind::Loyalty), 4);

    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    activate(&mut s, emperor, 0);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(counters_of(&s, emperor, CounterKind::Loyalty), 5);
    assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
}

#[test]
fn kyodai_grants_indestructible_only_while_you_control_it() {
    use crate::support::play::enter_until_target;
    use managym::state::{card::Keyword, game_object::Target};
    let mut s = five_color_setup(&["Kyodai, Soul of Kamigawa", "Gray Ogre", "Unsummon"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    enter_until_target(&mut s, "Kyodai, Soul of Kamigawa");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(s
        .game()
        .characteristics(ogre)
        .keywords
        .has(Keyword::Indestructible));
    let kyodai = permanent_named(&s, "Kyodai, Soul of Kamigawa");
    crate::support::play::cast(&mut s, "Unsummon");
    assert!(s.choose_target(Target::Permanent(kyodai)));
    settle(&mut s);
    assert!(!s
        .game()
        .characteristics(ogre)
        .keywords
        .has(Keyword::Indestructible));
}

const LION_SASH: &str = "Lion Sash";

fn sash_scenario() -> (Scenario, managym::state::game_object::PermanentId) {
    use crate::support::game::{five_color_setup_counts, put_onto_battlefield};
    let mut s = five_color_setup_counts(&[
        (LION_SASH, 2),
        ("Gray Ogre", 2),
        ("Bear Cub", 2),
        ("Unsummon", 2),
        ("Rancor", 2),
    ]);
    let sash = put_onto_battlefield(&mut s, 0, LION_SASH);
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    (s, sash)
}

/// CR 702.151a-b, Lion Sash rulings 2022-02-18: reconfigure attaches Lion
/// Sash to another creature, it stops being a creature (and a Cat) while
/// attached, and unattaching makes it a creature again. Phase
/// `reconfigure_equipment_loses_creature_type_while_attached`, Forge
/// `lion_sash.txt`.
#[test]
fn cr_702_151_lion_sash_is_not_a_creature_while_attached() {
    use crate::support::{
        game::{put_onto_battlefield, set_counters},
        play::{activate, offers_ability, settle},
    };

    let (mut s, sash) = sash_scenario();
    let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
    set_counters(&mut s, sash, CounterKind::PlusOnePlusOne, 2);
    assert!(s.game().characteristics(sash).types.is_creature());
    assert_eq!(s.game().characteristics(sash).power, 3);
    assert!(!offers_ability(&mut s, sash, 2), "nothing to unattach");

    activate(&mut s, sash, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    let attached = s.game().characteristics(sash);
    assert!(!attached.types.is_creature());
    assert!(!attached.subtypes.iter().any(|t| &**t == "Cat"));
    assert_eq!(s.game().characteristics(ogre).power, 2 + 2);

    assert!(offers_ability(&mut s, sash, 2));
    activate(&mut s, sash, 2);
    settle(&mut s);
    assert!(s.game().characteristics(sash).types.is_creature());
    assert_eq!(s.game().characteristics(sash).power, 3);
    assert_eq!(s.game().characteristics(ogre).power, 2);
}

/// CR 702.151a: reconfigure is not an equip ability, so activating it does
/// not count as an equip activation (Phase `reconfigure_is_not_equip`).
#[test]
fn cr_702_151_reconfigure_does_not_count_as_equip_activation() {
    use crate::support::{
        game::put_onto_battlefield,
        play::{activate, settle},
    };

    let (mut s, sash) = sash_scenario();
    let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
    activate(&mut s, sash, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(!s.game().characteristics(sash).types.is_creature());
    assert_eq!(s.game().state.turn.history[0].equip_abilities_activated, 0);
}

/// Lion Sash ruling 2022-02-18: an Aura that can enchant only creatures falls
/// off once reconfigure makes Lion Sash a non-creature (CR 704.5m).
#[test]
fn cr_702_151_creature_aura_falls_off_sash_that_reconfigures() {
    use crate::support::{
        game::put_onto_battlefield,
        play::{activate, cast, settle},
    };

    let (mut s, sash) = sash_scenario();
    let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
    cast(&mut s, "Rancor");
    assert!(s.choose_target(Target::Permanent(sash)));
    settle(&mut s);
    assert_eq!(
        s.game().characteristics(sash).power,
        1 + 2,
        "Rancor gives +2/+0"
    );
    activate(&mut s, sash, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(!s.game().characteristics(sash).types.is_creature());
    assert_eq!(
        s.game().characteristics(sash).power,
        1,
        "Rancor no longer applies"
    );
    assert_eq!(s.game().characteristics(ogre).power, 2);
}

/// Lion Sash ruling 2022-02-18: a later Layer-4 effect that makes the attached
/// Lion Sash a creature again unattaches it as a state-based action
/// (CR 704.5n); the WhileAttached effect then ends.
#[test]
fn cr_702_151_later_animation_unattaches_attached_sash() {
    use crate::support::{
        game::{five_color_setup_counts, put_onto_battlefield},
        play::{activate, cast, settle},
    };

    let mut s =
        five_color_setup_counts(&[(LION_SASH, 2), ("Gray Ogre", 2), ("Ensoul Artifact", 2)]);
    let sash = put_onto_battlefield(&mut s, 0, LION_SASH);
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
    activate(&mut s, sash, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(!s.game().characteristics(sash).types.is_creature());
    assert!(s.game().state.permanents[sash]
        .as_ref()
        .unwrap()
        .attached_to
        .is_some());

    cast(&mut s, "Ensoul Artifact");
    assert!(s.choose_target(Target::Permanent(sash)));
    settle(&mut s);
    assert!(s.game().characteristics(sash).types.is_creature());
    assert!(
        s.game().state.permanents[sash]
            .as_ref()
            .unwrap()
            .attached_to
            .is_none(),
        "CR 704.5n"
    );
}

/// Lion Sash ruling 2022-02-18: an effect other than reconfigure can attach
/// it, and it stops being a creature just the same.
#[test]
fn cr_702_151_another_effect_attaches_lion_sash_and_it_stops_being_a_creature() {
    use crate::support::{
        game::{move_to_hand, put_onto_battlefield},
        inspect::permanent,
        play::{cast_card, settle},
    };
    use managym::state::{
        ability::{Effect, ObjectSelector},
        predicate::CardPredicate,
    };
    let (mut s, sash) = sash_scenario();
    let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
    let spell = move_to_hand(&mut s, "Unsummon");
    s.game_mut().state[spell].spell_effects = vec![Effect::Attach {
        attachment: ObjectSelector::each_you_control(
            CardPredicate::default().with(|fields| fields.named = Some(LION_SASH.into())),
        ),
        what: ObjectSelector::each_you_control(
            CardPredicate::default().with(|fields| fields.named = Some("Gray Ogre".into())),
        ),
        optional: false,
        to_player: None,
    }]
    .into();
    s.set_player_mana_pool(0, "U");
    cast_card(&mut s, spell);
    settle(&mut s);
    assert_eq!(permanent(&s, sash).attached_to.is_some(), true);
    assert!(!s.game().characteristics(sash).types.is_creature());
    let _ = ogre;
}

/// Lion Sash ruling 2022-02-18: the not-a-creature effect lasts while attached
/// even if the Equipment loses its abilities.
#[test]
fn cr_702_151_attached_sash_stays_a_non_creature_after_losing_abilities() {
    use crate::support::{
        game::{put_onto_battlefield, until_end_of_turn},
        play::{activate, settle},
    };
    use managym::state::effect::Modification;
    let (mut s, sash) = sash_scenario();
    let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
    activate(&mut s, sash, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    until_end_of_turn(&mut s, sash, Modification::LoseAllAbilities);
    assert!(!s.game().characteristics(sash).types.is_creature());
}

/// Lion Sash rulings 2022-02-18: the Equipment does not tap with the creature
/// it is attached to; a tapped Equipment can still reconfigure, and becoming
/// attached does not untap it.
#[test]
fn cr_702_151_attachment_does_not_share_tapped_status() {
    use crate::support::{
        game::{clear_summoning_sickness, put_onto_battlefield},
        inspect::tapped,
        play::{activate, attack_with, settle},
    };
    let (mut s, sash) = sash_scenario();
    let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.game_mut().state.permanents[sash].as_mut().unwrap().tapped = true;
    activate(&mut s, sash, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(!s.game().characteristics(sash).types.is_creature());
    assert!(tapped(&s, sash), "attaching does not untap it");
    s.game_mut().state.permanents[sash].as_mut().unwrap().tapped = false;
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    assert!(tapped(&s, ogre));
    assert!(!tapped(&s, sash), "the Equipment stays untapped");
}

/// Lion Sash ruling 2022-02-18: reconfigure is two abilities, each at sorcery
/// speed: attach to another creature you control, and unattach only while
/// attached.
#[test]
fn cr_702_151_reconfigure_abilities_are_sorcery_speed_and_need_an_attachment_to_unattach() {
    use crate::support::{
        game::put_onto_battlefield,
        play::{activate, offers_ability, settle},
    };
    let (mut s, sash) = sash_scenario();
    let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
    assert!(offers_ability(&mut s, sash, 1));
    assert!(!offers_ability(&mut s, sash, 2), "nothing to unattach");
    activate(&mut s, sash, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(offers_ability(&mut s, sash, 2));
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    assert!(!offers_ability(&mut s, sash, 2), "not during combat");
    assert!(!offers_ability(&mut s, sash, 1), "not during combat");
}

/// Lion Sash can never be attached to itself (ruling 2022-02-18): it is not a
/// legal reconfigure target.
#[test]
fn cr_702_151_lion_sash_cannot_reconfigure_onto_itself() {
    use crate::support::play::offers_ability;

    let (mut s, sash) = sash_scenario();
    assert!(
        !offers_ability(&mut s, sash, 1),
        "no other creature to attach to"
    );
}

/// The exile ability counts only permanent cards (Oracle text).
#[test]
fn lion_sash_grows_only_from_exiled_permanent_cards() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::counters_of,
        play::{activate, settle},
    };

    let (mut s, sash) = sash_scenario();
    let spell = plant_in_graveyard(&mut s, 1, "Unsummon");
    let creature = plant_in_graveyard(&mut s, 1, "Bear Cub");
    for (card, counters) in [(spell, 0), (creature, 1)] {
        activate(&mut s, sash, 0);
        assert!(s.choose_target(Target::GraveyardCard(card)));
        settle(&mut s);
        assert_eq!(counters_of(&s, sash, CounterKind::PlusOnePlusOne), counters);
    }
}

mod fable_of_the_mirror_breaker {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, set_counters},
        inspect::{counters_of, hand, permanent_named},
        play::{activate, attack_with, cast, resolve_top, select_card, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::Target, permanent::CounterKind},
    };

    const FABLE: &str = "Fable of the Mirror-Breaker";
    const REFLECTION: &str = "Reflection of Kiki-Jiki";
    #[test]
    fn transferred_defector_token_survives_the_delayed_sacrifice() {
        for source in [REFLECTION, "Kiki-Jiki, Mirror Breaker"] {
            let mut s = fable_with(&["Humble Defector", "Kiki-Jiki, Mirror Breaker"], 2);
            let maker = if source == REFLECTION {
                permanent_named(&s, REFLECTION)
            } else {
                s.force_permanent_on_battlefield(0, source)
            };
            clear_summoning_sickness(&mut s, maker);
            let original = s.force_permanent_on_battlefield(0, "Humble Defector");
            s.set_player_mana_pool(0, "1");
            activate(&mut s, maker, 0);
            assert!(s.choose_target(Target::Permanent(original)));
            settle(&mut s);
            let token = s
                .battlefield_permanents_named(0, "Humble Defector")
                .into_iter()
                .find(|&id| id != original)
                .unwrap();
            activate(&mut s, token, 0);
            settle(&mut s);
            s.advance_to_active_step(0, StepKind::End);
            settle(&mut s);
            assert_eq!(
                s.battlefield_permanents_named(1, "Humble Defector"),
                [token]
            );
            assert_eq!(
                s.battlefield_permanents_named(0, "Humble Defector"),
                [original]
            );
        }
    }

    fn fable_after_chapter(lore: i32) -> crate::support::game::Scenario {
        fable_with(&[], lore)
    }

    fn fable_with(extra: &[&str], lore: i32) -> crate::support::game::Scenario {
        let mut names = vec![FABLE, "Gray Ogre", "Forest", "Mountain"];
        names.extend_from_slice(extra);
        let mut s = five_color_setup(&names);
        s.force_permanent_on_battlefield(0, FABLE);
        let saga = permanent_named(&s, FABLE);
        set_counters(&mut s, saga, CounterKind::Lore, lore);
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Main);
        settle(&mut s);
        s
    }

    /// Chapter I makes the 2/2 Goblin Shaman whose attack makes a Treasure.
    #[test]
    fn chapter_one_makes_a_goblin_shaman_that_makes_treasure_when_it_attacks() {
        let mut s = five_color_setup(&[FABLE]);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        cast(&mut s, FABLE);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(
            counters_of(&s, permanent_named(&s, FABLE), CounterKind::Lore),
            1
        );
        let shaman = permanent_named(&s, "Goblin Shaman Token");
        assert_eq!(s.game().characteristics(shaman).pt(), (2, 2));
        clear_summoning_sickness(&mut s, shaman);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, shaman);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    }

    /// Chapter II discards up to two cards and draws that many.
    #[test]
    fn chapter_two_discards_up_to_two_and_draws_that_many() {
        let mut s = five_color_setup(&[FABLE, "Gray Ogre", "Forest", "Mountain"]);
        s.force_permanent_on_battlefield(0, FABLE);
        let saga = permanent_named(&s, FABLE);
        set_counters(&mut s, saga, CounterKind::Lore, 1);
        crate::support::game::force_new_card_in_hand(&mut s, 0, "Forest");
        crate::support::game::force_new_card_in_hand(&mut s, 0, "Mountain");
        let before = hand(&s, 0).len();
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Main);
        resolve_top(&mut s);
        let discarded = hand(&s, 0)[0];
        select_card(&mut s, discarded);
        s.take_action_by_type(managym::agent::action::ActionType::DeclineChoice);
        settle(&mut s);
        assert!(!hand(&s, 0).contains(&discarded));
        assert!(
            hand(&s, 0).len() >= before,
            "one discarded, one drawn (plus the turn's draw)"
        );
    }

    /// Chapter III exiles the Saga and returns it as Reflection of Kiki-Jiki.
    #[test]
    fn chapter_three_returns_the_saga_transformed() {
        let s = fable_after_chapter(2);
        assert!(s.battlefield_permanents_named(0, FABLE).is_empty());
        let reflection = permanent_named(&s, REFLECTION);
        assert_eq!(s.game().characteristics(reflection).pt(), (2, 2));
    }

    /// The back face is a Creature Enchantment (Scryfall: "Enchantment Creature").
    #[test]
    fn reflection_is_a_creature_and_an_enchantment() {
        let s = fable_after_chapter(2);
        let reflection = permanent_named(&s, REFLECTION);
        let types = s.game().characteristics(reflection).types;
        assert!(types.is_creature());
        assert!(types
            .types
            .contains(&managym::state::card::CardType::Enchantment));
    }

    /// Chapter III returns the Saga "under your control": a stolen Fable
    /// comes back under its controller, not its owner.
    #[test]
    fn chapter_three_returns_the_reflection_under_the_sagas_controller() {
        let mut s = five_color_setup(&[FABLE]);
        s.force_permanent_on_battlefield(0, FABLE);
        let saga = permanent_named(&s, FABLE);
        set_counters(&mut s, saga, CounterKind::Lore, 2);
        s.game_mut().state.permanents[saga]
            .as_mut()
            .unwrap()
            .controller = managym::state::game_object::PlayerId(1);
        s.advance_to_active_step(0, StepKind::Upkeep);
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(1, StepKind::Main);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, REFLECTION).is_empty());
        assert_eq!(s.battlefield_permanents_named(1, REFLECTION).len(), 1);
    }

    /// {1},{T}: a hasty copy of another nonlegendary creature, sacrificed at
    /// the next end step; the Reflection itself is not a legal target.
    #[test]
    fn reflection_copies_another_nonlegendary_creature_with_haste_and_sacrifices_it() {
        let mut s = fable_after_chapter(2);
        let reflection = permanent_named(&s, REFLECTION);
        clear_summoning_sickness(&mut s, reflection);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "1");
        activate(&mut s, reflection, 0);
        assert!(!s.choose_target(Target::Permanent(reflection)));
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 2);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    fn copy_with_reflection(
        s: &mut crate::support::game::Scenario,
        target: managym::state::game_object::PermanentId,
    ) {
        let reflection = permanent_named(s, REFLECTION);
        clear_summoning_sickness(s, reflection);
        s.set_player_mana_pool(0, "1");
        activate(s, reflection, 0);
        assert!(s.choose_target(Target::Permanent(target)));
        settle(s);
    }

    /// Rulings 2022-02-18: the token copies only printed values (CR 707.2) -
    /// not counters or damage - and has haste.
    #[test]
    fn reflection_copies_printed_values_not_counters() {
        use managym::state::card::Keyword;
        let mut s = fable_after_chapter(2);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 2);
        copy_with_reflection(&mut s, ogre);
        let copies = s.battlefield_permanents_named(0, "Gray Ogre");
        let token = *copies.iter().find(|p| **p != ogre).expect("token copy");
        assert_eq!(s.game().characteristics(token).pt(), (2, 2));
        assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));
        assert!(crate::support::inspect::keywords(&s, token).has(Keyword::Haste));
    }

    /// Rulings 2022-02-18: copying a creature that is itself a copy uses the
    /// copiable values, i.e. what it is copying.
    #[test]
    fn reflection_copying_a_clone_copies_what_the_clone_copies() {
        let mut s = fable_with(&["Clone"], 2);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "UUUU");
        let clone_card = crate::support::play::cast_clone_as(&mut s, ogre);
        let clone = crate::support::inspect::permanent_of(&s, clone_card).expect("Clone entered");
        copy_with_reflection(&mut s, clone);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 3);
        assert!(s.battlefield_permanents_named(0, "Clone").is_empty());
    }

    /// Rulings 2022-02-18: a creature that copies the token gets the copied
    /// creature's values plus haste (an \"except\" clause is copiable, CR 707.9b)
    /// and is not sacrificed.
    #[test]
    fn a_clone_of_the_token_has_haste_but_is_not_sacrificed() {
        use managym::state::card::Keyword;
        let mut s = fable_with(&["Clone"], 2);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        copy_with_reflection(&mut s, ogre);
        let token = *s
            .battlefield_permanents_named(0, "Gray Ogre")
            .iter()
            .find(|p| **p != ogre)
            .expect("token copy");
        s.set_player_mana_pool(0, "UUUU");
        let clone_card = crate::support::play::cast_clone_as(&mut s, token);
        let clone = crate::support::inspect::permanent_of(&s, clone_card).expect("Clone entered");
        assert!(crate::support::inspect::keywords(&s, clone).has(Keyword::Haste));
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        let left = s.battlefield_permanents_named(0, "Gray Ogre");
        assert_eq!(left.len(), 2, "only the token is sacrificed");
        assert!(left.contains(&clone));
    }

    /// Rulings 2022-02-18: the token's enters-the-battlefield abilities
    /// trigger.
    #[test]
    fn the_token_copy_triggers_enters_abilities() {
        let mut s = fable_with(&["Wall of Omens"], 2);
        let wall = s.force_permanent_on_battlefield(0, "Wall of Omens");
        let before = hand(&s, 0).len();
        copy_with_reflection(&mut s, wall);
        assert_eq!(s.battlefield_permanents_named(0, "Wall of Omens").len(), 2);
        assert_eq!(hand(&s, 0).len(), before + 1, "the token's draw trigger");
    }

    /// Rulings 2022-02-18: X in the copied creature's mana cost is 0
    /// (CR 707.2), so a copied Walking Ballista enters with no counters.
    #[test]
    fn the_token_copy_of_walking_ballista_has_x_zero() {
        let mut s = fable_with(&["Walking Ballista"], 2);
        let ballista = s.force_permanent_on_battlefield(0, "Walking Ballista");
        set_counters(&mut s, ballista, CounterKind::PlusOnePlusOne, 2);
        copy_with_reflection(&mut s, ballista);
        assert_eq!(
            s.battlefield_permanents_named(0, "Walking Ballista").len(),
            1
        );
    }

    /// Rulings 2022-02-18: copying a token that copies nothing uses the
    /// characteristics its creating effect gave it (CR 707.2).
    #[test]
    fn reflection_copies_a_token_as_its_creating_effect_defined_it() {
        let mut s = fable_with(&[FABLE], 2);
        s.force_permanent_on_battlefield(0, FABLE);
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Main);
        settle(&mut s);
        let shaman = permanent_named(&s, "Goblin Shaman Token");
        copy_with_reflection(&mut s, shaman);
        assert_eq!(
            s.battlefield_permanents_named(0, "Goblin Shaman Token")
                .len(),
            2
        );
    }

    /// Rulings 2022-02-18: with Doubling Season each token is sacrificed.
    #[test]
    fn every_doubled_token_is_sacrificed() {
        let mut s =
            five_color_setup(&[FABLE, "Gray Ogre", "Doubling Season", "Forest", "Mountain"]);
        s.force_permanent_on_battlefield(0, "Doubling Season");
        s.force_permanent_on_battlefield(0, FABLE);
        let saga = permanent_named(&s, FABLE);
        set_counters(&mut s, saga, CounterKind::Lore, 1);
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Main);
        settle(&mut s);
        crate::support::play::resolve_top(&mut s);
        s.take_action_by_type(managym::agent::action::ActionType::DeclineChoice);
        settle(&mut s);
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Main);
        settle(&mut s);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        copy_with_reflection(&mut s, ogre);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 3);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    /// Rulings 2022-02-18 (CR 712.8a, 712.11): off the battlefield only the
    /// front face counts; on it the back face is red by color indicator and
    /// is no longer a Saga.
    #[test]
    fn each_face_has_its_own_characteristics() {
        use managym::state::mana::Color;
        let mut s = five_color_setup(&[FABLE]);
        let card = crate::support::game::plant_in_graveyard(&mut s, 0, FABLE);
        let object = crate::support::inspect::now(&s, card);
        assert_eq!(s.game().state[object].name, FABLE);
        assert_eq!(s.game().state[object].mana_value_with_x(0), 3);
        let mut s = fable_after_chapter(2);
        let reflection = permanent_named(&s, REFLECTION);
        let object = crate::support::inspect::card_of(&s, reflection);
        assert!(s.game().state[object].colors().contains(&Color::Red));
        assert_eq!(s.game().state[object].mana_value_with_x(0), 3);
        s.set_player_mana_pool(0, "");
    }
}

/// Touch the Spirit Realm exiles an artifact or creature until it leaves;
/// the exiled card comes back when the enchantment does.
#[test]
fn touch_the_spirit_realm_exiles_until_it_leaves() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand, move_card};
    use crate::support::inspect::{card_of, zone_of};
    use crate::support::play::{cast_card, pay_rest, settle};
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Touch the Spirit Realm", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let touch = force_new_card_in_hand(&mut s, 0, "Touch the Spirit Realm");
    cast_card(&mut s, touch);
    pay_rest(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
    let [touch_perm] = s.battlefield_permanents_named(0, "Touch the Spirit Realm")[..] else {
        panic!("Touch did not resolve");
    };
    let touch_card = card_of(&s, touch_perm);
    move_card(&mut s, touch_card, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
}

/// Channel exiles the target and returns it at the next end step.
#[test]
fn touch_the_spirit_realm_channel_returns_the_target_at_end_of_turn() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand};
    use crate::support::inspect::{card_of, zone_of};
    use crate::support::play::{activate_card, settle};
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Touch the Spirit Realm", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let touch = force_new_card_in_hand(&mut s, 0, "Touch the Spirit Realm");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, touch, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, touch), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
    s.advance_to_active_step(0, managym::flow::turn::StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
}

/// Rulings 2022-02-18: an exiled permanent's Auras go to the graveyard, its
/// Equipment stays unattached, its counters vanish, and the card returns as a
/// new object when Touch the Spirit Realm leaves.
#[test]
fn touch_the_spirit_realm_exile_unattaches_and_returns_a_new_object() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand, move_card, set_counters};
    use crate::support::inspect::{card_of, counters_of, zone_of};
    use crate::support::play::{cast_card, pay_rest, settle};
    use managym::state::permanent::CounterKind;
    use managym::state::{
        game_object::{AttachmentTarget, Target},
        zone::ZoneType,
    };

    let mut s = five_color_setup(&[
        "Touch the Spirit Realm",
        "Gray Ogre",
        "Pacifism",
        "Trusty Boomerang",
    ]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 2);
    let attachments = ["Pacifism", "Trusty Boomerang"].map(|name| {
        let id = s.force_permanent_on_battlefield(1, name);
        s.game_mut().state.permanents[id]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(ogre_card));
        card_of(&s, id)
    });
    let touch = force_new_card_in_hand(&mut s, 0, "Touch the Spirit Realm");
    cast_card(&mut s, touch);
    pay_rest(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, attachments[0]), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, attachments[1]), Some(ZoneType::Battlefield));
    let [touch_perm] = s.battlefield_permanents_named(0, "Touch the Spirit Realm")[..] else {
        panic!("Touch did not resolve");
    };
    let touch_card = card_of(&s, touch_perm);
    move_card(&mut s, touch_card, ZoneType::Graveyard);
    settle(&mut s);
    let back = crate::support::inspect::permanent_of(&s, ogre_card).expect("returned");
    assert_eq!(counters_of(&s, back, CounterKind::PlusOnePlusOne), 0);
}

/// Ruling 2022-02-18: if Touch leaves before its enters trigger resolves, the
/// target is not exiled.
#[test]
fn touch_the_spirit_realm_leaving_first_exiles_nothing() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand, move_card};
    use crate::support::inspect::{card_of, zone_of};
    use crate::support::play::{cast_card, pay_rest, settle};
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Touch the Spirit Realm", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let touch = force_new_card_in_hand(&mut s, 0, "Touch the Spirit Realm");
    cast_card(&mut s, touch);
    pay_rest(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert!(s.choose_target(Target::Permanent(ogre)));
    let [touch_perm] = s.battlefield_permanents_named(0, "Touch the Spirit Realm")[..] else {
        panic!("Touch did not enter");
    };
    let touch_card = card_of(&s, touch_perm);
    move_card(&mut s, touch_card, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
}

/// Rulings 2022-02-18: channel needs a target to be activated, an exiled token
/// ceases to exist, and a double-faced card returns front face up.
#[test]
fn touch_the_spirit_realm_channel_targets_tokens_and_double_faced_cards() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand, pin_top};
    use crate::support::inspect::{can_activate_card, card_of};
    use crate::support::play::{activate_card, enter_and_settle, pass_until, select_card, settle};
    use managym::agent::action::ActionSpaceKind;
    use managym::flow::turn::StepKind;
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Touch the Spirit Realm", "Prosperous Innkeeper"]);
    let touch = force_new_card_in_hand(&mut s, 0, "Touch the Spirit Realm");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate_card(&s, touch), "channel needs a target");
    enter_and_settle(&mut s, "Prosperous Innkeeper");
    let [treasure] = s.battlefield_permanents_named(0, "Treasure Token")[..] else {
        panic!("no Treasure");
    };
    s.set_player_mana_pool(0, "1W");
    activate_card(&mut s, touch, 0);
    assert!(s.choose_target(Target::Permanent(treasure)));
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());

    let mut s = five_color_setup(&[
        "Touch the Spirit Realm",
        "Delver of Secrets",
        "Giant Growth",
    ]);
    let delver = s.force_permanent_on_battlefield(0, "Delver of Secrets");
    let delver_card = card_of(&s, delver);
    let tops = pin_top(&mut s, &["Giant Growth"]);
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Upkeep);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, tops[0]);
    settle(&mut s);
    assert_eq!(
        s.game().characteristics(delver).name,
        "Insectile Aberration"
    );
    let touch = force_new_card_in_hand(&mut s, 0, "Touch the Spirit Realm");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.set_player_mana_pool(0, "1W");
    activate_card(&mut s, touch, 0);
    assert!(s.choose_target(Target::Permanent(delver)));
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    let back = crate::support::inspect::permanent_of(&s, delver_card).expect("returned");
    assert_eq!(s.game().characteristics(back).name, "Delver of Secrets");
}

/// Boseiju's Channel discards the land as a cost and needs a legal target (an
/// artifact, enchantment or nonbasic land an opponent controls); it costs {1}
/// less per legendary creature, never reducing {G}.
#[test]
fn boseiju_channel_discards_as_cost_and_needs_an_opposing_nonbasic_target() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{has_action, now, offered_targets, zone_of},
        play::{activate_card, settle},
    };
    let mut s = five_color_unfunded_setup(&[
        "Boseiju, Who Endures",
        "Azorius Guildgate",
        "Sol Ring",
        "Ragavan, Nimble Pilferer",
    ]);
    let boseiju = move_to_hand(&mut s, "Boseiju, Who Endures");
    s.set_player_mana_pool(0, "1G");
    s.force_permanent_on_battlefield(0, "Azorius Guildgate");
    s.force_permanent_on_battlefield(1, "Plains");
    s.game_mut().scenario_refresh_priority().unwrap();
    let channel =
        |a: &Action| matches!(a, Action::ActivateCardAbility { object, .. } if *object == boseiju);
    assert!(
        !has_action(&s, channel),
        "own nonbasic land and basics are not targets"
    );
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let gate = s.force_permanent_on_battlefield(1, "Azorius Guildgate");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, boseiju, 0);
    let offers = offered_targets(&s);
    assert_eq!(offers.len(), 2);
    assert!(offers.contains(&Target::Permanent(ring)));
    assert!(offers.contains(&Target::Permanent(gate)));
    assert!(s.choose_target(Target::Permanent(ring)));
    assert_eq!(zone_of(&s, now(&s, boseiju)), Some(ZoneType::Graveyard));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());

    // One legendary creature makes it cost {G}; {1}{G} is not needed.
    let mut cheap = five_color_unfunded_setup(&[
        "Boseiju, Who Endures",
        "Sol Ring",
        "Ragavan, Nimble Pilferer",
    ]);
    let boseiju = move_to_hand(&mut cheap, "Boseiju, Who Endures");
    cheap.force_permanent_on_battlefield(0, "Ragavan, Nimble Pilferer");
    cheap.force_permanent_on_battlefield(1, "Sol Ring");
    cheap.set_player_mana_pool(0, "G");
    cheap.game_mut().scenario_refresh_priority().unwrap();
    assert!(has_action(&cheap, channel_for(boseiju)));
    cheap.set_player_mana_pool(0, "1");
    cheap.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !has_action(&cheap, channel_for(boseiju)),
        "{{G}} is never reduced"
    );
}

fn channel_for(object: ObjectId) -> impl Fn(&Action) -> bool {
    move |a| matches!(a, Action::ActivateCardAbility { object: o, .. } if *o == object)
}

/// The target's controller may search for a land with a basic land type -
/// including a nonbasic dual such as Watery Grave - but not for a Guildgate.
#[test]
fn boseiju_lets_the_target_controller_search_for_any_land_with_a_basic_type() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::offered_cards,
        play::{activate_card, choose, pass_until, select_card, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::game_object::PlayerId};
    let mut s = five_color_unfunded_setup(&[
        "Boseiju, Who Endures",
        "Sol Ring",
        "Watery Grave",
        "Azorius Guildgate",
    ]);
    let boseiju = move_to_hand(&mut s, "Boseiju, Who Endures");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    s.set_player_mana_pool(0, "1G");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, boseiju, 0);
    assert!(s.choose_target(Target::Permanent(ring)));
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    let names: Vec<String> = offered_cards(&s)
        .iter()
        .map(|c| s.game().state[*c].name.to_string())
        .collect();
    assert!(names.iter().any(|n| n == "Watery Grave"), "{names:?}");
    assert!(names.iter().all(|n| n != "Azorius Guildgate"), "{names:?}");
    let grave = offered_cards(&s)
        .into_iter()
        .find(|c| s.game().state[*c].name == "Watery Grave")
        .unwrap();
    select_card(&mut s, grave);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Watery Grave").len(), 1);
}

/// The target's controller may decline the search: the land stays in the
/// library and the Channel still destroyed the target.
#[test]
fn boseiju_search_can_be_declined() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{activate_card, choose, pass_until, settle},
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_unfunded_setup(&["Boseiju, Who Endures", "Sol Ring", "Watery Grave"]);
    let boseiju = move_to_hand(&mut s, "Boseiju, Who Endures");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    s.set_player_mana_pool(0, "1G");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, boseiju, 0);
    assert!(s.choose_target(Target::Permanent(ring)));
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
    assert!(s.battlefield_permanents_named(1, "Watery Grave").is_empty());
}

/// An indestructible target survives the Channel, but it is still the target
/// of the ability, so its controller still gets the optional land search.
#[test]
fn boseiju_indestructible_target_survives_and_still_searches() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::offered_cards,
        play::{activate_card, choose, pass_until, select_card, settle},
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_unfunded_setup(&[
        "Boseiju, Who Endures",
        "Cascading Cataracts",
        "Watery Grave",
    ]);
    let boseiju = move_to_hand(&mut s, "Boseiju, Who Endures");
    let cataracts = s.force_permanent_on_battlefield(1, "Cascading Cataracts");
    s.set_player_mana_pool(0, "1G");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, boseiju, 0);
    assert!(s.choose_target(Target::Permanent(cataracts)));
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    let grave = offered_cards(&s)
        .into_iter()
        .find(|c| s.game().state[*c].name == "Watery Grave")
        .expect("the target's controller may still search");
    select_card(&mut s, grave);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(1, "Cascading Cataracts")
            .len(),
        1
    );
    assert_eq!(s.battlefield_permanents_named(1, "Watery Grave").len(), 1);
}

/// CR 608.2b: if the target is gone when the Channel resolves (its controller
/// sacrificed it in response), the ability fizzles and nobody searches.
#[test]
fn boseiju_fizzles_when_the_target_leaves_in_response_and_nobody_searches() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_card},
        inspect::{card_of, library},
        play::{activate_card, resolve_top, settle},
    };
    let mut s =
        five_color_unfunded_setup(&["Boseiju, Who Endures", "Aether Spellbomb", "Watery Grave"]);
    let boseiju = move_to_hand(&mut s, "Boseiju, Who Endures");
    let bomb = s.force_permanent_on_battlefield(1, "Aether Spellbomb");
    let bomb_card = card_of(&s, bomb);
    s.set_player_mana_pool(0, "1G");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, boseiju, 0);
    assert!(s.choose_target(Target::Permanent(bomb)));
    let before = library(&s, 1);
    move_card(&mut s, bomb_card, ZoneType::Graveyard);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(library(&s, 1), before, "no search, no shuffle");
    assert!(s.battlefield_permanents_named(1, "Watery Grave").is_empty());
}

/// Otawara's Channel returns any artifact, creature, enchantment or
/// planeswalker (yours included) but never a land.
#[test]
fn otawara_channel_discards_as_cost_and_returns_a_nonland_permanent() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{has_action, now, offered_targets, zone_of},
        play::{activate_card, settle},
    };
    let mut s = five_color_unfunded_setup(&[
        "Otawara, Soaring City",
        "Gray Ogre",
        "Ragavan, Nimble Pilferer",
    ]);
    let otawara = move_to_hand(&mut s, "Otawara, Soaring City");
    s.set_player_mana_pool(0, "3U");
    s.force_permanent_on_battlefield(1, "Plains");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !has_action(&s, channel_for(otawara)),
        "a land is not a target"
    );
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = card_of(&s, mine);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, otawara, 0);
    assert_eq!(offered_targets(&s), [Target::Permanent(mine)]);
    assert!(s.choose_target(Target::Permanent(mine)));
    assert_eq!(zone_of(&s, now(&s, otawara)), Some(ZoneType::Graveyard));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));

    // A legendary creature trims the generic part only: {2}{U}, not {3}.
    let mut cheap =
        five_color_unfunded_setup(&["Otawara, Soaring City", "Ragavan, Nimble Pilferer"]);
    let otawara = move_to_hand(&mut cheap, "Otawara, Soaring City");
    cheap.force_permanent_on_battlefield(0, "Ragavan, Nimble Pilferer");
    cheap.set_player_mana_pool(0, "2U");
    cheap.game_mut().scenario_refresh_priority().unwrap();
    assert!(has_action(&cheap, channel_for(otawara)));
    cheap.set_player_mana_pool(0, "3");
    cheap.game_mut().scenario_refresh_priority().unwrap();
    assert!(!has_action(&cheap, channel_for(otawara)));
}

mod reckoner_bankbuster {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters_of, permanent_named},
        play::{activate, enter_and_settle, settle, spend_colorless},
    };
    use managym::state::permanent::CounterKind;

    #[test]
    fn enters_with_three_charge_counters_and_pays_out_on_the_last() {
        let mut s = five_color_setup(&["Reckoner Bankbuster"]);
        enter_and_settle(&mut s, "Reckoner Bankbuster");
        let bank = permanent_named(&s, "Reckoner Bankbuster");
        assert_eq!(counters_of(&s, bank, CounterKind::Charge), 3);
        for left in [2, 1, 0] {
            s.game_mut().state.permanents[bank].as_mut().unwrap().tapped = false;
            s.game_mut().scenario_refresh_priority().unwrap();
            activate(&mut s, bank, 0);
            spend_colorless(&mut s);
            settle(&mut s);
            assert_eq!(counters_of(&s, bank, CounterKind::Charge), left);
            let tokens = s
                .game()
                .state
                .permanents
                .iter()
                .flatten()
                .filter(|p| s.game().state[p.object].name == "Pilot Token")
                .count();
            assert_eq!(tokens, usize::from(left == 0));
        }
        // The Pilot alone (power 1 + 2) pays Crew 3.
        assert!(crate::support::play::offers_ability(&mut s, bank, 1));
    }

    /// The Pilot's bonus applies to crewing only: its power stays 1 for Saddle 3.
    #[test]
    fn the_pilot_crews_with_bonus_power_but_cannot_saddle_on_it() {
        use crate::support::{inspect::has_action, play::offers_ability};
        use managym::agent::action::Action;
        let mut s = five_color_setup(&["Caustic Bronco", "Reckoner Bankbuster", "Gray Ogre"]);
        enter_and_settle(&mut s, "Reckoner Bankbuster");
        let bank = permanent_named(&s, "Reckoner Bankbuster");
        for _ in 0..3 {
            s.game_mut().state.permanents[bank].as_mut().unwrap().tapped = false;
            s.game_mut().scenario_refresh_priority().unwrap();
            activate(&mut s, bank, 0);
            spend_colorless(&mut s);
            settle(&mut s);
        }
        let bronco = s.force_permanent_on_battlefield(0, "Caustic Bronco");
        s.game_mut().state.permanents[bank].as_mut().unwrap().tapped = false;
        assert!(
            offers_ability(&mut s, bank, 1),
            "Pilot pays Crew 3 as power 3"
        );
        assert!(
            !has_action(
                &s,
                |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == bronco)
            ),
            "a power-1 Pilot cannot pay Saddle 3"
        );
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            has_action(
                &s,
                |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == bronco)
            ),
            "Gray Ogre (2) and the Pilot (1) together pay Saddle 3"
        );
    }
}

mod tameshi_reality_architect {
    use crate::support::{
        game::{five_color_setup, put_onto_battlefield},
        inspect::hand,
        play::{move_and_settle, settle},
    };
    use managym::state::zone::ZoneType;

    #[test]
    fn noncreature_bounces_draw_once_each_turn_and_creatures_do_not() {
        let mut s = five_color_setup(&["Tameshi, Reality Architect", "Sol Ring", "Gray Ogre"]);
        put_onto_battlefield(&mut s, 0, "Tameshi, Reality Architect");
        let ring = put_onto_battlefield(&mut s, 0, "Sol Ring");
        let ogre = put_onto_battlefield(&mut s, 1, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        let ring_obj = crate::support::inspect::card_of(&s, ring);
        let ogre_obj = crate::support::inspect::card_of(&s, ogre);
        let before = hand(&s, 0).len();
        move_and_settle(&mut s, ogre_obj, ZoneType::Hand);
        assert_eq!(
            hand(&s, 0).len(),
            before,
            "creatures do not trigger Tameshi"
        );
        move_and_settle(&mut s, ring_obj, ZoneType::Hand);
        settle(&mut s);
        // The bounced Sol Ring plus one drawn card.
        assert_eq!(hand(&s, 0).len(), before + 2);
        let island = put_onto_battlefield(&mut s, 0, "Island");
        let island_obj = crate::support::inspect::card_of(&s, island);
        move_and_settle(&mut s, island_obj, ZoneType::Hand);
        assert_eq!(
            hand(&s, 0).len(),
            before + 3,
            "only the land, no second draw"
        );
    }

    fn tameshi_activation(x: usize) -> crate::support::game::Scenario {
        use crate::support::{
            game::{five_color_unfunded_setup, plant_in_graveyard},
            play::{activate, choose_mode},
        };
        let mut s = five_color_unfunded_setup(&[
            "Tameshi, Reality Architect",
            "Sol Ring",
            "Reckoner Bankbuster",
            "Plains",
        ]);
        let tameshi = put_onto_battlefield(&mut s, 0, "Tameshi, Reality Architect");
        put_onto_battlefield(&mut s, 0, "Plains");
        plant_in_graveyard(&mut s, 0, "Sol Ring");
        plant_in_graveyard(&mut s, 0, "Reckoner Bankbuster");
        s.set_player_mana_pool(0, &format!("{x}W"));
        activate(&mut s, tameshi, 0);
        choose_mode(&mut s, x);
        s
    }

    /// {X}{W}, return a land: the artifact or enchantment card must have mana
    /// value X or less, and the returned land counts for Tameshi's draw.
    #[test]
    fn activation_returns_a_cheap_permanent_card_and_the_land_draws_once() {
        use crate::support::play::choose;
        use managym::agent::action::{Action, ActionSpaceKind};
        let mut s = tameshi_activation(1);
        let offered = s
            .action_space()
            .actions
            .iter()
            .filter(|a| matches!(a, Action::ChooseTarget { .. }))
            .count();
        assert_eq!(
            offered, 1,
            "Reckoner Bankbuster (MV 2) is out of range for X=1"
        );
        choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        while s.action_space().kind != ActionSpaceKind::Priority {
            choose(&mut s, |a| !matches!(a, Action::Decline { .. }));
        }
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
        assert!(s.battlefield_permanents_named(0, "Plains").is_empty());
        assert_eq!(hand(&s, 0).len(), 2, "the land plus Tameshi's draw");
    }

    #[test]
    fn a_larger_x_reaches_a_costlier_card() {
        use managym::agent::action::Action;
        let s = tameshi_activation(2);
        let offered = s
            .action_space()
            .actions
            .iter()
            .filter(|a| matches!(a, Action::ChooseTarget { .. }))
            .count();
        assert_eq!(offered, 2, "Sol Ring and Reckoner Bankbuster (MV 2)");
    }

    #[test]
    fn activation_is_sorcery_speed_only() {
        use crate::support::{
            game::{five_color_setup, plant_in_graveyard},
            play::offers_ability,
        };
        let mut s = five_color_setup(&["Tameshi, Reality Architect", "Sol Ring", "Plains"]);
        let tameshi = put_onto_battlefield(&mut s, 0, "Tameshi, Reality Architect");
        put_onto_battlefield(&mut s, 0, "Plains");
        plant_in_graveyard(&mut s, 0, "Sol Ring");
        assert!(offers_ability(&mut s, tameshi, 0));
        s.advance_to_step(managym::flow::turn::StepKind::BeginningOfCombat);
        assert!(!offers_ability(&mut s, tameshi, 0));
    }

    #[test]
    fn cards_returned_from_other_zones_do_not_trigger_it() {
        let mut s = five_color_setup(&["Tameshi, Reality Architect", "Sol Ring"]);
        put_onto_battlefield(&mut s, 0, "Tameshi, Reality Architect");
        s.game_mut().scenario_refresh_priority().unwrap();
        let ring = crate::support::game::plant_in_graveyard(&mut s, 0, "Sol Ring");
        let before = hand(&s, 0).len();
        move_and_settle(&mut s, ring, ZoneType::Hand);
        assert_eq!(hand(&s, 0).len(), before + 1);
    }
}

mod ao_the_dawn_sky {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::counters_of,
        play::{choose_mode, pass_until},
    };
    use managym::{
        agent::action::ActionSpaceKind, state::permanent::CounterKind, state::zone::ZoneType,
    };

    #[test]
    fn dying_can_put_counters_on_creatures_and_noncreature_vehicles() {
        let mut s = five_color_setup(&["Ao, the Dawn Sky", "Gray Ogre", "Reckoner Bankbuster"]);
        let ao = s.force_permanent_on_battlefield(0, "Ao, the Dawn Sky");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let bank = s.force_permanent_on_battlefield(0, "Reckoner Bankbuster");
        let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = crate::support::inspect::card_of(&s, ao);
        move_card(&mut s, card, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 1);
        crate::support::play::settle(&mut s);
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 2);
        assert_eq!(counters_of(&s, bank, CounterKind::PlusOnePlusOne), 2);
        assert_eq!(counters_of(&s, foe, CounterKind::PlusOnePlusOne), 0);
    }

    #[test]
    fn dying_can_put_a_nonland_permanent_from_the_top_seven_but_never_an_artifact_land() {
        use crate::support::{game::pin_top, inspect::zone_of, play::select_card};
        use managym::agent::action::Action;
        let mut s = five_color_setup(&["Ao, the Dawn Sky", "Treasure Vault", "Gray Ogre"]);
        let ao = s.force_permanent_on_battlefield(0, "Ao, the Dawn Sky");
        let top = pin_top(&mut s, &["Treasure Vault", "Gray Ogre"]);
        let card = crate::support::inspect::card_of(&s, ao);
        move_card(&mut s, card, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 0);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let offered: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::SelectCard { object, .. } => Some(*object),
                _ => None,
            })
            .collect();
        assert!(offered.contains(&top[1]), "Gray Ogre is offered");
        assert!(!offered.contains(&top[0]), "an Artifact Land is a land");
        select_card(&mut s, top[1]);
        crate::support::play::settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Library));
    }
}

mod junji_the_midnight_sky {
    use crate::support::{
        game::{clear_hand, five_color_setup, force_new_card_in_hand, move_card},
        inspect::hand,
        play::{choose_mode, pass_until, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    #[test]
    fn dying_can_make_each_opponent_discard_two_and_lose_two() {
        let mut s = five_color_setup(&["Junji, the Midnight Sky", "Gray Ogre"]);
        let junji = s.force_permanent_on_battlefield(0, "Junji, the Midnight Sky");
        clear_hand(&mut s, 1);
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let life = s.game().state.players[1].life;
        let card = crate::support::inspect::card_of(&s, junji);
        move_card(&mut s, card, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(hand(&s, 1).len(), 0);
        assert_eq!(s.game().state.players[1].life, life - 2);
    }

    /// Mode two reanimates a non-Dragon creature card from any graveyard under
    /// Junji's controller, who loses 2 life; Dragon cards are not targets.
    #[test]
    fn dying_can_reanimate_a_non_dragon_creature_from_any_graveyard() {
        use crate::support::game::plant_in_graveyard;
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&["Junji, the Midnight Sky", "Gray Ogre", "Glorybringer"]);
        let junji = s.force_permanent_on_battlefield(0, "Junji, the Midnight Sky");
        let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        let dragon = plant_in_graveyard(&mut s, 1, "Glorybringer");
        let life = s.life(0);
        let card = crate::support::inspect::card_of(&s, junji);
        move_card(&mut s, card, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 1);
        assert!(!s.choose_target(Target::GraveyardCard(dragon)));
        assert!(!s.choose_target(Target::GraveyardCard(card)));
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        assert_eq!(s.life(0), life - 2);
        assert_eq!(s.zone_size(1, ZoneType::Graveyard), 1);
    }
}

/// Experimental Synthesizer exiles the top card playable this turn when it
/// enters and again when it leaves, including when sacrificed for a Samurai.
#[test]
fn experimental_synthesizer_impulses_on_entering_and_leaving() {
    use crate::support::{
        game::pin_top,
        inspect::zone_of,
        play::{enter_and_settle, spend_colorless},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};
    let mut s = five_color_setup(&["Experimental Synthesizer", "Forest", "Island"]);
    let top = pin_top(&mut s, &["Island", "Forest"]);
    let entered = enter_and_settle(&mut s, "Experimental Synthesizer");
    let synth =
        crate::support::inspect::permanent_of(&s, crate::support::inspect::now(&s, entered))
            .expect("entered");
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Library));
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "RRR");
    activate(&mut s, synth, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Samurai Token").len(), 1);
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Exile));
}

/// The sacrifice ability is sorcery-speed, an exiled land is playable only
/// this turn, and the permission is gone on the next turn.
#[test]
fn experimental_synthesizer_sacrifice_is_sorcery_speed_and_exile_permission_expires() {
    use crate::support::{
        game::pin_top,
        inspect::{now, permanent_of, zone_of},
        play::{enter_and_settle, offers_ability},
    };
    use managym::{agent::action::Action, flow::turn::StepKind, state::zone::ZoneType};
    let mut s = five_color_setup(&["Experimental Synthesizer", "Forest", "Island"]);
    let top = pin_top(&mut s, &["Island", "Forest"]);
    let entered = enter_and_settle(&mut s, "Experimental Synthesizer");
    let synth = permanent_of(&s, now(&s, entered)).expect("entered");
    let land_offer = |s: &mut Scenario| {
        s.game_mut().scenario_refresh_priority().unwrap();
        let land = now(s, top[0]);
        s.action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::PlayLand { object, .. } if *object == land))
    };
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "RRR");
    assert!(
        land_offer(&mut s).is_some(),
        "the exiled land is playable this turn"
    );
    assert!(offers_ability(&mut s, synth, 0));
    s.advance_to_step(StepKind::BeginningOfCombat);
    s.set_player_mana_pool(0, "RRR");
    assert!(!offers_ability(&mut s, synth, 0), "sorcery timing only");
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
    assert!(
        land_offer(&mut s).is_none(),
        "the permission ended with the turn"
    );
}

fn march_modes(s: &mut Scenario) -> Vec<usize> {
    s.action_space()
        .actions
        .iter()
        .map(|action| match action {
            Action::ChooseMode { mode, .. } => *mode,
            other => panic!("expected count, got {other:?}"),
        })
        .collect()
}

#[test]
fn march_of_otherworldly_light_announces_exiles_before_targeting() {
    use crate::support::{inspect::zone_of, play::cast};
    let name = "March of Otherworldly Light";
    let mut s = five_color_setup(&[
        name,
        "Savannah Lions",
        "Swords to Plowshares",
        "Gray Ogre",
        "Lightning Bolt",
    ]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let first = move_to_hand(&mut s, "Savannah Lions");
    let second = move_to_hand(&mut s, "Swords to Plowshares");
    let wrong = move_to_hand(&mut s, "Lightning Bolt");
    s.set_player_mana_pool(0, "2W");
    cast(&mut s, name);
    assert_eq!(march_modes(&mut s), vec![3, 4, 5, 6]);
    choose_mode(&mut s, 3);
    assert_eq!(march_modes(&mut s), vec![1, 2]);
    choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(ogre)));
    assert_eq!(s.action_space().actions.len(), 2);
    s.step_action(0);
    assert_eq!(zone_of(&s, first), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, second), Some(ZoneType::Hand));
    assert_eq!(s.action_space().actions.len(), 1);
    s.step_action(0);
    settle(&mut s);
    for card in [first, second] {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }
    assert_eq!(zone_of(&s, wrong), Some(ZoneType::Hand));
    s.assert_zone_size(1, ZoneType::Exile, 1);
}

#[test]
fn march_of_wretched_sorrow_gains_the_announced_x() {
    use crate::support::{inspect::zone_of, play::cast};
    let name = "March of Wretched Sorrow";
    let mut s = five_color_setup(&[name, "Dark Ritual", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = move_to_hand(&mut s, "Dark Ritual");
    s.set_player_mana_pool(0, "B");
    cast(&mut s, name);
    assert_eq!(march_modes(&mut s), vec![0, 1, 2]);
    choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    s.assert_life(0, 22);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

#[test]
fn march_of_wretched_sorrow_gains_life_through_prevention_but_not_a_lost_target() {
    use crate::support::{game::move_card, play::cast};
    let name = "March of Wretched Sorrow";
    for blink in [false, true] {
        let mut s = five_color_setup(&[name, "Gray Ogre", "Sol Ring"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        set_counters(&mut s, ogre, CounterKind::Shield, 1);
        s.set_player_mana_pool(0, "3B");
        cast(&mut s, name);
        choose_mode(&mut s, 3);
        assert!(!s.choose_target(Target::Permanent(ring)));
        assert!(s.choose_target(Target::Permanent(ogre)));
        if blink {
            let card = card_of(&s, ogre);
            let exiled = move_card(&mut s, card, ZoneType::Exile);
            move_card(&mut s, exiled, ZoneType::Battlefield);
        }
        settle(&mut s);
        s.assert_life(0, if blink { 20 } else { 23 });
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
        if !blink {
            assert_eq!(counters_of(&s, ogre, CounterKind::Shield), 0);
        }
    }
}

#[test]
fn march_of_otherworldly_light_prices_tax_before_exiles_and_preserves_stack_value() {
    use crate::support::{
        inspect::top_spell,
        play::{cast, pay_rest},
    };
    use managym::{
        agent::observation::Observation,
        state::{
            cost_modification::{CastOrigin, CostModification, CostSubject},
            game_object::PlayerId,
            player::ManaPayment,
        },
    };
    let name = "March of Otherworldly Light";
    for mode in [ManaPayment::Auto, ManaPayment::Manual] {
        for (x, count, spent) in [(1, 1, 1), (3, 0, 3), (3, 1, 2)] {
            let mut s = five_color_setup(&[
                name,
                "Thalia, Guardian of Thraben",
                "Savannah Lions",
                "Sol Ring",
                "Training Grounds",
            ]);
            s.game_mut().mana_payment = [mode; 2];
            s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
            let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
            let reducer = s.force_permanent_on_battlefield(0, "Training Grounds");
            let source = card_of(&s, reducer);
            // This reduction cannot bring the total below two mana on its own.
            s.game_mut().state[source].statics = vec![CostModification::reduce_with_floor(
                CostSubject::Spells {
                    predicate: Default::default(),
                    origin: CastOrigin::Any,
                },
                2,
                2,
            )
            .into()];
            move_to_hand(&mut s, "Savannah Lions");
            s.set_player_mana_pool(0, "2W");
            cast(&mut s, name);
            choose_mode(&mut s, x);
            assert_eq!(march_modes(&mut s), [0, 1]);
            choose_mode(&mut s, count);
            assert!(s.choose_target(Target::Permanent(ring)));
            if count == 1 {
                choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
            }
            pay_rest(&mut s);
            assert_eq!(top_spell(&s).spent.total(), spent);
            let obs = Observation::for_player(s.game(), PlayerId(1));
            assert_eq!(
                obs.stack_objects[0].effective_mana_value(),
                Some((x + 1) as u8)
            );
        }
    }
}

#[test]
fn march_of_otherworldly_light_counts_identical_cards_but_still_requires_white() {
    use crate::support::{
        game::five_color_setup_counts,
        play::{cast_card, castable_with_pool},
    };
    let name = "March of Otherworldly Light";
    let mut s = five_color_setup_counts(&[(name, 1), ("Savannah Lions", 20), ("Hill Giant", 1)]);
    s.force_permanent_on_battlefield(1, "Hill Giant");
    for _ in 0..20 {
        move_to_hand(&mut s, "Savannah Lions");
    }
    let spell = move_to_hand(&mut s, name);
    assert!(!castable_with_pool(&mut s, "10", spell));
    s.set_player_mana_pool(0, "W");
    cast_card(&mut s, spell);
    assert_eq!(march_modes(&mut s), (4..=40).collect::<Vec<_>>());
    choose_mode(&mut s, 4);
    assert_eq!(march_modes(&mut s), (2..=20).collect::<Vec<_>>());
}

#[test]
fn march_of_otherworldly_light_at_zero_checks_the_target_appearance() {
    use crate::support::{game::move_card, play::cast};
    let name = "March of Otherworldly Light";
    for blink in [false, true] {
        let mut s = five_color_setup(&[name, "Mishra's Bauble", "Sol Ring"]);
        let bauble = s.force_permanent_on_battlefield(1, "Mishra's Bauble");
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        s.set_player_mana_pool(0, "1W");
        cast(&mut s, name);
        assert_eq!(march_modes(&mut s), [0, 1]);
        choose_mode(&mut s, 0);
        assert!(!s.choose_target(Target::Permanent(ring)));
        assert!(s.choose_target(Target::Permanent(bauble)));
        if blink {
            let card = card_of(&s, bauble);
            let exiled = move_card(&mut s, card, ZoneType::Exile);
            move_card(&mut s, exiled, ZoneType::Battlefield);
        }
        settle(&mut s);
        s.assert_zone_size(1, ZoneType::Exile, usize::from(!blink));
        assert_eq!(
            s.battlefield_permanents_named(1, "Mishra's Bauble").len(),
            usize::from(blink)
        );
    }
}

#[test]
fn march_of_wretched_sorrow_overpays_for_a_planeswalker_without_changing_x() {
    use crate::support::{
        game::planeswalker_with_loyalty,
        inspect::top_spell,
        play::{cast, pay_rest},
    };
    use managym::{agent::observation::Observation, state::game_object::PlayerId};
    let name = "March of Wretched Sorrow";
    let oko = "Oko, Thief of Crowns";
    let mut s = five_color_setup(&[name, oko, "Progenitus", "Duress"]);
    let walker = planeswalker_with_loyalty(&mut s, oko, 4);
    // Direct exile bypasses Progenitus’s graveyard replacement.
    move_to_hand(&mut s, "Progenitus");
    move_to_hand(&mut s, "Duress");
    s.set_player_mana_pool(0, "B");
    cast(&mut s, name);
    choose_mode(&mut s, 1);
    assert_eq!(march_modes(&mut s), [1, 2]);
    choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(walker)));
    for _ in 0..2 {
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    }
    pay_rest(&mut s);
    assert_eq!(top_spell(&s).spent.total(), 1);
    let obs = Observation::for_player(s.game(), PlayerId(1));
    assert_eq!(obs.stack_objects[0].effective_mana_value(), Some(2));
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Exile, 2);
    assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 3);
    s.assert_life(0, 21);
}

/// Spirited Companion draws a card when it enters.
#[test]
fn spirited_companion_draws_when_it_enters() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::hand;
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Spirited Companion"]);
    let before = hand(&s, 0).len();
    let id = enter_and_settle(&mut s, "Spirited Companion");
    assert_eq!(hand(&s, 0).len(), before + 1);
    let view = s
        .game()
        .characteristics(crate::support::inspect::permanent_of(&s, id).unwrap());
    assert!(view.is_creature());
    assert_eq!((view.power, view.toughness), (1, 1));
}

/// Michiko's Reign of Truth: chapters I and II pump by artifacts and
/// enchantments counted at resolution; chapter III returns Portrait of Michiko
/// transformed, which counts itself.
#[test]
fn michikos_reign_of_truth_pumps_then_becomes_portrait_of_michiko() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::permanent_named,
        play::settle,
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};

    let name = "Michiko's Reign of Truth";
    let mut s = five_color_setup(&[name, "Gray Ogre", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, name);
    s.force_permanent_on_battlefield(0, "Sol Ring");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let saga = permanent_named(&s, name);
    set_counters(&mut s, saga, CounterKind::Lore, 2);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Main);
    settle(&mut s);
    let portrait = permanent_named(&s, "Portrait of Michiko");
    // Saga is gone; Portrait is itself an enchantment and Sol Ring an artifact.
    assert_eq!(s.game().characteristics(portrait).pt(), (2, 2));
    let _ = ogre;
}

mod kumano_faces_kakkazan {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::{card_of, counters_of, permanent_named, zone_of},
        play::{cast, resolve_top, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::Target, permanent::CounterKind, zone::ZoneType},
    };

    const KUMANO: &str = "Kumano Faces Kakkazan";
    const ETCHING: &str = "Etching of Kumano";

    /// Chapter I deals 1 to each opponent and each planeswalker they control.
    #[test]
    fn chapter_one_hits_each_opponent() {
        let mut s = five_color_setup(&[KUMANO]);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        let life = s.game().state.players[1].life;
        cast(&mut s, KUMANO);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(s.game().state.players[1].life, life - 1);
        assert_eq!(
            counters_of(&s, permanent_named(&s, KUMANO), CounterKind::Lore),
            1
        );
    }

    /// Chapter III returns the Saga as a 2/2 haste Etching.
    #[test]
    fn chapter_three_returns_the_saga_transformed() {
        let mut s = five_color_setup(&[KUMANO]);
        s.force_permanent_on_battlefield(0, KUMANO);
        let saga = permanent_named(&s, KUMANO);
        set_counters(&mut s, saga, CounterKind::Lore, 2);
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Main);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, KUMANO).is_empty());
        let etching = permanent_named(&s, ETCHING);
        assert_eq!(s.game().characteristics(etching).pt(), (2, 2));
    }

    /// A creature dealt damage this turn by a source you controlled, even a
    /// spell that has since left the stack, is exiled instead of dying.
    #[test]
    fn a_creature_damaged_by_your_bolt_is_exiled_when_it_dies() {
        let mut s = five_color_setup(&[ETCHING, "Lightning Bolt", "Bear Cub"]);
        s.force_permanent_on_battlefield(0, ETCHING);
        let bear = s.force_permanent_on_battlefield(1, "Bear Cub");
        let card = card_of(&s, bear);
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Permanent(bear)));
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }

    /// The damage record survives a cold snapshot restore: a creature your
    /// Bolt hit earlier this turn is still exiled when it dies afterwards.
    #[test]
    fn the_damage_record_survives_a_snapshot_restore() {
        let mut s = five_color_setup(&[ETCHING, "Lightning Bolt", "Craw Wurm"]);
        s.force_permanent_on_battlefield(0, ETCHING);
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let card = card_of(&s, wurm);
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Permanent(wurm)));
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
        let snapshot = s.snapshot();
        s.restore(&snapshot);
        assert_eq!(s.snapshot().state_digest(), snapshot.state_digest());
        set_counters(&mut s, wurm, CounterKind::MinusOneMinusOne, 4);
        s.advance_to_active_step(1, StepKind::Upkeep);
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }

    /// A creature that dies with no damage from you is not exiled.
    #[test]
    fn a_creature_that_dies_without_your_damage_goes_to_the_graveyard() {
        let mut s = five_color_setup(&[ETCHING, "Bear Cub"]);
        s.force_permanent_on_battlefield(0, ETCHING);
        let bear = s.force_permanent_on_battlefield(1, "Bear Cub");
        let card = card_of(&s, bear);
        set_counters(&mut s, bear, CounterKind::MinusOneMinusOne, 2);
        s.advance_to_active_step(1, StepKind::Upkeep);
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }
}

mod rabbit_battery_and_blade_of_the_oni {
    use crate::support::{
        game::{five_color_setup, put_onto_battlefield, set_counters},
        inspect::{keywords, observed, permanent},
        play::{activate, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, game_object::Target, permanent::CounterKind},
    };

    fn board(
        equipment: &str,
    ) -> (
        crate::support::game::Scenario,
        managym::state::game_object::PermanentId,
        managym::state::game_object::PermanentId,
    ) {
        let mut s = five_color_setup(&[equipment, "Gray Ogre"]);
        let gear = put_onto_battlefield(&mut s, 0, equipment);
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().scenario_refresh_priority().unwrap();
        (s, gear, ogre)
    }

    fn reconfigure(
        s: &mut crate::support::game::Scenario,
        gear: managym::state::game_object::PermanentId,
        ogre: managym::state::game_object::PermanentId,
    ) {
        activate(s, gear, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(s);
    }

    /// CR 702.151a: attached, Rabbit Battery is a +1/+1 haste Equipment and no
    /// creature; unattaching ({R} again) makes it a 1/1 haste Rabbit.
    #[test]
    fn rabbit_battery_pumps_and_hastes_while_attached_then_is_a_creature_again() {
        let (mut s, battery, ogre) = board("Rabbit Battery");
        assert!(s.game().characteristics(battery).types.is_creature());
        reconfigure(&mut s, battery, ogre);
        assert!(!s.game().characteristics(battery).types.is_creature());
        assert!(!s.game().characteristics(battery).has_subtype("Rabbit"));
        assert_eq!(
            (observed(&s, ogre).power, observed(&s, ogre).toughness),
            (3, 3)
        );
        assert!(keywords(&s, ogre).has(Keyword::Haste));
        activate(&mut s, battery, 1);
        settle(&mut s);
        assert!(s.game().characteristics(battery).types.is_creature());
        assert_eq!(observed(&s, ogre).power, 2);
        assert!(permanent(&s, battery).attached_to.is_none());
    }

    /// Blade of the Oni rulings 2022-02-18: the equipped creature's base P/T
    /// becomes 5/5 (counters still add), it gains menace and becomes a black
    /// Demon in addition to its other colors and types.
    #[test]
    fn blade_of_the_oni_sets_base_pt_adds_black_and_demon_and_keeps_counters() {
        let (mut s, blade, ogre) = board("Blade of the Oni");
        assert_eq!(
            (observed(&s, blade).power, observed(&s, blade).toughness),
            (3, 1)
        );
        set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
        reconfigure(&mut s, blade, ogre);
        assert!(!s.game().characteristics(blade).types.is_creature());
        assert!(!s.game().characteristics(blade).has_subtype("Demon"));
        assert_eq!(
            (observed(&s, ogre).power, observed(&s, ogre).toughness),
            (6, 6)
        );
        assert!(keywords(&s, ogre).has(Keyword::Menace));
        assert!(s.game().characteristics(ogre).has_subtype("Demon"));
        let colors = observed(&s, ogre).colors.clone().unwrap_or_default();
        assert!(
            colors.iter().any(|c| c.eq_ignore_ascii_case("black")),
            "{colors:?}"
        );
        assert!(
            colors.iter().any(|c| c.eq_ignore_ascii_case("red")),
            "{colors:?}"
        );
    }
}

/// Eiganjo's Channel needs an attacking or blocking creature as a target
/// before the land can be discarded; one legendary creature trims {1}.
#[test]
fn eiganjo_channel_deals_four_to_an_attacker_and_needs_a_target() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        inspect::{has_action, now, zone_of},
        play::{activate_card, attack_with},
    };
    let mut s = five_color_unfunded_setup(&[
        "Eiganjo, Seat of the Empire",
        "Craw Wurm",
        "Ragavan, Nimble Pilferer",
    ]);
    let eiganjo = move_to_hand(&mut s, "Eiganjo, Seat of the Empire");
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    clear_summoning_sickness(&mut s, wurm);
    s.set_player_mana_pool(0, "2W");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !has_action(&s, channel_for(eiganjo)),
        "no attacking or blocking creature to target"
    );
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, wurm);
    s.set_player_mana_pool(0, "2W");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        has_action(&s, channel_for(eiganjo)),
        "{:?}",
        s.action_space()
    );
    activate_card(&mut s, eiganjo, 0);
    assert!(s.choose_target(Target::Permanent(wurm)));
    assert_eq!(zone_of(&s, now(&s, eiganjo)), Some(ZoneType::Graveyard));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Craw Wurm").is_empty());

    // One legendary creature makes it cost {1}{W}; {W} alone is never enough.
    let mut cheap = five_color_unfunded_setup(&[
        "Eiganjo, Seat of the Empire",
        "Craw Wurm",
        "Ragavan, Nimble Pilferer",
    ]);
    let eiganjo = move_to_hand(&mut cheap, "Eiganjo, Seat of the Empire");
    cheap.force_permanent_on_battlefield(0, "Ragavan, Nimble Pilferer");
    let wurm = cheap.force_permanent_on_battlefield(0, "Craw Wurm");
    clear_summoning_sickness(&mut cheap, wurm);
    cheap.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut cheap, wurm);
    cheap.set_player_mana_pool(0, "1W");
    cheap.game_mut().scenario_refresh_priority().unwrap();
    assert!(has_action(&cheap, channel_for(eiganjo)));
    cheap.set_player_mana_pool(0, "W");
    cheap.game_mut().scenario_refresh_priority().unwrap();
    assert!(!has_action(&cheap, channel_for(eiganjo)));
}

/// Sokenzan's Channel makes two hasty 1/1 colorless Spirits; the haste ends
/// with the turn.
#[test]
fn sokenzan_channel_makes_two_spirits_with_haste_until_end_of_turn() {
    use crate::support::{game::five_color_unfunded_setup, play::activate_card};
    use managym::state::card::Keyword;
    let mut s = five_color_unfunded_setup(&["Sokenzan, Crucible of Defiance"]);
    let sokenzan = move_to_hand(&mut s, "Sokenzan, Crucible of Defiance");
    s.set_player_mana_pool(0, "3R");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, sokenzan, 0);
    settle(&mut s);
    let spirits = s.battlefield_permanents_named(0, "Spirit Token");
    assert_eq!(spirits.len(), 2);
    for spirit in &spirits {
        let view = s.game().characteristics(*spirit);
        assert_eq!(view.pt(), (1, 1));
        assert!(view.keywords.has(Keyword::Haste));
    }
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(!s
        .game()
        .characteristics(spirits[0])
        .keywords
        .has(Keyword::Haste));
}

/// Takenuma mills three, then returns a creature or planeswalker from the
/// whole graveyard - milled cards included - and does nothing harmful when
/// there is none.
#[test]
fn takenuma_channel_mills_then_returns_a_creature_from_the_graveyard() {
    use crate::support::{
        game::{five_color_unfunded_setup, pin_top, plant_in_graveyard},
        play::{activate_card, pass_until},
    };
    let mut s = five_color_unfunded_setup(&["Takenuma, Abandoned Mire", "Craw Wurm", "Forest"]);
    let takenuma = move_to_hand(&mut s, "Takenuma, Abandoned Mire");
    pin_top(&mut s, &["Forest", "Craw Wurm", "Forest"]);
    s.set_player_mana_pool(0, "3B");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, takenuma, 0);
    settle(&mut s);
    // The only creature card is the milled one, so it is returned outright.
    s.assert_zone_size(0, ZoneType::Hand, 1);
    s.assert_zone_size(0, ZoneType::Graveyard, 3);

    let mut two = five_color_unfunded_setup(&["Takenuma, Abandoned Mire", "Craw Wurm", "Forest"]);
    let takenuma = move_to_hand(&mut two, "Takenuma, Abandoned Mire");
    plant_in_graveyard(&mut two, 0, "Craw Wurm");
    pin_top(&mut two, &["Forest", "Craw Wurm", "Forest"]);
    two.set_player_mana_pool(0, "3B");
    two.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut two, takenuma, 0);
    pass_until(&mut two, ActionSpaceKind::LookAndSelect);
    assert_eq!(
        two.action_space().focus.len(),
        2,
        "planted and milled creature"
    );
    choose(&mut two, |a| matches!(a, Action::SelectCard { .. }));
    settle(&mut two);
    two.assert_zone_size(0, ZoneType::Hand, 1);
    two.assert_zone_size(0, ZoneType::Graveyard, 4);

    let mut none = five_color_unfunded_setup(&["Takenuma, Abandoned Mire", "Forest"]);
    let takenuma = move_to_hand(&mut none, "Takenuma, Abandoned Mire");
    pin_top(&mut none, &["Forest", "Forest", "Forest"]);
    none.set_player_mana_pool(0, "3B");
    none.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut none, takenuma, 0);
    settle(&mut none);
    none.assert_zone_size(0, ZoneType::Graveyard, 4);
    none.assert_zone_size(0, ZoneType::Hand, 0);
}

#[test]
fn kaito_shizuki_abilities_and_end_step_phase_out() {
    use crate::support::{
        game::{clear_hand, set_counters},
        play::{activate, enter_and_settle},
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};

    let mut s = five_color_setup(&["Kaito Shizuki", "Forest"]);
    let kaito = {
        enter_and_settle(&mut s, "Kaito Shizuki");
        permanent_named(&s, "Kaito Shizuki")
    };
    clear_hand(&mut s, 0);

    // +1: draw, then discard unless you attacked this turn (you didn't).
    activate(&mut s, kaito, 0);
    settle(&mut s);
    assert!(s.zone_size(0, ZoneType::Hand) <= 1);

    // -2: unblockable 1/1 Ninja.
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    activate(&mut s, kaito, 1);
    settle(&mut s);
    let ninja = s.battlefield_permanents_named(0, "Ninja Token");
    assert_eq!(ninja.len(), 1);
    assert_eq!(s.game().characteristics(ninja[0]).pt(), (1, 1));

    // -7: the emblem exists.
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    set_counters(&mut s, kaito, CounterKind::Loyalty, 7);
    activate(&mut s, kaito, 2);
    settle(&mut s);
    assert!(s
        .game()
        .state
        .zones
        .top(ZoneType::Command, managym::state::game_object::PlayerId(0))
        .is_some());
}

#[test]
fn kaito_shizuki_phases_out_at_your_end_step_when_it_entered_this_turn() {
    use crate::support::play::enter_and_settle;
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Kaito Shizuki"]);
    enter_and_settle(&mut s, "Kaito Shizuki");
    let kaito = permanent_named(&s, "Kaito Shizuki");
    assert!(!crate::support::inspect::permanent(&s, kaito).is_phased_out());
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert!(crate::support::inspect::permanent(&s, kaito).is_phased_out());
}

#[test]
fn kaito_shizuki_phases_back_in_with_the_same_loyalty_and_does_not_phase_out_again() {
    use crate::support::{inspect::counters_of, play::enter_and_settle};
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};

    let mut s = five_color_setup(&["Kaito Shizuki"]);
    enter_and_settle(&mut s, "Kaito Shizuki");
    let kaito = permanent_named(&s, "Kaito Shizuki");
    let loyalty = counters_of(&s, kaito, CounterKind::Loyalty);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert!(s.game().is_phased_out(kaito));
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert!(!s.game().is_phased_out(kaito), "phases in during untap");
    assert_eq!(counters_of(&s, kaito, CounterKind::Loyalty), loyalty);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert!(
        !s.game().is_phased_out(kaito),
        "no second phase-out trigger"
    );
}

mod shigeki_jukai_visionary {
    use crate::support::{
        game::{clear_hand, five_color_setup, pin_library_top, plant_in_graveyard, ready},
        inspect::{now, zone_of},
        play::{activate, activate_card, choose_mode, pay_rest, select_card, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    /// Returning Shigeki is a cost; of the top four a land enters tapped and
    /// the rest go to the graveyard.
    #[test]
    fn reveals_four_puts_a_land_onto_the_battlefield_and_mills_the_rest() {
        let mut s = five_color_setup(&[
            "Shigeki, Jukai Visionary",
            "Forest",
            "Gray Ogre",
            "Craw Wurm",
            "Mountain",
        ]);
        let shigeki = s.force_permanent_on_battlefield(0, "Shigeki, Jukai Visionary");
        ready(&mut s, "Shigeki, Jukai Visionary");
        let top = pin_library_top(&mut s, 0, &["Forest", "Gray Ogre", "Craw Wurm", "Mountain"]);
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, shigeki, 0);
        pay_rest(&mut s);
        crate::support::play::resolve_top(&mut s);
        select_card(&mut s, top[0]);
        settle(&mut s);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Battlefield));
        for &o in &top[1..] {
            assert_eq!(zone_of(&s, o), Some(ZoneType::Graveyard));
        }
        assert_eq!(
            s.battlefield_permanents_named(0, "Shigeki, Jukai Visionary")
                .len(),
            0
        );
        let _ = now;
    }

    /// Channel: X target nonlegendary cards from the graveyard return to hand;
    /// a legendary card is not a candidate.
    #[test]
    fn channel_returns_x_nonlegendary_cards() {
        let mut s = five_color_setup(&[
            "Shigeki, Jukai Visionary",
            "Gray Ogre",
            "Craw Wurm",
            "Teval, Arbiter of Virtue",
        ]);
        clear_hand(&mut s, 0);
        let shigeki =
            crate::support::game::force_new_card_in_hand(&mut s, 0, "Shigeki, Jukai Visionary");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let wurm = plant_in_graveyard(&mut s, 0, "Craw Wurm");
        let teval = plant_in_graveyard(&mut s, 0, "Teval, Arbiter of Virtue");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate_card(&mut s, shigeki, 1);
        choose_mode(&mut s, 2);
        assert!(!s.choose_target(Target::GraveyardCard(teval)));
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        assert!(s.choose_target(Target::GraveyardCard(wurm)));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, wurm), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, teval), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, shigeki), Some(ZoneType::Graveyard));
    }

    /// X = 0 targets nothing: Shigeki is still discarded as the cost and
    /// nothing returns.
    #[test]
    fn channel_with_x_zero_returns_nothing_but_still_discards() {
        let mut s = five_color_setup(&["Shigeki, Jukai Visionary", "Gray Ogre"]);
        clear_hand(&mut s, 0);
        let shigeki =
            crate::support::game::force_new_card_in_hand(&mut s, 0, "Shigeki, Jukai Visionary");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate_card(&mut s, shigeki, 1);
        choose_mode(&mut s, 0);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, shigeki), Some(ZoneType::Graveyard));
    }
}

/// Patchwork Automaton grows when its controller casts an artifact spell
/// and not for other spells.
#[test]
fn patchwork_automaton_grows_for_artifact_spells_only() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{counters_of, permanent_named},
        play::{cast_card, settle},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        permanent::CounterKind,
    };
    let mut s = five_color_setup(&["Patchwork Automaton", "Lightning Bolt", "Ichor Wellspring"]);
    s.force_permanent_on_battlefield(0, "Patchwork Automaton");
    let a = permanent_named(&s, "Patchwork Automaton");
    let well = force_new_card_in_hand(&mut s, 0, "Ichor Wellspring");
    s.set_player_mana_pool(0, "2");
    cast_card(&mut s, well);
    settle(&mut s);
    assert_eq!(counters_of(&s, a, CounterKind::PlusOnePlusOne), 1);

    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.set_player_mana_pool(0, "R");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(
        counters_of(&s, a, CounterKind::PlusOnePlusOne),
        1,
        "nonartifact spells do not trigger Patchwork Automaton"
    );
}

/// Oni-Cult Anvil: sacrificing an artifact pings and gains; the first
/// artifact to leave on your turn makes one Construct, once each turn.
#[test]
fn oni_cult_anvil_sacrifices_artifacts_for_drain_and_a_single_construct() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::card_of,
        play::{activate, select_card, settle},
    };
    let mut s = five_color_setup(&["Oni-Cult Anvil", "Ichor Wellspring", "Patchwork Automaton"]);
    let anvil = s.force_permanent_on_battlefield(0, "Oni-Cult Anvil");
    clear_summoning_sickness(&mut s, anvil);
    let well = s.force_permanent_on_battlefield(0, "Ichor Wellspring");
    let well_card = card_of(&s, well);
    activate(&mut s, anvil, 0);
    select_card(&mut s, well_card);
    settle(&mut s);
    assert_eq!(s.life(1), 19);
    assert_eq!(s.life(0), 21);
    assert_eq!(
        s.battlefield_permanents_named(0, "Construct Token").len(),
        1
    );
}

mod tatsunari_toad_rider {
    use crate::support::{game::five_color_setup, play::cast};

    /// The first enchantment spell makes Keimi; while a creature named Keimi
    /// is controlled, further enchantment spells make no second one, and
    /// Keimi itself drains for each enchantment cast.
    #[test]
    fn first_enchantment_makes_keimi_then_keimi_drains() {
        let mut s = five_color_setup(&[
            "Tatsunari, Toad Rider",
            "Kumano Faces Kakkazan",
            "Michiko's Reign of Truth",
        ]);
        s.force_permanent_on_battlefield(0, "Tatsunari, Toad Rider");
        s.set_player_mana_pool(0, "RRWW");
        cast(&mut s, "Kumano Faces Kakkazan");
        super::settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Keimi").len(), 1);
        let opp = s.life(1);
        cast(&mut s, "Michiko's Reign of Truth");
        super::settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Keimi").len(), 1);
        assert_eq!(s.life(1), opp - 1);
        assert_eq!(s.life(0), 21);
    }

    /// The rewritten `{1}{G/U}` ability: Tatsunari and the targeted Frog can
    /// only be blocked by flying or reach creatures this turn.
    #[test]
    fn activation_restricts_blockers_to_flying_or_reach() {
        use crate::support::{
            game::clear_summoning_sickness,
            play::{activate, attack_with},
        };
        use managym::{agent::action::Action, flow::turn::StepKind, state::game_object::Target};
        let mut s = five_color_setup(&[
            "Tatsunari, Toad Rider",
            "Kumano Faces Kakkazan",
            "Gray Ogre",
            "Serra Angel",
        ]);
        s.game_mut().skip_trivial = false;
        let tatsunari = s.force_permanent_on_battlefield(0, "Tatsunari, Toad Rider");
        clear_summoning_sickness(&mut s, tatsunari);
        s.set_player_mana_pool(0, "RRWW");
        cast(&mut s, "Kumano Faces Kakkazan");
        super::settle(&mut s);
        let keimi = s.battlefield_permanents_named(0, "Keimi")[0];
        clear_summoning_sickness(&mut s, keimi);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let angel = s.force_permanent_on_battlefield(1, "Serra Angel");
        s.set_player_mana_pool(0, "1U");
        activate(&mut s, tatsunari, 0);
        assert!(s.choose_target(Target::Permanent(keimi)));
        super::settle(&mut s);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, tatsunari);
        s.advance_to_step(StepKind::DeclareBlockers);
        let blockers: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::DeclareBlocker {
                    blocker,
                    attacker: Some(_),
                    ..
                } => Some(*blocker),
                _ => None,
            })
            .collect();
        assert!(blockers.contains(&angel));
        assert!(!blockers.contains(&ogre));
    }
}

/// Tamiyo's Safekeeping protects any permanent you control, gains 2 life, and
/// cannot target an opponent's permanent.
#[test]
fn tamiyos_safekeeping_protects_a_noncreature_permanent_and_gains_two() {
    use crate::support::{
        game::five_color_setup,
        inspect::keywords,
        play::{cast, settle},
    };
    use managym::state::{card::Keyword, game_object::Target};
    let mut s = five_color_setup(&["Tamiyo's Safekeeping", "Gray Ogre", "Plains"]);
    let land = s.force_permanent_on_battlefield(0, "Plains");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Tamiyo's Safekeeping");
    assert!(!s.choose_target(Target::Permanent(theirs)));
    assert!(s.choose_target(Target::Permanent(land)));
    settle(&mut s);
    assert!(keywords(&s, land).has(Keyword::Hexproof));
    assert!(keywords(&s, land).has(Keyword::Indestructible));
    s.assert_life(0, 22);
}

/// Ruling 2022-02-18 (e8f751e27096): the discarded card is a legal target of
/// the reflexive trigger, which goes on the stack after the discard.
#[test]
fn the_restoration_of_eiganjo_chapter_two_can_return_the_card_it_discarded() {
    use crate::support::{
        game::five_color_setup,
        play::{reach_chapter, resolve_top},
    };
    let mut s = five_color_setup(&[
        "The Restoration of Eiganjo",
        "Savannah Lions",
        "Lightning Bolt",
    ]);
    let saga = s.force_permanent_on_battlefield(0, "The Restoration of Eiganjo");
    let lions = crate::support::game::force_new_card_in_hand(&mut s, 0, "Savannah Lions");
    reach_chapter(&mut s, saga, 2);
    resolve_top(&mut s);
    crate::support::play::choose_mode(&mut s, 0);
    crate::support::play::select_card(&mut s, lions);
    // The reflexive trigger is on the stack and the discarded card (new object
    // in the graveyard) is its only target.
    let offered: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            managym::agent::action::Action::ChooseTarget { target, .. } => Some(*target),
            _ => None,
        })
        .collect();
    assert_eq!(offered.len(), 1);
    assert!(matches!(
        offered[0],
        managym::state::game_object::Target::GraveyardCard(_)
    ));
    assert!(s.choose_target(offered[0]));
    resolve_top(&mut s);
    assert!(s.battlefield_permanents_named(0, "Savannah Lions").len() == 1);
}

/// CR 712.14: The Restoration of Eiganjo's chapter III returns it as Architect
/// of Restoration, a 3/4 vigilance creature.
#[test]
fn the_restoration_of_eiganjo_transforms_into_architect_of_restoration() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, permanent_named},
        play::enter_and_settle,
    };
    use managym::state::card::CardType;
    let mut s = five_color_setup(&["The Restoration of Eiganjo"]);
    enter_and_settle(&mut s, "The Restoration of Eiganjo");
    let permanent = permanent_named(&s, "The Restoration of Eiganjo");
    s.game_mut()
        .transform_permanent(permanent, managym::flow::zones::TransformCause::Instruction);
    let object = card_of(&s, permanent);
    assert_eq!(s.game().state[object].name, "Architect of Restoration");
    assert!(s
        .game()
        .characteristics(permanent)
        .types
        .types
        .contains(&CardType::Creature));
}

const MARCH_OF_RECKLESS_JOY: &str = "March of Reckless Joy";

/// Cast March of Reckless Joy for `x`, exiling nothing from hand, with
/// `exiled` on top of the library, and resolve it. Returns the exiled cards.
fn resolve_reckless_joy(s: &mut Scenario, x: usize, exiled: &[&str]) -> Vec<ObjectId> {
    use crate::support::{game::pin_top, play::cast};
    let top = pin_top(s, exiled);
    s.set_player_mana_pool(0, &format!("{x}R"));
    cast(s, MARCH_OF_RECKLESS_JOY);
    choose_mode(s, x);
    settle(s);
    top
}

fn cast_exiled(s: &mut Scenario, card: ObjectId, pool: &str) {
    s.set_player_mana_pool(0, pool);
    crate::support::play::cast_card(s, card);
    settle(s);
}

// CR 601.2a: the grants of one March share two plays; ruling 2022-02-18: the
// cards are chosen as they are played, not at resolution.
#[test]
fn march_of_reckless_joy_allows_two_plays_of_the_exiled_cards() {
    use crate::support::inspect::zone_of;
    let mut s = five_color_setup(&[MARCH_OF_RECKLESS_JOY, "Savannah Lions"]);
    let lions = resolve_reckless_joy(&mut s, 3, &["Savannah Lions"; 3]);
    s.assert_zone_size(0, ZoneType::Exile, 3);
    for card in &lions {
        assert!(castable_with_pool(&mut s, "W", *card));
    }
    cast_exiled(&mut s, lions[2], "W");
    assert!(
        castable_with_pool(&mut s, "W", lions[0]),
        "one play is left"
    );
    cast_exiled(&mut s, lions[0], "W");
    assert_eq!(zone_of(&s, lions[0]), Some(ZoneType::Battlefield));
    assert!(
        !castable_with_pool(&mut s, "W", lions[1]),
        "both plays are used"
    );
}

// A land play spends one of the two plays (unlike XMage, which counts only
// casts) and the quota does not reset on the next turn (unlike Forge).
#[test]
fn march_of_reckless_joy_counts_land_plays_across_both_turns() {
    use crate::support::inspect::can_play_land;
    let mut s = five_color_setup(&[MARCH_OF_RECKLESS_JOY, "Forest", "Savannah Lions"]);
    let top = resolve_reckless_joy(&mut s, 3, &["Forest", "Savannah Lions", "Savannah Lions"]);
    assert!(can_play_land(&s, top[0]));
    s.game_mut().scenario_refresh_priority().unwrap();
    let forest = crate::support::inspect::now(&s, top[0]);
    choose(
        &mut s,
        |a| matches!(a, Action::PlayLand { object, .. } if *object == forest),
    );
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    cast_exiled(&mut s, top[1], "W");
    assert!(
        !castable_with_pool(&mut s, "W", top[2]),
        "a land and a spell used both plays"
    );
}

// The grants end with the controller's next turn.
#[test]
fn march_of_reckless_joy_cards_stay_exiled_after_the_next_turn() {
    let mut s = five_color_setup(&[MARCH_OF_RECKLESS_JOY, "Savannah Lions"]);
    let lions = resolve_reckless_joy(&mut s, 2, &["Savannah Lions"; 2]);
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(
        castable_with_pool(&mut s, "W", lions[0]),
        "still playable next turn"
    );
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(!castable_with_pool(&mut s, "W", lions[0]));
    assert!(!castable_with_pool(&mut s, "W", lions[1]));
}

// Each resolution issues its own group of two plays.
#[test]
fn march_of_reckless_joy_groups_are_independent() {
    let mut s = five_color_setup(&[MARCH_OF_RECKLESS_JOY, "Savannah Lions"]);
    let first = resolve_reckless_joy(&mut s, 2, &["Savannah Lions"; 2]);
    let second = resolve_reckless_joy(&mut s, 2, &["Savannah Lions"; 2]);
    cast_exiled(&mut s, first[0], "W");
    cast_exiled(&mut s, first[1], "W");
    assert!(castable_with_pool(&mut s, "W", second[0]));
    cast_exiled(&mut s, second[0], "W");
    assert!(castable_with_pool(&mut s, "W", second[1]));
}

// Observation: two plays left, then only one.
#[test]
fn march_of_reckless_joy_projects_the_group_remaining() {
    use managym::{agent::observation::Observation, state::game_object::PlayerId};
    let mut s = five_color_setup(&[MARCH_OF_RECKLESS_JOY, "Savannah Lions"]);
    let lions = resolve_reckless_joy(&mut s, 3, &["Savannah Lions"; 3]);
    let plays = |s: &Scenario| {
        let view = Observation::for_player(s.game(), PlayerId(0));
        view.agent_cards
            .iter()
            .filter(|c| c.zone == ZoneType::Exile)
            .flat_map(|c| &c.cast_permissions)
            .map(|p| (p.one_of, p.group_plays))
            .collect::<Vec<_>>()
    };
    assert_eq!(plays(&s), vec![(false, Some(2)); 3]);
    cast_exiled(&mut s, lions[1], "W");
    assert_eq!(plays(&s), vec![(true, None); 2]);
}

// Oracle: exactly the top X cards are exiled, X = 0 exiles nothing, and the
// spell is an instant (castable outside a main phase).
#[test]
fn march_of_reckless_joy_exiles_exactly_x_cards_at_instant_speed() {
    let mut s = five_color_setup(&[MARCH_OF_RECKLESS_JOY, "Savannah Lions"]);
    let top = resolve_reckless_joy(&mut s, 2, &["Savannah Lions"; 3]);
    assert_eq!(top.len(), 3);
    s.assert_zone_size(0, ZoneType::Exile, 2);
    let mut s = five_color_setup(&[MARCH_OF_RECKLESS_JOY]);
    resolve_reckless_joy(&mut s, 0, &[]);
    s.assert_zone_size(0, ZoneType::Exile, 0);
    assert!(s.game().state.cast_permissions.is_empty());
    let mut s = five_color_setup(&[MARCH_OF_RECKLESS_JOY]);
    let march = crate::support::game::force_new_card_in_hand(&mut s, 0, MARCH_OF_RECKLESS_JOY);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    assert!(castable_with_pool(&mut s, "R", march));
}

// Ruling 2022-02-18: on the stack the mana value is the chosen X plus 1.
#[test]
fn march_of_reckless_joy_mana_value_is_x_plus_one_on_the_stack() {
    use crate::support::{inspect::stack_spell_card, play::cast};
    let mut s = five_color_setup(&[MARCH_OF_RECKLESS_JOY]);
    s.set_player_mana_pool(0, "3R");
    cast(&mut s, MARCH_OF_RECKLESS_JOY);
    choose_mode(&mut s, 3);
    let spell = stack_spell_card(&s, MARCH_OF_RECKLESS_JOY);
    assert_eq!(s.game().state[spell].mana_value_with_x(3), 4);
}

// Ruling 2022-02-18: exiling more red cards than needed is allowed, but the
// cost never drops below {R}.
#[test]
fn march_of_reckless_joy_cost_reduction_cannot_remove_the_red_mana() {
    use crate::support::{
        game::{clear_hand, force_new_card_in_hand},
        inspect::zone_of,
        play::{cast, select_card},
    };
    let mut s = five_color_setup(&[MARCH_OF_RECKLESS_JOY, "Lightning Bolt", "Savannah Lions"]);
    clear_hand(&mut s, 0);
    let bolts: Vec<_> = (0..2)
        .map(|_| force_new_card_in_hand(&mut s, 0, "Lightning Bolt"))
        .collect();
    crate::support::game::pin_top(&mut s, &["Savannah Lions"; 2]);
    s.set_player_mana_pool(0, "R");
    cast(&mut s, MARCH_OF_RECKLESS_JOY);
    choose_mode(&mut s, 2);
    choose_mode(&mut s, 2);
    for &bolt in &bolts {
        select_card(&mut s, bolt);
    }
    for &bolt in &bolts {
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
    }
    crate::support::play::pay_rest(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Exile, 4);
}

#[test]
fn march_of_reckless_joy_prices_each_x_with_only_the_other_red_cards() {
    use crate::support::{
        game::{clear_hand, force_new_card_in_hand},
        play::cast_card,
    };
    let thalia = "Thalia, Guardian of Thraben";
    for (red, mixed, tax) in [(0, false, 0), (2, false, 0), (2, true, 1)] {
        let mut s = five_color_setup(&[
            MARCH_OF_RECKLESS_JOY,
            "Lightning Bolt",
            "Shock",
            "Savannah Lions",
            thalia,
        ]);
        clear_hand(&mut s, 0);
        let march = force_new_card_in_hand(&mut s, 0, MARCH_OF_RECKLESS_JOY);
        let eligible: Vec<_> = ["Lightning Bolt", "Shock"]
            .into_iter()
            .take(red)
            .map(|name| force_new_card_in_hand(&mut s, 0, name))
            .collect();
        if mixed {
            force_new_card_in_hand(&mut s, 0, "Savannah Lions");
        }
        if tax > 0 {
            s.force_permanent_on_battlefield(1, thalia);
        }
        assert!(!castable_with_pool(&mut s, "8", march));
        s.set_player_mana_pool(0, "2R");
        cast_card(&mut s, march);
        let counts = |x: usize| (0..=red).filter(move |n| x + tax <= 2 + 2 * n);
        let xs: Vec<_> = (0..=255).filter(|&x| counts(x).next().is_some()).collect();
        assert_eq!(march_modes(&mut s), xs);
        if red > 0 {
            choose_mode(&mut s, 1);
            assert_eq!(march_modes(&mut s), counts(1).collect::<Vec<_>>());
            choose_mode(&mut s, 1);
            let choices: Vec<_> = s
                .action_space()
                .actions
                .iter()
                .map(|action| match action {
                    Action::SelectCard { object, .. } => *object,
                    other => panic!("expected an exile choice, got {other:?}"),
                })
                .collect();
            assert_eq!(choices, eligible);
        }
    }
}

#[test]
fn march_of_reckless_joy_cannot_exile_a_spirit_guide_for_both_mana_and_reduction() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::zone_of,
        play::{cast_card, choose, pay_rest, select_card},
    };
    for (pool, max_x, count) in [("", 0, 0), ("1", 1, 0), ("R", 2, 1)] {
        let mut s = five_color_unfunded_setup(&[MARCH_OF_RECKLESS_JOY, "Simian Spirit Guide"]);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Manual;
        let march = force_new_card_in_hand(&mut s, 0, MARCH_OF_RECKLESS_JOY);
        let guide = force_new_card_in_hand(&mut s, 0, "Simian Spirit Guide");
        s.set_player_mana_pool(0, pool);
        cast_card(&mut s, march);
        assert_eq!(march_modes(&mut s), (0..=max_x).collect::<Vec<_>>());
        choose_mode(&mut s, max_x);
        // A sole payable count goes straight to the corresponding payment.
        if count == 0 {
            choose(
                &mut s,
                |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == guide),
            );
        } else {
            select_card(&mut s, guide);
        }
        pay_rest(&mut s);
        assert_eq!(zone_of(&s, guide), Some(ZoneType::Exile));
        assert_eq!(s.game().state.stack_objects.len(), 1);
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    }
}
