//! Tests for cards filed in `src/wwk.rs`, in card order.
use crate::support::{
    game::{five_color_setup, force_new_card_in_hand, until_end_of_turn, Scenario},
    inspect::{card_of, hand, offered_cards_with_aliases, zone_of},
    play::{activate, bolt, cast_card, castable, choose_mode, select_card, settle},
};
use managym::agent::action::{Action, ActionSpaceKind, ActionType};
use managym::state::effect::Modification;
use managym::state::game_object::PlayerId;
use managym::state::target::Target;
use managym::state::zone::ZoneType;

/// Place every Kalastria trigger, targeting the opponent; return how many.
fn place_targeting_opponent(s: &mut crate::support::game::Scenario) -> usize {
    for _ in 0..20 {
        match s.action_space().kind {
            ActionSpaceKind::ChooseTarget => {
                assert!(s.choose_target(Target::Player(PlayerId(1))));
            }
            ActionSpaceKind::OrderTriggers => s.step_action(0),
            _ => break,
        }
    }
    s.game().state.stack_objects.len()
}

/// Kalastria Highborn's target player is announced as the trigger is put on
/// the stack (CR 603.3d), before the optional {B} is offered on resolution.
#[test]
fn kalastria_highborn_targets_before_offering_its_payment() {
    let mut s = five_color_setup(&["Kalastria Highborn", "Lightning Bolt"]);
    let highborn = s.force_permanent_on_battlefield(0, "Kalastria Highborn");
    bolt(&mut s, highborn);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert_eq!(place_targeting_opponent(&mut s), 1);
    s.set_player_mana_pool(0, "BBB");
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    let pending = s.game().clone();
    for pay in [true, false] {
        *s.game_mut() = pending.clone();
        if pay {
            assert!(s.take_action_by_type(ActionType::PayCost));
        } else {
            crate::support::play::choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        settle(&mut s);
        s.assert_life(1, if pay { 18 } else { 20 });
        s.assert_life(0, if pay { 22 } else { 20 });
    }
}

/// The Vampire test reads the dying creature as it last existed: a copy of
/// Kalastria and a creature granted Vampire trigger it; a Vampire whose
/// creature types were replaced does not.
#[test]
fn kalastria_highborn_reads_a_dying_creatures_last_known_types() {
    for (case, expected) in [("copy", 2), ("granted", 1), ("stripped", 0)] {
        let mut s = five_color_setup(&[
            "Kalastria Highborn",
            "Gray Ogre",
            "Stromkirk Bloodthief",
            "Lightning Bolt",
        ]);
        let highborn = s.force_permanent_on_battlefield(0, "Kalastria Highborn");
        let victim = match case {
            "copy" => {
                let island = s.force_permanent_on_battlefield(0, "Island");
                let original = s.game().state[card_of(&s, highborn)].clone();
                let copy = card_of(&s, island);
                s.game_mut().state[copy].become_copy_of(&original, &[]);
                island
            }
            "granted" => {
                let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
                until_end_of_turn(
                    &mut s,
                    ogre,
                    Modification::AddSubtypes(vec!["Vampire".into()]),
                );
                ogre
            }
            _ => {
                let thief = s.force_permanent_on_battlefield(0, "Stromkirk Bloodthief");
                until_end_of_turn(
                    &mut s,
                    thief,
                    Modification::SetCreatureTypes(vec!["Citizen".into()]),
                );
                thief
            }
        };
        bolt(&mut s, victim);
        assert_eq!(place_targeting_opponent(&mut s), expected, "{case}");
    }
}

/// Dragonmaster Outcast makes a 5/5 flying Dragon at its controller's
/// upkeep only while that player controls six or more lands.
#[test]
fn dragonmaster_outcast_makes_a_dragon_with_six_lands() {
    use crate::support::game::{five_color_setup, force_lands};
    use managym::{flow::turn::StepKind, state::card::Keyword};
    for (lands, dragons) in [(5, 0), (6, 1)] {
        let mut s = five_color_setup(&["Dragonmaster Outcast"]);
        s.force_permanent_on_battlefield(0, "Dragonmaster Outcast");
        let have = s.zone_size(0, managym::state::zone::ZoneType::Battlefield) - 1;
        force_lands(&mut s, 0, "Mountain", lands - have.min(lands));
        force_lands(&mut s, 1, "Forest", 6);
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Draw);
        let made = s.battlefield_permanents_named(0, "Dragon Token");
        assert_eq!(made.len(), dragons, "{lands} lands");
        if let Some(&dragon) = made.first() {
            let view = s.game().characteristics(dragon);
            assert_eq!((view.power, view.toughness), (5, 5));
            assert!(view.keywords.has(Keyword::Flying));
        }
    }
}

#[test]
fn foundations_grant_basilisk_collar() {
    use managym::state::card::Keyword;
    crate::check_attachment_grant(
        "Basilisk Collar",
        Some("2"),
        (2, 2),
        &[Keyword::Deathtouch, Keyword::Lifelink],
    );
}

#[test]
fn foundations_5f_pulse_tracker() {
    use managym::flow::turn::StepKind;
    let (mut s, ..) = crate::attack_and_resolve("Pulse Tracker");
    assert_eq!((s.life(0), s.life(1)), (20, 19));
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!((s.life(0), s.life(1)), (20, 18));
}

fn eye_of_ugin_setup() -> Scenario {
    five_color_setup(&[
        "Eye of Ugin",
        "Void Winnower",
        "Three Tree Mascot",
        "Taurean Mauler",
        "Shivan Dragon",
        "Sol Ring",
        "Consign to Memory",
    ])
}

/// "Colorless Eldrazi spells you cast cost {2} less": Void Winnower
/// ({9}) is castable from seven mana and the changeling Three Tree
/// Mascot ({2}, every creature type) from none. Colorless Sol Ring and
/// red Shivan Dragon are not reduced, nor are the opponent's spells.
/// The discounted Winnower is still a colorless spell Consign to Memory
/// can counter.
#[test]
fn eye_of_ugin_reduces_only_your_colorless_eldrazi_spells() {
    let mut s = eye_of_ugin_setup();
    let winnower = force_new_card_in_hand(&mut s, 0, "Void Winnower");
    s.set_player_mana_pool(0, "7");
    assert!(!castable(&mut s, winnower), "no Eye yet");
    s.force_permanent_on_battlefield(0, "Eye of Ugin");
    assert!(castable(&mut s, winnower));

    s.set_player_mana_pool(0, "");
    let mascot = force_new_card_in_hand(&mut s, 0, "Three Tree Mascot");
    let sol_ring = force_new_card_in_hand(&mut s, 0, "Sol Ring");
    assert!(castable(&mut s, mascot));
    assert!(!castable(&mut s, sol_ring));
    s.set_player_mana_pool(0, "2RR");
    let dragon = force_new_card_in_hand(&mut s, 0, "Shivan Dragon");
    assert!(!castable(&mut s, dragon));
    let mauler = force_new_card_in_hand(&mut s, 0, "Taurean Mauler");
    s.set_player_mana_pool(0, "R");
    assert!(!castable(&mut s, mauler), "colored changeling");
    s.game_mut().state[mauler].color_override = Some(Default::default());
    assert!(
        castable(&mut s, mauler),
        "colorless changeling with a red cost"
    );

    let mut theirs = eye_of_ugin_setup();
    theirs.force_permanent_on_battlefield(1, "Eye of Ugin");
    let winnower_mine = force_new_card_in_hand(&mut theirs, 0, "Void Winnower");
    theirs.set_player_mana_pool(0, "7");
    assert!(!castable(&mut theirs, winnower_mine), "the opponent's Eye");

    s.set_player_mana_pool(0, "7");
    cast_card(&mut s, winnower);
    let consign = force_new_card_in_hand(&mut s, 1, "Consign to Memory");
    s.pass_priority();
    cast_card(&mut s, consign);
    choose_mode(&mut s, 0);
    assert!(
        s.choose_target(Target::StackSpell(crate::support::inspect::now(
            &s, winnower
        )))
    );
    settle(&mut s);
    assert_eq!(zone_of(&s, winnower), Some(ZoneType::Graveyard));
}

