//! Tests for cards filed in `src/afr.rs`, in card order.

use crate::support::game::move_card;
use crate::support::inspect::zone_of;
use crate::support::{
    game::{five_color_setup, ready, Scenario},
    inspect::{can_cast, library_card, permanent_named},
    play::{
        activate, activate_first, activate_named, cast, choose, choose_mode, enter_and_settle,
        play_and_settle, search_select, select_card, settle, spend_colorless,
    },
};
use managym::{
    agent::action::Action,
    state::{
        game_object::{PermanentId, PlayerId, Target},
        zone::ZoneType,
    },
};

#[test]
fn dispute_sacrifices_before_responses_draws_two_and_makes_live_treasure() {
    let mut s = five_color_setup(&["Deadly Dispute", "Unlucky Cabbage Merchant"]);
    s.allow_priority_floats();
    play_and_settle(&mut s, "Unlucky Cabbage Merchant");
    let food = permanent_named(&s, "Food Token");
    let food_card = s.game().state.permanents[food].as_ref().unwrap().object;
    cast(&mut s, "Deadly Dispute");
    let hand = s.game().state.zones.size(ZoneType::Hand, PlayerId(0));
    select_card(&mut s, food_card);
    spend_colorless(&mut s);
    assert_ne!(zone_of(&s, food_card), Some(ZoneType::Battlefield));
    settle(&mut s);
    // Deadly Dispute left the hand as it was announced (CR 601.2a).
    assert_eq!(
        s.game().state.zones.size(ZoneType::Hand, PlayerId(0)),
        hand + 2
    );
    let treasure = permanent_named(&s, "Treasure Token");
    let stack = s.game().state.stack_objects.len();
    activate_first(&mut s, treasure);
    assert_eq!(s.game().state.stack_objects.len(), stack);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 4, .. }));
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
}

/// CR 601.2h: choosing between two black mana units chooses the producer
/// recorded on the spell. Forge and XMage both branch on the actual mana
/// paid, and give the nonland choice to the caster only in the Treasure branch.
#[test]
fn devour_intellect_chooses_the_spent_source_from_either_pool_order() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{now, offered_cards, top_spell},
        play::{cast_card, choose_mode, tap_for_mana},
    };
    use managym::state::{mana::Color, player::ManaPayment};

    for treasure_first in [false, true] {
        let mut s = five_color_unfunded_setup(&["Devour Intellect", "Gray Ogre", "Hill Giant"]);
        s.game_mut().skip_trivial = true;
        s.game_mut().mana_payment[0] = ManaPayment::Manual;
        s.allow_priority_floats();
        let spell = force_new_card_in_hand(&mut s, 0, "Devour Intellect");
        let land = force_new_card_in_hand(&mut s, 1, "Forest");
        let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let giant = force_new_card_in_hand(&mut s, 1, "Hill Giant");
        let swamp = s.force_permanent_on_battlefield(0, "Swamp");
        s.game_mut().create_token("token.treasure", PlayerId(0));
        let treasure = permanent_named(&s, "Treasure Token");
        let producers = [swamp, treasure].map(|id| s.game().permanent_object(id).unwrap());
        s.game_mut().scenario_refresh_priority().unwrap();
        let float_treasure = |s: &mut crate::support::game::Scenario| {
            activate_first(s, treasure);
            choose_mode(s, Color::Black as usize);
        };
        if treasure_first {
            float_treasure(&mut s);
            tap_for_mana(&mut s, swamp);
        } else {
            tap_for_mana(&mut s, swamp);
            float_treasure(&mut s);
        }
        assert_ne!(zone_of(&s, producers[1]), Some(ZoneType::Battlefield));
        cast_card(&mut s, spell);
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. }))
        {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }

        assert_eq!(s.action_space().actions.len(), 2);
        let payment = s.clone();
        for spend_treasure in [false, true] {
            let mut branch = payment.clone();
            let mode = usize::from(spend_treasure != treasure_first);
            use managym::decision::Command;

            let frame = branch.game().semantic_decision_frame().unwrap();
            let source_name = if spend_treasure { "Treasure" } else { "Swamp" };
            assert!(frame.offers[mode].label.contains(source_name), "{frame:?}");
            let paid = Command {
                command_id: format!("devour-source-{mode}"),
                expected_revision: frame.revision,
                offer_id: frame.offers[mode].id.0,
                object_preconditions: Vec::new(),
            };
            branch.assert_exact_restore(|s| {
                s.game_mut().execute_semantic_command(&paid).unwrap();
            });
            assert_eq!(
                top_spell(&branch).spent.mana()[0].source.unwrap().object,
                producers[usize::from(spend_treasure)]
            );
            for _ in 0..2 {
                if branch.action_space().kind != managym::agent::action::ActionSpaceKind::Priority {
                    break;
                }
                branch.pass_priority();
            }
            let expected_player = if spend_treasure {
                PlayerId(0)
            } else {
                PlayerId(1)
            };
            assert_eq!(branch.action_space().player, Some(expected_player));
            let offered = offered_cards(&branch);
            assert!(offered.contains(&ogre) && offered.contains(&giant));
            assert_eq!(offered.contains(&land), !spend_treasure);
            assert_eq!(
                branch.game().state.fixture_hand(1).len(),
                if spend_treasure { 3 } else { 0 }
            );
            let discarded = if spend_treasure { giant } else { land };
            select_card(&mut branch, discarded);
            assert_eq!(
                zone_of(&branch, now(&branch, discarded)),
                Some(ZoneType::Graveyard)
            );
        }
    }
}

/// CR 601.2h and 608.2h: a pool can contain mana from many copies of each
/// producer, including sacrificed tokens whose characteristics survive in LKI.
#[test]
fn devour_intellect_folds_equivalent_pooled_producers() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, set_counters},
        play::{cast_card, choose_mode, tap_for_mana},
    };
    use managym::{
        agent::observation::Observation,
        state::{mana::Color, permanent::CounterKind, player::ManaPayment},
    };

    for countered_swamp in [false, true] {
        let mut s = five_color_unfunded_setup(&["Devour Intellect", "Gray Ogre"]);
        s.game_mut().skip_trivial = true;
        s.game_mut().mana_payment[0] = ManaPayment::Manual;
        s.allow_priority_floats();
        let spell = force_new_card_in_hand(&mut s, 0, "Devour Intellect");
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let swamps = (0..8)
            .map(|_| s.force_permanent_on_battlefield(0, "Swamp"))
            .collect::<Vec<_>>();
        if countered_swamp {
            set_counters(&mut s, swamps[0], CounterKind::PlusOnePlusOne, 1);
        }
        for _ in 0..8 {
            s.game_mut().create_token("token.treasure", PlayerId(0));
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        for swamp in swamps {
            tap_for_mana(&mut s, swamp);
        }
        for _ in 0..8 {
            let treasure = permanent_named(&s, "Treasure Token");
            activate_first(&mut s, treasure);
            choose_mode(&mut s, Color::Black as usize);
        }
        let observation = Observation::for_player(s.game(), PlayerId(0));
        let mut pooled = observation
            .agent
            .pooled_mana_sources
            .iter()
            .map(|pool| pool.mana[Color::Black as usize])
            .collect::<Vec<_>>();
        pooled.sort_unstable();
        assert_eq!(
            pooled,
            if countered_swamp {
                vec![1, 7, 8]
            } else {
                vec![8, 8]
            }
        );

        cast_card(&mut s, spell);
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. }))
        {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }

        let frame = s.game().semantic_decision_frame().unwrap();
        assert_eq!(
            frame.offers.len(),
            2 + usize::from(countered_swamp),
            "{frame:?}"
        );
        assert_eq!(
            frame
                .offers
                .iter()
                .filter(|offer| offer.label.contains("Treasure"))
                .count(),
            1,
            "{frame:?}"
        );
    }
}

#[test]
fn deadly_dispute_additional_sacrifice_uses_delve_from_teval() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, move_from_library},
        inspect::{card_of, now, offered_cards, top_spell},
        play::cast_card,
    };
    use managym::state::payment::{How, Toward};
    let mut s = five_color_unfunded_setup(&[
        "Deadly Dispute",
        "Teval, Arbiter of Virtue",
        "Gray Ogre",
        "Hill Giant",
    ]);
    s.force_permanent_on_battlefield(0, "Teval, Arbiter of Virtue");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre = card_of(&s, ogre);
    s.force_permanent_on_battlefield(0, "Swamp");
    let dispute = force_new_card_in_hand(&mut s, 0, "Deadly Dispute");
    let giant = move_from_library(&mut s, 0, "Hill Giant", ZoneType::Graveyard);
    cast_card(&mut s, dispute);
    select_card(&mut s, ogre);
    // The Ogre the cost sacrifices can be delved too (CR 601.2h).
    assert_eq!(offered_cards(&s), [giant, ogre]);
    select_card(&mut s, giant);
    let spell = top_spell(&s);
    assert_eq!(spell.spent.total(), 1);
    assert_eq!(
        spell
            .spent
            .contributed(How::Exiled, Toward::Delve)
            .map(|paid| s.game().state.zones.successor(paid).unwrap())
            .collect::<Vec<_>>(),
        [now(&s, giant)]
    );
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
}

