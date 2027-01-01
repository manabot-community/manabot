//! March of the Machine card behavior.

#[test]
fn foundations_5d_wary_thespian() {
    use crate::support::game::{five_color_setup, move_card, put_onto_battlefield};
    use crate::support::inspect::card_of;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Wary Thespian"]);
    let id = put_onto_battlefield(&mut s, 0, "Wary Thespian");
    crate::assert_surveil_one(&mut s);
    let card = card_of(&s, id);
    move_card(&mut s, card, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::assert_surveil_one(&mut s);
}

/// "Elspeth's Smite deals 3 damage to target attacking or blocking creature.
/// If that creature would die this turn, exile it instead." Only creatures
/// in combat are offered. A blocker it kills is exiled; an attacker that
/// survives it and then dies to combat damage is exiled; one that survives
/// the turn goes to the graveyard as usual.
#[test]
fn foundations_5g_elspeths_smite() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, move_card, Scenario},
        inspect::{card_of, offered_targets, permanent_of, zone_of},
        play::{attack_with, cast, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{
            game_object::{PermanentId, Target},
            zone::ZoneType,
        },
    };
    // Player 0's `attacker` attacks; player 1's Gray Ogre blocks it when `block`.
    let combat =
        |attacker: &str, block: bool| -> (Scenario, PermanentId, PermanentId, PermanentId) {
            let mut s = five_color_setup(&["Elspeth's Smite", "Craw Wurm", "Gray Ogre"]);
            let attacking = s.force_permanent_on_battlefield(0, attacker);
            let idle = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let blocker = s.force_permanent_on_battlefield(1, "Gray Ogre");
            clear_summoning_sickness(&mut s, attacking);
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, attacking);
            s.advance_to_active_step(0, StepKind::DeclareBlockers);
            if block {
                s.declare_block();
            } else {
                s.decline_block();
            }
            assert_ne!(s.action_space().kind, ActionSpaceKind::DeclareBlocker);
            s.set_player_mana_pool(0, "W");
            cast(&mut s, "Elspeth's Smite");
            (s, attacking, idle, blocker)
        };

    let (mut s, attacking, idle, blocker) = combat("Gray Ogre", true);
    let offers = offered_targets(&s);
    assert!(offers.contains(&Target::Permanent(attacking)));
    assert!(offers.contains(&Target::Permanent(blocker)));
    assert!(!offers.contains(&Target::Permanent(idle)));
    let card = card_of(&s, blocker);
    assert!(s.choose_target(Target::Permanent(blocker)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));

    // The Wurm survives 3 damage, then dies to the Ogre's 2.
    let (mut s, wurm, _, _) = combat("Craw Wurm", true);
    let card = card_of(&s, wurm);
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));

    // A nonlethal hit also replaces a later non-damage death that turn.
    let (mut s, wurm, _, _) = combat("Craw Wurm", false);
    let card = card_of(&s, wurm);
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
    let sacrificed = move_card(&mut s, card, ZoneType::Graveyard);
    assert_eq!(zone_of(&s, sacrificed), Some(ZoneType::Exile));

    // Unblocked, it survives the turn and the replacement ends at cleanup.
    let (mut s, wurm, _, _) = combat("Craw Wurm", false);
    let card = card_of(&s, wurm);
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert!(s.game().exiled_if_it_would_die(wurm));
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(!s
        .game()
        .exiled_if_it_would_die(permanent_of(&s, card).unwrap()));
    let card = move_card(&mut s, card, ZoneType::Graveyard);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// Cast "Temporal Cleansing" from a funded pool and resolve it to the owner's
/// choice of where `target` goes.
fn cleanse(
    s: &mut crate::support::game::Scenario,
    target: managym::state::game_object::PermanentId,
) {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, resolve_top},
    };
    use managym::state::game_object::Target;
    let spell = force_new_card_in_hand(s, 0, "Temporal Cleansing");
    s.set_player_mana_pool(0, "UUUU");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(s, spell);
    assert!(s.choose_target(Target::Permanent(target)));
    // A caster with an untapped creature is asked how to pay (convoke).
    if s.action_space().kind != managym::agent::action::ActionSpaceKind::Priority {
        crate::support::play::pay_rest(s);
    }
    resolve_top(s);
}

/// The owner chooses second from the top or the bottom; with an empty library
/// "second from the top" is simply the library's only position (CR 401.7).
#[test]
fn temporal_cleansing_puts_the_permanent_second_from_the_top_or_on_the_bottom() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{card_of, library, library_top, now, offered_targets},
        play::{cast_card, choose_mode},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    let mut s = five_color_unfunded_setup(&["Temporal Cleansing", "Gray Ogre"]);
    let land = s.force_permanent_on_battlefield(1, "Forest");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, ogre);

    let mut targeting = s.clone();
    let spell =
        crate::support::game::force_new_card_in_hand(&mut targeting, 0, "Temporal Cleansing");
    targeting.set_player_mana_pool(0, "UUUU");
    targeting.game_mut().scenario_refresh_priority().unwrap();
    targeting.game_mut().skip_trivial = false;
    cast_card(&mut targeting, spell);
    assert!(!offered_targets(&targeting).contains(&Target::Permanent(land)));

    let top = library_top(&s, 1);
    cleanse(&mut s, ogre);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    let mut bottom = s.clone();
    choose_mode(&mut s, 0);
    choose_mode(&mut bottom, 1);
    let cards = library(&s, 1);
    assert_eq!(cards[cards.len() - 1], top);
    assert_eq!(cards[cards.len() - 2], now(&s, card));
    assert_eq!(library(&bottom, 1)[0], now(&bottom, card));

    let mut empty = five_color_unfunded_setup(&["Temporal Cleansing", "Gray Ogre"]);
    let ogre = empty.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&empty, ogre);
    for object in library(&empty, 1) {
        crate::support::game::move_card(&mut empty, object, ZoneType::Exile);
    }
    cleanse(&mut empty, ogre);
    choose_mode(&mut empty, 0);
    assert_eq!(library(&empty, 1), [now(&empty, card)]);
}

/// Ruling: the owner puts all of a melded permanent's cards in the chosen
/// place, in any order.
#[test]
fn temporal_cleansing_puts_both_halves_of_a_melded_permanent_together() {
    use crate::support::{
        game::five_color_setup,
        inspect::{library, library_top},
        play::choose_mode,
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};
    for mode in [0, 1] {
        let mut s = five_color_setup(&["Temporal Cleansing", "Graf Rats", "Midnight Scavengers"]);
        let (host, _) = crate::support::cards::meld_chittering_host(&mut s, 0);
        // A sorcery: finish this combat first.
        s.advance_to_step(StepKind::DeclareAttackers);
        while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
            s.decline_attack();
        }
        s.advance_to_active_step(0, StepKind::Main);
        let top = library_top(&s, 0);
        cleanse(&mut s, host);
        choose_mode(&mut s, mode);

        // The second prompt orders the two cards; both orders are available.
        let mut orders = Vec::new();
        for order in [0, 1] {
            let mut branch = s.clone();
            choose_mode(&mut branch, order);
            let cards = library(&branch, 0);
            let placed = if mode == 0 {
                assert_eq!(cards[cards.len() - 1], top);
                &cards[cards.len() - 3..cards.len() - 1]
            } else {
                &cards[..2]
            };
            let names: Vec<_> = placed
                .iter()
                .map(|&card| branch.game().state[card].name.to_string())
                .collect();
            orders.push(names);
        }
        assert_ne!(orders[0], orders[1]);
        orders[0].reverse();
        assert_eq!(orders[0], orders[1]);
        let mut names = orders.pop().unwrap();
        names.sort();
        assert_eq!(names, ["Graf Rats", "Midnight Scavengers"]);
    }
}

/// Ghalta and Mavren: "whenever you attack" offers two modes. The Dinosaur
/// enters tapped and attacking sized by the greatest power among the other
/// attackers (0/0 and dead when it attacks alone); the Vampires number the
/// other attackers.
#[test]
fn ghalta_and_mavren_modes_read_the_other_attackers() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::tapped,
        play::{attack_with_group, choose_mode, settle_targeting_opponent},
    };
    use managym::flow::turn::StepKind;

    const GHALTA: &str = "Ghalta and Mavren";
    const OGRE: &str = "Gray Ogre";
    for (names, power, damage) in [
        (&[GHALTA][..], 0, 12),
        (&[OGRE], 2, 2),
        (&[OGRE, GHALTA], 2, 14),
        (&[OGRE, "Serra Angel", "Hill Giant"], 4, 9),
        (&[OGRE, OGRE, OGRE, OGRE, "Bear Cub"], 2, 10),
    ] {
        for mode in [0, 1] {
            let mut s = five_color_setup(&[
                GHALTA,
                OGRE,
                "Blood Artist",
                "Serra Angel",
                "Hill Giant",
                "Bear Cub",
            ]);
            let ghalta = s.force_permanent_on_battlefield(0, GHALTA);
            s.force_permanent_on_battlefield(0, "Blood Artist");
            let mut attackers = Vec::new();
            for &name in names {
                let id = if name == GHALTA {
                    ghalta
                } else {
                    s.force_permanent_on_battlefield(0, name)
                };
                clear_summoning_sickness(&mut s, id);
                attackers.push(id);
            }
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with_group(&mut s, &attackers);
            choose_mode(&mut s, mode);
            settle_targeting_opponent(&mut s);

            let dinosaurs = s.battlefield_permanents_named(0, "Dinosaur Token");
            let vampires = s.battlefield_permanents_named(0, "Vampire Token");
            let others = names.iter().filter(|&&name| name != GHALTA).count();
            assert_eq!(vampires.len(), if mode == 1 { others } else { 0 });
            assert_eq!(dinosaurs.len(), usize::from(mode == 0 && power > 0));
            for dinosaur in dinosaurs {
                assert!(tapped(&s, dinosaur));
                assert_eq!(s.game().characteristics(dinosaur).pt(), (power, power));
            }
            // Only the 0/0 Dinosaur dies and triggers Blood Artist (CR 704.5f).
            let drain = i32::from(mode == 0 && others == 0);
            s.assert_life(0, 20 + drain);
            s.advance_to_active_step(0, StepKind::PostcombatMain);
            let extra = if mode == 0 { power } else { 0 };
            s.assert_life(1, 20 - damage - extra - drain);
        }
    }
}

/// The Dinosaur token is never declared as an attacker, so "whenever a
/// creature you control attacks" sees only Ghalta and the Ogre (CR 508.4,
/// ruling 41bf02fd425d); and its attack target is its controller's choice,
/// here a planeswalker while Ghalta attacks the player (ruling 255437abb44b).
#[test]
fn ghalta_and_mavren_dinosaur_attacks_a_chosen_planeswalker_without_being_declared() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, set_counters},
        play::{attack_with_group, choose_mode},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::{combat::AttackTarget, turn::StepKind},
        state::permanent::CounterKind,
    };

    let mut s = five_color_setup(&[
        "Ghalta and Mavren",
        "Gray Ogre",
        "Ingris Stingerquill",
        "Chandra, Chill of Compliance",
    ]);
    s.force_permanent_on_battlefield(0, "Ingris Stingerquill");
    let ghalta = s.force_permanent_on_battlefield(0, "Ghalta and Mavren");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ghalta);
    clear_summoning_sickness(&mut s, ogre);
    let chandra = s.force_permanent_on_battlefield(1, "Chandra, Chill of Compliance");
    set_counters(&mut s, chandra, CounterKind::Loyalty, 3);
    let chandra_object = s.game().permanent_object(chandra).unwrap();
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[ghalta, ogre]);
    loop {
        match s.action_space().kind {
            ActionSpaceKind::OrderTriggers => s.step_action(0),
            ActionSpaceKind::Modal => choose_mode(&mut s, 0),
            _ => break,
        }
    }
    for _ in 0..6 {
        if s.action_space().kind == ActionSpaceKind::Priority {
            s.pass_priority();
        }
    }
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(chandra)));
    crate::support::play::settle(&mut s);
    let dinosaur = s.battlefield_permanents_named(0, "Dinosaur Token")[0];
    let combat = s.game().state.combat.as_ref().unwrap();
    assert!(combat
        .attack_targets
        .contains(&(dinosaur, Some(AttackTarget::Permanent(chandra_object)))));
    assert!(combat.attack_targets.contains(&(
        ghalta,
        Some(AttackTarget::Player(managym::state::game_object::PlayerId(
            1
        )))
    )));
    // Only Ghalta and the Ogre were declared: two Ingris triggers.
    s.assert_life(1, 18);
}

#[test]
fn ozolith_adds_one_to_each_counter_placement_on_your_artifacts_and_creatures_only() {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters, permanent_named},
        play::{activate, enter_and_settle, settle, spend_colorless},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[
        "Ozolith, the Shattered Spire",
        "Gray Ogre",
        "Savannah Lions",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
    enter_and_settle(&mut s, "Ozolith, the Shattered Spire");
    let ozolith = permanent_named(&s, "Ozolith, the Shattered Spire");
    crate::support::game::clear_summoning_sickness(&mut s, ozolith);
    activate(&mut s, ozolith, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(counters(&s, ogre), 2, "one counter plus one more");
    assert_eq!(counters(&s, lions), 0);
    assert_eq!(counters(&s, ozolith), 0, "does not count itself");
}

/// Ruling 2023-04-14 (8fe46ca0caa1): an Ozolith that enters with +1/+1
/// counters does not add its own bonus to them.
#[test]
fn ozolith_entering_with_counters_does_not_add_to_itself() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{counters, permanent_named},
        play::{cast_card, pay_rest, settle},
    };
    use managym::state::{
        card::{EntryScope, ReplacementEffect},
        permanent::CounterKind,
    };
    let mut s = five_color_setup(&["Ozolith, the Shattered Spire"]);
    let card = force_new_card_in_hand(&mut s, 0, "Ozolith, the Shattered Spire");
    s.game_mut().state[card]
        .replacement_effects
        .push(ReplacementEffect::EntersWithCounters {
            tapped_if: None,
            on: EntryScope::This,
            count: 1.into(),
            condition: None,
            kind: CounterKind::PlusOnePlusOne,
            extra_counters: Vec::new(),
        });
    cast_card(&mut s, card);
    pay_rest(&mut s);
    settle(&mut s);
    let ozolith = permanent_named(&s, "Ozolith, the Shattered Spire");
    assert_eq!(counters(&s, ozolith), 1, "its own bonus is not added");
}