/// "{7}, {T}: Search your library for a colorless creature card":
/// the search uses cards' current colors, not their printed mana costs.
#[test]
fn eye_of_ugin_tutors_a_colorless_creature_card() {
    let mut s = eye_of_ugin_setup();
    let eye = s.force_permanent_on_battlefield(0, "Eye of Ugin");
    s.set_player_mana_pool(0, "");
    s.allow_priority_floats();
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!s.action_space().actions.iter().any(|action| matches!(
        action, Action::ActivateAbility { permanent, .. } | Action::TapForMana { permanent, .. }
            if *permanent == eye
    )));
    // Use one real library card's effective color to model a color-changing effect.
    for card in crate::support::inspect::library(&s, 0) {
        if s.game().state[card].name == "Shivan Dragon" {
            s.game_mut().state[card].color_override = Some(Default::default());
        }
    }
    s.set_player_mana_pool(0, "7");
    activate(&mut s, eye, 0);
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "the tutor is not a mana ability"
    );
    s.pass_priority();
    s.pass_priority();
    let offered = offered_cards_with_aliases(&s);
    let mut names: Vec<String> = offered
        .iter()
        .map(|&card| s.game().state[card].name.to_string())
        .collect();
    names.sort();
    names.dedup();
    assert_eq!(
        names,
        ["Shivan Dragon", "Three Tree Mascot", "Void Winnower"]
    );
    let winnower = *offered
        .iter()
        .find(|&&card| s.game().state[card].name == "Void Winnower")
        .unwrap();
    select_card(&mut s, winnower);
    settle(&mut s);
    assert_eq!(zone_of(&s, winnower), Some(ZoneType::Hand));
    assert_eq!(hand(&s, 0).len(), 1);
}

#[test]
fn kalastria_highborn_counts_simultaneous_deaths_but_cannot_pay_for_an_illegal_target() {
    use crate::support::play::{cast, resolve_top, settle, spend_colorless};

    let mut s = five_color_setup(&[
        "Kalastria Highborn",
        "Stromkirk Bloodthief",
        "Day of Judgment",
        "Crystal Barricade",
    ]);
    for name in ["Kalastria Highborn", "Stromkirk Bloodthief"] {
        s.force_permanent_on_battlefield(0, name);
    }
    cast(&mut s, "Day of Judgment");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(place_targeting_opponent(&mut s), 2);

    s.force_permanent_on_battlefield(1, "Crystal Barricade");
    s.set_player_mana_pool(0, "BB");
    for _ in 0..2 {
        resolve_top(&mut s);
        assert_eq!(
            s.action_space().kind,
            ActionSpaceKind::Priority,
            "no PayOrNot"
        );
    }
    settle(&mut s);
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
    s.assert_life(0, 20);
    s.assert_life(1, 20);
}