/// With an empty graveyard, Deadly Dispute ({1}{B}, sacrifice an artifact
/// or creature) under Teval delves the creature its own cost sacrifices: the
/// costs are paid in any order once mana abilities are done (CR 601.2g-h,
/// 702.66a). Picking the Ogre for delve sacrifices it first.
#[test]
fn deadly_dispute_delves_the_creature_it_sacrifices() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{card_of, now, offered_cards, top_spell},
        play::{cast_card, castable},
    };
    use managym::state::payment::{How, Toward};
    let mut s =
        five_color_unfunded_setup(&["Deadly Dispute", "Teval, Arbiter of Virtue", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Teval, Arbiter of Virtue");
    s.force_permanent_on_battlefield(0, "Swamp");
    let dispute = force_new_card_in_hand(&mut s, 0, "Deadly Dispute");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre = card_of(&s, ogre);
    assert!(castable(&mut s, dispute));
    cast_card(&mut s, dispute);
    select_card(&mut s, ogre);
    // Chosen, not yet sacrificed: mana abilities come first (CR 601.2g).
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Battlefield));
    assert_eq!(offered_cards(&s), [ogre]);
    select_card(&mut s, ogre);
    let spell = top_spell(&s);
    assert_eq!(spell.spent.total(), 1);
    assert_eq!(
        spell
            .spent
            .contributed(How::Exiled, Toward::Delve)
            .map(|paid| s.game().state.zones.successor(paid).unwrap())
            .collect::<Vec<_>>(),
        [now(&s, ogre)]
    );
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
}

#[test]
fn selected_sacrifice_cannot_also_fund_the_announced_spell() {
    for mode in 0..3 {
        let mut s = five_color_setup(&[
            "Deadly Dispute",
            "Tireless Provisioner",
            "Callous Inspector",
        ]);
        if mode == 2 {
            enter_and_settle(&mut s, "Callous Inspector");
        }
        s.game_mut().create_token("token.treasure", PlayerId(0));
        let treasure = permanent_named(&s, "Treasure Token");
        let treasure_card = s.game().state.permanents[treasure].as_ref().unwrap().object;
        s.set_player_mana_pool(0, if mode == 1 { "BB" } else { "B" });
        let dispute = library_card(&s, 0, "Deadly Dispute");
        let dispute = move_card(&mut s, dispute, ZoneType::Hand);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(
            can_cast(&s, dispute),
            mode > 0,
            "one Treasure cannot be both mana and sacrifice"
        );
        if mode == 0 {
            continue;
        }
        choose(
            &mut s,
            |a| matches!(a, Action::CastSpell { object, .. } if *object == dispute),
        );
        let offers_treasure =
            s.action_space().actions.iter().any(
                |a| matches!(a, Action::SelectCard { object, .. } if *object == treasure_card),
            );
        assert_eq!(offers_treasure, mode == 1);
        if mode == 1 {
            choose(
                &mut s,
                |a| matches!(a, Action::SelectCard { object, .. } if *object == treasure_card),
            );
        } else {
            let inspector = permanent_named(&s, "Callous Inspector");
            let inspector_card = s.game().state.permanents[inspector]
                .as_ref()
                .unwrap()
                .object;
            choose(
                &mut s,
                |a| matches!(a, Action::SelectCard { object, .. } if *object == inspector_card),
            );
            activate_named(&mut s, "Treasure Token", 0);
            choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
        }
        assert!(s.game().state.permanents[treasure].is_none());
        assert_eq!(zone_of(&s, dispute), Some(ZoneType::Stack));
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    }
}

#[test]
fn a_mana_tap_can_precede_a_distinct_sacrifice_cost() {
    for pool in ["0", "B"] {
        let mut s = five_color_setup(&["Deadly Dispute", "Llanowar Elves"]);
        let elves_card = enter_and_settle(&mut s, "Llanowar Elves");
        ready(&mut s, "Llanowar Elves");
        let elves = permanent_named(&s, "Llanowar Elves");
        s.set_player_mana_pool(0, pool);
        let dispute = library_card(&s, 0, "Deadly Dispute");
        let dispute = move_card(&mut s, dispute, ZoneType::Hand);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(can_cast(&s, dispute), pool == "B");
        if pool == "B" {
            choose(
                &mut s,
                |a| matches!(a, Action::CastSpell { object, .. } if *object == dispute),
            );
            choose(
                &mut s,
                |a| matches!(a, Action::SelectCard { object, .. } if *object == elves_card),
            );
            // Tap and sacrifice are different costs: G plus pooled B pays 1B,
            // then the still-present tapped creature pays the sacrifice.
            assert!(s.game().state.permanents[elves].is_none());
            assert_eq!(zone_of(&s, elves_card), Some(ZoneType::Graveyard));
            assert_eq!(zone_of(&s, dispute), Some(ZoneType::Stack));
            assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
        }
    }
}

#[test]
fn removal_respects_mana_value_and_excluded_creature_types() {
    for name in ["Power Word Kill", "Epic Downfall"] {
        let mut s = five_color_setup(&[name, "Eyetwitch", "Gnarled Professor"]);
        let small = s.force_permanent_on_battlefield(1, "Eyetwitch");
        let big = s.force_permanent_on_battlefield(1, "Gnarled Professor");
        if name == "Power Word Kill" {
            let object = s.game().state.permanents[small].as_ref().unwrap().object;
            s.game_mut().state[object].subtypes.push("Dragon".into());
        }
        cast(&mut s, name);
        assert!(!s.action_space().actions.iter().any(|action| matches!(
        action,
        Action::ChooseTarget { target: managym::state::target::Target::Permanent(id), .. } if *id == small
    )));
        let target_card = s.game().state.permanents[big].as_ref().unwrap().object;
        assert!(s.choose_target(Target::Permanent(big)));
        settle(&mut s);
        assert_eq!(
            zone_of(&s, target_card),
            Some(if name == "Epic Downfall" {
                ZoneType::Exile
            } else {
                ZoneType::Graveyard
            })
        );
    }
}

#[test]
fn foundations_5f_vampire_spawn() {
    use crate::support::game::five_color_setup;
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Vampire Spawn"]);
    enter_and_settle(&mut s, "Vampire Spawn");
    assert_eq!((s.life(0), s.life(1)), (22, 18));
}

#[test]
fn cr_111_4_minsc_names_the_hamster_boo() {
    use crate::support::{
        inspect::{card_of, offered_targets},
        play::{activate, choose_mode},
    };
    use managym::state::{
        card::Keyword,
        game_object::{ObjectKind, Target},
        mana::{Color, Colors},
    };

    let mut s = five_color_setup(&["Minsc, Beloved Ranger", "Gray Ogre"]);
    cast(&mut s, "Minsc, Beloved Ranger");
    settle(&mut s);
    let minsc = permanent_named(&s, "Minsc, Beloved Ranger");
    let boo = permanent_named(&s, "Boo");
    let original = s.game().characteristics(boo);
    assert_eq!(s.game().state[card_of(&s, boo)].kind(), ObjectKind::Token);
    assert_eq!(original.name, "Boo");
    assert_eq!(original.subtypes.as_slice(), ["Hamster"]);
    assert_eq!(original.pt(), (1, 1));
    assert_eq!(original.colors, Colors::from_iter([Color::Red]));
    assert!(original.is_legendary);
    assert!(original.keywords.has(Keyword::Trample));
    assert!(original.keywords.has(Keyword::Haste));

    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    activate(&mut s, minsc, 0);
    choose_mode(&mut s, 3);
    assert!(!offered_targets(&s).contains(&Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(boo)));
    spend_colorless(&mut s);
    settle(&mut s);
    let changed = s.game().characteristics(boo);
    assert_eq!(changed.name, "Boo");
    assert!(changed.creature_types.contains("Hamster"));
    assert!(changed.creature_types.contains("Giant"));
    assert_eq!(changed.pt(), (3, 3));
}

/// A changeling has every creature type, Angel, Demon and Dragon included,
/// so it is never a legal Power Word Kill target.
#[test]
fn power_word_kill_cannot_target_a_changeling() {
    use crate::support::{game::move_to_hand, play::castable};
    let mut s = five_color_setup(&["Power Word Kill", "Taurean Mauler", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Taurean Mauler");
    let kill = move_to_hand(&mut s, "Power Word Kill");
    assert!(!castable(&mut s, kill));
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    assert!(castable(&mut s, kill));
}

#[test]
fn minsc_sets_new_base_power_below_pumps_and_counters() {
    use crate::support::{
        game::{five_color_unfunded_setup, set_counters, until_end_of_turn},
        play::{activate, choose_mode, pay_rest, settle},
    };
    use managym::state::{effect::Modification, game_object::Target, permanent::CounterKind};

    let mut s = five_color_unfunded_setup(&["Minsc, Beloved Ranger", "Gray Ogre"]);
    let minsc = s.force_permanent_on_battlefield(0, "Minsc, Beloved Ranger");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::SetBasePt {
            power: Some(7),
            toughness: Some(7),
        },
    );
    until_end_of_turn(&mut s, ogre, Modification::pump(2, 3));
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
    assert_eq!(s.game().characteristics(ogre).pt(), (10, 11));
    s.set_player_mana_pool(0, "4");
    activate(&mut s, minsc, 0);
    choose_mode(&mut s, 4);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (7, 8));
}