#[test]
fn an_opponents_ozolith_does_not_add_to_your_counter_placements() {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters, permanent_named},
        play::{activate, enter_and_settle, settle, spend_colorless},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Ozolith, the Shattered Spire", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Ozolith, the Shattered Spire");
    enter_and_settle(&mut s, "Ozolith, the Shattered Spire");
    let ozolith = permanent_named(&s, "Ozolith, the Shattered Spire");
    crate::support::game::clear_summoning_sickness(&mut s, ozolith);
    activate(&mut s, ozolith, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        counters(&s, ogre),
        2,
        "only your own Ozolith applies (legendary, one per controller)"
    );
}

/// Ozolith ruling: controlling two (kept by Sakashima's legend-rule exemption,
/// CR 707.9b), each adds one, so a counter placement gains two extra.
#[test]
fn two_ozoliths_add_two_counters_to_each_counter_placement() {
    use crate::support::{
        game::five_color_setup,
        inspect::counters,
        play::{activate, settle, spend_colorless},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[
        "Ozolith, the Shattered Spire",
        "Sakashima of a Thousand Faces",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Sakashima of a Thousand Faces");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let first = s.force_permanent_on_battlefield(0, "Ozolith, the Shattered Spire");
    s.force_permanent_on_battlefield(0, "Ozolith, the Shattered Spire");
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Ozolith, the Shattered Spire")
            .len(),
        2,
        "Sakashima keeps both legends"
    );
    crate::support::game::clear_summoning_sickness(&mut s, first);
    activate(&mut s, first, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(counters(&s, ogre), 3, "one counter plus one per Ozolith");
}

/// Ozolith ruling: with Doubling Season the counters' controller orders the two
/// replacements, giving (1 + 1) * 2 = 4 or 1 * 2 + 1 = 3 (CR 616.1).
#[test]
fn ozolith_and_doubling_season_apply_in_the_controllers_order() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{counters, permanent_named},
        play::{activate, choose_replacement, enter_and_settle, settle, spend_colorless},
    };
    use managym::state::game_object::Target;
    let mut results = Vec::new();
    for pick in [0, 1] {
        let mut s = five_color_setup(&[
            "Ozolith, the Shattered Spire",
            "Doubling Season",
            "Gray Ogre",
        ]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Doubling Season");
        enter_and_settle(&mut s, "Ozolith, the Shattered Spire");
        let ozolith = permanent_named(&s, "Ozolith, the Shattered Spire");
        clear_summoning_sickness(&mut s, ozolith);
        activate(&mut s, ozolith, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        choose_replacement(&mut s, pick);
        settle(&mut s);
        results.push(counters(&s, ogre));
    }
    results.sort();
    assert_eq!(results, [3, 4]);
}

/// Faerie Mastermind: only the opponent's second draw each turn pays off,
/// including one caused by its own symmetric draw ability.
#[test]
fn faerie_mastermind_draws_on_the_opponents_second_draw_only() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{activate, settle},
    };
    use managym::state::{game_object::PlayerId, zone::ZoneType};
    let mut s = five_color_setup(&["Faerie Mastermind"]);
    let mastermind = s.force_permanent_on_battlefield(0, "Faerie Mastermind");
    clear_summoning_sickness(&mut s, mastermind);
    s.game_mut().scenario_refresh_priority().unwrap();
    let mine = s.zone_size(0, ZoneType::Hand);
    // The opponent's first draw does nothing.
    s.game_mut().draw_cards(PlayerId(1), 1);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, mine);
    // Their second draw (here from the symmetric ability) pays: I draw once
    // for the ability and once for the trigger.
    s.set_player_mana_pool(0, "3U");
    activate(&mut s, mastermind, 0);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, mine + 2);
    // A third draw does not.
    s.game_mut().draw_cards(PlayerId(1), 1);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, mine + 2);
}

/// Faerie Mastermind need not have been under its controller's control when
/// the opponent drew their first card, only when they draw the second.
#[test]
fn faerie_mastermind_counts_a_first_draw_made_before_it_arrived() {
    use crate::support::play::settle;
    use managym::state::{game_object::PlayerId, zone::ZoneType};
    let mut s = crate::support::game::five_color_setup(&["Faerie Mastermind"]);
    s.game_mut().scenario_refresh_priority().unwrap();
    s.game_mut().draw_cards(PlayerId(1), 1);
    settle(&mut s);
    s.force_permanent_on_battlefield(0, "Faerie Mastermind");
    s.game_mut().scenario_refresh_priority().unwrap();
    let mine = s.zone_size(0, ZoneType::Hand);
    s.game_mut().draw_cards(PlayerId(1), 1);
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, mine + 1);
}

/// Sunfall: "Exile all creatures. Incubate X, where X is the number of
/// creatures exiled this way" (CR 701.53a, 111.10i). The Incubator token
/// enters with X +1/+1 counters; `{2}: Transform` turns it into a 0/0
/// Phyrexian artifact creature that keeps them and has no transform ability
/// (XMage `IncubateTest.test_Transform_Normal`,
/// `test_Abilities_BackFaceOfIncubatorTokenMustNotHaveTransform`).
#[test]
fn cr_701_53a_sunfall_incubates_for_each_exiled_creature() {
    use crate::support::{
        game::{five_color_setup_counts, put_onto_battlefield},
        inspect::{can_activate, counters},
        play::{activate, cast, settle},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup_counts(&[("Sunfall", 2), ("Gray Ogre", 4)]);
    put_onto_battlefield(&mut s, 0, "Gray Ogre");
    put_onto_battlefield(&mut s, 0, "Gray Ogre");
    put_onto_battlefield(&mut s, 1, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut s, "Sunfall");
    settle(&mut s);

    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    let token = s.battlefield_permanents_named(0, "Incubator Token")[0];
    assert_eq!(counters(&s, token), 3);
    assert!(!s.game().characteristics(token).types.is_creature());
    assert!(can_activate(&s, token));

    activate(&mut s, token, 0);
    settle(&mut s);
    let back = s.battlefield_permanents_named(0, "Phyrexian Token")[0];
    let chars = s.game().characteristics(back);
    assert!(chars.types.is_creature());
    assert_eq!(
        (chars.power, chars.toughness),
        (3, 3),
        "0/0 plus three counters"
    );
    assert!(
        !can_activate(&s, back),
        "the back face has no transform ability"
    );
}

/// Sunfall ruling 2023-04-14: with no creatures exiled, Incubate 0 still
/// makes an Incubator with no counters, and transforming it leaves a 0/0
/// Phyrexian that dies to state-based actions (CR 704.5f).
#[test]
fn cr_701_53a_incubate_zero_makes_an_incubator_that_dies_when_transformed() {
    use crate::support::{
        game::five_color_setup_counts,
        inspect::counters,
        play::{activate, cast, settle},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup_counts(&[("Sunfall", 2)]);
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut s, "Sunfall");
    settle(&mut s);
    let token = s.battlefield_permanents_named(0, "Incubator Token")[0];
    assert_eq!(counters(&s, token), 0);
    activate(&mut s, token, 0);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Phyrexian Token")
        .is_empty());
    assert!(s
        .battlefield_permanents_named(0, "Incubator Token")
        .is_empty());
}

/// CR 712.9 / XMage `test_Transform_CopiedByPermanent_FrontSide`: a
/// single-faced permanent copying an Incubator token has only its front face,
/// so activating `{2}` does not transform it.
#[test]
fn cr_712_9_a_single_faced_copy_of_an_incubator_token_does_not_transform() {
    use crate::support::{
        game::five_color_setup_counts,
        inspect::{can_activate, permanent_of},
        play::{activate, cast, pay_rest, resolve_top, settle, spend_colorless},
    };
    use managym::flow::turn::StepKind;
    use managym::state::game_object::Target;

    let mut s = five_color_setup_counts(&[("Sunfall", 2), ("Phyrexian Metamorph", 2)]);
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut s, "Sunfall");
    settle(&mut s);
    let token = s.battlefield_permanents_named(0, "Incubator Token")[0];

    s.set_player_mana_pool(0, "UUUU");
    let card = cast(&mut s, "Phyrexian Metamorph");
    spend_colorless(&mut s);
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(token)));
    settle(&mut s);

    let copy = permanent_of(&s, card).expect("the Metamorph entered as a copy");
    s.set_player_mana_pool(0, "UU");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        can_activate(&s, copy),
        "the copy keeps the transform ability"
    );
    activate(&mut s, copy, 0);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(permanent_of(&s, card), Some(copy), "the copy stays put");
    assert_eq!(
        s.game().characteristics(copy).name,
        "Incubator Token",
        "a single-faced copy never shows the back face"
    );
}

/// CR 707.8a / XMage `IncubateTest`: a token copy of an Incubator token is
/// double-faced, so `{2}` transforms it into a Phyrexian artifact creature
/// that, with no counters, dies as a 0/0 (CR 704.5f).
#[test]
fn cr_707_8a_a_token_copy_of_an_incubator_token_transforms() {
    use crate::support::{
        game::five_color_setup_counts,
        play::{activate, cast, resolve_top, settle, spend_colorless},
    };
    use managym::flow::turn::StepKind;
    use managym::state::game_object::Target;

    let mut s = five_color_setup_counts(&[("Sunfall", 2), ("Relm's Sketching", 2)]);
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut s, "Sunfall");
    settle(&mut s);
    let token = s.battlefield_permanents_named(0, "Incubator Token")[0];

    s.set_player_mana_pool(0, "CCUU");
    cast(&mut s, "Relm's Sketching");
    assert!(s.choose_target(Target::Permanent(token)));
    spend_colorless(&mut s);
    settle(&mut s);
    let [copy] = s
        .battlefield_permanents_named(0, "Incubator Token")
        .into_iter()
        .filter(|&id| id != token)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one token copy of the Incubator");
    };

    s.set_player_mana_pool(0, "UU");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, copy, 0);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Incubator Token"),
        vec![token],
        "the copy transformed"
    );
    assert!(s
        .battlefield_permanents_named(0, "Phyrexian Token")
        .is_empty());
}

/// Doubling Season doubles Sunfall's Incubator token and, because the counters
/// are part of the same entry, the +1/+1 counters it enters with
/// (CR 614.1c, 701.53a; Phase `incubate.rs`).
#[test]
fn cr_701_53a_doubling_season_doubles_incubator_tokens_and_entry_counters() {
    use crate::support::{
        game::{five_color_setup_counts, put_onto_battlefield},
        inspect::counters,
        play::{cast, settle},
    };
    use managym::flow::turn::StepKind;

    let mut s =
        five_color_setup_counts(&[("Sunfall", 2), ("Gray Ogre", 4), ("Doubling Season", 1)]);
    put_onto_battlefield(&mut s, 0, "Gray Ogre");
    put_onto_battlefield(&mut s, 0, "Gray Ogre");
    put_onto_battlefield(&mut s, 0, "Doubling Season");
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut s, "Sunfall");
    settle(&mut s);

    let tokens = s.battlefield_permanents_named(0, "Incubator Token");
    assert_eq!(tokens.len(), 2);
    for token in tokens {
        assert_eq!(counters(&s, token), 4, "two exiled creatures, doubled");
    }
}

/// An external transform flips Incubator and Phyrexian back and forth and
/// keeps the counters (CR 701.28, 712.1; XMage
/// `IncubateTest.test_Transform_IncubatorToken`).
#[test]
fn cr_712_1_external_transform_flips_incubator_token_and_keeps_counters() {
    use crate::support::{
        game::{five_color_setup_counts, put_onto_battlefield},
        inspect::counters,
        play::{cast, settle},
    };
    use managym::flow::{turn::StepKind, zones::TransformCause};

    let mut s = five_color_setup_counts(&[("Sunfall", 2), ("Gray Ogre", 4)]);
    put_onto_battlefield(&mut s, 0, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut s, "Sunfall");
    settle(&mut s);
    let token = s.battlefield_permanents_named(0, "Incubator Token")[0];
    for expect_back in [true, false, true] {
        s.game_mut()
            .transform_permanent(token, TransformCause::Instruction);
        let name = if expect_back {
            "Phyrexian Token"
        } else {
            "Incubator Token"
        };
        assert_eq!(s.battlefield_permanents_named(0, name), vec![token]);
        assert_eq!(counters(&s, token), 1);
    }
}

/// A Clone copies a transformed Phyrexian token's copiable values only: the
/// copy has neither the counters nor the Incubator face, so as a 0/0 it dies
/// while the original stays (CR 707.2, 707.8a; XMage
/// `test_Transform_CopiedByPermanent_BackSide`).
#[test]
fn cr_707_8a_clone_of_phyrexian_token_copies_neither_counters_nor_the_other_face() {
    use crate::support::{
        game::{five_color_setup_counts, put_onto_battlefield},
        inspect::counters,
        play::{cast, cast_clone_as, settle},
    };
    use managym::flow::{turn::StepKind, zones::TransformCause};

    let mut s = five_color_setup_counts(&[("Sunfall", 2), ("Gray Ogre", 4), ("Clone", 2)]);
    put_onto_battlefield(&mut s, 0, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut s, "Sunfall");
    settle(&mut s);
    let token = s.battlefield_permanents_named(0, "Incubator Token")[0];
    s.game_mut()
        .transform_permanent(token, TransformCause::Instruction);
    assert_eq!(
        s.battlefield_permanents_named(0, "Phyrexian Token"),
        vec![token]
    );
    s.set_player_mana_pool(0, "UUUU");
    cast_clone_as(&mut s, token);
    assert_eq!(
        s.battlefield_permanents_named(0, "Phyrexian Token"),
        vec![token]
    );
    assert_eq!(counters(&s, token), 1);
    assert!(s.battlefield_permanents_named(0, "Clone").is_empty());
}