/// Nature's Claim destroys the artifact and its controller, not the caster,
/// gains 4 life.
#[test]
fn natures_claim_gives_the_destroyed_permanents_controller_four_life() {
    let mut s = five_color_setup(&["Nature's Claim", "Sol Ring"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let card = card_of(&s, ring);
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::cast_owned(&mut s, "Nature's Claim");
    assert!(s.choose_target(Target::Permanent(ring)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    s.assert_life(1, 24);
    s.assert_life(0, 20);
}

/// If the target is illegal on resolution the spell does nothing: no life.
#[test]
fn natures_claim_with_an_illegal_target_gains_no_life() {
    use crate::support::game::until_end_of_turn;
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
    };
    let mut s = five_color_setup(&["Nature's Claim", "Sol Ring"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::cast_owned(&mut s, "Nature's Claim");
    assert!(s.choose_target(Target::Permanent(ring)));
    until_end_of_turn(
        &mut s,
        ring,
        Modification::AddKeywords(Keywords::of(&[Keyword::Hexproof])),
    );
    settle(&mut s);
    assert!(s.game().state.permanents[ring].is_some());
    s.assert_life(1, 20);
}

#[test]
fn celestial_colonnade_enters_tapped_and_pays_either_color() {
    crate::support::play::tapped_dual_land_pays_either_color(
        "Celestial Colonnade",
        "WU",
        |_, _| {},
    );
}

/// 2015-08-25 and 2010-03-01 rulings: colorless until animated, still a land,
/// and no creature entered the battlefield.
#[test]
fn celestial_colonnade_becomes_an_elemental_until_end_of_turn() {
    crate::support::play::manland_becomes_an_elemental(
        "Celestial Colonnade",
        "3WU",
        (4, 4),
        &[
            managym::state::mana::Color::White,
            managym::state::mana::Color::Blue,
        ],
        &[
            managym::state::card::Keyword::Flying,
            managym::state::card::Keyword::Vigilance,
        ],
    );
}

#[test]
fn celestial_colonnade_summoning_sickness_binds_once_it_is_a_creature() {
    crate::support::play::manland_summoning_sickness("Celestial Colonnade", 1, "3WU");
}

#[test]
fn stirring_wildwood_enters_tapped_and_pays_either_color() {
    crate::support::play::tapped_dual_land_pays_either_color("Stirring Wildwood", "GW", |_, _| {});
}

/// 2015-08-25 and 2010-03-01 rulings: colorless until animated, still a land,
/// and no creature entered the battlefield.
#[test]
fn stirring_wildwood_becomes_an_elemental_until_end_of_turn() {
    crate::support::play::manland_becomes_an_elemental(
        "Stirring Wildwood",
        "1WG",
        (3, 4),
        &[
            managym::state::mana::Color::Green,
            managym::state::mana::Color::White,
        ],
        &[managym::state::card::Keyword::Reach],
    );
}

#[test]
fn stirring_wildwood_summoning_sickness_binds_once_it_is_a_creature() {
    crate::support::play::manland_summoning_sickness("Stirring Wildwood", 1, "1WG");
}

#[test]
fn creeping_tar_pit_enters_tapped_and_pays_either_color() {
    crate::support::play::tapped_dual_land_pays_either_color("Creeping Tar Pit", "UB", |_, _| {});
}

/// 2015-08-25 and 2010-03-01 rulings: colorless until animated, still a land,
/// and no creature entered the battlefield.
#[test]
fn creeping_tar_pit_becomes_an_elemental_until_end_of_turn() {
    crate::support::play::manland_becomes_an_elemental(
        "Creeping Tar Pit",
        "1UB",
        (3, 2),
        &[
            managym::state::mana::Color::Blue,
            managym::state::mana::Color::Black,
        ],
        &[],
    );
}

#[test]
fn creeping_tar_pit_summoning_sickness_binds_once_it_is_a_creature() {
    crate::support::play::manland_summoning_sickness("Creeping Tar Pit", 1, "1UB");
}

#[test]
fn lavaclaw_reaches_enters_tapped_and_pays_either_color() {
    crate::support::play::tapped_dual_land_pays_either_color("Lavaclaw Reaches", "BR", |_, _| {});
}

/// 2015-08-25 and 2010-03-01 rulings: colorless until animated, still a land,
/// and no creature entered the battlefield.
#[test]
fn lavaclaw_reaches_becomes_an_elemental_until_end_of_turn() {
    crate::support::play::manland_becomes_an_elemental(
        "Lavaclaw Reaches",
        "1BR",
        (2, 2),
        &[
            managym::state::mana::Color::Black,
            managym::state::mana::Color::Red,
        ],
        &[],
    );
}

#[test]
fn lavaclaw_reaches_summoning_sickness_binds_once_it_is_a_creature() {
    crate::support::play::manland_summoning_sickness("Lavaclaw Reaches", 1, "1BR");
}

#[test]
fn raging_ravine_enters_tapped_and_pays_either_color() {
    crate::support::play::tapped_dual_land_pays_either_color("Raging Ravine", "RG", |_, _| {});
}

/// 2015-08-25 and 2010-03-01 rulings: colorless until animated, still a land,
/// and no creature entered the battlefield.
#[test]
fn raging_ravine_becomes_an_elemental_until_end_of_turn() {
    crate::support::play::manland_becomes_an_elemental(
        "Raging Ravine",
        "2RG",
        (3, 3),
        &[
            managym::state::mana::Color::Red,
            managym::state::mana::Color::Green,
        ],
        &[],
    );
}

#[test]
fn raging_ravine_summoning_sickness_binds_once_it_is_a_creature() {
    crate::support::play::manland_summoning_sickness("Raging Ravine", 1, "2RG");
}

/// 2018-12-07 ruling: tapping an attacking Colonnade for mana leaves it
/// attacking.
#[test]
fn celestial_colonnade_tapped_for_mana_keeps_attacking() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        play::{animate_land, attack_with, pass_until, tap_for_mana},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_unfunded_setup(&["Celestial Colonnade", "Sol Ring"]);
    let land = s.force_permanent_on_battlefield(0, "Celestial Colonnade");
    clear_summoning_sickness(&mut s, land);
    s.force_permanent_on_battlefield(0, "Sol Ring");
    animate_land(&mut s, land, 1, "3WU");
    s.allow_priority_floats();
    pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::DeclareAttacker,
    );
    attack_with(&mut s, land);
    tap_for_mana(&mut s, land);
    assert!(s.game().state.permanents[land].as_ref().unwrap().tapped);
    s.advance_to_step(StepKind::PostcombatMain);
    s.assert_life(1, 16);
}

/// 2018-12-07 ruling: a vigilant Colonnade can tap for the cost of its own
/// attack and still attacks.
#[test]
fn celestial_colonnade_pays_its_own_attack_cost() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        play::{animate_land, attack_with, pass_until, pay_rest},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_unfunded_setup(&[
        "Celestial Colonnade",
        "Dáin, Lord of the Iron Hills",
        "Sol Ring",
        "Sol Ring",
    ]);
    let land = s.force_permanent_on_battlefield(0, "Celestial Colonnade");
    clear_summoning_sickness(&mut s, land);
    for name in ["Dáin, Lord of the Iron Hills", "Sol Ring", "Sol Ring"] {
        s.force_permanent_on_battlefield(1, name);
    }
    animate_land(&mut s, land, 1, "3WU");
    pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::DeclareAttacker,
    );
    attack_with(&mut s, land);
    pay_rest(&mut s);
    assert!(s.game().state.permanents[land].as_ref().unwrap().tapped);
    s.advance_to_step(StepKind::PostcombatMain);
    s.assert_life(1, 16);
}

#[test]
fn creeping_tar_pit_cannot_be_blocked_once_animated() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{animate_land, attack_with, pass_until},
    };
    use managym::{agent::action::Action, flow::turn::StepKind};

    let mut s = five_color_setup(&["Creeping Tar Pit", "Giant Spider"]);
    let pit = s.force_permanent_on_battlefield(0, "Creeping Tar Pit");
    clear_summoning_sickness(&mut s, pit);
    s.force_permanent_on_battlefield(1, "Giant Spider");
    animate_land(&mut s, pit, 1, "1UB");
    pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::DeclareAttacker,
    );
    attack_with(&mut s, pit);
    for _ in 0..6 {
        if s.current_step() == StepKind::PostcombatMain {
            break;
        }
        assert!(
            !s.action_space().actions.iter().any(|a| matches!(
                a,
                Action::DeclareBlocker {
                    attacker: Some(_),
                    ..
                }
            )),
            "no block is offered"
        );
        s.advance_default_action();
    }
    s.assert_life(1, 17);
}

#[test]
fn lavaclaw_reaches_pumps_its_power_by_x() {
    use crate::support::{
        game::five_color_setup,
        play::{activate, animate_land, choose_mode},
    };

    let mut s = five_color_setup(&["Lavaclaw Reaches"]);
    let land = s.force_permanent_on_battlefield(0, "Lavaclaw Reaches");
    animate_land(&mut s, land, 1, "1BR");
    s.set_player_mana_pool(0, "3");
    activate(&mut s, land, 2);
    choose_mode(&mut s, 3);
    crate::support::play::settle(&mut s);
    assert_eq!(s.game().characteristics(land).pt(), (5, 2));
}

/// 2025-07-25 rulings: each activation grants another trigger, and the
/// counters stay on the land after it stops being a creature.
#[test]
fn raging_ravine_triggers_once_per_activation_and_keeps_counters() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::counters_of,
        play::{animate_land, attack_with, pass_until},
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};

    for activations in [1, 2] {
        let mut s = five_color_setup(&["Raging Ravine"]);
        let ravine = s.force_permanent_on_battlefield(0, "Raging Ravine");
        clear_summoning_sickness(&mut s, ravine);
        for _ in 0..activations {
            animate_land(&mut s, ravine, 1, "2RG");
        }
        pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::DeclareAttacker,
        );
        attack_with(&mut s, ravine);
        s.advance_to_step(StepKind::PostcombatMain);
        s.assert_life(1, 17 - activations);
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert!(!s.game().characteristics(ravine).is_creature());
        assert_eq!(
            counters_of(&s, ravine, CounterKind::PlusOnePlusOne),
            activations
        );
    }
}

/// CR 305.7: Magus removes the Ravine's printed abilities, not the creature it
/// already became or the trigger an effect granted it.
#[test]
fn raging_ravine_animated_before_magus_keeps_its_granted_trigger() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::counters_of,
        play::{animate_land, attack_with, offers_ability, pass_until},
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};

    let mut s = five_color_setup(&["Raging Ravine", "Magus of the Moon"]);
    let ravine = s.force_permanent_on_battlefield(0, "Raging Ravine");
    clear_summoning_sickness(&mut s, ravine);
    animate_land(&mut s, ravine, 1, "2RG");
    s.force_permanent_on_battlefield(0, "Magus of the Moon");
    let view = s.game().characteristics(ravine);
    assert!(view.is_creature() && view.has_subtype("Mountain"));
    assert_eq!(view.pt(), (3, 3));
    drop(view);
    s.set_player_mana_pool(0, "2RG");
    assert!(
        !offers_ability(&mut s, ravine, 1),
        "printed ability is gone"
    );
    pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::DeclareAttacker,
    );
    attack_with(&mut s, ravine);
    s.advance_to_step(StepKind::PostcombatMain);
    assert_eq!(counters_of(&s, ravine, CounterKind::PlusOnePlusOne), 1);
}