#[test]
fn teleportation_circle_blinks_a_target_at_your_end_step_or_nothing() {
    use crate::support::{
        game::set_counters,
        inspect::{counters_of, now, permanent},
    };
    use managym::{
        agent::action::ActionSpaceKind, flow::turn::StepKind, state::permanent::CounterKind,
    };
    for decline in [false, true] {
        let mut s = five_color_setup(&["Teleportation Circle", "Gray Ogre", "Plains"]);
        s.force_permanent_on_battlefield(0, "Teleportation Circle");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
        let before = s.game().state.permanents[ogre].as_ref().unwrap().object;
        // Lands are neither artifacts nor creatures.
        s.force_permanent_on_battlefield(0, "Plains");
        s.advance_to_step(StepKind::End);
        assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
        if decline {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            settle(&mut s);
            assert_eq!(now(&s, before), before, "up to one: no target, no blink");
            assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
        } else {
            assert!(s.choose_target(Target::Permanent(ogre)));
            settle(&mut s);
            let returned = now(&s, before);
            assert_ne!(returned, before, "exiled and returned as a new object");
            let id = s.game().state.permanent_of(returned).unwrap();
            assert_eq!(permanent(&s, id).controller, PlayerId(0));
            assert_eq!(counters_of(&s, id, CounterKind::PlusOnePlusOne), 0);
        }
    }
}

#[test]
fn unexpected_windfall_discards_as_a_cost_and_creates_two_treasures() {
    use crate::support::play::cast_discarding_a_chosen_card;
    for auto in [false, true] {
        let s = cast_discarding_a_chosen_card("Unexpected Windfall", 4, auto);
        assert_eq!(s.zone_size(0, managym::state::zone::ZoneType::Hand), 3);
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 2);
    }
}

#[test]
fn unexpected_windfall_countered_spell_keeps_the_discard_paid() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, move_to_hand},
        inspect::{top_spell, zone_of},
        play::{cast_card, pay_rest, select_card, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&[
        "Unexpected Windfall",
        "Gray Ogre",
        "Hill Giant",
        "Counterspell",
    ]);
    let spell = move_to_hand(&mut s, "Unexpected Windfall");
    let discarded = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    force_new_card_in_hand(&mut s, 0, "Hill Giant");
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    cast_card(&mut s, spell);
    select_card(&mut s, discarded);
    pay_rest(&mut s);
    let spell = top_spell(&s).object;
    s.pass_priority();
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(spell)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, discarded), Some(ZoneType::Graveyard));
    assert_eq!(s.zone_size(0, ZoneType::Hand), 1);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
}

#[test]
fn treasure_vault_pays_twice_x_and_sacrifices_the_land_for_x_treasures() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::card_of,
        play::{activate, choose_mode},
    };
    let mut s = five_color_unfunded_setup(&["Treasure Vault"]);
    let vault = s.force_permanent_on_battlefield(0, "Treasure Vault");
    let card = card_of(&s, vault);
    s.set_player_mana_pool(0, "4");
    activate(&mut s, vault, 1);
    choose_mode(&mut s, 2);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 2);
}

#[test]
fn prosperous_innkeeper_makes_a_treasure_and_gains_life_for_other_creatures() {
    use crate::support::{game::five_color_setup, play::enter_and_settle};
    let mut s = five_color_setup(&["Prosperous Innkeeper"]);
    enter_and_settle(&mut s, "Prosperous Innkeeper");
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    s.assert_life(0, 20);
    crate::support::cards::gains_life_when_another_creature_enters("Prosperous Innkeeper");
}

#[test]
fn ranger_class_wolf_then_counters_on_attack_then_casts_creatures_from_the_top() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, pin_top},
        inspect::{card_of, counters},
        play::{activate, attack_with},
    };
    let mut s = combat_priority_setup(&["Ranger Class", "Gray Ogre"]);
    let class = s.force_permanent_on_battlefield(0, "Ranger Class");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let level = |s: &crate::support::game::Scenario| s.game().class_level(card_of(s, class));
    s.set_player_mana_pool(0, "1G");
    activate(&mut s, class, 0);
    settle(&mut s);
    assert_eq!(level(&s), 2);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    settle(&mut s);
    assert_eq!(counters(&s, ogre), 1);
    let top = pin_top(&mut s, &["Gray Ogre"])[0];
    assert!(
        !can_cast(&mut s, top),
        "level 2 grants no top-of-library casting"
    );
}

#[test]
fn ranger_class_level_three_casts_creature_spells_from_the_top_and_keeps_wolf_and_attack_benefit() {
    use crate::support::{game::pin_top, inspect::card_of, play::activate};
    let mut s = five_color_setup(&["Ranger Class", "Gray Ogre"]);
    enter_and_settle(&mut s, "Ranger Class");
    let class = permanent_named(&s, "Ranger Class");
    assert_eq!(s.battlefield_permanents_named(0, "Wolf Token").len(), 1);
    let top = pin_top(&mut s, &["Gray Ogre"])[0];
    s.set_player_mana_pool(0, "3R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&mut s, top), "level 1 cannot cast from the top");
    for (index, mana) in [(0, "1G"), (1, "3G")] {
        s.set_player_mana_pool(0, mana);
        activate(&mut s, class, index);
        settle(&mut s);
    }
    assert_eq!(s.game().class_level(card_of(&s, class)), 3);
    s.set_player_mana_pool(0, "3R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        can_cast(&mut s, top),
        "level 3 casts creature spells from the top"
    );
    let noncreature = pin_top(&mut s, &["Ranger Class"])[0];
    assert!(!can_cast(&mut s, noncreature), "only creature spells");
}

#[test]
fn ranger_class_level_two_triggers_once_per_combat_however_many_creatures_attack() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        inspect::counters,
        play::{activate, attack_with_group},
    };
    let mut s = combat_priority_setup(&["Ranger Class", "Gray Ogre"]);
    let class = s.force_permanent_on_battlefield(0, "Ranger Class");
    let first = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(0, "Gray Ogre");
    for ogre in [first, second] {
        clear_summoning_sickness(&mut s, ogre);
    }
    s.set_player_mana_pool(0, "1G");
    activate(&mut s, class, 0);
    settle(&mut s);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[first, second]);
    settle(&mut s);
    assert_eq!(counters(&s, first) + counters(&s, second), 1);
}

/// Ranger Class rulings: the level 3 permission only adds a place to cast from.
/// Timing and the full cost are unchanged (CR 601.2f, 117.1a), and the top card
/// stays in the library until the cast is announced.
#[test]
fn ranger_class_level_three_top_cast_keeps_sorcery_timing_and_full_cost() {
    use crate::support::{game::pin_top, inspect::card_of, play::activate};
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Ranger Class", "Gray Ogre"]);
    enter_and_settle(&mut s, "Ranger Class");
    let class = permanent_named(&s, "Ranger Class");
    for (index, mana) in [(0, "1G"), (1, "3G")] {
        s.set_player_mana_pool(0, mana);
        activate(&mut s, class, index);
        settle(&mut s);
    }
    assert_eq!(s.game().class_level(card_of(&s, class)), 3);
    let top = pin_top(&mut s, &["Gray Ogre"])[0];
    // Gray Ogre costs {2}{R}: two mana is not enough.
    s.set_player_mana_pool(0, "1R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !can_cast(&mut s, top),
        "the top card still costs its full mana cost"
    );
    s.set_player_mana_pool(0, "2R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&mut s, top));
    // Outside a main phase the creature spell is not castable from the top.
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    let top = pin_top(&mut s, &["Gray Ogre"])[0];
    s.set_player_mana_pool(0, "2R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&mut s, top), "no flash: still sorcery timing");
}

/// Ranger Class rulings: at level 3 the controller sees the top card, and a
/// creature cast from there still pays its additional cost (CR 601.2b, 601.2f).
#[test]
fn ranger_class_level_three_shows_the_top_card_to_its_controller_and_pays_additional_costs() {
    use crate::support::{
        game::{move_to_hand, pin_library_top},
        inspect::{card_of, now},
        play::{activate, cast_card},
    };
    use managym::agent::observation::Observation;
    use managym::state::game_object::PlayerId;
    let mut s = five_color_setup(&["Ranger Class", "Lesser Masticore", "Gray Ogre"]);
    enter_and_settle(&mut s, "Ranger Class");
    let class = permanent_named(&s, "Ranger Class");
    let [masticore] = pin_library_top(&mut s, 0, &["Lesser Masticore"])[..] else {
        unreachable!()
    };
    assert!(
        Observation::for_player(s.game(), PlayerId(0))
            .agent
            .known_library
            .is_empty(),
        "level 1 shows no top card"
    );
    for (index, mana) in [(0, "1G"), (1, "3G")] {
        s.set_player_mana_pool(0, mana);
        activate(&mut s, class, index);
        settle(&mut s);
    }
    assert_eq!(s.game().class_level(card_of(&s, class)), 3);
    let own = Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(
        own.agent.known_library.keys().copied().collect::<Vec<_>>(),
        [0]
    );
    assert!(Observation::for_player(s.game(), PlayerId(1))
        .opponent
        .known_library
        .is_empty());
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    s.set_player_mana_pool(0, "4");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, masticore);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Lesser Masticore").len(),
        1
    );
    assert_eq!(
        zone_of(&s, now(&s, ogre)),
        Some(ZoneType::Graveyard),
        "the discard additional cost was paid"
    );
}