mod etali_primal_conqueror {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, pin_library_top, Scenario},
        inspect::zone_of,
        play::{activate, attack_with, cast, resolve_top, select_card, settle},
    };
    use managym::{
        agent::action::{ActionSpaceKind, ActionType},
        flow::turn::StepKind,
        state::{game_object::ObjectId, player::ManaPayment, zone::ZoneType},
    };

    const ETALI: &str = "Etali, Primal Conqueror";
    const SICKNESS: &str = "Etali, Primal Sickness";

    /// Both libraries start with a land over a nonland card; returns Etali's
    /// ETB offer with `[my_land, my_nonland, their_land, their_nonland]`.
    fn etali_trigger() -> (Scenario, [ObjectId; 4]) {
        let mut s = five_color_setup(&[ETALI, "Forest", "Gray Ogre", "Llanowar Elves"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let mine = pin_library_top(&mut s, 0, &["Forest", "Gray Ogre"]);
        let theirs = pin_library_top(&mut s, 1, &["Forest", "Llanowar Elves"]);
        cast(&mut s, ETALI);
        resolve_top(&mut s);
        resolve_top(&mut s);
        (s, [mine[0], mine[1], theirs[0], theirs[1]])
    }

    /// CR 701.13a: each player exiles until their own nonland card; the
    /// lands stay exiled and both nonland hits are offered together.
    #[test]
    fn enter_exiles_each_players_library_until_a_nonland_card() {
        let (s, exiled) = etali_trigger();
        for card in exiled {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        }
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    }

    /// Any number of the exiled nonland cards (from every player) are cast
    /// free in the order chosen during resolution; the lands are never cast.
    #[test]
    fn both_players_nonland_cards_may_be_cast_for_free() {
        let (mut s, [land, ogre, their_land, elves]) = etali_trigger();
        select_card(&mut s, elves);
        select_card(&mut s, ogre);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, "Llanowar Elves").len(), 1);
        for card in [land, their_land] {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        }
    }

    /// Declining casts nothing; uncast cards stay in exile.
    #[test]
    fn declined_cards_stay_exiled() {
        let (mut s, exiled) = etali_trigger();
        assert!(s.take_action_by_type(ActionType::DeclineChoice));
        settle(&mut s);
        for card in exiled {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        }
    }

    /// Ruling 2023-04-14: uncast cards, lands included, stay exiled and cannot
    /// be cast on later turns.
    #[test]
    fn uncast_cards_cannot_be_cast_on_a_later_turn() {
        use crate::support::play::{castable, next_precombat_main_of};
        let (mut s, [_, ogre, _, _]) = etali_trigger();
        assert!(s.take_action_by_type(ActionType::DeclineChoice));
        settle(&mut s);
        next_precombat_main_of(&mut s, 0);
        s.set_player_mana_pool(0, "5");
        assert!(!castable(&mut s, ogre));
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    }

    /// Ruling 2023-04-14: losing to ten poison counters is a rule of the game,
    /// so Etali need not be on the battlefield when the tenth arrives.
    #[test]
    fn ten_poison_counters_lose_the_game_without_etali_on_the_battlefield() {
        use managym::state::permanent::CounterKind;
        let mut s = five_color_setup(&[ETALI]);
        s.game_mut().state.players[1]
            .counters
            .change(CounterKind::Poison, 10);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.pass_priority();
        assert!(s.game().is_game_over());
        assert_eq!(s.game().state.loss(1).unwrap().reason(), Some("poison"));
    }

    /// {9}{G/P}: transform at sorcery speed; the back face is an 11/11 whose
    /// combat damage to a player gives that many poison counters (CR 704.5c).
    #[test]
    fn transformed_etali_poisons_the_player_it_damages() {
        let mut s = five_color_setup(&[ETALI]);
        let etali = s.force_permanent_on_battlefield(0, ETALI);
        clear_summoning_sickness(&mut s, etali);
        s.set_player_mana_pool(0, "9G");
        activate(&mut s, etali, 0);
        settle(&mut s);
        let back = crate::support::inspect::permanent_named(&s, SICKNESS);
        assert_eq!(s.game().characteristics(back).pt(), (11, 11));
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, back);
        while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
            s.decline_block();
        }
        s.advance_to_step(StepKind::EndOfCombat);
        assert!(s.game().is_game_over());
        assert_eq!(s.game().state.loss(1).unwrap().reason(), Some("poison"));
    }
}

mod pile_on {
    use crate::support::{
        game::{five_color_setup, five_color_unfunded_setup, move_to_hand},
        inspect::{can_cast, card_of, zone_of},
        play::{cast, pass_until, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    #[test]
    fn four_creatures_convoke_it_without_mana() {
        let mut s = five_color_unfunded_setup(&["Pile On", "Gray Ogre", "Vampire Nighthawk"]);
        let card = move_to_hand(&mut s, "Pile On");
        for _ in 0..3 {
            s.force_permanent_on_battlefield(0, "Gray Ogre");
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, card), "three creatures cannot pay {{B}}");
        s.force_permanent_on_battlefield(0, "Vampire Nighthawk");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, card));
    }

    #[test]
    fn it_destroys_the_target_and_surveils() {
        let mut s = five_color_setup(&["Pile On", "Gray Ogre"]);
        let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let victim_card = card_of(&s, victim);
        cast(&mut s, "Pile On");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(victim)));
        settle(&mut s);
        assert_eq!(zone_of(&s, victim_card), Some(ZoneType::Graveyard));
    }

    /// Runs Pile On on a lone opponent creature with two distinct cards on top,
    /// calls `choose` at the surveil decision, and returns the scenario and cards.
    fn surveil_two(
        choose: impl FnOnce(
            &mut crate::support::game::Scenario,
            [managym::state::game_object::ObjectId; 2],
        ),
    ) -> (
        crate::support::game::Scenario,
        Vec<managym::state::game_object::ObjectId>,
    ) {
        let mut s = five_color_setup(&["Pile On", "Gray Ogre", "Lightning Bolt", "Hill Giant"]);
        let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let top = crate::support::game::pin_top(&mut s, &["Lightning Bolt", "Hill Giant"]);
        cast(&mut s, "Pile On");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(victim)));
        crate::support::play::spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        choose(&mut s, [top[0], top[1]]);
        settle(&mut s);
        (s, top)
    }

    /// Ruling 2024-01-12: surveil may keep every card, graveyard every card, or
    /// split them.
    #[test]
    fn surveil_two_may_keep_all_bin_all_or_split() {
        use crate::support::play::choose as act;
        let (s, top) = surveil_two(|s, _| {
            act(s, |a| {
                matches!(a, managym::agent::action::Action::Decline { .. })
            })
        });
        assert!(top
            .iter()
            .all(|c| zone_of(&s, crate::support::inspect::now(&s, *c)) == Some(ZoneType::Library)));
        let (s, top) = surveil_two(|s, top| {
            crate::support::play::select_card(s, top[0]);
            crate::support::play::select_card(s, top[1]);
        });
        assert!(top.iter().all(
            |c| zone_of(&s, crate::support::inspect::now(&s, *c)) == Some(ZoneType::Graveyard)
        ));
        let (s, top) = surveil_two(|s, top| {
            crate::support::play::select_card(s, top[0]);
            act(s, |a| {
                matches!(a, managym::agent::action::Action::Decline { .. })
            });
        });
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, top[0])),
            Some(ZoneType::Graveyard)
        );
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, top[1])),
            Some(ZoneType::Library)
        );
    }
}

/// Chrome Host Seedshark: casting a noncreature spell incubates for that
/// spell's mana value.
#[test]
fn chrome_host_seedshark_incubates_for_a_noncreature_spell() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle, spend_colorless},
    };

    let mut s = five_color_setup(&["Chrome Host Seedshark", "Skullclamp"]);
    s.force_permanent_on_battlefield(0, "Chrome Host Seedshark");
    s.set_player_mana_pool(0, "1");
    cast(&mut s, "Skullclamp");
    spend_colorless(&mut s);
    settle(&mut s);
    let tokens = s.battlefield_permanents_named(0, "Incubator Token");
    assert_eq!(tokens.len(), 1);
}

/// Ruling 2023-04-14: a noncreature spell with {X} in its cost uses the
/// chosen X for the mana value, so Mind Twist with X = 2 incubates for 3.
#[test]
fn chrome_host_seedshark_uses_the_chosen_x_for_the_spells_mana_value() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::counters_of,
        play::{cast_card, choose_mode, settle, spend_colorless},
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Chrome Host Seedshark", "Mind Twist"]);
    s.force_permanent_on_battlefield(0, "Chrome Host Seedshark");
    let twist = force_new_card_in_hand(&mut s, 0, "Mind Twist");
    cast_card(&mut s, twist);
    choose_mode(&mut s, 2);
    spend_colorless(&mut s);
    settle(&mut s);
    let [token] = s.battlefield_permanents_named(0, "Incubator Token")[..] else {
        panic!("one Incubator");
    };
    assert_eq!(counters_of(&s, token, CounterKind::PlusOnePlusOne), 3);
}

/// Chrome Host Seedshark triggers only on noncreature spells: a creature spell
/// makes no Incubator, and a mana-value-1 noncreature spell adds exactly one
/// counter.
#[test]
fn chrome_host_seedshark_ignores_creature_spells_and_counts_one_counter() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::counters_of,
        play::{cast_card, settle, spend_colorless},
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Chrome Host Seedshark", "Skullclamp", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Chrome Host Seedshark");
    s.set_player_mana_pool(0, "2R");
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    cast_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert!(s
        .battlefield_permanents_named(0, "Incubator Token")
        .is_empty());
    s.set_player_mana_pool(0, "1");
    let clamp = force_new_card_in_hand(&mut s, 0, "Skullclamp");
    cast_card(&mut s, clamp);
    spend_colorless(&mut s);
    settle(&mut s);
    let [token] = s.battlefield_permanents_named(0, "Incubator Token")[..] else {
        panic!("one Incubator");
    };
    assert_eq!(counters_of(&s, token, CounterKind::PlusOnePlusOne), 1);
}

/// Rampaging Raptor deals combat damage to the defending player and that
/// much to a planeswalker they control.
#[test]
fn rampaging_raptor_repeats_combat_damage_on_a_planeswalker() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, set_counters},
        inspect::counters_of,
        play::{attack_with, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::Target, permanent::CounterKind},
    };

    let mut s = combat_priority_setup(&["Rampaging Raptor", "Ajani Resolute"]);
    let raptor = s.force_permanent_on_battlefield(0, "Rampaging Raptor");
    clear_summoning_sickness(&mut s, raptor);
    let walker = s.force_permanent_on_battlefield(1, "Ajani Resolute");
    set_counters(&mut s, walker, CounterKind::Loyalty, 6);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, raptor);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    let _ = s.choose_target(Target::Permanent(walker));
    settle(&mut s);
    s.assert_life(1, 16);
    assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 2);
}

/// Rampaging Raptor's trigger needs combat damage dealt to an opponent: when
/// a creature blocks it, the damage goes to the creature and the planeswalker
/// is untouched.
#[test]
fn rampaging_raptor_blocked_does_not_damage_the_planeswalker() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, set_counters},
        inspect::counters_of,
        play::{attack_with, settle},
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};

    let mut s = combat_priority_setup(&["Rampaging Raptor", "Ajani Resolute", "Craw Wurm"]);
    let raptor = s.force_permanent_on_battlefield(0, "Rampaging Raptor");
    clear_summoning_sickness(&mut s, raptor);
    let walker = s.force_permanent_on_battlefield(1, "Ajani Resolute");
    set_counters(&mut s, walker, CounterKind::Loyalty, 6);
    s.force_permanent_on_battlefield(1, "Craw Wurm");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, raptor);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    s.declare_block();
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    settle(&mut s);
    assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 6);
    s.assert_life(1, 20);
}