/// Whether the blocker declaration offers any block at all.
fn block_offered(s: &Scenario) -> bool {
    s.action_space().kind == ActionSpaceKind::DeclareBlocker
        && s.action_space().actions.iter().any(|a| {
            matches!(
                a,
                Action::DeclareBlocker {
                    attacker: Some(_),
                    ..
                }
            )
        })
}

/// CR 702.14c, ruling 2010-02-01: islandwalk reads the defending player's
/// lands' subtypes, so a typed nonbasic Island or a land turned into an
/// Island counts, while a land that merely makes {U}, an Island turned into
/// another land type, a phased-out Island, or the attacker's own Island does
/// not.
#[test]
fn thada_adel_islandwalk_follows_the_defenders_island_subtype() {
    use crate::support::game::until_end_of_turn;
    use managym::state::effect::Modification;
    #[derive(Clone, Copy)]
    enum Setup {
        Land(&'static str),
        Retyped,
        PhasedOut,
        OwnIsland,
    }
    for (setup, unblockable) in [
        (Setup::Land("Island"), true),
        (Setup::Land("Steam Vents"), true),
        (Setup::Retyped, true),
        (Setup::Land("Mountain"), false),
        (Setup::Land("Scalding Tarn"), false),
        (Setup::PhasedOut, false),
        (Setup::OwnIsland, false),
    ] {
        let mut s = five_color_setup(&[
            "Thada Adel, Acquisitor",
            "Bear Cub",
            "Island",
            "Steam Vents",
            "Mountain",
            "Scalding Tarn",
        ]);
        let thada = s.force_permanent_on_battlefield(0, "Thada Adel, Acquisitor");
        crate::support::game::clear_summoning_sickness(&mut s, thada);
        let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
        crate::support::game::clear_summoning_sickness(&mut s, cub);
        match setup {
            Setup::Land(name) => {
                s.force_permanent_on_battlefield(1, name);
            }
            Setup::Retyped => {
                let land = s.force_permanent_on_battlefield(1, "Mountain");
                until_end_of_turn(
                    &mut s,
                    land,
                    Modification::AddSubtypes(vec!["Island".into()]),
                );
            }
            Setup::PhasedOut => {
                let island = s.force_permanent_on_battlefield(1, "Island");
                s.game_mut().phase_out([island]);
            }
            Setup::OwnIsland => {
                s.force_permanent_on_battlefield(0, "Island");
            }
        }
        crate::support::play::pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        crate::support::play::attack_with(&mut s, thada);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareBlockers);
        assert_eq!(!block_offered(&s), unblockable);
    }
}

/// Thada Adel searches the damaged player's library: the artifact is exiled,
/// the library shuffled, and its controller may play the card this turn.
#[test]
fn thada_adel_searches_the_damaged_players_library_for_an_artifact() {
    use crate::support::{game::pin_library_top, inspect::zone_of};
    let mut s = five_color_setup(&["Thada Adel, Acquisitor", "Sol Ring", "Island"]);
    let thada = s.force_permanent_on_battlefield(0, "Thada Adel, Acquisitor");
    crate::support::game::clear_summoning_sickness(&mut s, thada);
    s.force_permanent_on_battlefield(1, "Island");
    let ring = pin_library_top(&mut s, 1, &["Sol Ring"])[0];
    crate::support::play::pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    crate::support::play::attack_with(&mut s, thada);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::CombatDamage);
    for _ in 0..6 {
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::SelectCard { .. }))
        {
            break;
        }
        s.pass_priority();
    }
    select_card(&mut s, ring);
    settle(&mut s);
    assert_eq!(zone_of(&s, ring), Some(ZoneType::Exile));
    assert!(
        s.game().state.events.iter().any(|e| matches!(
            e,
            managym::flow::event::GameEvent::LibrarySearched { player } if *player == PlayerId(0)
        )),
        "the controller searched"
    );
    s.advance_to_active_step(0, managym::flow::turn::StepKind::PostcombatMain);
    assert!(
        crate::support::play::castable_with_pool(&mut s, "1", ring),
        "may play the exiled artifact this turn"
    );
}

/// WotC ruling 2010-03-01 (Thada Adel): an artifact land found this way may be
/// played as a land, using the turn's one land drop.
#[test]
fn thada_adel_lets_its_controller_play_an_exiled_artifact_land() {
    use crate::support::{
        game::{force_new_card_in_hand, pin_library_top},
        inspect::{can_play_land, permanent_of, zone_of},
    };
    let mut s = five_color_setup(&["Thada Adel, Acquisitor", "Power Depot", "Island"]);
    let thada = s.force_permanent_on_battlefield(0, "Thada Adel, Acquisitor");
    crate::support::game::clear_summoning_sickness(&mut s, thada);
    s.force_permanent_on_battlefield(1, "Island");
    let depot = pin_library_top(&mut s, 1, &["Power Depot"])[0];
    crate::support::play::pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    crate::support::play::attack_with(&mut s, thada);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::CombatDamage);
    for _ in 0..6 {
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::SelectCard { .. }))
        {
            break;
        }
        s.pass_priority();
    }
    select_card(&mut s, depot);
    settle(&mut s);
    assert_eq!(zone_of(&s, depot), Some(ZoneType::Exile));
    s.advance_to_active_step(0, managym::flow::turn::StepKind::PostcombatMain);
    let island = force_new_card_in_hand(&mut s, 0, "Island");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        can_play_land(&s, depot),
        "the exiled artifact land is playable"
    );
    let live = crate::support::inspect::now(&s, depot);
    let index = s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::PlayLand { object, .. } if *object == live))
        .unwrap();
    s.step_action(index);
    settle(&mut s);
    assert!(permanent_of(&s, depot).is_some());
    assert!(!can_play_land(&s, island), "it used the turn's land drop");
}

/// Thada Adel's search happens even with no artifact to find, and a card
/// that goes unplayed stays exiled when the turn ends.
#[test]
fn thada_adel_searches_without_an_artifact_and_unplayed_cards_stay_exiled() {
    use crate::support::{game::pin_library_top, inspect::zone_of};
    let searched = |s: &crate::support::game::Scenario| {
        s.game().state.events.iter().any(|e| {
            matches!(
                e,
                managym::flow::event::GameEvent::LibrarySearched { player } if *player == PlayerId(0)
            )
        })
    };
    for artifact in [false, true] {
        let mut s = five_color_setup(&["Thada Adel, Acquisitor", "Sol Ring", "Island"]);
        let thada = s.force_permanent_on_battlefield(0, "Thada Adel, Acquisitor");
        crate::support::game::clear_summoning_sickness(&mut s, thada);
        s.force_permanent_on_battlefield(1, "Island");
        let top = pin_library_top(&mut s, 1, &[if artifact { "Sol Ring" } else { "Island" }])[0];
        crate::support::play::pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        crate::support::play::attack_with(&mut s, thada);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::CombatDamage);
        for _ in 0..6 {
            if searched(&s)
                || s.action_space()
                    .actions
                    .iter()
                    .any(|a| matches!(a, Action::SelectCard { .. }))
            {
                break;
            }
            s.pass_priority();
        }
        if artifact {
            select_card(&mut s, top);
        }
        settle(&mut s);
        assert!(searched(&s), "the search happens even with no artifact");
        if artifact {
            s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
            assert_eq!(
                zone_of(&s, top),
                Some(ZoneType::Exile),
                "unplayed card stays exiled"
            );
        } else {
            assert_eq!(zone_of(&s, top), Some(ZoneType::Library));
        }
    }
}