#[test]
fn ranger_class_level_three_new_top_stays_hidden_until_the_cast_finishes() {
    use crate::support::{
        game::{move_to_hand, pin_library_top},
        inspect::card_of,
        play::{activate, cast_card},
    };
    use managym::agent::observation::Observation;
    use managym::state::game_object::PlayerId;
    let mut s = five_color_setup(&["Ranger Class", "Lesser Masticore", "Gray Ogre", "Bear Cub"]);
    enter_and_settle(&mut s, "Ranger Class");
    let class = permanent_named(&s, "Ranger Class");
    let [masticore, _] = pin_library_top(&mut s, 0, &["Lesser Masticore", "Bear Cub"])[..] else {
        unreachable!()
    };
    for (index, mana) in [(0, "1G"), (1, "3G")] {
        s.set_player_mana_pool(0, mana);
        activate(&mut s, class, index);
        settle(&mut s);
    }
    assert_eq!(s.game().class_level(card_of(&s, class)), 3);
    move_to_hand(&mut s, "Gray Ogre");
    move_to_hand(&mut s, "Gray Ogre");
    s.set_player_mana_pool(0, "4");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, masticore);
    // The additional discard is still being chosen: the cast is unfinished
    // and the Bears now on top must not be shown (Ranger Class ruling).
    let own = Observation::for_player(s.game(), PlayerId(0));
    assert!(
        own.agent.known_library.is_empty(),
        "new top card hidden mid-cast, saw {:?}",
        own.agent.known_library
    );
    settle(&mut s);
    assert_eq!(
        Observation::for_player(s.game(), PlayerId(0))
            .agent
            .known_library
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        [0],
        "the new top is visible once the cast finishes"
    );
}

mod nadaar {
    use super::*;
    use managym::state::dungeon::{DungeonId, PlayerDungeon};

    fn marker(s: &crate::support::game::Scenario) -> PlayerDungeon {
        s.game().state.players[0].dungeon
    }

    fn power_of(s: &crate::support::game::Scenario, name: &str) -> i32 {
        let id = permanent_named(s, name);
        s.game().characteristics(id).power
    }

    /// CR 701.49a: the first venture chooses a dungeon and enters its
    /// topmost room, whose ability triggers (CR 309.4).
    #[test]
    fn entering_ventures_into_the_chosen_dungeon() {
        let mut s = five_color_setup(&["Nadaar, Selfless Paladin"]);
        enter_and_settle(&mut s, "Nadaar, Selfless Paladin");
        assert_eq!(
            marker(&s).current,
            Some((DungeonId::LostMineOfPhandelver, 0))
        );
    }

    /// CR 701.49b, 704.5t: venturing into the bottommost room completes the
    /// dungeon after its ability resolves, and only then do the other
    /// creatures grow.
    #[test]
    fn completing_a_dungeon_pumps_other_creatures() {
        let mut s = five_color_setup(&["Nadaar, Selfless Paladin", "Gray Ogre"]);
        enter_and_settle(&mut s, "Gray Ogre");
        assert_eq!(power_of(&s, "Gray Ogre"), 2);
        s.game_mut().scenario_set_dungeon(
            PlayerId(0),
            PlayerDungeon {
                current: Some((DungeonId::LostMineOfPhandelver, 4)),
                completed: 0,
            },
        );
        enter_and_settle(&mut s, "Nadaar, Selfless Paladin");
        let dungeon = marker(&s);
        assert_eq!(dungeon.current, None);
        assert!(dungeon.has_completed(DungeonId::LostMineOfPhandelver));
        assert_eq!(power_of(&s, "Gray Ogre"), 3);
        assert_eq!(power_of(&s, "Nadaar, Selfless Paladin"), 3);
    }

    /// CR 309.4, 603.3d: a room's ability targets as it is put on the stack,
    /// though the room is no object.
    #[test]
    fn storeroom_puts_a_counter_on_a_chosen_creature() {
        use crate::support::play::pass_until;
        use managym::agent::action::ActionSpaceKind;
        let mut s = five_color_setup(&["Nadaar, Selfless Paladin", "Gray Ogre"]);
        enter_and_settle(&mut s, "Gray Ogre");
        s.game_mut().scenario_set_dungeon(
            PlayerId(0),
            PlayerDungeon {
                current: Some((DungeonId::LostMineOfPhandelver, 1)),
                completed: 0,
            },
        );
        let library = library_card(&s, 0, "Nadaar, Selfless Paladin");
        move_card(&mut s, library, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 0);
        assert_eq!(
            marker(&s).current,
            Some((DungeonId::LostMineOfPhandelver, 3))
        );
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        s.choose_target_named("Gray Ogre");
        settle(&mut s);
        assert_eq!(power_of(&s, "Gray Ogre"), 3);
    }
    /// CR 309.4: Cradle of the Death God creates The Atropal, then the
    /// bottommost room completes the dungeon (CR 704.5t).
    #[test]
    fn cradle_of_the_death_god_creates_the_atropal_and_completes() {
        let mut s = five_color_setup(&["Nadaar, Selfless Paladin"]);
        s.game_mut().scenario_set_dungeon(
            PlayerId(0),
            PlayerDungeon {
                current: Some((DungeonId::TombOfAnnihilation, 2)),
                completed: 0,
            },
        );
        enter_and_settle(&mut s, "Nadaar, Selfless Paladin");
        assert!(marker(&s).has_completed(DungeonId::TombOfAnnihilation));
        let atropal = permanent_named(&s, "The Atropal");
        assert_eq!(s.game().characteristics(atropal).power, 5);
    }

    fn set_marker(s: &mut crate::support::game::Scenario, room: u8) {
        s.game_mut().scenario_set_dungeon(
            PlayerId(0),
            PlayerDungeon {
                current: Some((DungeonId::TombOfAnnihilation, room)),
                completed: 0,
            },
        );
    }

    /// CR 309.4: Veils of Fear makes a player with no card to discard lose
    /// 2 life; both players are affected.
    #[test]
    fn veils_of_fear_costs_each_player_with_an_empty_hand_two_life() {
        let mut s = five_color_setup(&["Nadaar, Selfless Paladin"]);
        crate::support::game::clear_hand(&mut s, 0);
        crate::support::game::clear_hand(&mut s, 1);
        set_marker(&mut s, 0);
        enter_and_settle(&mut s, "Nadaar, Selfless Paladin");
        assert_eq!(marker(&s).current, Some((DungeonId::TombOfAnnihilation, 1)));
        s.assert_life(0, 18);
        s.assert_life(1, 18);
    }

    /// CR 309.4: Sandfall Cell charges 2 life only to a player who sacrifices
    /// nothing; the opponent here controls no artifact, creature or land.
    #[test]
    fn sandfall_cell_costs_a_player_with_nothing_to_sacrifice_two_life() {
        let mut s = five_color_setup(&["Nadaar, Selfless Paladin"]);
        set_marker(&mut s, 1);
        enter_and_settle(&mut s, "Nadaar, Selfless Paladin");
        settle(&mut s);
        assert_eq!(marker(&s).current, Some((DungeonId::TombOfAnnihilation, 3)));
        s.assert_life(1, 18);
    }
    /// CR 309.4: Runestone Caverns exiles the top two cards of the library.
    #[test]
    fn runestone_caverns_exiles_the_top_two_cards() {
        let mut s = five_color_setup(&["Nadaar, Selfless Paladin"]);
        s.game_mut().scenario_set_dungeon(
            PlayerId(0),
            PlayerDungeon {
                current: Some((DungeonId::DungeonOfTheMadMage, 4)),
                completed: 0,
            },
        );
        let library = s.game().state.zones.size(ZoneType::Library, PlayerId(0));
        enter_and_settle(&mut s, "Nadaar, Selfless Paladin");
        assert_eq!(
            marker(&s).current,
            Some((DungeonId::DungeonOfTheMadMage, 5))
        );
        assert_eq!(
            s.game().state.zones.size(ZoneType::Library, PlayerId(0)),
            library - 1 - 2
        );
        assert_eq!(s.game().state.zones.size(ZoneType::Exile, PlayerId(0)), 2);
    }