mod invasion_of_gobakhan {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, Scenario},
        inspect::counters_of,
        play::{choose, enter_and_settle, pass_until, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{
            game_object::{AttackTarget, ObjectId},
            permanent::CounterKind,
        },
    };

    const SIEGE: &str = "Invasion of Gobakhan";
    const ARRAY: &str = "Lightshield Array";

    /// CR 310.4b: the Siege enters with its printed defense as counters.
    #[test]
    fn enters_with_three_defense_counters() {
        let mut s = combat_priority_setup(&[SIEGE]);
        let siege_object = enter_and_settle(&mut s, SIEGE);
        let siege = s.game().state.permanent_of(siege_object).unwrap();
        assert_eq!(counters_of(&s, siege, CounterKind::Defense), 3);
    }

    /// CR 310.8, 506.3d: its controller attacks it; the protector is the
    /// defending player. Combat damage removes defense counters (CR 120.3h).
    #[test]
    fn combat_damage_removes_defense_counters() {
        let mut s = combat_priority_setup(&[SIEGE, "Gray Ogre"]);
        let siege_object = enter_and_settle(&mut s, SIEGE);
        let siege = s.game().state.permanent_of(siege_object).unwrap();
        attack_siege(&mut s, siege_object, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::EndOfCombat);
        assert_eq!(counters_of(&s, siege, CounterKind::Defense), 1);
    }

    /// CR 310.10: a battle that is also a creature can't attack.
    #[test]
    fn an_animated_battle_cannot_attack() {
        use crate::support::game::until_end_of_turn;
        use managym::state::effect::Modification;
        let mut s = combat_priority_setup(&[SIEGE]);
        let siege_object = enter_and_settle(&mut s, SIEGE);
        let siege = s.game().state.permanent_of(siege_object).unwrap();
        clear_summoning_sickness(&mut s, siege);
        until_end_of_turn(&mut s, siege, Modification::BecomeCreature);
        assert!(s.game().characteristics(siege).is_creature());
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        assert!(!s.action_space().actions.iter().any(
            |a| matches!(a, Action::DeclareAttacker { permanent, .. } if *permanent == siege)
        ));
    }

    pub(super) fn attack_siege(s: &mut Scenario, siege_object: ObjectId, creature: &str) {
        let attacker = s.force_permanent_on_battlefield(0, creature);
        clear_summoning_sickness(s, attacker);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        assert!(
            siege_is_attackable(s, siege_object),
            "the opponent protects it"
        );
        choose(
            s,
            |a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(AttackTarget::Permanent(o)), .. } if *permanent == attacker && *o == siege_object),
        );
        settle(s);
    }

    fn cast_defeated_siege(s: &mut Scenario) {
        choose(s, |a| {
            matches!(
                a,
                Action::CastSpell {
                    profile: managym::state::card::SpellProfile::BackFace,
                    ..
                }
            )
        });
        settle(s);
    }

    /// A defeated Siege (CR 310.11): exiled, then offered cast transformed.
    fn defeated_siege_offer() -> Scenario {
        let mut s = combat_priority_setup(&[SIEGE, "Serra Angel"]);
        let siege_object = enter_and_settle(&mut s, SIEGE);
        attack_siege(&mut s, siege_object, "Serra Angel");
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        s
    }

    /// CR 310.11, 704.5v: the last counter's trigger exiles the Siege and
    /// the controller may cast it transformed without paying; it enters as
    /// Lightshield Array.
    #[test]
    fn defeat_casts_the_back_face_free() {
        let mut s = defeated_siege_offer();
        cast_defeated_siege(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, ARRAY).len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, SIEGE).len(), 0);
    }

    /// Ruling 2023-04-14 (087183): a permanent that becomes a copy of a Siege
    /// has no defense counters (CR 310.4b only applies on entering), so it
    /// goes to the graveyard (CR 704.5v) without exiling or casting a face.
    #[test]
    fn a_siege_copy_without_defense_counters_dies_without_the_defeat_trigger() {
        use crate::support::{
            game::{five_color_setup, force_new_card_in_hand},
            inspect::zone_of,
            play::{cast_card, spend_colorless},
        };
        use managym::state::{game_object::Target, zone::ZoneType};
        let mut s = five_color_setup(&[SIEGE, "Gray Ogre", "Mirrorform"]);
        let siege_object = enter_and_settle(&mut s, SIEGE);
        let siege = s.game().state.permanent_of(siege_object).unwrap();
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let _ = ogre;
        let mirror = force_new_card_in_hand(&mut s, 0, "Mirrorform");
        cast_card(&mut s, mirror);
        assert!(s.choose_target(Target::Permanent(siege)));
        spend_colorless(&mut s);
        crate::support::play::resolve_everything(&mut s);
        assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        assert_eq!(s.battlefield_permanents_named(0, ARRAY).len(), 0);
        assert!(s.game().state.latest_objects().any(|(i, o)| {
            o.name == "Gray Ogre" && zone_of(&s, i) == Some(ZoneType::Graveyard)
        }));
    }

    /// Ruling 2023-04-14 (1b773d): a token or non-transforming copy of a Siege
    /// that is defeated stays exiled; there is no back face to cast.
    #[test]
    fn a_nontransforming_siege_copy_stays_exiled_when_defeated() {
        use crate::support::{
            game::{five_color_setup, force_new_card_in_hand},
            inspect::{permanent_of, zone_of},
            play::{cast_card, resolve_top, spend_colorless},
        };
        use managym::state::{game_object::Target, zone::ZoneType};
        let mut s = five_color_setup(&[SIEGE, "Clever Impersonator", "Serra Angel"]);
        let siege_object = enter_and_settle(&mut s, SIEGE);
        let imp = force_new_card_in_hand(&mut s, 0, "Clever Impersonator");
        cast_card(&mut s, imp);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(
            s.game().state.permanent_of(siege_object).unwrap()
        )));
        settle(&mut s);
        let copy = permanent_of(&s, imp).expect("Impersonator entered");
        assert_eq!(counters_of(&s, copy, CounterKind::Defense), 3);
        let copy_object = s.game().permanent_object(copy).unwrap();
        attack_siege(&mut s, copy_object, "Serra Angel");
        s.advance_to_active_step(0, StepKind::EndOfCombat);
        assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        assert!(permanent_of(&s, imp).is_none());
        assert_eq!(zone_of(&s, imp), Some(ZoneType::Exile));
    }

    /// Rulings 2023-04-14 (ae26c5, 80f9db): a permanent that becomes a copy of a
    /// Siege has its controller choose a protector (the opponent, so it can be
    /// attacked), and a transforming double-faced card that is such a copy is
    /// exiled when defeated and cast transformed. Defense counters stand in for
    /// the ones Nesting Grounds would move onto it first.
    #[test]
    fn a_transforming_siege_copy_is_attackable_and_cast_transformed_when_defeated() {
        use crate::support::{
            game::{five_color_setup, force_new_card_in_hand, set_counters},
            play::{cast_card, resolve_everything, spend_colorless},
        };
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&[SIEGE, "Outland Liberator", "Mirrorform", "Serra Angel"]);
        let siege_object = enter_and_settle(&mut s, SIEGE);
        // At night, nightbound Frenzied Trapbreaker stays on its back face.
        s.game_mut()
            .scenario_set_day_night(managym::state::ability::DayNight::Night);
        let liberator = s.force_permanent_on_battlefield(0, "Outland Liberator");
        set_counters(&mut s, liberator, CounterKind::Defense, 3);
        let mirror = force_new_card_in_hand(&mut s, 0, "Mirrorform");
        cast_card(&mut s, mirror);
        assert!(s.choose_target(Target::Permanent(
            s.game().state.permanent_of(siege_object).unwrap()
        )));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        let copy_object = s.game().permanent_object(liberator).unwrap();
        assert!(s.game().characteristics(liberator).types.is_battle());
        attack_siege(&mut s, copy_object, "Serra Angel");
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        cast_defeated_siege(&mut s);
        let back = s.battlefield_permanents_named(0, "Frenzied Trapbreaker");
        assert_eq!(back.len(), 1, "cast again from exile transformed");
    }

    /// Declining the cast leaves the Siege exiled.
    #[test]
    fn declined_defeat_cast_stays_exiled() {
        let mut s = defeated_siege_offer();
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, ARRAY).len(), 0);
        assert_eq!(s.battlefield_permanents_named(0, SIEGE).len(), 0);
    }

    fn siege_is_attackable(s: &mut Scenario, siege: ObjectId) -> bool {
        s.action_space().actions.iter().any(|a| {
            matches!(a, Action::DeclareAttacker { attack: Some(AttackTarget::Permanent(o)), .. } if *o == siege)
        })
    }

    /// CR 704.5w: a battle's controller is never its protector. When
    /// control passes to the old protector, the other player now protects it.
    #[test]
    fn control_change_reassigns_the_protector() {
        let mut s = combat_priority_setup(&[SIEGE, "Gray Ogre"]);
        let siege_object = enter_and_settle(&mut s, SIEGE);
        let siege = s.game().state.permanent_of(siege_object).unwrap();
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.game_mut().state.permanents[siege]
            .as_mut()
            .unwrap()
            .controller = managym::state::game_object::PlayerId(1);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        assert!(
            !siege_is_attackable(&mut s, siege_object),
            "the new controller's opponent's turn: its own protector cannot attack it"
        );
    }

    /// CR 506.3d: the protector (the controller's opponent) defends the battle
    /// and may block creatures attacking it.
    #[test]
    fn the_protector_blocks_creatures_attacking_the_battle() {
        let mut s = combat_priority_setup(&[SIEGE, "Gray Ogre", "Gray Ogre"]);
        let siege_object = enter_and_settle(&mut s, SIEGE);
        let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let blocker = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, attacker);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        choose(
            &mut s,
            |a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(AttackTarget::Permanent(o)), .. } if *permanent == attacker && *o == siege_object),
        );
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::DeclareBlockers);
        choose(
            &mut s,
            |a| matches!(a, Action::DeclareBlocker { blocker: b, attacker: Some(t), .. } if *b == blocker && *t == attacker),
        );
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::EndOfCombat);
        let siege = s.game().state.permanent_of(siege_object).unwrap();
        assert_eq!(
            counters_of(&s, siege, CounterKind::Defense),
            3,
            "the blocker took the damage"
        );
    }

    /// Ruling 2023-04-14 (6e15f4): a battle that stops being a battle is removed
    /// from combat, so the creature that attacked it deals it no damage.
    #[test]
    fn an_attacked_battle_that_stops_being_a_battle_takes_no_combat_damage() {
        use crate::support::game::until_end_of_turn;
        use managym::state::{card::CardType, effect::Modification};
        let mut s = combat_priority_setup(&[SIEGE, "Gray Ogre"]);
        let siege_object = enter_and_settle(&mut s, SIEGE);
        let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, attacker);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        choose(
            &mut s,
            |a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(AttackTarget::Permanent(o)), .. } if *permanent == attacker && *o == siege_object),
        );
        settle(&mut s);
        let siege = s.game().state.permanent_of(siege_object).unwrap();
        let before = counters_of(&s, siege, CounterKind::Defense);
        until_end_of_turn(
            &mut s,
            siege,
            Modification::RemoveTypes(vec![CardType::Battle]),
        );
        s.advance_to_active_step(0, StepKind::EndOfCombat);
        assert_eq!(counters_of(&s, siege, CounterKind::Defense), before);
    }

    /// CR 310.10: a battle that is also a creature can't block.
    #[test]
    fn an_animated_battle_cannot_block() {
        use crate::support::game::until_end_of_turn;
        use managym::state::effect::Modification;
        let mut s = combat_priority_setup(&[SIEGE, "Gray Ogre"]);
        let siege = s.force_permanent_on_battlefield(1, SIEGE);
        let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, attacker);
        until_end_of_turn(&mut s, siege, Modification::BecomeCreature);
        assert!(s.game().characteristics(siege).is_creature());
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        choose(
            &mut s,
            |a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == attacker),
        );
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::DeclareBlockers);
        assert!(!s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::DeclareBlocker { blocker, .. } if *blocker == siege)));
    }

    /// CR 506.4: an attacking creature that stops being a creature, or becomes
    /// a battle, is removed from combat; one that merely gains a type stays.
    #[test]
    fn an_attacker_that_stops_being_a_creature_or_becomes_a_battle_leaves_combat() {
        use crate::support::game::until_end_of_turn;
        use managym::state::card::CardType;
        use managym::state::effect::Modification;
        let attacking = |s: &Scenario, id| {
            s.game()
                .state
                .combat
                .as_ref()
                .is_some_and(|c| c.attackers().any(|a| a == id))
        };
        let attack = |modification: Option<Modification>| {
            let mut s = combat_priority_setup(&["Gray Ogre"]);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            clear_summoning_sickness(&mut s, ogre);
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            choose(
                &mut s,
                |a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == ogre),
            );
            settle(&mut s);
            assert!(attacking(&s, ogre));
            if let Some(m) = modification {
                until_end_of_turn(&mut s, ogre, m);
                s.advance_to_active_step(0, StepKind::DeclareBlockers);
            }
            attacking(&s, ogre)
        };
        assert!(attack(None));
        assert!(attack(Some(Modification::AddTypes(vec![
            CardType::Artifact
        ]))));
        assert!(!attack(Some(Modification::RemoveTypes(vec![
            CardType::Creature
        ]))));
        assert!(!attack(Some(Modification::AddTypes(vec![
            CardType::Battle
        ]))));
    }

    /// Lightshield Array puts a +1/+1 counter on each creature that attacked
    /// this turn, not on creatures that stayed home.
    #[test]
    fn lightshield_array_counters_only_creatures_that_attacked() {
        let mut s = combat_priority_setup(&[ARRAY, "Gray Ogre"]);
        s.game_mut().skip_trivial = false;
        s.force_permanent_on_battlefield(0, ARRAY);
        let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let idle = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, attacker);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        let index = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == attacker))
            .expect("the ogre can attack");
        s.step_action(index);
        while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
            s.decline_attack();
        }
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(counters_of(&s, attacker, CounterKind::PlusOnePlusOne), 1);
        assert_eq!(counters_of(&s, idle, CounterKind::PlusOnePlusOne), 0);
    }

    /// Looking at the hand is its own instruction: an opponent's all-land hand
    /// is still looked at though nothing can be exiled.
    #[test]
    fn etb_looks_at_an_all_land_hand() {
        use crate::support::game::{force_new_card_in_hand, move_card};
        use managym::{
            agent::observation::Observation,
            state::{game_object::PlayerId, zone::ZoneType},
        };
        let mut s = combat_priority_setup(&[SIEGE, "Forest"]);
        force_new_card_in_hand(&mut s, 1, "Forest");
        let siege_object = crate::support::inspect::library_card(&s, 0, SIEGE);
        move_card(&mut s, siege_object, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::resolve_everything(&mut s);
        let known = Observation::for_player(s.game(), PlayerId(0))
            .opponent
            .known_hand;
        assert_eq!(known.values().sum::<u32>(), 1, "the Forest was looked at");
    }

    /// Sacrificing Lightshield Array gives each creature you control hexproof
    /// and indestructible until end of turn.
    #[test]
    fn lightshield_array_sacrifice_grants_hexproof_and_indestructible() {
        use managym::state::card::Keyword;
        let mut s = combat_priority_setup(&[ARRAY, "Gray Ogre"]);
        let array = s.force_permanent_on_battlefield(0, ARRAY);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == array),
        );
        settle(&mut s);
        let keywords = &s.game().characteristics(ogre).keywords;
        assert!(keywords.has(Keyword::Hexproof));
        assert!(keywords.has(Keyword::Indestructible));
        assert_eq!(s.battlefield_permanents_named(0, ARRAY).len(), 0);
    }

    /// Ruling 2023-04-21: only creatures you control as the sacrifice ability
    /// resolves gain the keywords; a creature entering later does not.
    #[test]
    fn lightshield_array_sacrifice_skips_creatures_that_enter_later() {
        use managym::state::card::Keyword;
        let mut s = combat_priority_setup(&[ARRAY, "Gray Ogre"]);
        let array = s.force_permanent_on_battlefield(0, ARRAY);
        let early = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == array),
        );
        settle(&mut s);
        let late = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let keywords = &s.game().characteristics(late).keywords;
        assert!(!keywords.has(Keyword::Hexproof));
        assert!(!keywords.has(Keyword::Indestructible));
        assert!(s
            .game()
            .characteristics(early)
            .keywords
            .has(Keyword::Hexproof));
    }

    /// The ETB looks at the opponent's hand and may exile a nonland card; its
    /// owner may then cast it from exile for {2} more.
    #[test]
    fn etb_exiles_a_nonland_card_and_taxes_its_owner_two() {
        use crate::support::{game::force_new_card_in_hand, inspect::zone_of};
        use managym::state::zone::ZoneType;
        let mut s = combat_priority_setup(&[SIEGE, "Gray Ogre"]);
        let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let siege_object = crate::support::inspect::library_card(&s, 0, SIEGE);
        crate::support::game::move_card(&mut s, siege_object, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        choose(
            &mut s,
            |a| matches!(a, Action::SelectCard { object, .. } if *object == ogre),
        );
        settle(&mut s);
        let exiled = s
            .game()
            .state
            .latest_objects()
            .find_map(|(i, o)| {
                (o.name == "Gray Ogre" && zone_of(&s, i) == Some(ZoneType::Exile)).then_some(i)
            })
            .expect("the Ogre was exiled");
        let casts = |s: &mut Scenario| {
            s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::CastSpell { object, .. } if *object == exiled))
        };
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(1, "RRRR");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!casts(&mut s), "{{2}}{{R}} plus {{2}} needs five mana");
        s.set_player_mana_pool(1, "RRRRR");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(casts(&mut s));
    }
}