#[test]
fn natures_claim_gains_life_even_when_indestructible_prevents_destruction() {
    let mut s = five_color_setup(&["Nature's Claim", "Captain America's Shield"]);
    let shield = s.force_permanent_on_battlefield(0, "Captain America's Shield");
    let claim = crate::support::play::cast(&mut s, "Nature's Claim");
    assert!(s.choose_target(Target::Permanent(shield)));
    settle(&mut s);
    assert_eq!(zone_of(&s, claim), Some(ZoneType::Graveyard));
    assert!(s.game().state.permanents[shield].is_some());
    s.assert_life(0, 24);
    s.assert_life(1, 20);
}

/// Death's Shadow is 13/13 less your life total, and negative life counts as 0
/// (ruling 2010-06-22), so it never exceeds 13/13.
#[test]
fn deaths_shadow_tracks_life_and_clamps_negative_life() {
    use crate::support::game::{enter_battlefield, five_color_setup};

    let mut s = five_color_setup(&["Death's Shadow"]);
    let shadow = enter_battlefield(&mut s, "Death's Shadow");
    s.game_mut().state.players[0].life = 20;
    assert_eq!(s.game().characteristics(shadow).pt(), (-7, -7));
    s.game_mut().state.players[0].life = 13;
    assert_eq!(s.game().characteristics(shadow).pt(), (0, 0));
    s.game_mut().state.players[0].life = -5;
    assert_eq!(s.game().characteristics(shadow).pt(), (13, 13));
}

/// Death's Shadow under Platinum Angel (CR 104.3b, ruling 2010-06-22): a player
/// at negative life who cannot lose keeps a 13/13 Shadow, and it survives.
#[test]
fn deaths_shadow_survives_at_negative_life_under_platinum_angel() {
    use crate::support::{game::five_color_setup, play::settle};

    let mut s = five_color_setup(&["Death's Shadow", "Platinum Angel"]);
    s.force_permanent_on_battlefield(0, "Platinum Angel");
    let shadow = s.force_permanent_on_battlefield(0, "Death's Shadow");
    s.game_mut().state.players[0].life = -10;
    settle(&mut s);
    assert!(!s.game().is_game_over());
    assert!(s.game().state.permanents[shadow].is_some());
    assert_eq!(s.game().characteristics(shadow).pt(), (13, 13));
}

/// Death's Shadow ruling 2020-08-07: its size-setting ability works only on the
/// battlefield; elsewhere its power and toughness are 13.
#[test]
fn deaths_shadow_is_thirteen_thirteen_in_hand() {
    let pack = managym::cards::content_pack::default_content_pack();
    let id = pack.definition_id("Death's Shadow").unwrap();
    let printed = &pack.definition(id).unwrap().printed;
    assert_eq!((printed.power, printed.toughness), (Some(13), Some(13)));
}

/// Stoneforge Mystic searches for an Equipment on entering and later puts an
/// Equipment from hand onto the battlefield, unattached.
#[test]
fn stoneforge_mystic_fetches_and_puts_an_equipment_onto_the_battlefield() {
    use crate::support::{
        game::{five_color_setup, put_onto_battlefield},
        inspect::{library_card, permanent_of},
        play::{activate, pass_until, select_card},
    };
    let mut s = five_color_setup(&["Stoneforge Mystic", "Fireshrieker", "Gray Ogre"]);
    let mystic = put_onto_battlefield(&mut s, 0, "Stoneforge Mystic");
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let equipment = library_card(&s, 0, "Fireshrieker");
    assert!(offered_cards_with_aliases(&s).contains(&equipment));
    select_card(&mut s, equipment);
    settle(&mut s);
    assert_eq!(zone_of(&s, equipment), Some(ZoneType::Hand));
    crate::support::game::clear_summoning_sickness(&mut s, mystic);
    s.set_player_mana_pool(0, "1W");
    activate(&mut s, mystic, 0);
    crate::support::play::pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, equipment);
    settle(&mut s);
    let fireshrieker = permanent_of(&s, equipment).unwrap();
    assert!(s.game().state.permanents[fireshrieker]
        .as_ref()
        .unwrap()
        .attached_to
        .is_none());
}

/// Jace, the Mind Sculptor `+2` (Forge `Dig`, XMage `LookLibraryTopCardTargetPlayerEffect`):
/// the looker alone learns the top card of the target library (CR 401.2).
mod jace_the_mind_sculptor {
    use super::*;
    use crate::support::{
        game::{enter_battlefield, pin_library_top},
        inspect::{counters_of, library, library_top},
    };
    use managym::agent::observation::Observation;
    use managym::state::permanent::CounterKind;

    const JACE: &str = "Jace, the Mind Sculptor";

    fn known(s: &Scenario, viewer: usize, of_agent: bool) -> Vec<u32> {
        known_in(s.game(), viewer, of_agent)
    }

    fn known_in(game: &managym::Game, viewer: usize, of_agent: bool) -> Vec<u32> {
        let obs = Observation::for_player(game, PlayerId(viewer));
        let data = if of_agent { &obs.agent } else { &obs.opponent };
        data.known_library.keys().copied().collect()
    }