    /// CR 309.4: Runestone Caverns' exiled cards stay playable on a later
    /// turn, not only the turn the room was entered.
    #[test]
    fn runestone_caverns_exiled_land_is_playable_on_a_later_turn() {
        use crate::support::game::pin_top;
        use managym::agent::action::Action;
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(&["Nadaar, Selfless Paladin"]);
        s.game_mut().scenario_set_dungeon(
            PlayerId(0),
            PlayerDungeon {
                current: Some((DungeonId::DungeonOfTheMadMage, 4)),
                completed: 0,
            },
        );
        pin_top(&mut s, &["Forest", "Forest"]);
        enter_and_settle(&mut s, "Nadaar, Selfless Paladin");
        let exiled: Vec<_> = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Exile, PlayerId(0))
            .to_vec();
        assert_eq!(exiled.len(), 2);
        s.advance_to_active_step(1, StepKind::Draw);
        s.advance_to_active_step(0, StepKind::Main);
        let offered = s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PlayLand { object, .. } if exiled.contains(object)));
        assert!(offered, "exiled Forest is still playable on the next turn");
    }

    /// CR 309.4: Oubliette makes only its controller discard a card and
    /// sacrifice a creature, an artifact and a land; the opponent is untouched.
    #[test]
    fn oubliette_costs_only_its_controller_a_discard_and_three_sacrifices() {
        let mut s = five_color_setup(&["Nadaar, Selfless Paladin", "Gray Ogre", "Sol Ring"]);
        enter_and_settle(&mut s, "Gray Ogre");
        enter_and_settle(&mut s, "Sol Ring");
        s.force_permanent_on_battlefield(0, "Forest");
        crate::support::game::move_from_library(&mut s, 0, "Plains", ZoneType::Hand);
        let ogre = permanent_named(&s, "Gray Ogre");
        let ring = permanent_named(&s, "Sol Ring");
        let mine =
            |s: &crate::support::game::Scenario, zone| s.game().state.zones.size(zone, PlayerId(0));
        let theirs =
            |s: &crate::support::game::Scenario, zone| s.game().state.zones.size(zone, PlayerId(1));
        let (hand, graveyard) = (mine(&s, ZoneType::Hand), mine(&s, ZoneType::Graveyard));
        let battlefield = mine(&s, ZoneType::Battlefield);
        let opponent = (
            theirs(&s, ZoneType::Hand),
            theirs(&s, ZoneType::Battlefield),
        );
        set_marker(&mut s, 0);
        let library = library_card(&s, 0, "Nadaar, Selfless Paladin");
        move_card(&mut s, library, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::pass_until(&mut s, managym::agent::action::ActionSpaceKind::Modal);
        choose_mode(&mut s, 1);
        assert_eq!(marker(&s).current, Some((DungeonId::TombOfAnnihilation, 2)));
        for _ in 0..16 {
            settle(&mut s);
            if s.game().state.stack_objects.is_empty() {
                break;
            }
        }
        assert!(
            s.game().state.permanents[ogre].is_none(),
            "creature sacrificed"
        );
        assert!(
            s.game().state.permanents[ring].is_none(),
            "artifact sacrificed"
        );
        assert_eq!(mine(&s, ZoneType::Hand), hand - 1, "one card discarded");
        // Nadaar entered (+1); creature, artifact and one land left (-3).
        assert_eq!(mine(&s, ZoneType::Battlefield), battlefield + 1 - 3);
        assert_eq!(mine(&s, ZoneType::Graveyard), graveyard + 4);
        assert_eq!(
            (
                theirs(&s, ZoneType::Hand),
                theirs(&s, ZoneType::Battlefield)
            ),
            opponent
        );
    }

    /// CR 309.4: Deep Mines scries 3 and leads to Mad Wizard's Lair.
    #[test]
    fn deep_mines_scries_three_and_leads_to_the_lair() {
        use managym::state::dungeon::DungeonId as D;
        let mut s = five_color_setup(&["Nadaar, Selfless Paladin"]);
        s.game_mut().scenario_set_dungeon(
            PlayerId(0),
            PlayerDungeon {
                current: Some((D::DungeonOfTheMadMage, 6)),
                completed: 0,
            },
        );
        enter_and_settle(&mut s, "Nadaar, Selfless Paladin");
        assert_eq!(marker(&s).current, Some((D::DungeonOfTheMadMage, 7)));
        let room = managym::cards::content_pack::default_content_pack()
            .dungeon_room(D::DungeonOfTheMadMage, 7)
            .unwrap();
        assert_eq!(room.name, "Deep Mines");
        assert_eq!(room.next, &[8]);
    }

    /// CR 309.4: Mad Wizard's Lair draws three cards, then completes the
    /// dungeon (CR 704.5t).
    #[test]
    fn mad_wizards_lair_draws_three_and_completes() {
        let mut s = five_color_setup(&["Nadaar, Selfless Paladin"]);
        s.game_mut().scenario_set_dungeon(
            PlayerId(0),
            PlayerDungeon {
                current: Some((DungeonId::DungeonOfTheMadMage, 7)),
                completed: 0,
            },
        );
        let hand = s.game().state.zones.size(ZoneType::Hand, PlayerId(0));
        enter_and_settle(&mut s, "Nadaar, Selfless Paladin");
        assert!(marker(&s).has_completed(DungeonId::DungeonOfTheMadMage));
        assert_eq!(
            s.game().state.zones.size(ZoneType::Hand, PlayerId(0)),
            hand + 3
        );
    }

    /// "Draw three cards and reveal them. You may cast one of them without
    /// paying its mana cost": only the drawn castable cards are offered, not
    /// the card already in hand.
    #[test]
    fn mad_wizards_lair_offers_only_the_drawn_cards_for_a_free_cast() {
        use crate::support::game::pin_top;
        use managym::agent::action::ActionSpaceKind;
        let mut s = five_color_setup(&[
            "Nadaar, Selfless Paladin",
            "Gray Ogre",
            "Juggernaut",
            "Llanowar Elves",
        ]);
        s.game_mut().skip_trivial = false;
        let old = library_card(&s, 0, "Juggernaut");
        move_card(&mut s, old, ZoneType::Hand);
        pin_top(&mut s, &["Gray Ogre", "Llanowar Elves", "Plains"]);
        s.game_mut().scenario_set_dungeon(
            PlayerId(0),
            PlayerDungeon {
                current: Some((DungeonId::DungeonOfTheMadMage, 7)),
                completed: 0,
            },
        );
        let nadaar = library_card(&s, 0, "Nadaar, Selfless Paladin");
        move_card(&mut s, nadaar, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        for _ in 0..12 {
            if s.action_space().kind == ActionSpaceKind::LookAndSelect {
                break;
            }
            s.pass_priority();
        }
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        let offered: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::SelectCard { object, .. } => Some(*object),
                _ => None,
            })
            .collect();
        assert_eq!(offered.len(), 2);
        let mut names: Vec<_> = offered
            .iter()
            .map(|o| s.game().state[*o].name.to_string())
            .collect();
        names.sort();
        assert_eq!(names, ["Gray Ogre", "Llanowar Elves"]);
        let ogre = offered
            .into_iter()
            .find(|o| s.game().state[*o].name == "Gray Ogre")
            .unwrap();
        select_card(&mut s, ogre);
        settle(&mut s);
        // Cast for free: the Ogre is on the battlefield with no mana spent.
        permanent_named(&s, "Gray Ogre");
    }

    /// Put Nadaar onto the battlefield and stop at the venture's choice.
    fn enter_until_venture_choice(s: &mut crate::support::game::Scenario) {
        use crate::support::play::pass_until;
        use managym::agent::action::ActionSpaceKind;
        let nadaar = library_card(s, 0, "Nadaar, Selfless Paladin");
        move_card(s, nadaar, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(s, ActionSpaceKind::Modal);
    }

    /// CR 701.49c: venturing while the bottommost room's ability is still on
    /// the stack completes that dungeon and starts a new one.
    #[test]
    fn venturing_with_the_bottommost_room_ability_on_the_stack_completes_it() {
        let mut s = five_color_setup(&["Nadaar, Selfless Paladin"]);
        s.game_mut().scenario_set_dungeon(
            PlayerId(0),
            PlayerDungeon {
                current: Some((DungeonId::LostMineOfPhandelver, 6)),
                completed: 0,
            },
        );
        enter_until_venture_choice(&mut s);
        assert_eq!(marker(&s).current, None);
        assert!(marker(&s).has_completed(DungeonId::LostMineOfPhandelver));
        choose_mode(&mut s, 0);
        assert!(marker(&s).current.is_some());
    }

    /// CR 701.49a: with no dungeon in the command zone the player chooses any
    /// dungeon and puts their marker on its first room.
    #[test]
    fn first_venture_chooses_any_dungeon_and_enters_its_first_room() {
        let mut s = five_color_setup(&["Nadaar, Selfless Paladin"]);
        enter_until_venture_choice(&mut s);
        assert_eq!(s.action_space().actions.len(), 3);
        choose_mode(&mut s, 1);
        assert_eq!(
            marker(&s).current,
            Some((DungeonId::DungeonOfTheMadMage, 0))
        );
    }

    /// CR 701.49b: a player in a dungeon moves only to a room its arrows
    /// lead to: never backwards, sideways or into a second dungeon.
    #[test]
    fn later_venture_offers_only_the_rooms_below_the_marker() {
        let mut s = five_color_setup(&["Nadaar, Selfless Paladin"]);
        s.game_mut().scenario_set_dungeon(
            PlayerId(0),
            PlayerDungeon {
                current: Some((DungeonId::LostMineOfPhandelver, 1)),
                completed: 0,
            },
        );
        enter_until_venture_choice(&mut s);
        assert_eq!(s.action_space().actions.len(), 2);
        choose_mode(&mut s, 1);
        assert_eq!(
            marker(&s).current,
            Some((DungeonId::LostMineOfPhandelver, 4))
        );
    }

    /// CR 704.5t: the dungeon leaves the command zone as a state-based action,
    /// once the bottommost room's ability has resolved, and Nadaar counts it
    /// as completed even though it was not on the battlefield before.
    #[test]
    fn completed_dungeon_is_removed_after_its_last_room_ability_resolves() {
        let mut s = five_color_setup(&["Nadaar, Selfless Paladin", "Gray Ogre"]);
        enter_and_settle(&mut s, "Gray Ogre");
        s.game_mut().scenario_set_dungeon(
            PlayerId(0),
            PlayerDungeon {
                current: Some((DungeonId::LostMineOfPhandelver, 4)),
                completed: 0,
            },
        );
        let nadaar = library_card(&s, 0, "Nadaar, Selfless Paladin");
        move_card(&mut s, nadaar, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        for _ in 0..10 {
            if marker(&s).current == Some((DungeonId::LostMineOfPhandelver, 6)) {
                break;
            }
            s.step_action(0);
        }
        assert_eq!(
            marker(&s).current,
            Some((DungeonId::LostMineOfPhandelver, 6))
        );
        assert!(!marker(&s).has_completed(DungeonId::LostMineOfPhandelver));
        assert_eq!(
            power_of(&s, "Gray Ogre"),
            2,
            "not completed while its ability waits"
        );
        settle(&mut s);
        assert_eq!(marker(&s).current, None);
        assert!(marker(&s).has_completed(DungeonId::LostMineOfPhandelver));
        assert_eq!(power_of(&s, "Gray Ogre"), 3);
    }

    /// CR 701.49a: a player who completed a dungeon may choose it again.
    #[test]
    fn venture_after_completing_offers_every_dungeon_again() {
        let mut s = five_color_setup(&["Nadaar, Selfless Paladin"]);
        s.game_mut().scenario_set_dungeon(
            PlayerId(0),
            PlayerDungeon {
                current: None,
                completed: 1 << DungeonId::LostMineOfPhandelver as u8,
            },
        );
        enter_until_venture_choice(&mut s);
        assert_eq!(s.action_space().actions.len(), 3);
        choose_mode(&mut s, 0);
        let dungeon = marker(&s);
        assert_eq!(dungeon.current, Some((DungeonId::LostMineOfPhandelver, 0)));
        assert!(dungeon.has_completed(DungeonId::LostMineOfPhandelver));
    }

    /// CR 701.49b, 309.4: the room is chosen while the venture resolves, so
    /// its ability goes on the stack with no player able to respond first.
    #[test]
    fn entered_room_ability_triggers_straight_after_the_choice() {
        let mut s = five_color_setup(&["Nadaar, Selfless Paladin"]);
        enter_until_venture_choice(&mut s);
        let life = s.game().state.players[0].life;
        choose_mode(&mut s, 1);
        assert_eq!(
            marker(&s).current,
            Some((DungeonId::DungeonOfTheMadMage, 0))
        );
        assert_eq!(
            s.game().state.players[0].life,
            life,
            "Yawning Portal has not resolved"
        );
        assert_eq!(s.game().state.stack_objects.len(), 1);
        settle(&mut s);
        assert_eq!(s.game().state.players[0].life, life + 1);
    }
}

mod portable_hole {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::zone_of,
        play::{enter_until_target, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    /// Only a nonland permanent with mana value 2 or less is offered, and it
    /// returns when the Hole leaves (CR 610.3).
    #[test]
    fn exiles_a_cheap_permanent_until_the_hole_leaves() {
        let mut s = five_color_setup(&["Portable Hole", "Llanowar Elves", "Gray Ogre", "Forest"]);
        let elves = s.force_permanent_on_battlefield(1, "Llanowar Elves");
        let card = crate::support::inspect::card_of(&s, elves);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let land = s.force_permanent_on_battlefield(1, "Forest");
        let hole = enter_until_target(&mut s, "Portable Hole");
        assert!(!s.choose_target(Target::Permanent(ogre)));
        assert!(!s.choose_target(Target::Permanent(land)));
        assert!(s.choose_target(Target::Permanent(elves)));
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(1, "Llanowar Elves")
            .is_empty());
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        let cur = crate::support::inspect::now(&s, hole);
        move_card(&mut s, cur, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Llanowar Elves").len(), 1);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, hole)),
            Some(ZoneType::Graveyard)
        );
    }

    /// Ruling 2021-07-23: if the Hole leaves before its ability resolves, the
    /// target is not exiled (CR 610.3b).
    #[test]
    fn leaving_before_the_ability_resolves_exiles_nothing() {
        let mut s = five_color_setup(&["Portable Hole", "Llanowar Elves"]);
        let elves = s.force_permanent_on_battlefield(1, "Llanowar Elves");
        let hole = enter_until_target(&mut s, "Portable Hole");
        assert!(s.choose_target(Target::Permanent(elves)));
        let cur = crate::support::inspect::now(&s, hole);
        move_card(&mut s, cur, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Llanowar Elves").len(), 1);
    }

    /// Counters on the exiled permanent cease to exist; the returning card is a
    /// new object (CR 400.7, 610.3).
    #[test]
    fn returning_permanent_has_no_counters() {
        use crate::support::{game::set_counters, inspect::counters_of};
        use managym::state::permanent::CounterKind;
        let mut s = five_color_setup(&["Portable Hole", "Llanowar Elves"]);
        let elves = s.force_permanent_on_battlefield(1, "Llanowar Elves");
        set_counters(&mut s, elves, CounterKind::PlusOnePlusOne, 2);
        let hole = enter_until_target(&mut s, "Portable Hole");
        assert!(s.choose_target(Target::Permanent(elves)));
        settle(&mut s);
        let cur = crate::support::inspect::now(&s, hole);
        move_card(&mut s, cur, ZoneType::Graveyard);
        settle(&mut s);
        let back = s.battlefield_permanents_named(1, "Llanowar Elves");
        assert_eq!(back.len(), 1);
        assert_eq!(counters_of(&s, back[0], CounterKind::PlusOnePlusOne), 0);
    }
}

mod shambling_ghast {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::pt_modifications,
        play::{choose_mode, enter_and_settle, pass_until, settle},
    };
    use managym::state::zone::ZoneType;

    #[test]
    fn dying_can_create_a_treasure() {
        let mut s = five_color_setup(&["Shambling Ghast"]);
        let ghast = enter_and_settle(&mut s, "Shambling Ghast");
        move_card(&mut s, ghast, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, managym::agent::action::ActionSpaceKind::Modal);
        choose_mode(&mut s, 1);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    }

    #[test]
    fn dying_can_shrink_an_opponents_creature() {
        let mut s = five_color_setup(&["Shambling Ghast", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ghast = enter_and_settle(&mut s, "Shambling Ghast");
        move_card(&mut s, ghast, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, managym::agent::action::ActionSpaceKind::Modal);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(pt_modifications(&s, ogre), (-1, -1));
    }
}

/// Oswald searches for an artifact with mana value exactly one higher than
/// the sacrificed artifact's and puts it onto the battlefield.
#[test]
fn oswald_fiddlebender_finds_an_artifact_one_mana_value_higher() {
    let (mut s, oswald) = oswald_ready(&["Sol Ring", "Dolmen Gate", "Hedron Archive"]);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let offered = oswald_sacrifice_and_search(&mut s, oswald, ring);
    assert!(!offered.is_empty());
    assert!(
        offered.iter().all(|n| n == "Dolmen Gate"),
        "Sol Ring is mana value 1, so only mana value 2 is offered: {offered:?}"
    );
    assert!(s.battlefield_permanents_named(0, "Sol Ring").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Dolmen Gate").len(), 1);
}

/// A mana value 0 artifact makes Oswald fetch mana value 1.
#[test]
fn oswald_fiddlebender_reads_a_mana_value_zero_sacrifice_as_zero() {
    let (mut s, oswald) = oswald_ready(&["Black Lotus", "Sol Ring", "Dolmen Gate"]);
    let lotus = s.force_permanent_on_battlefield(0, "Black Lotus");
    let offered = oswald_sacrifice_and_search(&mut s, oswald, lotus);
    assert!(offered.iter().all(|n| n == "Sol Ring"), "{offered:?}");
    assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
}

/// Oswald with the named cards in the library, ready to activate.
fn oswald_ready(names: &[&str]) -> (Scenario, PermanentId) {
    use crate::support::game::{clear_summoning_sickness, put_onto_battlefield};
    let mut all = vec!["Oswald Fiddlebender"];
    all.extend_from_slice(names);
    let mut s = five_color_setup(&all);
    let oswald = put_onto_battlefield(&mut s, 0, "Oswald Fiddlebender");
    clear_summoning_sickness(&mut s, oswald);
    (s, oswald)
}

fn oswald_sacrifice_and_search(
    s: &mut Scenario,
    oswald: PermanentId,
    fodder: PermanentId,
) -> Vec<String> {
    let object = crate::support::inspect::card_of(s, fodder);
    activate(s, oswald, 0);
    select_card(s, object);
    search_select(s, |_| true)
}

/// A copy has the mana value of what it copies: Copy Artifact copying a
/// mana value 4 artifact finds mana value 5, not 3.
#[test]
fn oswald_fiddlebender_reads_a_copied_artifact_as_the_copied_mana_value() {
    let (mut s, oswald) = oswald_ready(&[
        "Hedron Archive",
        "Copy Artifact",
        "Gilded Lotus",
        "Dolmen Gate",
    ]);
    let archive = s.force_permanent_on_battlefield(0, "Hedron Archive");
    cast(&mut s, "Copy Artifact");
    spend_colorless(&mut s);
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    assert!(s.choose_target(Target::Permanent(archive)));
    settle(&mut s);
    let copy = s.battlefield_permanents_named(0, "Hedron Archive")[1];
    let offered = oswald_sacrifice_and_search(&mut s, oswald, copy);
    assert!(!offered.is_empty());
    assert!(offered.iter().all(|n| n == "Gilded Lotus"), "{offered:?}");
}

/// A token has mana value 0: sacrificing a Treasure finds mana value 1.
#[test]
fn oswald_fiddlebender_reads_an_artifact_token_as_mana_value_zero() {
    let (mut s, oswald) = oswald_ready(&["Prosperous Innkeeper", "Sol Ring", "Dolmen Gate"]);
    enter_and_settle(&mut s, "Prosperous Innkeeper");
    let treasure = permanent_named(&s, "Treasure Token");
    let offered = oswald_sacrifice_and_search(&mut s, oswald, treasure);
    assert!(!offered.is_empty());
    assert!(offered.iter().all(|n| n == "Sol Ring"), "{offered:?}");
}

/// An {X} artifact on the battlefield has X = 0 (CR 202.3e).
#[test]
fn oswald_fiddlebender_reads_an_x_artifact_as_x_zero() {
    let (mut s, oswald) = oswald_ready(&["Engineered Explosives", "Sol Ring", "Dolmen Gate"]);
    let explosives = s.force_permanent_on_battlefield(0, "Engineered Explosives");
    let offered = oswald_sacrifice_and_search(&mut s, oswald, explosives);
    assert!(!offered.is_empty());
    assert!(offered.iter().all(|n| n == "Sol Ring"), "{offered:?}");
}

/// Oswald's ability is sorcery-speed and needs {W}, no summoning sickness
/// and an artifact to sacrifice.
#[test]
fn oswald_fiddlebender_activation_gates() {
    use crate::support::{inspect::can_activate, play::offers_ability};
    let (mut s, oswald) = oswald_ready(&["Sol Ring", "Dolmen Gate"]);
    assert!(
        !offers_ability(&mut s, oswald, 0),
        "no artifact to sacrifice"
    );
    s.force_permanent_on_battlefield(0, "Sol Ring");
    assert!(offers_ability(&mut s, oswald, 0));
    s.set_player_mana_pool(0, "UUUU");
    assert!(!offers_ability(&mut s, oswald, 0), "{{W}} is required");

    let mut s = five_color_setup(&["Oswald Fiddlebender", "Sol Ring", "Dolmen Gate"]);
    let oswald = s.force_permanent_on_battlefield(0, "Oswald Fiddlebender");
    s.force_permanent_on_battlefield(0, "Sol Ring");
    assert!(!offers_ability(&mut s, oswald, 0), "summoning sickness");
    ready(&mut s, "Oswald Fiddlebender");
    assert!(can_activate(&s, oswald));
    cast(&mut s, "Dolmen Gate");
    assert!(!can_activate(&s, oswald), "a spell is on the stack");
}

/// Declining the found card still leaves the sacrifice paid and nothing new.
#[test]
fn oswald_fiddlebender_can_fail_to_find() {
    let (mut s, oswald) = oswald_ready(&["Sol Ring", "Dolmen Gate"]);
    s.force_permanent_on_battlefield(0, "Sol Ring");
    activate(&mut s, oswald, 0);
    crate::support::play::select_cost_cards(&mut s);
    search_select(&mut s, |_| false);
    assert!(s.battlefield_permanents_named(0, "Sol Ring").is_empty());
    assert!(s.battlefield_permanents_named(0, "Dolmen Gate").is_empty());
}

/// Cave of the Frost Dragon, Den of the Bugbear and Hall of Storm Giants enter
/// untapped with at most one other land and tapped with two or more; lands
/// entering together do not count one another (CR 614.12).
#[test]
fn afr_manlands_enter_tapped_with_two_or_more_other_lands() {
    use crate::support::play::{check_fastland_up_to, check_simultaneous_fastlands_up_to};
    for name in [
        "Cave of the Frost Dragon",
        "Den of the Bugbear",
        "Hall of Storm Giants",
    ] {
        check_fastland_up_to(name, 1);
        check_simultaneous_fastlands_up_to(&[name, name], 1);
    }
}

#[test]
fn afr_manlands_animate_into_their_creature_forms_until_end_of_turn() {
    use crate::support::play::animate_land;
    use managym::{
        flow::turn::StepKind,
        state::{
            card::Keyword,
            mana::Color::{Blue, Red, White},
        },
    };
    for (name, mana, pt, subtype, color, keyword) in [
        (
            "Cave of the Frost Dragon",
            "4W",
            (3, 4),
            "Dragon",
            White,
            Some(Keyword::Flying),
        ),
        ("Den of the Bugbear", "3R", (3, 2), "Goblin", Red, None),
        ("Hall of Storm Giants", "5U", (7, 7), "Giant", Blue, None),
    ] {
        let mut s = five_color_setup(&[name]);
        let land = s.force_permanent_on_battlefield(0, name);
        animate_land(&mut s, land, 0, mana);
        let view = s.game().characteristics(land);
        assert!(view.is_land() && view.is_creature(), "{name}");
        assert_eq!(view.pt(), pt, "{name}");
        assert!(view.has_subtype(subtype), "{name}");
        assert_eq!(view.colors, [color].into_iter().collect(), "{name}");
        if let Some(keyword) = keyword {
            assert!(view.keywords.has(keyword), "{name}");
        }
        drop(view);
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert!(!s.game().characteristics(land).is_creature(), "{name}");
    }
}

/// CR 302.6 (rulings 2021-07-23): animated on the turn it entered, none can
/// tap for mana or attack.
#[test]
fn afr_manlands_animated_the_turn_they_enter_have_summoning_sickness() {
    use crate::support::play::manland_summoning_sickness;
    manland_summoning_sickness("Cave of the Frost Dragon", 0, "4W");
    manland_summoning_sickness("Den of the Bugbear", 0, "3R");
    manland_summoning_sickness("Hall of Storm Giants", 0, "5U");
}

/// Den of the Bugbear: each activation grants another attack trigger, so two
/// activations make two tapped-and-attacking Goblin tokens (ruling 2021-07-23).
#[test]
fn den_of_the_bugbear_grants_one_goblin_trigger_per_activation() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{animate_land, attack_with},
    };
    use managym::flow::turn::StepKind;
    for activations in [1, 2] {
        let mut s = five_color_setup(&["Den of the Bugbear"]);
        let land = s.force_permanent_on_battlefield(0, "Den of the Bugbear");
        clear_summoning_sickness(&mut s, land);
        for _ in 0..activations {
            animate_land(&mut s, land, 0, "3R");
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, land);
        settle(&mut s);
        let goblins = s.battlefield_permanents_named(0, "Goblin Token");
        assert_eq!(goblins.len(), activations);
        for goblin in goblins {
            assert_eq!(s.game().characteristics(goblin).pt(), (1, 1));
        }
    }
}

/// CR 702.21a (ruling 2021-07-23): ward triggers only when the permanent
/// becomes the target of a spell or ability, so ward granted in response to an
/// opponent's targeting spell does not trigger for it.
#[test]
fn hall_of_storm_giants_ward_granted_in_response_does_not_trigger() {
    use crate::support::game::{clear_hand, force_lands};
    use crate::support::play::{activate, cast_only, settle};
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};
    let mut s = five_color_setup(&["Hall of Storm Giants", "Beast Within"]);
    let hall = s.force_permanent_on_battlefield(0, "Hall of Storm Giants");
    force_lands(&mut s, 1, "Forest", 3);
    clear_hand(&mut s, 1);
    s.force_card_in_hand(1, "Beast Within");
    s.advance_to_active_step(1, StepKind::Main);
    s.allow_priority_floats();
    cast_only(&mut s);
    s.choose_target_named("Hall of Storm Giants");
    s.pass_priority();
    assert_eq!(s.game().state.stack_objects.len(), 1);
    s.set_player_mana_pool(0, "5U");
    activate(&mut s, hall, 0);
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.game().state.stack_objects.len(), 1, "only Beast Within");
    settle(&mut s);
    assert_ne!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    assert!(s
        .battlefield_permanents_named(0, "Hall of Storm Giants")
        .is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Beast Token").len(), 1);
}

/// Hall of Storm Giants: each activation grants one more ward {3}
/// (ruling 2021-07-23); before animating it has none.
#[test]
fn hall_of_storm_giants_gains_one_ward_per_activation() {
    use crate::support::play::animate_land;
    use managym::state::card::StaticAbility;
    let mut s = five_color_setup(&["Hall of Storm Giants"]);
    let land = s.force_permanent_on_battlefield(0, "Hall of Storm Giants");
    let wards = |s: &Scenario| {
        s.game()
            .characteristics(land)
            .static_abilities
            .iter()
            .filter(|ability| matches!(ability, StaticAbility::Ward(_)))
            .count()
    };
    assert_eq!(wards(&s), 0);
    animate_land(&mut s, land, 0, "5U");
    assert_eq!(wards(&s), 1);
    animate_land(&mut s, land, 0, "5U");
    assert_eq!(wards(&s), 2);
}

/// Ruling 2021-07-23: animated twice, Hall of Storm Giants has two instances
/// of ward {3}, each triggering separately, so a targeting spell must pay {3}
/// twice (CR 702.21a/b) or be countered.
#[test]
fn hall_of_storm_giants_animated_twice_triggers_ward_twice() {
    use crate::support::{
        game::{clear_hand, force_lands},
        play::{animate_land, cast_only, settle},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};
    for (pool, destroyed) in [("6", true), ("3", false)] {
        let mut s = five_color_setup(&["Hall of Storm Giants", "Beast Within"]);
        let hall = s.force_permanent_on_battlefield(0, "Hall of Storm Giants");
        force_lands(&mut s, 1, "Forest", 3);
        clear_hand(&mut s, 1);
        s.force_card_in_hand(1, "Beast Within");
        s.advance_to_active_step(0, StepKind::Main);
        animate_land(&mut s, hall, 0, "5U");
        animate_land(&mut s, hall, 0, "5U");
        s.allow_priority_floats();
        s.pass_priority();
        cast_only(&mut s);
        s.choose_target_named("Hall of Storm Giants");
        s.set_player_mana_pool(1, pool);
        let (mut ordered, mut prompts) = (false, 0);
        for _ in 0..16 {
            match s.action_space().kind {
                ActionSpaceKind::OrderTriggers => {
                    ordered = true;
                    s.step_action(0);
                }
                ActionSpaceKind::PayOrNot if ordered => {
                    prompts += 1;
                    s.step_action(0);
                }
                ActionSpaceKind::PayOrNot => s.step_action(0),
                ActionSpaceKind::Priority if !s.game().state.stack_objects.is_empty() => {
                    s.pass_priority()
                }
                _ => break,
            }
        }
        assert!(ordered, "two ward triggers wait to be ordered");
        settle(&mut s);
        assert_eq!(prompts, 2, "one prompt per ward trigger, pool {pool}");
        assert_eq!(
            s.battlefield_permanents_named(0, "Hall of Storm Giants")
                .is_empty(),
            destroyed,
            "pool {pool}"
        );
    }
}

/// Wish resolves and grants a play from outside the game for the turn.
#[test]
fn wish_resolves_and_grants_an_outside_the_game_play() {
    use crate::support::{
        game::five_color_setup,
        play::{cast_owned, settle, spend_colorless},
    };
    let mut s = five_color_setup(&["Wish"]);
    cast_owned(&mut s, "Wish");
    spend_colorless(&mut s);
    settle(&mut s);
    let wish = crate::support::inspect::owned_card(&s, 0, "Wish");
    assert_eq!(zone_of(&s, wish), Some(ZoneType::Graveyard));
}

/// Wish offers the sideboard's cards only once it resolves, at their normal
/// costs and timing; the choice is made when playing, not when Wish resolves.
#[test]
fn wish_offers_outside_game_plays_at_normal_cost_and_timing() {
    use crate::support::{
        game::{deck, force_new_card_in_hand},
        play::cast_card,
    };
    use managym::{flow::turn::StepKind, state::player::ManaPayment};
    let mut s = Scenario::with_sideboards(
        deck(&[("Island", 35), ("Wish", 4)]),
        deck(&[("Island", 40)]),
        deck(&[("Lightning Bolt", 1), ("Mountain", 1)]),
        deck(&[]),
        71,
    );
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let outside = |s: &Scenario| {
        s.action_space()
            .actions
            .iter()
            .filter(|a| {
                matches!(a, Action::PlayLand { object, .. } | Action::CastSpell { object, .. }
                    if s.game().state.is_outside_game(*object))
            })
            .count()
    };
    assert_eq!(outside(&s), 0);
    s.set_player_mana_pool(0, "2R");
    let wish = force_new_card_in_hand(&mut s, 0, "Wish");
    cast_card(&mut s, wish);
    crate::support::play::resolve_top(&mut s);
    s.set_player_mana_pool(0, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(outside(&s), 2, "the land and the Bolt");
    let bolt = s
        .action_space()
        .actions
        .iter()
        .find_map(|a| match a {
            Action::CastSpell { object, .. } if s.game().state.is_outside_game(*object) => {
                Some(*object)
            }
            _ => None,
        })
        .expect("Bolt is offered");
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !s.action_space().actions.iter().any(|a| matches!(
            a, Action::CastSpell { object, .. } if *object == bolt
        )),
        "costs still have to be paid"
    );
}

/// Two resolved Wishes grant two independent outside-game plays (CR 400.11),
/// each spent by one play, and the unused grant expires at end of turn. A
/// cold restore keeps the unplayed sideboard cards outside the game and out of
/// the opponent's view.
#[test]
fn two_wishes_grant_two_independent_outside_game_plays_that_expire() {
    use crate::support::{
        game::{deck, force_new_card_in_hand},
        play::{cast_card, resolve_top},
    };
    use managym::{flow::turn::StepKind, state::player::ManaPayment};
    let mut s = Scenario::with_sideboards(
        deck(&[("Island", 20), ("Wish", 20)]),
        deck(&[("Island", 40)]),
        deck(&[("Lightning Bolt", 3)]),
        deck(&[]),
        71,
    );
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let outside_casts = |s: &Scenario| {
        s.action_space()
            .actions
            .iter()
            .filter(|a| {
                matches!(a, Action::CastSpell { object, .. }
                    if s.game().state.is_outside_game(*object))
            })
            .count()
    };
    for _ in 0..2 {
        s.set_player_mana_pool(0, "2R");
        let wish = force_new_card_in_hand(&mut s, 0, "Wish");
        cast_card(&mut s, wish);
        resolve_top(&mut s);
    }
    s.set_player_mana_pool(0, "RRR");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(outside_casts(&s) > 0, "both grants are live");

    let snapshot = s.snapshot();
    let restored = snapshot.restore(Default::default()).unwrap();
    assert!(
        !restored
            .observation_for_player(1)
            .unwrap()
            .to_json()
            .contains("Lightning Bolt"),
        "the opponent never sees an unplayed sideboard card"
    );
    let owner = restored.observation_for_player(0).unwrap();
    assert_eq!(
        owner.agent_sideboard.len(),
        3,
        "restore keeps the sideboard"
    );

    for _ in 0..2 {
        assert!(outside_casts(&s) > 0);
        let bolt = s
            .action_space()
            .actions
            .iter()
            .position(|a| {
                matches!(a, Action::CastSpell { object, .. }
                    if s.game().state.is_outside_game(*object))
            })
            .unwrap();
        s.step_action(bolt);
        crate::support::play::choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        resolve_top(&mut s);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(outside_casts(&s), 0, "two grants, two plays");

    // A single Wish's grant expires at the end of the turn.
    s.set_player_mana_pool(0, "2R");
    let wish = force_new_card_in_hand(&mut s, 0, "Wish");
    cast_card(&mut s, wish);
    resolve_top(&mut s);
    s.advance_to_active_step(1, StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(outside_casts(&s), 0, "the grant ended with the turn");
}