/// "For each player, choose a creature or planeswalker card in that player's
/// graveyard. Put those cards onto the battlefield under your control. Then
/// each creature you control becomes a Phyrexian in addition to its other
/// types." You choose for both players; a planeswalker enters but is not a
/// creature, so it is no Phyrexian (CR 205.3d), and the grant is permanent
/// for the creatures that were there.
#[test]
fn breach_the_multiverse_steals_one_from_each_graveyard_and_makes_your_creatures_phyrexian() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        play::{
            cast_card, pass_until, pay_rest, resolve_everything, resolve_top, select_card,
            spend_colorless,
        },
    };
    use managym::{agent::action::ActionSpaceKind, state::game_object::PlayerId};
    let mut s = five_color_setup(&[
        "Breach the Multiverse",
        "Hill Giant",
        "Savannah Lions",
        "Ajani Resolute",
    ]);
    let ally = s.force_permanent_on_battlefield(0, "Hill Giant");
    let enemy = s.force_permanent_on_battlefield(1, "Hill Giant");
    let lions = plant_in_graveyard(&mut s, 0, "Savannah Lions");
    let ajani = plant_in_graveyard(&mut s, 1, "Ajani Resolute");
    let spell = force_new_card_in_hand(&mut s, 0, "Breach the Multiverse");
    cast_card(&mut s, spell);
    pay_rest(&mut s);
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::Priority);
    resolve_top(&mut s);
    for chosen in [lions, ajani] {
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        select_card(&mut s, chosen);
    }
    resolve_everything(&mut s);
    let [lions] = s.battlefield_permanents_named(0, "Savannah Lions")[..] else {
        panic!("Lions enter under your control")
    };
    let [ajani] = s.battlefield_permanents_named(0, "Ajani Resolute")[..] else {
        panic!("Ajani enters under your control")
    };
    for creature in [ally, lions] {
        assert!(s.game().characteristics(creature).has_subtype("Phyrexian"));
    }
    assert!(!s.game().characteristics(ajani).has_subtype("Phyrexian"));
    assert!(!s.game().characteristics(enemy).has_subtype("Phyrexian"));
}

/// Breach the Multiverse may take a card that was just milled, and a creature
/// that stops being a creature stops being a Phyrexian.
#[test]
fn breach_the_multiverse_takes_milled_cards_and_phyrexian_follows_creature_status() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, pin_top, plant_in_graveyard},
        play::{
            animate_land, cast_card, pass_until, pay_rest, resolve_everything, resolve_top,
            spend_colorless,
        },
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};
    let mut s = five_color_setup(&[
        "Breach the Multiverse",
        "Savannah Lions",
        "Ajani Resolute",
        "Mishra's Factory",
    ]);
    let factory = s.force_permanent_on_battlefield(0, "Mishra's Factory");
    crate::support::game::clear_summoning_sickness(&mut s, factory);
    animate_land(&mut s, factory, 0, "1");
    pin_top(&mut s, &["Savannah Lions"]);
    plant_in_graveyard(&mut s, 1, "Ajani Resolute");
    let spell = force_new_card_in_hand(&mut s, 0, "Breach the Multiverse");
    s.set_player_mana_pool(0, "20WWWWWWUUUUUUBBBBBBRRRRRRGGGGGG");
    cast_card(&mut s, spell);
    pay_rest(&mut s);
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::Priority);
    resolve_top(&mut s);
    resolve_everything(&mut s);
    assert!(!s
        .battlefield_permanents_named(0, "Savannah Lions")
        .is_empty());
    assert!(s.game().characteristics(factory).has_subtype("Phyrexian"));
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(!s.game().characteristics(factory).is_creature());
    assert!(!s.game().characteristics(factory).has_subtype("Phyrexian"));
    // Ruling 4cdc6da98e40: animating it again makes it a Phyrexian again.
    s.advance_to_active_step(0, StepKind::Upkeep);
    animate_land(&mut s, factory, 0, "1");
    assert!(s.game().characteristics(factory).is_creature());
    assert!(s.game().characteristics(factory).has_subtype("Phyrexian"));
}

/// Chandra, Hope's Beacon: `-X` deals X damage to each of up to two targets
/// (creatures, planeswalkers, or players); `+1` exiles five and lets you cast
/// only one instant or sorcery from among them.
#[test]
fn chandra_hopes_beacon_minus_x_hits_two_targets_and_plus_one_exiles_five() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        play::{activate, enter_and_settle, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
            zone::ZoneType,
        },
    };

    let mut s = five_color_setup(&["Chandra, Hope's Beacon", "Gray Ogre"]);
    enter_and_settle(&mut s, "Chandra, Hope's Beacon");
    let chandra = crate::support::inspect::permanent_named(&s, "Chandra, Hope's Beacon");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = crate::support::inspect::card_of(&s, ogre);

    // +1: five cards leave the library for exile.
    let library = s.zone_size(0, ZoneType::Library);
    activate(&mut s, chandra, 1);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Library), library - 5);
    assert_eq!(s.zone_size(0, ZoneType::Exile), 5);

    // -X with X = 2: one creature and one player.
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    set_counters(&mut s, chandra, CounterKind::Loyalty, 5);
    activate(&mut s, chandra, 2);
    crate::support::play::choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 18);
    assert_ne!(
        crate::support::inspect::zone_of(&s, ogre_card),
        Some(ZoneType::Battlefield)
    );
}

/// Chandra +1 ruling 0c4e00807b2a: the spell cast from the exiled cards must
/// be an instant or sorcery, but the exiled card may be a creature card whose
/// Adventure half is the instant.
#[test]
fn chandra_hopes_beacon_plus_one_casts_an_adventure_half_of_an_exiled_creature_card() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::{card_of, zone_of},
        play::{activate, cast_profile, cast_profiles, enter_and_settle, settle},
    };
    use managym::state::{card::SpellProfile, game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Chandra, Hope's Beacon", "Bonecrusher Giant", "Gray Ogre"]);
    enter_and_settle(&mut s, "Chandra, Hope's Beacon");
    let chandra = crate::support::inspect::permanent_named(&s, "Chandra, Hope's Beacon");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let giant = pin_top(&mut s, &["Bonecrusher Giant"])[0];

    activate(&mut s, chandra, 1);
    settle(&mut s);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Exile));

    // Only the instant Adventure half is offered; the creature half is not.
    let profiles = cast_profiles(&mut s, giant);
    assert!(profiles.contains(&SpellProfile::Adventure), "{profiles:?}");
    assert!(!profiles.contains(&SpellProfile::Front), "{profiles:?}");
    cast_profile(&mut s, giant, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_ne!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
}

/// Chandra +1: "You may cast one of them" — casting one exiled card ends the
/// permission to cast the other exiled cards.
#[test]
fn chandra_hopes_beacon_plus_one_permits_casting_only_one_exiled_card() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::{card_of, zone_of},
        play::{activate, cast_profile, cast_profiles, enter_and_settle, settle},
    };
    use managym::state::{card::SpellProfile, game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Chandra, Hope's Beacon", "Lightning Bolt", "Gray Ogre"]);
    enter_and_settle(&mut s, "Chandra, Hope's Beacon");
    let chandra = crate::support::inspect::permanent_named(&s, "Chandra, Hope's Beacon");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let bolts = pin_top(&mut s, &["Lightning Bolt", "Lightning Bolt"]);
    activate(&mut s, chandra, 1);
    settle(&mut s);
    assert_eq!(zone_of(&s, bolts[0]), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, bolts[1]), Some(ZoneType::Exile));
    assert!(!cast_profiles(&mut s, bolts[1]).is_empty());
    cast_profile(&mut s, bolts[0], SpellProfile::Front);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_ne!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
    assert!(
        cast_profiles(&mut s, bolts[1]).is_empty(),
        "the second exiled Bolt can no longer be cast"
    );
}

/// Chandra, Hope's Beacon: "Whenever you cast an instant or sorcery spell,
/// copy it. ... This ability triggers only once each turn." The first Bolt of
/// the turn is copied (6 damage); the second is not (3 more).
#[test]
fn chandra_hopes_beacon_copies_only_the_first_instant_or_sorcery_each_turn() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, settle},
    };
    use managym::state::game_object::{PlayerId, Target};

    let mut s = five_color_setup(&["Chandra, Hope's Beacon", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Chandra, Hope's Beacon");

    for expected_life in [14, 11] {
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        s.assert_life(1, expected_life);
    }
}

/// Chandra, Hope's Beacon +2: "Add two mana in any combination of colors."
#[test]
fn chandra_hopes_beacon_plus_two_adds_two_mana() {
    use crate::support::{
        game::five_color_setup,
        play::{activate, settle},
    };

    let mut s = five_color_setup(&["Chandra, Hope's Beacon"]);
    let chandra = s.force_permanent_on_battlefield(0, "Chandra, Hope's Beacon");
    s.set_player_mana_pool(0, "");
    activate(&mut s, chandra, 0);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
}

mod voldaren_thrillseeker {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, Scenario},
        inspect::{card_of, counters_of, permanent_of, zone_of},
        play::{activate, enter_until_target, offers_ability, resolve_top, settle},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        permanent::CounterKind,
        zone::ZoneType,
    };

    fn setup() -> Scenario {
        five_color_setup(&["Voldaren Thrillseeker", "Hill Giant"])
    }

    /// CR 702.165a: targeting itself puts two counters on it and grants no
    /// duplicate ability: it keeps exactly its own printed one.
    #[test]
    fn backup_on_itself_puts_two_counters_without_a_second_ability() {
        let mut s = setup();
        let id = enter_until_target(&mut s, "Voldaren Thrillseeker");
        let me = permanent_of(&s, id).unwrap();
        assert!(s.choose_target(Target::Permanent(me)));
        settle(&mut s);
        assert_eq!(counters_of(&s, me, CounterKind::PlusOnePlusOne), 2);
        assert_eq!(s.game().characteristics(me).pt(), (3, 3));
        assert!(offers_ability(&mut s, me, 0));
        assert!(!offers_ability(&mut s, me, 1));
    }

    /// Backup on another creature: it gets the counters and the sacrifice
    /// ability, which deals damage equal to its last known power; the
    /// Thrillseeker keeps its own printed ability.
    #[test]
    fn backup_on_another_creature_grants_the_sacrifice_ability() {
        let mut s = setup();
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        clear_summoning_sickness(&mut s, giant);
        let id = enter_until_target(&mut s, "Voldaren Thrillseeker");
        let thrill = permanent_of(&s, id).unwrap();
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(counters_of(&s, giant, CounterKind::PlusOnePlusOne), 2);
        assert_eq!(counters_of(&s, thrill, CounterKind::PlusOnePlusOne), 0);
        assert!(offers_ability(&mut s, thrill, 0));
        assert!(offers_ability(&mut s, giant, 0));

        s.set_player_mana_pool(0, "1");
        let giant_card = card_of(&s, giant);
        activate(&mut s, giant, 0);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(s.life(1), 20 - 5, "Hill Giant 3/3 with two counters");
        assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Graveyard));
    }
}

mod deeproot_wayfinder {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard, Scenario},
        inspect::{library_top, offered_cards, permanent_of, tapped, zone_of},
        play::{attack_with, choose, pass_until, select_card, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::zone::ZoneType,
    };

    fn attack_unblocked() -> (Scenario, managym::state::game_object::ObjectId) {
        let mut s = five_color_setup(&["Deeproot Wayfinder", "Forest"]);
        let forest = plant_in_graveyard(&mut s, 0, "Forest");
        let w = s.force_permanent_on_battlefield(0, "Deeproot Wayfinder");
        clear_summoning_sickness(&mut s, w);
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, w);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        (s, forest)
    }

    /// Surveil 1 first, then an optional non-targeted return of a land
    /// card from the graveyard, entering tapped; the surveilled land is a
    /// legal choice.
    #[test]
    fn surveil_then_returns_a_graveyard_land_tapped() {
        let (mut s, forest) = attack_unblocked();
        let top = library_top(&s, 0);
        assert_eq!(offered_cards(&s), [top]);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        assert!(offered_cards(&s).contains(&forest));
        select_card(&mut s, forest);
        settle(&mut s);
        let p = permanent_of(&s, forest).expect("land returned");
        assert!(tapped(&s, p));
    }

    #[test]
    fn the_land_may_be_declined() {
        let (mut s, forest) = attack_unblocked();
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, forest), Some(ZoneType::Graveyard));
    }
}