    fn look_at_opponent(s: &mut Scenario, jace: managym::state::game_object::PermanentId) {
        activate(s, jace, 0);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle_to_choice(s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
    }

    fn settle_to_choice(s: &mut Scenario) {
        for _ in 0..8 {
            if s.action_space().kind != ActionSpaceKind::Priority {
                return;
            }
            s.step_action(0);
        }
    }

    #[test]
    fn plus_two_bottoms_the_opponents_top_card_for_the_looker_alone() {
        let mut s = five_color_setup(&[JACE, "Forest", "Swamp", "Gray Ogre"]);
        let jace = enter_battlefield(&mut s, JACE);
        let top = pin_library_top(&mut s, 1, &["Gray Ogre", "Forest", "Swamp"]);
        let size = library(&s, 1).len() as u32;
        let definition = s.game().state[top[0]].definition_id;
        look_at_opponent(&mut s, jace);
        assert!(
            known(&s, 1, true).is_empty(),
            "the owner never sees the look"
        );
        select_card(&mut s, top[0]);
        settle(&mut s);
        assert_eq!(counters_of(&s, jace, CounterKind::Loyalty), 5);
        assert_eq!(
            s.game().state[library(&s, 1)[0]].definition_id,
            definition,
            "the looked-at card is now the bottom"
        );
        assert_eq!(known(&s, 0, false), vec![size - 1]);
        assert!(known(&s, 1, true).is_empty());
        assert!(known(&s, 1, false).is_empty());
    }

    #[test]
    fn plus_two_leaving_it_on_top_keeps_the_looker_informed_only() {
        let mut s = five_color_setup(&[JACE, "Forest", "Swamp", "Gray Ogre"]);
        let jace = enter_battlefield(&mut s, JACE);
        let top = pin_library_top(&mut s, 1, &["Gray Ogre", "Forest", "Swamp"]);
        look_at_opponent(&mut s, jace);
        let decline = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::Decline { .. }))
            .expect("may decline");
        s.step_action(decline);
        settle(&mut s);
        assert_eq!(library_top(&s, 1), top[0]);
        assert_eq!(known(&s, 0, false), vec![0]);
        assert!(known(&s, 1, true).is_empty());
    }

    /// The owner shuffling their library ends the looker's top-card
    /// knowledge, while the looker's known decklist still remembers the card.
    #[test]
    fn plus_two_knowledge_clears_when_the_owner_shuffles_but_the_decklist_remembers() {
        use crate::support::{
            inspect::library_card,
            play::{activate, pass_until, select_card},
        };
        let mut s = five_color_setup(&[JACE, "Forest", "Swamp", "Gray Ogre", "Evolving Wilds"]);
        let jace = enter_battlefield(&mut s, JACE);
        let top = pin_library_top(&mut s, 1, &["Gray Ogre", "Forest", "Swamp"]);
        look_at_opponent(&mut s, jace);
        let decline = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::Decline { .. }))
            .expect("may decline");
        s.step_action(decline);
        settle(&mut s);
        assert_eq!(known(&s, 0, false), vec![0]);
        let wilds = s.force_permanent_on_battlefield(1, "Evolving Wilds");
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
        activate(&mut s, wilds, 0);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let forest = library_card(&s, 1, "Forest");
        select_card(&mut s, forest);
        settle(&mut s);
        assert!(
            known(&s, 0, false).is_empty(),
            "the shuffle retires the look"
        );
        let name = s.game().state[top[0]].name.to_string();
        assert!(s
            .game()
            .known_decklist(PlayerId(0))
            .unwrap()
            .known_main
            .contains_key(&name));
    }

    /// The looker keeps the looked-at top card through sampling; the owner's
    /// own sample reshuffles that library without leaking or panicking.
    #[test]
    fn looked_card_survives_sampling_for_each_viewer() {
        let mut s = five_color_setup(&[JACE, "Forest", "Swamp", "Gray Ogre"]);
        let jace = enter_battlefield(&mut s, JACE);
        let top = pin_library_top(&mut s, 1, &["Gray Ogre", "Forest", "Swamp"]);
        let definition = s.game().state[top[0]].definition_id;
        look_at_opponent(&mut s, jace);
        let decline = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::Decline { .. }))
            .expect("may decline");
        s.step_action(decline);
        settle(&mut s);
        for seed in 0..4 {
            let mut as_looker = s.game().clone();
            as_looker.determinize(PlayerId(0), seed).unwrap();
            assert_eq!(
                as_looker.state[*as_looker
                    .state
                    .zones
                    .zone_objects(ZoneType::Library, PlayerId(1))
                    .last()
                    .unwrap()]
                .definition_id,
                definition,
                "the looker still knows the top card"
            );
            assert_eq!(known_in(&as_looker, 0, false), vec![0]);
            let mut as_owner = s.game().clone();
            as_owner.determinize(PlayerId(1), seed).unwrap();
            assert!(known_in(&as_owner, 1, true).is_empty());
            assert!(known_in(&as_owner, 1, false).is_empty());
        }
    }

    /// What Jace's controller privately saw stays in place through sampling
    /// and a later shuffle of unseen positions.
    #[test]
    fn looked_card_survives_determinize_then_shuffle_unseen_libraries() {
        let mut s = five_color_setup(&[JACE, "Forest", "Swamp", "Gray Ogre"]);
        let jace = enter_battlefield(&mut s, JACE);
        let top = pin_library_top(&mut s, 1, &["Gray Ogre", "Forest", "Swamp"]);
        let definition = s.game().state[top[0]].definition_id;
        look_at_opponent(&mut s, jace);
        let decline = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::Decline { .. }))
            .expect("may decline");
        s.step_action(decline);
        settle(&mut s);
        for seed in 0..4 {
            let mut game = s.game().clone();
            game.determinize(PlayerId(0), seed).unwrap();
            game.shuffle_unseen_libraries(seed + 100);
            let library = game
                .state
                .zones
                .zone_objects(ZoneType::Library, PlayerId(1));
            assert_eq!(
                game.state[*library.last().unwrap()].definition_id,
                definition,
                "the looked-at top card is not shuffled away"
            );
        }
    }

    #[test]
    fn plus_two_on_yourself_is_an_ordinary_own_look() {
        let mut s = five_color_setup(&[JACE, "Forest", "Gray Ogre"]);
        let jace = enter_battlefield(&mut s, JACE);
        pin_library_top(&mut s, 0, &["Gray Ogre", "Forest"]);
        activate(&mut s, jace, 0);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle_to_choice(&mut s);
        let decline = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::Decline { .. }))
            .unwrap();
        s.step_action(decline);
        settle(&mut s);
        assert_eq!(known(&s, 0, true), vec![0]);
        assert!(known(&s, 1, false).is_empty());
    }

    #[test]
    fn zero_draws_three_then_puts_two_back() {
        let mut s = five_color_setup(&[JACE, "Forest", "Swamp", "Gray Ogre"]);
        let jace = enter_battlefield(&mut s, JACE);
        let before = hand(&s, 0).len();
        let top = pin_library_top(&mut s, 0, &["Gray Ogre", "Forest", "Swamp"]);
        activate(&mut s, jace, 1);
        settle_to_choice(&mut s);
        for _ in 0..2 {
            assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
            let obj = s
                .action_space()
                .actions
                .iter()
                .find_map(|a| match a {
                    Action::SelectCard { object, .. } => Some(*object),
                    _ => None,
                })
                .unwrap();
            select_card(&mut s, obj);
        }
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 1);
        assert_eq!(counters_of(&s, jace, CounterKind::Loyalty), 3);
        let _ = top;
    }

    /// Ruling 2020-08-07: the draw and both put-backs happen inside the one
    /// resolving ability; nobody receives priority between them.
    #[test]
    fn zero_draws_and_puts_back_without_priority_in_between() {
        let mut s = five_color_setup(&[JACE, "Forest", "Swamp", "Gray Ogre"]);
        let jace = enter_battlefield(&mut s, JACE);
        let before = hand(&s, 0).len();
        pin_library_top(&mut s, 0, &["Gray Ogre", "Forest", "Swamp"]);
        activate(&mut s, jace, 1);
        settle_to_choice(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 3, "three cards drawn first");
        for _ in 0..2 {
            assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
            assert!(
                !s.game().state.stack_objects.is_empty(),
                "the ability is still resolving"
            );
            let obj = s
                .action_space()
                .actions
                .iter()
                .find_map(|a| match a {
                    Action::SelectCard { object, .. } => Some(*object),
                    _ => None,
                })
                .unwrap();
            select_card(&mut s, obj);
        }
        assert_eq!(hand(&s, 0).len(), before + 1);
    }

    /// Ruling 2020-08-07: a target with an empty hand shuffles nothing, so
    /// their library stays empty.
    #[test]
    fn minus_twelve_on_an_empty_hand_leaves_the_library_empty() {
        let mut s = five_color_setup(&[JACE, "Forest", "Gray Ogre"]);
        let jace = enter_battlefield(&mut s, JACE);
        s.game_mut()
            .state
            .change_counters(jace, CounterKind::Loyalty, 9);
        crate::support::game::clear_hand(&mut s, 1);
        let library_before = s.zone_size(1, ZoneType::Library);
        activate(&mut s, jace, 3);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Hand), 0);
        assert_eq!(s.zone_size(1, ZoneType::Library), 0);
        assert_eq!(s.zone_size(1, ZoneType::Exile), library_before);
    }

    #[test]
    fn minus_twelve_exiles_the_library_and_shuffles_the_hand_in() {
        let mut s = five_color_setup(&[JACE, "Forest", "Gray Ogre"]);
        let jace = enter_battlefield(&mut s, JACE);
        s.game_mut()
            .state
            .change_counters(jace, CounterKind::Loyalty, 9);
        force_new_card_in_hand(&mut s, 1, "Forest");
        let hand_before = hand(&s, 1).len();
        assert!(hand_before > 0);
        let library_before = s.zone_size(1, ZoneType::Library);
        activate(&mut s, jace, 3);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Hand), 0);
        assert_eq!(s.zone_size(1, ZoneType::Hand), 0);
        assert_eq!(s.zone_size(1, ZoneType::Library), hand_before);
        assert_eq!(s.zone_size(1, ZoneType::Exile), library_before);
    }
}