/// CR 712.14: Vorinclex returns transformed as The Grand Evolution, a Saga whose
/// chapter I mills ten cards.
#[test]
fn vorinclex_transforms_into_the_grand_evolution() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, permanent_named},
        play::enter_and_settle,
    };
    let mut s = five_color_setup(&["Vorinclex"]);
    enter_and_settle(&mut s, "Vorinclex");
    let permanent = permanent_named(&s, "Vorinclex");
    s.game_mut()
        .transform_permanent(permanent, managym::flow::zones::TransformCause::Instruction);
    assert_eq!(
        s.game().state[card_of(&s, permanent)].name,
        "The Grand Evolution"
    );
}

/// CR 712.14: Heliod transforms into Heliod, the Warped Eclipse, a 4/6 blue and
/// white God.
#[test]
fn heliod_the_radiant_dawn_transforms_into_the_warped_eclipse() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, permanent_named},
        play::enter_and_settle,
    };
    let mut s = five_color_setup(&["Heliod, the Radiant Dawn"]);
    enter_and_settle(&mut s, "Heliod, the Radiant Dawn");
    let permanent = permanent_named(&s, "Heliod, the Radiant Dawn");
    s.game_mut()
        .transform_permanent(permanent, managym::flow::zones::TransformCause::Instruction);
    assert_eq!(
        s.game().state[card_of(&s, permanent)].name,
        "Heliod, the Warped Eclipse"
    );
    assert_eq!(s.game().characteristics(permanent).pt(), (4, 6));
}

/// CR 712.14: Rona transforms into Rona, Tolarian Obliterator, a 5/5 trampler.
#[test]
fn rona_herald_of_invasion_transforms_into_the_obliterator() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, keywords, permanent_named},
        play::enter_and_settle,
    };
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Rona, Herald of Invasion"]);
    enter_and_settle(&mut s, "Rona, Herald of Invasion");
    let permanent = permanent_named(&s, "Rona, Herald of Invasion");
    s.game_mut()
        .transform_permanent(permanent, managym::flow::zones::TransformCause::Instruction);
    assert_eq!(
        s.game().state[card_of(&s, permanent)].name,
        "Rona, Tolarian Obliterator"
    );
    assert_eq!(s.game().characteristics(permanent).pt(), (5, 5));
    assert!(keywords(&s, permanent).has(Keyword::Trample));
}

/// Invasion of Amonkhet: each player mills three, then each opponent discards
/// a card and you draw a card.
#[test]
fn invasion_of_amonkhet_mills_both_players_then_discards_and_draws() {
    use crate::support::{game::five_color_setup, play::enter_and_settle};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Invasion of Amonkhet", "Gray Ogre"]);
    s.force_card_in_hand(1, "Gray Ogre");
    let library = s.zone_size(1, ZoneType::Library);
    let hand = s.zone_size(0, ZoneType::Hand);
    enter_and_settle(&mut s, "Invasion of Amonkhet");
    assert_eq!(s.zone_size(1, ZoneType::Library), library - 3);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 3);
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), 3 + 1);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// Invasion of Amonkhet resolves in order: the mill comes first, so the card
/// the opponent then discards lands on top of the milled cards.
#[test]
fn invasion_of_amonkhet_mills_before_the_discard() {
    use crate::support::{game::five_color_setup, play::enter_and_settle};
    use managym::state::{game_object::PlayerId, zone::ZoneType};
    let mut s = five_color_setup(&["Invasion of Amonkhet", "Gray Ogre"]);
    s.force_card_in_hand(1, "Gray Ogre");
    enter_and_settle(&mut s, "Invasion of Amonkhet");
    let graveyard: Vec<String> = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Graveyard, PlayerId(1))
        .iter()
        .map(|id| s.game().state[*id].name.to_string())
        .collect();
    assert_eq!(graveyard.len(), 4);
    assert_eq!(graveyard.last().map(String::as_str), Some("Gray Ogre"));
}

/// Invasion of Amonkhet // Lazotep Convert: the defeated Siege is cast
/// transformed and enters as a copy of a creature card in a graveyard.
mod lazotep_convert {
    use super::invasion_of_gobakhan::attack_siege;
    use crate::support::{
        game::{combat_priority_setup, plant_in_graveyard, Scenario},
        play::{choose, enter_and_settle, pass_until, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::game_object::{ObjectId, Target},
    };

    const SIEGE: &str = "Invasion of Amonkhet";

    /// Casts the defeated Siege transformed and lets it resolve, stopping at
    /// the copy choice.
    fn cast_back_face(s: &mut Scenario) {
        choose(s, |a| {
            matches!(
                a,
                managym::agent::action::Action::CastSpell {
                    profile: managym::state::card::SpellProfile::BackFace,
                    ..
                }
            )
        });
        pass_until(s, ActionSpaceKind::ChooseTarget);
    }

    /// Defeats the Siege, casts Lazotep Convert, and has it enter as a copy of
    /// the creature card planted in the controller's graveyard.
    fn lazotep_copying(creature: &str) -> (Scenario, ObjectId) {
        let mut s = combat_priority_setup(&[SIEGE, "Serra Angel", creature]);
        let siege_object = enter_and_settle(&mut s, SIEGE);
        let card = plant_in_graveyard(&mut s, 0, creature);
        attack_siege(&mut s, siege_object, "Serra Angel");
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        cast_back_face(&mut s);
        assert!(
            s.choose_target(Target::GraveyardCard(card)),
            "copy the graveyard card"
        );
        settle(&mut s);
        (s, card)
    }

    /// Ruling 2023-04-14 (4740561a120e): Lazotep Convert copies exactly what
    /// was printed on the creature card (name, ability), except it is a 4/4
    /// and a black Zombie in addition to its other colors and types.
    #[test]
    fn lazotep_convert_copies_the_printed_card_with_its_exceptions() {
        let (s, _) = lazotep_copying("Mindful Biomancer");
        let copy = s.battlefield_permanents_named(0, "Mindful Biomancer");
        assert_eq!(copy.len(), 1, "entered as the copied card");
        assert!(s
            .battlefield_permanents_named(0, "Lazotep Convert")
            .is_empty());
        let c = s.game().characteristics(copy[0]);
        assert_eq!(c.pt(), (4, 4));
        assert!(c.has_subtype("Zombie"));
        assert!(c.has_subtype("Dryad"));
        assert!(c.colors.contains(&managym::state::mana::Color::Black));
        assert!(c.colors.contains(&managym::state::mana::Color::Green));
        assert!(!c.colors.contains(&managym::state::mana::Color::Blue));
    }

    /// Ruling 2023-04-14 (d6a3e880b66b): the copied card's enters-the-battlefield
    /// abilities trigger as Lazotep Convert enters.
    #[test]
    fn lazotep_convert_triggers_the_copied_enters_ability() {
        let mut s = combat_priority_setup(&[SIEGE, "Serra Angel", "Cauldron Familiar"]);
        let siege_object = enter_and_settle(&mut s, SIEGE);
        let card = plant_in_graveyard(&mut s, 0, "Cauldron Familiar");
        attack_siege(&mut s, siege_object, "Serra Angel");
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let life = s.game().state.players[0].life;
        cast_back_face(&mut s);
        assert!(s.choose_target(Target::GraveyardCard(card)));
        settle(&mut s);
        assert_eq!(
            s.game().state.players[0].life,
            life + 1,
            "copied ETB gained life"
        );
    }
}

/// Zilortha, Apex of Ikoria (CR 510.1c): a blocked non-Human creature may
/// assign its combat damage as though it weren't blocked, all or nothing;
/// the blocker still deals its own damage. Humans are not offered the choice.
mod zilortha_unblocked_damage {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, Scenario},
        play::{attack_with, choose_mode},
    };
    use managym::{
        flow::{decision::Decision, turn::StepKind},
        state::game_object::PlayerId,
    };

    fn blocked_attack(attacker: &str) -> (Scenario, managym::state::game_object::PermanentId) {
        let mut s = combat_priority_setup(&[attacker, "Glory Seeker", "Zilortha, Apex of Ikoria"]);
        s.force_permanent_on_battlefield(0, "Zilortha, Apex of Ikoria");
        let creature = s.force_permanent_on_battlefield(0, attacker);
        let blocker = s.force_permanent_on_battlefield(1, "Glory Seeker");
        clear_summoning_sickness(&mut s, creature);
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, creature);
        s.advance_to_step(StepKind::DeclareBlockers);
        s.declare_block();
        s.advance_to_step(StepKind::CombatDamage);
        (s, blocker)
    }

    fn asks_unblocked(s: &Scenario) -> bool {
        matches!(
            s.game()
                .state
                .suspended_decision
                .as_ref()
                .map(|d| &d.decision),
            Some(Decision::AssignCombatDamage { blocker: None, .. })
        )
    }

    #[test]
    fn a_blocked_non_human_may_assign_all_its_damage_to_the_defender() {
        let (mut s, blocker) = blocked_attack("Gray Ogre");
        assert!(asks_unblocked(&s));
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        let life = s.life(1);
        choose_mode(&mut s, 1);
        assert_eq!(s.life(1), life - 2);
        assert_eq!(
            s.game().state.permanents[blocker]
                .as_ref()
                .map(|p| p.damage),
            Some(0)
        );
    }

    #[test]
    fn declining_assigns_damage_to_the_blocker_as_usual() {
        let (mut s, blocker) = blocked_attack("Gray Ogre");
        let life = s.life(1);
        choose_mode(&mut s, 0);
        assert_eq!(s.life(1), life);
        assert!(s.game().state.permanents[blocker].is_none());
    }

    #[test]
    fn the_choice_comes_before_damage_and_the_blocker_still_deals_its_own() {
        let (mut s, blocker) = blocked_attack("Gray Ogre");
        let life = s.life(1);
        assert!(asks_unblocked(&s), "asked just before damage is dealt");
        assert_eq!(s.life(1), life);
        assert_eq!(
            s.game().state.permanents[blocker]
                .as_ref()
                .map(|p| p.damage),
            Some(0)
        );
        choose_mode(&mut s, 1);
        assert_eq!(s.life(1), life - 2, "all damage went to the defender");
        assert!(
            s.battlefield_permanents_named(0, "Gray Ogre").is_empty(),
            "the blocker's damage still killed the attacker"
        );
    }

    #[test]
    fn the_choice_offers_only_decline_or_all_and_carries_the_real_damage() {
        use managym::agent::action::Action;
        let (s, _) = blocked_attack("Gray Ogre");
        let modes: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .map(|action| match action {
                Action::ChooseMode { mode, .. } => *mode,
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        assert_eq!(modes, vec![0, 1], "never one offer per point of damage");
        let Some(Decision::AssignCombatDamage {
            remaining,
            blocker: None,
            ..
        }) = s
            .game()
            .state
            .suspended_decision
            .as_ref()
            .map(|d| &d.decision)
        else {
            panic!("expected the unblocked choice");
        };
        assert_eq!(*remaining, 2, "Gray Ogre's real damage");
        let context = s.game().decision_context(PlayerId(0)).unwrap();
        assert_eq!(context.stage, "assign_combat_damage");
        assert!(context.instruction.contains("as though it weren't blocked"));
    }

    #[test]
    fn a_forked_game_answers_the_choice_independently() {
        let (mut s, _) = blocked_attack("Gray Ogre");
        let fork = s.game().clone();
        let life = s.life(1);
        choose_mode(&mut s, 1);
        assert_eq!(s.life(1), life - 2);
        assert!(matches!(
            fork.state.suspended_decision.as_ref().map(|d| &d.decision),
            Some(Decision::AssignCombatDamage { blocker: None, .. })
        ));
        assert_eq!(fork.state.players[1].life, life);
    }

    #[test]
    fn a_blocked_human_is_not_offered_the_choice() {
        let (s, _) = blocked_attack("Glory Seeker");
        assert!(!asks_unblocked(&s));
    }
}

/// Invasion of Ikoria searches for a non-Human creature with mana value X or
/// less; a Human is never found, and X below the mana value finds nothing.
#[test]
fn invasion_of_ikoria_searches_for_a_non_human_creature_with_mana_value_x_or_less() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, choose, choose_mode, resolve_top, settle},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    let run = |x: usize, creature: &str| {
        let mut s = five_color_unfunded_setup(&["Invasion of Ikoria", creature]);
        let card = force_new_card_in_hand(&mut s, 0, "Invasion of Ikoria");
        s.set_player_mana_pool(0, &format!("{x}GG"));
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, card);
        choose_mode(&mut s, x);
        resolve_top(&mut s);
        resolve_top(&mut s);
        for _ in 0..4 {
            if s.action_space().kind == ActionSpaceKind::LookAndSelect {
                choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
            } else if s.action_space().kind != ActionSpaceKind::Priority {
                choose_mode(&mut s, 1);
            }
        }
        settle(&mut s);
        s.battlefield_permanents_named(0, creature).len()
    };
    assert_eq!(run(3, "Gray Ogre"), 1, "Ogre, mana value 3");
    assert_eq!(run(2, "Gray Ogre"), 0, "mana value 3 is above X = 2");
    assert_eq!(run(3, "Glory Seeker"), 0, "Human is excluded");
}

/// Heliod, the Warped Eclipse: spells cost {1} less for each card opponents
/// drew this turn. The reduction is generic only and never changes the
/// spell's mana cost or mana value.
#[test]
fn heliod_the_warped_eclipse_reduces_only_generic_cost_per_opponent_draw() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::cast_card,
    };
    use managym::state::game_object::PlayerId;
    let mut s = five_color_unfunded_setup(&["Heliod, the Radiant Dawn", "Gray Ogre"]);
    let heliod = s.force_permanent_on_battlefield(0, "Heliod, the Radiant Dawn");
    s.game_mut()
        .transform_permanent(heliod, managym::flow::zones::TransformCause::Instruction);
    s.game_mut().draw_cards(PlayerId(1), 3);
    crate::support::play::settle(&mut s);
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    // Gray Ogre costs {2}{R}: three draws remove both generic but not the R.
    assert_eq!(
        crate::support::inspect::observed(&s, heliod).mana_value(),
        4,
        "the reduction never changes a mana value"
    );
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !s.action_space().actions.iter().any(|a| matches!(a, managym::agent::action::Action::CastSpell { object, .. } if *object == ogre)),
        "the colored {{R}} is never reduced"
    );
    s.set_player_mana_pool(0, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, ogre);
    let on_stack = s.game().state.stack_objects.len();
    assert_eq!(on_stack, 1, "cast for {{R}} alone");
}

/// Heliod, the Warped Eclipse never changes the mana cost or mana value of the
/// spell it makes cheaper: Gray Ogre cast for {R} alone is still mana value 3.
#[test]
fn heliod_the_warped_eclipse_leaves_the_cast_spells_mana_value_unchanged() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::cast_card,
    };
    use managym::state::game_object::PlayerId;
    let mut s = five_color_unfunded_setup(&["Heliod, the Radiant Dawn", "Gray Ogre"]);
    let heliod = s.force_permanent_on_battlefield(0, "Heliod, the Radiant Dawn");
    s.game_mut()
        .transform_permanent(heliod, managym::flow::zones::TransformCause::Instruction);
    s.game_mut().draw_cards(PlayerId(1), 2);
    crate::support::play::settle(&mut s);
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    s.set_player_mana_pool(0, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, ogre);
    let observation = managym::agent::observation::Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(observation.stack_objects[0].effective_mana_value(), Some(3));
}

/// Ruling 2023-04-14: cost increases (here Thalia's {1} on a noncreature
/// spell) apply before Heliod's reduction (CR 601.2f). With one opposing
/// draw, Lightning Bolt costs {R}{1} then {R}, not {R} then {R}{1}.
#[test]
fn heliod_the_warped_eclipse_reduces_after_cost_increases() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::castable_with_pool,
    };
    use managym::state::game_object::PlayerId;
    let mut s = five_color_unfunded_setup(&[
        "Heliod, the Radiant Dawn",
        "Thalia, Guardian of Thraben",
        "Lightning Bolt",
    ]);
    let heliod = s.force_permanent_on_battlefield(0, "Heliod, the Radiant Dawn");
    s.game_mut()
        .transform_permanent(heliod, managym::flow::zones::TransformCause::Instruction);
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(
        !castable_with_pool(&mut s, "R", bolt),
        "taxed to {{1}}{{R}}"
    );
    s.game_mut().draw_cards(PlayerId(1), 1);
    crate::support::play::settle(&mut s);
    assert!(
        castable_with_pool(&mut s, "R", bolt),
        "reduced after the tax"
    );
}

/// Ruling 2023-04-14: Heliod's flash applies only to casting spells, so on the
/// opponent's turn a creature spell is castable but a land is not playable.
#[test]
fn heliod_the_warped_eclipse_grants_flash_only_to_spells() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::can_play_land,
        play::castable_with_pool,
    };
    use managym::flow::turn::StepKind;
    for with_heliod in [false, true] {
        let mut s =
            five_color_unfunded_setup(&["Heliod, the Radiant Dawn", "Gray Ogre", "Dryad Arbor"]);
        if with_heliod {
            let heliod = s.force_permanent_on_battlefield(0, "Heliod, the Radiant Dawn");
            s.game_mut()
                .transform_permanent(heliod, managym::flow::zones::TransformCause::Instruction);
        }
        s.advance_to_active_step(1, StepKind::Main);
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let arbor = force_new_card_in_hand(&mut s, 0, "Dryad Arbor");
        s.pass_priority();
        assert_eq!(castable_with_pool(&mut s, "2R", ogre), with_heliod);
        assert!(!can_play_land(&s, arbor));
    }
}

/// Ruling 2023-04-14: the reduction applies to a flashback cost. Faithless
/// Looting's {2}{R} flashback costs {R} after two opposing draws.
#[test]
fn heliod_the_warped_eclipse_reduces_a_flashback_cost() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, castable_with_pool, settle},
    };
    use managym::state::game_object::PlayerId;
    let mut s = five_color_unfunded_setup(&["Heliod, the Radiant Dawn", "Faithless Looting"]);
    let heliod = s.force_permanent_on_battlefield(0, "Heliod, the Radiant Dawn");
    s.game_mut()
        .transform_permanent(heliod, managym::flow::zones::TransformCause::Instruction);
    let looting = force_new_card_in_hand(&mut s, 0, "Faithless Looting");
    s.set_player_mana_pool(0, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, looting);
    settle(&mut s);
    assert!(
        !castable_with_pool(&mut s, "R", looting),
        "flashback is {{2}}{{R}}"
    );
    s.game_mut().draw_cards(PlayerId(1), 2);
    settle(&mut s);
    assert!(castable_with_pool(&mut s, "R", looting), "reduced to {{R}}");
}

/// Ruling 2023-04-14: X is chosen before the total cost is calculated, so one
/// opposing draw turns Mind Twist's X = 2 cost {2}{B} into {1}{B}, while the
/// spell's mana value still counts X.
#[test]
fn heliod_the_warped_eclipse_reduces_the_total_cost_after_x_is_chosen() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, choose_mode, settle},
    };
    use managym::state::game_object::PlayerId;
    let mut s = five_color_unfunded_setup(&["Heliod, the Radiant Dawn", "Mind Twist"]);
    let heliod = s.force_permanent_on_battlefield(0, "Heliod, the Radiant Dawn");
    s.game_mut()
        .transform_permanent(heliod, managym::flow::zones::TransformCause::Instruction);
    s.game_mut().draw_cards(PlayerId(1), 1);
    settle(&mut s);
    let twist = force_new_card_in_hand(&mut s, 0, "Mind Twist");
    s.set_player_mana_pool(0, "1B");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, twist);
    choose_mode(&mut s, 2);
    let observation = managym::agent::observation::Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(observation.stack_objects[0].effective_mana_value(), Some(3));
}

mod rona_herald_of_invasion {
    use crate::support::{
        game::{clear_hand, five_color_setup, force_new_card_in_hand, Scenario},
        inspect::{counters_of, now as now_card, permanent_named, tapped, zone_of},
        play::{
            cast_card, enter_and_settle, pay_rest, play_land, resolve_top, select_card, settle,
            tap, target_opponent,
        },
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::zones::TransformCause,
        state::{permanent::CounterKind, zone::ZoneType},
    };

    const RONA: &str = "Rona, Herald of Invasion";

    fn tapped_rona(extra: &[&str]) -> (Scenario, managym::state::game_object::PermanentId) {
        let mut names = vec![RONA];
        names.extend_from_slice(extra);
        let mut s = five_color_setup(&names);
        enter_and_settle(&mut s, RONA);
        let rona = permanent_named(&s, RONA);
        tap(&mut s, rona);
        (s, rona)
    }

    /// Ruling 2023-04-14 (1d2ce18950eb): the untap trigger goes on the stack
    /// above the legendary spell, so it resolves first; a nonlegendary spell
    /// causes no trigger.
    #[test]
    fn untap_trigger_resolves_before_the_legendary_spell() {
        let (mut s, rona) = tapped_rona(&["Vorinclex", "Gray Ogre"]);
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        cast_card(&mut s, ogre);
        settle(&mut s);
        assert!(tapped(&s, rona), "a nonlegendary spell does not untap Rona");
        let vorinclex = force_new_card_in_hand(&mut s, 0, "Vorinclex");
        cast_card(&mut s, vorinclex);
        pay_rest(&mut s);
        assert_eq!(s.game().state.stack_objects.len(), 2, "spell and trigger");
        resolve_top(&mut s);
        assert!(!tapped(&s, rona), "the trigger resolved first");
        assert_eq!(
            s.game().state.stack_objects.len(),
            1,
            "the legendary spell is still on the stack"
        );
        assert_ne!(zone_of(&s, vorinclex), Some(ZoneType::Battlefield));
    }

    /// Ruling 2023-04-14 (6db379c77654): playing a legendary land is not
    /// casting a spell.
    #[test]
    fn playing_a_legendary_land_does_not_untap() {
        let (mut s, rona) = tapped_rona(&["Karakas"]);
        force_new_card_in_hand(&mut s, 0, "Karakas");
        play_land(&mut s, "Karakas");
        settle(&mut s);
        assert!(s.game().state.stack_objects.is_empty());
        assert!(tapped(&s, rona));
    }

    /// A transformed Rona whose damage trigger casts `spell` from the
    /// controller's hand (the only card left) after a Lightning Bolt hits it.
    fn bolted_obliterator(
        spell: &str,
        extra: &[&str],
    ) -> (Scenario, managym::state::game_object::ObjectId) {
        let mut names = vec![RONA, spell, "Lightning Bolt"];
        names.extend_from_slice(extra);
        let mut s = five_color_setup(&names);
        enter_and_settle(&mut s, RONA);
        let rona = permanent_named(&s, RONA);
        s.game_mut()
            .transform_permanent(rona, TransformCause::Instruction);
        clear_hand(&mut s, 0);
        let card = force_new_card_in_hand(&mut s, 0, spell);
        crate::support::play::bolt(&mut s, rona);
        (s, card)
    }

    /// Ruling 2023-04-14 (8697b2bdb4e8, 1abd98e24db7): the exiled nonland card
    /// is cast during the trigger's resolution, and an {X} spell has X = 0.
    #[test]
    fn free_cast_happens_during_resolution_with_x_zero() {
        let (mut s, card) = bolted_obliterator("Mind Twist", &[]);
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        let hand = s.zone_size(1, ZoneType::Hand);
        select_card(&mut s, card);
        if s.action_space().kind != ActionSpaceKind::Priority {
            target_opponent(&mut s);
        }
        assert_eq!(
            crate::support::inspect::stack_spell_card(&s, "Mind Twist"),
            now_card(&s, card),
            "the spell is on the stack while the trigger is still resolving"
        );
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        assert_eq!(
            s.zone_size(1, ZoneType::Hand),
            hand,
            "X = 0 discards nothing"
        );
    }

    /// Ruling 2023-04-14 (6c3c36d17c26): a free cast offers no alternative
    /// cost, so an impending Overlord enters as a creature with no time counters.
    #[test]
    fn free_cast_offers_no_alternative_cost() {
        let (mut s, card) = bolted_obliterator("Overlord of the Balemurk", &[]);
        resolve_top(&mut s);
        select_card(&mut s, card);
        settle(&mut s);
        let overlord = permanent_named(&s, "Overlord of the Balemurk");
        assert_eq!(counters_of(&s, overlord, CounterKind::Time), 0);
        assert_eq!(s.game().characteristics(overlord).pt(), (5, 5));
    }

    /// A random land card may be put onto the battlefield under your control.
    #[test]
    fn a_random_land_may_be_put_onto_the_battlefield() {
        let (mut s, card) = bolted_obliterator("Forest", &[]);
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
    }
}

mod vorinclex_the_grand_evolution {
    use crate::support::{
        game::{five_color_setup, Scenario},
        inspect::{counters_of, hand, library_card},
        play::{choose_mode, reach_chapter, resolve_top, search_select, settle},
    };
    use managym::{
        agent::action::ActionType,
        flow::zones::TransformCause,
        state::{
            game_object::{PermanentId, Target},
            permanent::CounterKind,
        },
    };

    /// A transformed Vorinclex (The Grand Evolution) with two of its
    /// controller's creatures.
    fn saga_with_two_ogres() -> (Scenario, PermanentId, [PermanentId; 2]) {
        let mut s = five_color_setup(&["Vorinclex", "Lightning Bolt", "Gray Ogre"]);
        let saga = s.force_permanent_on_battlefield(0, "Vorinclex");
        s.game_mut()
            .transform_permanent(saga, TransformCause::Instruction);
        let ogres = [
            s.force_permanent_on_battlefield(0, "Gray Ogre"),
            s.force_permanent_on_battlefield(0, "Gray Ogre"),
        ];
        (s, saga, ogres)
    }

    /// Ruling 2023-04-14 (3a483618c6df): any land with the Forest type may
    /// be found, not just cards named Forest.
    #[test]
    fn the_search_finds_any_land_with_the_forest_type() {
        let mut s = five_color_setup(&["Vorinclex", "Breeding Pool", "Forest"]);
        let vorinclex = library_card(&s, 0, "Vorinclex");
        crate::support::game::move_card(
            &mut s,
            vorinclex,
            managym::state::zone::ZoneType::Battlefield,
        );
        s.game_mut().scenario_refresh_priority().unwrap();
        let offered = search_select(&mut s, |name| name == "Breeding Pool");
        assert!(offered.iter().any(|n| n == "Breeding Pool"));
        assert!(hand(&s, 0)
            .iter()
            .any(|c| s.game().state[*c].name == "Breeding Pool"));
    }

    /// Ruling 2023-04-14 (4fdb8dabe9e5): the creatures gaining the fight
    /// ability are fixed as chapter III resolves; a later arrival lacks it.
    #[test]
    fn chapter_three_fixes_its_affected_creatures_as_it_resolves() {
        let (mut s, saga, ogres) = saga_with_two_ogres();
        reach_chapter(&mut s, saga, 3);
        resolve_top(&mut s);
        settle(&mut s);
        let late = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let granted =
            |s: &Scenario, p: PermanentId| s.game().characteristics(p).activated_abilities.len();
        assert!(granted(&s, ogres[0]) > granted(&s, late));
        assert_eq!(granted(&s, ogres[0]), granted(&s, ogres[1]));
    }