/// The second ability may put any Equipment card from hand onto the
/// battlefield, not only the one the first ability fetched.
#[test]
fn stoneforge_mystic_puts_any_equipment_card_from_hand_onto_the_battlefield() {
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand, put_onto_battlefield},
        inspect::permanent_of,
        play::{activate, pass_until, pay_rest, select_card},
    };
    let mut s = five_color_setup(&["Stoneforge Mystic", "Umezawa's Jitte"]);
    let mystic = put_onto_battlefield(&mut s, 0, "Stoneforge Mystic");
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    s.take_action_by_type(managym::agent::action::ActionType::DeclineChoice);
    settle(&mut s);
    let jitte = force_new_card_in_hand(&mut s, 0, "Umezawa's Jitte");
    clear_summoning_sickness(&mut s, mystic);
    s.set_player_mana_pool(0, "1W");
    activate(&mut s, mystic, 0);
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, jitte);
    settle(&mut s);
    assert!(permanent_of(&s, jitte).is_some());
}

#[test]
fn everflowing_chalice_prices_the_total_and_taps_for_each_counter() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{counters_of, permanent_named, top_spell},
        play::tap_for_mana,
    };
    use managym::state::{permanent::CounterKind, player::ManaPayment};
    const NAME: &str = "Everflowing Chalice";
    const REDUCER: &str = "Voyager Quickwelder";
    const TAX: &str = "Thalia, Guardian of Thraben";
    for payment in [ManaPayment::Auto, ManaPayment::Manual] {
        for (modifier, mana, count) in [
            (None, 4, 0),
            (None, 2, 1),
            (Some(REDUCER), 3, 2),
            (Some(TAX), 5, 2),
        ] {
            let mut s = five_color_unfunded_setup(&[NAME, REDUCER, TAX]);
            s.game_mut().mana_payment[0] = payment;
            if let Some(name) = modifier {
                s.force_permanent_on_battlefield(0, name);
            }
            let card = force_new_card_in_hand(&mut s, 0, NAME);
            s.set_player_mana_pool(0, &mana.to_string());
            cast_card(&mut s, card);
            let max = if mana == 2 { 1 } else { 2 };
            assert!(s
                .action_space()
                .actions
                .iter()
                .map(|a| match a {
                    Action::ChooseMode { mode, .. } => *mode,
                    _ => panic!("{a:?}"),
                })
                .eq(0..=max));
            choose_mode(&mut s, count);
            let spell = top_spell(&s);
            assert_eq!(spell.spent.total(), if count == 0 { 0 } else { mana });
            assert_eq!(spell.announced_costs.kicker_count() as usize, count);
            assert_eq!(s.game().state[spell.object].mana_value_with_x(0), 0);
            settle(&mut s);
            let chalice = permanent_named(&s, NAME);
            assert_eq!(counters_of(&s, chalice, CounterKind::Charge), count as i32);
            s.allow_priority_floats();
            s.game_mut().scenario_refresh_priority().unwrap();
            let before = s.game().state.players[0].mana_pool.total();
            tap_for_mana(&mut s, chalice);
            assert_eq!(
                s.game().state.players[0].mana_pool.total() - before,
                count as u16
            );
        }
    }
}

#[test]
fn everflowing_chalice_from_lurrus_can_be_kicked_beyond_the_mana_value_limit() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{counters_of, permanent_named},
    };
    use managym::state::{permanent::CounterKind, player::ManaPayment};
    const NAME: &str = "Everflowing Chalice";
    const LURRUS: &str = "Lurrus of the Dream-Den";
    let mut s = five_color_setup(&[NAME, LURRUS]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, LURRUS);
    let card = plant_in_graveyard(&mut s, 0, NAME);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, card);
    choose_mode(&mut s, 3);
    settle(&mut s);
    assert_eq!(
        counters_of(&s, permanent_named(&s, NAME), CounterKind::Charge),
        3
    );
}

mod arbor_elf {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{offered_targets, tapped},
        play::{activate, settle},
    };
    use managym::state::game_object::Target;

    fn tap(s: &mut crate::support::game::Scenario, id: managym::state::game_object::PermanentId) {
        s.game_mut().state.permanents[id].as_mut().unwrap().tapped = true;
    }

    /// Untaps a basic Forest.
    #[test]
    fn untaps_a_basic_forest() {
        let mut s = five_color_setup(&["Arbor Elf", "Forest"]);
        let elf = s.force_permanent_on_battlefield(0, "Arbor Elf");
        clear_summoning_sickness(&mut s, elf);
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        tap(&mut s, forest);
        activate(&mut s, elf, 0);
        let _ = s.choose_target(Target::Permanent(forest));
        settle(&mut s);
        assert!(!tapped(&s, forest));
        assert!(tapped(&s, elf));
    }

    /// 2022-... Forest is a land type: a nonbasic land with the subtype
    /// Forest is a legal target; a Mountain is not.
    #[test]
    fn targets_any_land_with_the_forest_subtype_and_no_other() {
        let mut s = five_color_setup(&["Arbor Elf", "Breeding Pool", "Mountain"]);
        let elf = s.force_permanent_on_battlefield(0, "Arbor Elf");
        clear_summoning_sickness(&mut s, elf);
        let pool = s.force_permanent_on_battlefield(0, "Breeding Pool");
        let mountain = s.force_permanent_on_battlefield(0, "Mountain");
        tap(&mut s, pool);
        activate(&mut s, elf, 0);
        let targets = offered_targets(&s);
        assert!(targets.contains(&Target::Permanent(pool)), "{targets:?}");
        assert!(
            !targets.contains(&Target::Permanent(mountain)),
            "{targets:?}"
        );
        assert!(s.choose_target(Target::Permanent(pool)));
        settle(&mut s);
        assert!(!tapped(&s, pool));
    }
}

/// Lodestone Golem taxes nonartifact spells for both players and leaves
/// artifact spells alone (it is a static cost increase, CR 601.2f).
#[test]
fn lodestone_golem_taxes_nonartifact_spells_of_both_players() {
    for golem_controller in [0, 1] {
        let mut s = five_color_setup(&["Lodestone Golem", "Lightning Bolt", "Ichor Wellspring"]);
        s.force_permanent_on_battlefield(golem_controller, "Lodestone Golem");
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        let artifact = force_new_card_in_hand(&mut s, 0, "Ichor Wellspring");
        s.set_player_mana_pool(0, "R");
        assert!(!castable(&mut s, bolt), "{{R}} plus the Golem's {{1}}");
        s.set_player_mana_pool(0, "1R");
        assert!(castable(&mut s, bolt));
        s.set_player_mana_pool(0, "2");
        assert!(castable(&mut s, artifact), "artifact spells are untaxed");
    }
}