    fn chapter_two_on_stack() -> (Scenario, [PermanentId; 2]) {
        let (mut s, saga, ogres) = saga_with_two_ogres();
        reach_chapter(&mut s, saga, 2);
        for ogre in ogres {
            assert!(s.choose_target(Target::Permanent(ogre)));
        }
        let _ = s.take_action_by_type(ActionType::DeclineChoice);
        choose_mode(&mut s, 5);
        (s, ogres)
    }

    /// Ruling 2023-04-14 (5cc738a7d645): targets and distribution are chosen
    /// as the ability goes on the stack, before it resolves.
    #[test]
    fn chapter_two_chooses_targets_and_distribution_on_the_stack() {
        let (mut s, ogres) = chapter_two_on_stack();
        assert_eq!(s.game().state.stack_objects.len(), 1);
        assert_eq!(counters_of(&s, ogres[0], CounterKind::PlusOnePlusOne), 0);
        resolve_top(&mut s);
        assert_eq!(counters_of(&s, ogres[0], CounterKind::PlusOnePlusOne), 5);
        assert_eq!(counters_of(&s, ogres[1], CounterKind::PlusOnePlusOne), 2);
    }

    /// Ruling 2023-04-14 (ed4eeb177e50): an illegal target's share is lost;
    /// the other keeps its original share.
    #[test]
    fn chapter_two_keeps_its_distribution_when_a_target_is_illegal() {
        use crate::support::{game::move_card, inspect::card_of};
        let (mut s, ogres) = chapter_two_on_stack();
        let gone = card_of(&s, ogres[1]);
        move_card(&mut s, gone, managym::state::zone::ZoneType::Graveyard);
        resolve_top(&mut s);
        assert_eq!(counters_of(&s, ogres[0], CounterKind::PlusOnePlusOne), 5);
    }
}

mod hoarding_broodlord {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{library_card, zone_of},
        play::{castable, select_card, settle},
    };
    use managym::state::zone::ZoneType;

    fn exiled_by_broodlord() -> (
        crate::support::game::Scenario,
        managym::state::game_object::ObjectId,
        managym::state::game_object::ObjectId,
        managym::state::game_object::PermanentId,
    ) {
        let mut s = five_color_unfunded_setup(&[
            "Hoarding Broodlord",
            "Gray Ogre",
            "Hill Giant",
            "Act of Treason",
        ]);
        let helpers: Vec<_> = (0..3)
            .map(|_| s.force_permanent_on_battlefield(0, "Gray Ogre"))
            .collect();
        for helper in helpers {
            crate::support::game::clear_summoning_sickness(&mut s, helper);
        }
        let ogre_in_hand = {
            let card = library_card(&s, 0, "Gray Ogre");
            crate::support::game::move_card(&mut s, card, ZoneType::Hand)
        };
        let broodlord = library_card(&s, 0, "Hoarding Broodlord");
        let broodlord = crate::support::game::move_card(&mut s, broodlord, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::LookAndSelect,
        );
        let giant = library_card(&s, 0, "Hill Giant");
        select_card(&mut s, giant);
        settle(&mut s);
        let exiled = crate::support::inspect::now(&s, giant);
        let permanent = s.game().state.permanent_of(broodlord).unwrap();
        (s, exiled, ogre_in_hand, permanent)
    }

    #[test]
    fn it_exiles_a_searched_card_that_can_be_cast_with_convoke() {
        let (mut s, exiled, ogre_in_hand, _) = exiled_by_broodlord();
        assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
        assert!(
            castable(&mut s, exiled),
            "convoke pays for the exiled spell"
        );
        assert!(
            !castable(&mut s, ogre_in_hand),
            "spells cast from hand have no convoke"
        );
    }

    /// Ruling 2023-04-14: a control change does not change who may play the
    /// exiled card, so the Broodlord's new controller cannot.
    #[test]
    fn a_control_change_does_not_let_the_new_controller_play_it() {
        use crate::support::play::{cast_card, resolve_everything};
        use managym::{flow::turn::StepKind, state::game_object::Target};
        let (mut s, exiled, _, broodlord) = exiled_by_broodlord();
        let treason = crate::support::game::force_new_card_in_hand(&mut s, 1, "Act of Treason");
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(1, "2R");
        cast_card(&mut s, treason);
        assert!(s.choose_target(Target::Permanent(broodlord)));
        resolve_everything(&mut s);
        s.set_player_mana_pool(1, "3R");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!crate::support::inspect::can_cast(&s, exiled));
    }

    /// Ruling 2023-04-14: the exiler keeps access after the Broodlord leaves.
    #[test]
    fn the_card_stays_playable_after_the_broodlord_leaves() {
        let (mut s, exiled, _, broodlord) = exiled_by_broodlord();
        let card = crate::support::inspect::card_of(&s, broodlord);
        crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
        assert!(crate::support::play::castable_with_pool(
            &mut s, "3R", exiled
        ));
    }
}

mod corrupted_conviction {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::zone_of,
        play::{cast_card, castable, select_cost_cards, settle},
    };
    use managym::state::zone::ZoneType;

    /// It cannot be cast without a creature to sacrifice, and sacrificing is a
    /// cost paid before the spell can be responded to (CR 601.2h).
    #[test]
    fn sacrifices_a_creature_as_a_cost_to_draw_two() {
        let mut s = five_color_setup(&["Corrupted Conviction", "Gray Ogre"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Corrupted Conviction");
        assert!(!castable(&mut s, spell));
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        assert!(castable(&mut s, spell));
        let card = crate::support::inspect::card_of(&s, ogre);
        let hand = s.zone_size(0, ZoneType::Hand);
        cast_card(&mut s, spell);
        select_cost_cards(&mut s);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, card)),
            Some(ZoneType::Graveyard)
        );
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand - 1 + 2);
    }
}

/// MOM 1: enchantments, artifacts, Sieges and a planeswalker.
mod mom_permanents {
    use crate::support::{
        game::{
            five_color_setup, force_new_card_in_hand, plant_in_graveyard, planeswalker_with_loyalty,
        },
        inspect::observed,
        play::{activate, enchant_with, enter_and_settle, settle},
    };
    use managym::state::zone::ZoneType;

    /// Archangel Elspeth +1 makes a 1/1 lifelink Soldier; -6 returns nonland
    /// permanent cards with mana value 3 or less, and only those.
    #[test]
    fn archangel_elspeth_makes_soldiers_and_reanimates_cheap_permanents() {
        let mut s = five_color_setup(&["Archangel Elspeth", "Gray Ogre", "Serra Angel", "Forest"]);
        let walker = planeswalker_with_loyalty(&mut s, "Archangel Elspeth", 4);
        activate(&mut s, walker, 0);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Soldier Token").len(), 1);
        let walker = planeswalker_with_loyalty(&mut s, "Archangel Elspeth", 6);
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        plant_in_graveyard(&mut s, 0, "Serra Angel");
        plant_in_graveyard(&mut s, 0, "Forest");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, walker, 2);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, "Serra Angel").len(), 0);
        assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), 0);
    }

    /// Astral Wingspan draws on entering and grants +2/+2 and flying.
    #[test]
    fn astral_wingspan_draws_and_pumps() {
        let mut s = five_color_setup(&["Astral Wingspan", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let hand = s.zone_size(0, ZoneType::Hand);
        enchant_with(&mut s, "Astral Wingspan", "4U", ogre);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert_eq!(observed(&s, ogre).power, 2 + 2);
        assert_eq!(observed(&s, ogre).toughness, 2 + 2);
    }

    /// Crystal Carapace grants +3/+3.
    #[test]
    fn crystal_carapace_grants_three_three() {
        let mut s = five_color_setup(&["Crystal Carapace", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        enchant_with(&mut s, "Crystal Carapace", "3G", ogre);
        assert_eq!(observed(&s, ogre).power, 2 + 3);
        assert_eq!(observed(&s, ogre).toughness, 2 + 3);
    }

    /// Failed Conversion kills a 4-toughness creature and surveils.
    #[test]
    fn failed_conversion_kills_and_surveils() {
        let mut s = five_color_setup(&["Failed Conversion", "Craw Wurm"]);
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        s.set_player_mana_pool(0, "4B");
        crate::support::play::cast(&mut s, "Failed Conversion");
        crate::support::play::pass_until(&mut s, managym::agent::action::ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(wurm)));
        crate::support::play::pass_until(&mut s, managym::agent::action::ActionSpaceKind::LookAndSelect);
        assert_eq!(s.battlefield_permanents_named(0, "Craw Wurm").len(), 0);
    }

    /// Gift of Compleation incubates 3.
    #[test]
    fn gift_of_compleation_incubates_three() {
        let mut s = five_color_setup(&["Gift of Compleation"]);
        enter_and_settle(&mut s, "Gift of Compleation");
        let tokens = s.battlefield_permanents_named(0, "Incubator Token");
        assert_eq!(tokens.len(), 1);
    }

    /// City on Fire triples damage from sources you control (CR 614.1a); an
    /// opponent's City leaves your damage alone, and two Cities multiply by nine.
    #[test]
    fn city_on_fire_triples_damage_from_your_sources() {
        use crate::support::play::cast;
        use managym::state::game_object::{PlayerId, Target};
        use managym::state::player::ManaPayment;
        for (mine, theirs, expected) in [(0, 0, 3), (1, 0, 9), (2, 0, 27), (0, 1, 3)] {
            let mut s = five_color_setup(&["City on Fire", "Lightning Strike"]);
            s.game_mut().mana_payment[0] = ManaPayment::Auto;
            for _ in 0..mine {
                s.force_permanent_on_battlefield(0, "City on Fire");
            }
            for _ in 0..theirs {
                s.force_permanent_on_battlefield(1, "City on Fire");
            }
            cast(&mut s, "Lightning Strike");
            assert!(s.choose_target(Target::Player(PlayerId(1))));
            settle(&mut s);
            assert_eq!(s.life(1), 20 - expected, "{mine} mine, {theirs} theirs");
        }
    }

    /// Invasion of Belenon makes a 2/2 Knight with vigilance.
    #[test]
    fn invasion_of_belenon_makes_a_knight() {
        let mut s = five_color_setup(&["Invasion of Belenon"]);
        enter_and_settle(&mut s, "Invasion of Belenon");
        assert_eq!(s.battlefield_permanents_named(0, "Knight Token").len(), 1);
    }

    /// Invasion of Kaladesh makes a 1/1 flying Thopter.
    #[test]
    fn invasion_of_kaladesh_makes_a_thopter() {
        let mut s = five_color_setup(&["Invasion of Kaladesh"]);
        enter_and_settle(&mut s, "Invasion of Kaladesh");
        assert_eq!(s.battlefield_permanents_named(0, "Thopter Token").len(), 1);
    }

    /// Invasion of Kaldheim exiles the hand and draws that many cards.
    #[test]
    fn invasion_of_kaldheim_exiles_the_hand_and_draws_that_many() {
        let mut s = five_color_setup(&["Invasion of Kaldheim", "Gray Ogre"]);
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let hand = s.zone_size(0, ZoneType::Hand);
        enter_and_settle(&mut s, "Invasion of Kaldheim");
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
        assert_eq!(s.zone_size(0, ZoneType::Exile), hand);
    }

    fn equip_to(s: &mut crate::support::game::Scenario, equipment: &str, creature: &str) -> managym::state::game_object::PermanentId {
        use managym::state::game_object::AttachmentTarget;
        let host = s.force_permanent_on_battlefield(0, creature);
        let host_object = s.game().state.permanents[host].as_ref().unwrap().object;
        let gear = s.force_permanent_on_battlefield(0, equipment);
        s.game_mut().state.permanents[gear].as_mut().unwrap().attached_to =
            Some(AttachmentTarget::Permanent(host_object));
        host
    }

    /// Beamtown Beatstick gives +1/+0 and menace to the equipped creature.
    #[test]
    fn beamtown_beatstick_gives_plus_one_power_and_menace() {
        let mut s = five_color_setup(&["Beamtown Beatstick", "Gray Ogre"]);
        let ogre = equip_to(&mut s, "Beamtown Beatstick", "Gray Ogre");
        assert_eq!(observed(&s, ogre).power, 3);
        assert_eq!(observed(&s, ogre).toughness, 2);
        assert!(crate::support::inspect::keywords(&s, ogre).has(managym::state::card::Keyword::Menace));
    }

    /// Bladed Battle-Fan gives +1/+0 only.
    #[test]
    fn bladed_battle_fan_gives_plus_one_power() {
        let mut s = five_color_setup(&["Bladed Battle-Fan", "Gray Ogre"]);
        let ogre = equip_to(&mut s, "Bladed Battle-Fan", "Gray Ogre");
        assert_eq!(observed(&s, ogre).power, 3);
        assert_eq!(observed(&s, ogre).toughness, 2);
    }
    /// Aetherwing's power equals the number of artifacts its controller controls.
    #[test]
    fn aetherwing_power_counts_artifacts_you_control() {
        let mut s = five_color_setup(&["Aetherwing, Golden-Scale Flagship", "Sol Ring"]);
        let wing = s.force_permanent_on_battlefield(0, "Aetherwing, Golden-Scale Flagship");
        let base = observed(&s, wing).power;
        assert_eq!(base, 1);
        s.force_permanent_on_battlefield(0, "Sol Ring");
        assert_eq!(observed(&s, wing).power, 2);
    }

    /// Flywheel Racer's mana ability works only while it is a creature (crewed).
    #[test]
    fn flywheel_racer_taps_for_mana_only_while_crewed() {
        use crate::support::{
            inspect::{can_activate, card_of},
            play::{resolve_everything, select_card},
        };
        let mut s = five_color_setup(&["Flywheel Racer", "Gray Ogre"]);
        let racer = s.force_permanent_on_battlefield(0, "Flywheel Racer");
        // No creature to crew with: neither crew nor mana is offered.
        assert!(!can_activate(&s, racer));
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, racer, 1);
        let ogre_card = card_of(&s, ogre);
        select_card(&mut s, ogre_card);
        resolve_everything(&mut s);
        // Ogre is tapped, so only the mana ability can be offered now.
        assert!(can_activate(&s, racer));
    }
}