/// Lodestone Golem rulings 2010-03-01: the tax adds to the total cost without
/// changing X, and increases apply before reductions.
#[test]
fn lodestone_golem_tax_keeps_x_and_applies_before_reductions() {
    use crate::support::{
        inspect::hand,
        play::{cast_card, choose_mode},
    };
    let mut s = five_color_setup(&["Lodestone Golem", "Prosperity"]);
    s.force_permanent_on_battlefield(0, "Lodestone Golem");
    let card = force_new_card_in_hand(&mut s, 0, "Prosperity");
    let before = hand(&s, 1).len();
    s.set_player_mana_pool(0, "3U");
    cast_card(&mut s, card);
    choose_mode(&mut s, 2);
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), before + 2, "X stays 2 with the tax paid");
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);

    let mut s = five_color_setup(&["Lodestone Golem", "Mocking Sprite", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Lodestone Golem");
    s.force_permanent_on_battlefield(0, "Mocking Sprite");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.set_player_mana_pool(0, "R");
    assert!(castable(&mut s, bolt), "{{R}} + {{1}} - {{1}}");
}

/// [2017-03-14] Explore draws a card and lets its controller play a second land.
#[test]
fn explore_draws_and_allows_exactly_one_additional_land() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::can_play_land,
        play::{cast, play_land, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Explore", "Forest"]);
    cast(&mut s, "Explore");
    let library = s.zone_size(0, ZoneType::Library);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Library), library - 1);
    play_land(&mut s, "Forest");
    play_land(&mut s, "Forest");
    let third = force_new_card_in_hand(&mut s, 0, "Forest");
    assert!(!can_play_land(&s, third));
}

/// [2017-03-14] Two Explores stack: three land plays this turn.
#[test]
fn two_explores_allow_three_land_plays() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::can_play_land,
        play::{cast, play_land, settle},
    };
    let mut s = five_color_setup(&["Explore", "Forest"]);
    cast(&mut s, "Explore");
    settle(&mut s);
    cast(&mut s, "Explore");
    settle(&mut s);
    for _ in 0..3 {
        play_land(&mut s, "Forest");
    }
    let fourth = force_new_card_in_hand(&mut s, 0, "Forest");
    assert!(!can_play_land(&s, fourth));
}

/// [2017-03-14] Cast on another player's turn (here with Leyline of
/// Anticipation), Explore still draws a card but grants no extra land play.
#[test]
fn explore_on_another_players_turn_draws_but_allows_no_extra_land() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::can_play_land,
        play::{cast, play_land, settle},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};
    let mut s = five_color_setup(&["Explore", "Forest", "Leyline of Anticipation"]);
    s.force_permanent_on_battlefield(0, "Leyline of Anticipation");
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.pass_priority();
    s.set_player_mana_pool(0, "2G");
    cast(&mut s, "Explore");
    let library = s.zone_size(0, ZoneType::Library);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Library), library - 1);
    s.advance_to_active_step(0, StepKind::Main);
    play_land(&mut s, "Forest");
    let second = force_new_card_in_hand(&mut s, 0, "Forest");
    assert!(!can_play_land(&s, second));
}

/// Searing Blaze deals 1 to the player and their creature, or 3 each with a
/// land entered under your control this turn (checked on resolution).
#[test]
fn searing_blaze_deals_one_or_three_with_landfall() {
    use crate::support::play::{cast_owned, spend_colorless};
    let run = |landfall: bool| {
        let mut s = five_color_setup(&["Searing Blaze", "Craw Wurm", "Forest"]);
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        if landfall {
            crate::support::play::play_land(&mut s, "Forest");
        }
        cast_owned(&mut s, "Searing Blaze");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(s.choose_target(Target::Permanent(wurm)));
        spend_colorless(&mut s);
        settle(&mut s);
        (
            s.life(1),
            s.game().state.permanents[wurm].as_ref().unwrap().damage,
        )
    };
    assert_eq!(run(false), (19, 1));
    assert_eq!(run(true), (17, 3));
}

/// Searing Blaze needs two targets as it is cast: a player and a creature that
/// player controls. With no creature on the battlefield it cannot be cast.
#[test]
fn searing_blaze_cannot_be_cast_without_a_creature_to_target() {
    let mut s = five_color_setup(&["Searing Blaze", "Craw Wurm"]);
    let blaze = force_new_card_in_hand(&mut s, 0, "Searing Blaze");
    assert!(!crate::support::play::castable_with_pool(
        &mut s, "RR", blaze
    ));
    s.force_permanent_on_battlefield(1, "Craw Wurm");
    assert!(crate::support::play::castable_with_pool(
        &mut s, "RR", blaze
    ));
}

/// Searing Blaze's landfall is checked as it resolves, not as it is cast; a
/// land that entered earlier this turn counts even after it left, and several
/// lands give no more than one. The landfall damage replaces the normal one.
#[test]
fn searing_blaze_landfall_is_checked_on_resolution_and_counts_once() {
    use crate::support::{
        game::{move_card, move_from_library},
        play::{cast_owned, play_land, spend_colorless},
    };
    let blaze = |s: &mut crate::support::game::Scenario,
                 wurm: managym::state::game_object::PermanentId| {
        cast_owned(s, "Searing Blaze");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(s.choose_target(Target::Permanent(wurm)));
        spend_colorless(s);
    };
    let outcome = |s: &crate::support::game::Scenario,
                   wurm: managym::state::game_object::PermanentId| {
        (
            s.life(1),
            s.game().state.permanents[wurm].as_ref().unwrap().damage,
        )
    };

    // A land entering while Blaze is on the stack counts.
    let mut s = five_color_setup(&["Searing Blaze", "Craw Wurm", "Forest"]);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    blaze(&mut s, wurm);
    move_from_library(&mut s, 0, "Forest", ZoneType::Battlefield);
    settle(&mut s);
    assert_eq!(outcome(&s, wurm), (17, 3));

    // Two lands, one of which has already left, still give 3, not more.
    let mut s = five_color_setup(&["Searing Blaze", "Craw Wurm", "Forest"]);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let first = play_land(&mut s, "Forest");
    let first_object = s.game().permanent_object(first).unwrap();
    move_card(&mut s, first_object, ZoneType::Graveyard);
    move_from_library(&mut s, 0, "Forest", ZoneType::Battlefield);
    blaze(&mut s, wurm);
    settle(&mut s);
    assert_eq!(outcome(&s, wurm), (17, 3));

    // Once it has resolved, a later land adds nothing.
    move_from_library(&mut s, 0, "Forest", ZoneType::Battlefield);
    settle(&mut s);
    assert_eq!(outcome(&s, wurm), (17, 3));
}

/// If one of Searing Blaze's targets is illegal on resolution, it still deals
/// damage to the other.
#[test]
fn searing_blaze_still_damages_the_other_target_when_one_is_gone() {
    use crate::support::{
        game::move_card,
        play::{cast_owned, spend_colorless},
    };
    let mut s = five_color_setup(&["Searing Blaze", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let wurm_object = s.game().permanent_object(wurm).unwrap();
    cast_owned(&mut s, "Searing Blaze");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Permanent(wurm)));
    spend_colorless(&mut s);
    move_card(&mut s, wurm_object, ZoneType::Graveyard);
    settle(&mut s);
    s.assert_life(1, 19);
}
