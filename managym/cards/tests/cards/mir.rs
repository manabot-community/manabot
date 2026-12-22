//! Mirage card behavior.

#[test]
fn foundations_5d_pacifism() {
    use crate::support::game::{five_color_setup, move_card};
    use crate::support::inspect::{card_of, permanent_named};
    use crate::support::play::{cast, settle};
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::flow::turn::StepKind;
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Pacifism", "Gray Ogre", "Hill Giant"]);
    let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let free = s.force_permanent_on_battlefield(1, "Hill Giant");
    let ours = s.force_permanent_on_battlefield(0, "Gray Ogre");
    for id in [ours, target, free] {
        crate::support::game::clear_summoning_sickness(&mut s, id);
    }
    cast(&mut s, "Pacifism");
    assert!(s.choose_target(Target::Permanent(target)));
    settle(&mut s);
    let aura = permanent_named(&s, "Pacifism");
    let source = card_of(&s, aura);
    let mut removed = s.clone();
    move_card(&mut removed, source, ZoneType::Graveyard);
    for (branch, allowed) in [(&mut s, false), (&mut removed, true)] {
        branch.advance_to_active_step(0, StepKind::DeclareAttackers);
        branch.declare_attack();
        branch.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::DeclareBlocker,
            "blockers".into(),
        );
        let mut blockers = Vec::new();
        while branch.action_space().kind == ActionSpaceKind::DeclareBlocker {
            for action in &branch.action_space().actions {
                if let Action::DeclareBlocker {
                    blocker,
                    attacker: Some(_),
                    ..
                } = action
                {
                    blockers.push(*blocker);
                }
            }
            branch.decline_block();
        }
        assert!(blockers.contains(&free));
        assert_eq!(blockers.contains(&target), allowed);
        branch.advance_until(
            |s| s.active_player() == 1 && s.action_space().kind == ActionSpaceKind::DeclareAttacker,
            "attacker declaration".into(),
        );
        let mut attackers = Vec::new();
        while branch.action_space().kind == ActionSpaceKind::DeclareAttacker {
            for action in &branch.action_space().actions {
                if let Action::DeclareAttacker {
                    permanent,
                    attack: Some(_),
                    ..
                } = action
                {
                    attackers.push(*permanent);
                }
            }
            branch.decline_attack();
        }
        assert!(attackers.contains(&free));
        assert_eq!(attackers.contains(&target), allowed);
    }
}

#[test]
fn cr_701_24g_gravebane_zombie_stays_above_the_shuffled_colossus() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, now, zone_of},
        play::{cast, choose_mode, settle},
    };
    use managym::state::{game_object::PlayerId, zone::ZoneType};

    for reverse in [false, true] {
        let mut s = five_color_setup(&[
            "Gravebane Zombie",
            "Darksteel Colossus",
            "Black Sun's Zenith",
            "Melek, Izzet Paragon",
        ]);
        let names = ["Gravebane Zombie", "Darksteel Colossus"];
        let first = s.force_permanent_on_battlefield(1, names[usize::from(reverse)]);
        let second = s.force_permanent_on_battlefield(1, names[usize::from(!reverse)]);
        let (zombie, colossus) = if reverse {
            (second, first)
        } else {
            (first, second)
        };
        let zombie = card_of(&s, zombie);
        let colossus = card_of(&s, colossus);
        let owner = PlayerId(1);
        s.force_permanent_on_battlefield(owner.0, "Melek, Izzet Paragon");
        s.game_mut().scenario_refresh_priority().unwrap();
        let library = s.game().state.zones.zone_objects(ZoneType::Library, owner);
        let revealed = *library.last().unwrap();
        let revealed_card = s.game().state.card_of(revealed).unwrap();
        let library_before: Vec<_> = library
            .iter()
            .map(|&object| s.game().state.card_of(object).unwrap())
            .collect();
        assert_eq!(
            s.game().state.players[owner.0].known_library.public.get(&0),
            Some(&s.game().state[revealed].definition_id)
        );
        s.set_player_mana_pool(0, "BB11");
        cast(&mut s, "Black Sun's Zenith");
        let snapshot = s.snapshot();
        s.restore(&snapshot);
        assert_eq!(
            s.game().state.zones.top(ZoneType::Library, owner),
            Some(revealed)
        );
        choose_mode(&mut s, 11);
        settle(&mut s);

        assert_eq!(zone_of(&s, zombie), Some(ZoneType::Library));
        assert_eq!(zone_of(&s, colossus), Some(ZoneType::Library));
        let top = s.game().state.zones.top(ZoneType::Library, owner).unwrap();
        assert_eq!(s.game().state[top].name, "Gravebane Zombie");
        assert!(s.game().state.object(revealed).is_err());
        let renewed = s.game().state.object_of(revealed_card);
        assert_eq!(zone_of(&s, renewed), Some(ZoneType::Library));
        let arrivals = [now(&s, zombie), now(&s, colossus)];
        let shuffled: Vec<_> = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Library, owner)
            .iter()
            .copied()
            .filter(|object| !arrivals.contains(object))
            .map(|object| s.game().state.card_of(object).unwrap())
            .collect();
        assert_ne!(shuffled, library_before);
        assert_eq!(
            s.game().state.players[1].known_library.public.get(&0),
            Some(&s.game().state[top].definition_id)
        );
    }
}

#[test]
fn cr_704_4_maro_reads_its_controllers_hand_in_each_zone() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::card_of,
    };
    use managym::state::game_object::PlayerId;

    let mut s = five_color_setup(&["Maro", "Bear Cub"]);
    let on_board = s.force_permanent_on_battlefield(0, "Maro");
    let in_hand = move_to_hand(&mut s, "Maro");
    assert_eq!(s.game().object_pt(in_hand), (1, 1));
    assert_eq!(s.game().characteristics(on_board).pt(), (1, 1));

    s.game_mut().draw_cards(PlayerId(0), 2);
    assert_eq!(s.game().object_pt(in_hand), (3, 3));
    assert_eq!(s.game().object_pt(card_of(&s, on_board)), (3, 3));
    assert_eq!(s.game().characteristics(on_board).pt(), (3, 3));
}

/// Quirion Elves taps for {G} or for one mana of the color chosen as it
/// entered.
#[test]
fn quirion_elves_taps_for_green_or_its_chosen_color() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::permanent_of,
        play::{activate, cast, choose_entry_value, resolve_top, settle},
    };
    use managym::state::mana::Mana;
    for (index, expected) in [(0, "G"), (1, "R")] {
        let mut s = five_color_setup(&["Quirion Elves"]);
        s.set_player_mana_pool(0, "1G");
        let spell = cast(&mut s, "Quirion Elves");
        resolve_top(&mut s);
        choose_entry_value(&mut s, "Red");
        settle(&mut s);
        let elves = permanent_of(&s, spell).expect("entered");
        clear_summoning_sickness(&mut s, elves);
        s.set_player_mana_pool(0, "");
        s.allow_priority_floats();
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, elves, index);
        settle(&mut s);
        let pool = &s.game().state.players[0].mana_pool;
        assert_eq!(pool.total(), 1);
        let want: managym::state::mana::ManaPool = Mana::parse(expected).into();
        assert_eq!(pool.mana, want.mana, "ability {index}");
    }
}

#[test]
fn maro_survives_an_empty_hand_during_balins_resolution() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{card_of, hand, zone_of},
        play::{cast, choose_mode, resolve_top, spend_colorless},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Maro", "Balin, Loremaster"]);
    let maro = s.force_permanent_on_battlefield(0, "Maro");
    let permanent_card = card_of(&s, maro);
    let discard = force_new_card_in_hand(&mut s, 0, "Mountain");
    cast(&mut s, "Balin, Loremaster");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    resolve_top(&mut s);
    choose_mode(&mut s, 0);
    assert_eq!(zone_of(&s, discard), Some(ZoneType::Graveyard));
    assert_eq!(hand(&s, 0).len(), 1);
    assert_eq!(zone_of(&s, permanent_card), Some(ZoneType::Battlefield));
    assert_eq!(s.game().characteristics(maro).pt(), (1, 1));
}

#[test]
fn flash_reduces_generic_mana_and_allows_mana_abilities_during_resolution() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::zone_of,
        play::{cast, choose, pay_rest, resolve_top, selection_command, settle},
    };
    use managym::{
        agent::action::Action,
        state::{player::ManaPayment, zone::ZoneType},
    };

    let mut s =
        five_color_unfunded_setup(&["Flash", "Mai, Jaded Edge", "Thalia, Guardian of Thraben"]);
    let creature = move_to_hand(&mut s, "Mai, Jaded Edge");
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    s.force_permanent_on_battlefield(0, "Mountain");
    s.set_player_mana_pool(0, "2U");
    cast(&mut s, "Flash");
    pay_rest(&mut s);
    s.game_mut().mana_payment = [ManaPayment::Manual; 2];
    s.allow_priority_floats();
    resolve_top(&mut s);
    let command = selection_command(&s, creature);
    s.assert_exact_restore(|s| {
        s.game_mut().execute_semantic_command(&command).unwrap();
    });
    assert_eq!(zone_of(&s, creature), Some(ZoneType::Battlefield));

    let mut declined = s.clone();
    choose(&mut declined, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(zone_of(&declined, creature), Some(ZoneType::Graveyard));

    choose(&mut s, |a| matches!(a, Action::TapForMana { .. }));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, creature), Some(ZoneType::Battlefield));
}

#[test]
fn flash_offers_zero_payment_for_x_and_can_decline_the_creature() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::zone_of,
        play::{cast, choose, resolve_top, select_card, settle, spend_colorless},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};

    let mut s = five_color_setup(&["Flash", "Marketback Walker"]);
    let creature = move_to_hand(&mut s, "Marketback Walker");
    cast(&mut s, "Flash");
    spend_colorless(&mut s);
    resolve_top(&mut s);

    let mut declined = s.clone();
    choose(&mut declined, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(zone_of(&declined, creature), Some(ZoneType::Hand));

    select_card(&mut s, creature);
    assert_eq!(zone_of(&s, creature), Some(ZoneType::Battlefield));
    assert!(s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::Decline { .. })));
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    assert_eq!(
        zone_of(&s, creature),
        Some(ZoneType::Graveyard),
        "zero toughness after Flash resolves"
    );
}

#[test]
fn flash_sacrifices_before_either_entry_or_death_trigger_goes_on_the_stack() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::zone_of,
        play::{cast, choose, resolve_top, select_card, spend_colorless},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::zone::ZoneType,
    };

    let mut s = five_color_setup(&["Flash", "Aerid Konstrari"]);
    let creature = move_to_hand(&mut s, "Aerid Konstrari");
    let flash = cast(&mut s, "Flash");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, creature);
    assert_eq!(zone_of(&s, flash), Some(ZoneType::Stack));
    assert_eq!(zone_of(&s, creature), Some(ZoneType::Battlefield));
    assert_eq!(s.game().state.stack_objects.len(), 1);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(zone_of(&s, flash), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, creature), Some(ZoneType::Graveyard));
    while s.action_space().kind == ActionSpaceKind::OrderTriggers {
        s.step_action(0);
    }
    assert_eq!(s.game().state.stack_objects.len(), 2);
}

#[test]
fn flash_cannot_pay_an_absent_mana_cost() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::zone_of,
        play::{cast, choose, resolve_top, select_card, spend_colorless},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};

    let mut s = five_color_setup(&["Flash", "Dryad Arbor"]);
    let creature = move_to_hand(&mut s, "Dryad Arbor");
    cast(&mut s, "Flash");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, creature);
    assert!(s
        .action_space()
        .actions
        .iter()
        .all(|a| matches!(a, Action::Decline { .. })));
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(zone_of(&s, creature), Some(ZoneType::Graveyard));
}

#[test]
fn flash_reduces_the_generic_side_of_a_monocolored_hybrid_symbol() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::zone_of,
        play::{cast, choose, pay_rest, resolve_top, select_card},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};

    let mut s = five_color_unfunded_setup(&["Flash", "Temur Tawnyback"]);
    let creature = move_to_hand(&mut s, "Temur Tawnyback");
    s.set_player_mana_pool(0, "5U");
    cast(&mut s, "Flash");
    pay_rest(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, creature);
    // The three generic halves owe {6}, which Flash reduces to the four remaining mana.
    choose(&mut s, |a| matches!(a, Action::ChooseMode { .. }));
    pay_rest(&mut s);
    assert_eq!(zone_of(&s, creature), Some(ZoneType::Battlefield));
}

#[test]
fn crystal_vein_can_pay_two_colorless_by_sacrificing_itself() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{card_of, zone_of},
        play::{cast_card, choose, settle},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};
    let mut s = five_color_unfunded_setup(&["Crystal Vein", "Grim Monolith"]);
    let vein = s.force_permanent_on_battlefield(0, "Crystal Vein");
    let card = card_of(&s, vein);
    let monolith = force_new_card_in_hand(&mut s, 0, "Grim Monolith");
    cast_card(&mut s, monolith);
    choose(
        &mut s,
        |a| matches!(a, Action::ActivateAbility { permanent, ability_index: 1, .. } if *permanent == vein),
    );
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(s.battlefield_permanents_named(0, "Grim Monolith").len(), 1);
}

/// Cast Phyrexian Dreadnought with `giants` Hill Giants (3/3) already in play
/// and run until its entry trigger asks for the sacrifice.
fn dreadnought_asking(
    giants: usize,
) -> (
    crate::support::game::Scenario,
    Vec<managym::state::game_object::ObjectId>,
    managym::state::game_object::ObjectId,
) {
    use crate::support::game::five_color_setup;
    use crate::support::play::{cast, pass_until, resolve_top, spend_colorless};
    use managym::agent::action::ActionSpaceKind;

    let mut s = five_color_setup(&["Phyrexian Dreadnought", "Hill Giant"]);
    let giants = (0..giants)
        .map(|_| {
            let id = s.force_permanent_on_battlefield(0, "Hill Giant");
            s.game().state.permanents[id].as_ref().unwrap().object
        })
        .collect();
    let spell = cast(&mut s, "Phyrexian Dreadnought");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    (s, giants, spell)
}

/// CR 118.3, 701.21a: any number of creatures with total power 12 or more
/// pay together; Dreadnought stays and the offer keeps the PayCost finish.
#[test]
fn phyrexian_dreadnought_sacrifices_creatures_with_enough_total_power() {
    use crate::support::inspect::zone_of;
    use crate::support::play::{choose, select_card, settle};
    use managym::agent::action::Action;
    use managym::state::zone::ZoneType;

    let (mut s, giants, spell) = dreadnought_asking(4);
    assert!(s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::Decline { .. })));
    for &giant in &giants[..3] {
        select_card(&mut s, giant);
        assert!(
            !s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::Decline { .. } | Action::PayCost { .. })),
            "a started payment cannot decline or finish early"
        );
    }
    // Only the last giant (or the Dreadnought itself, 12 power) completes it.
    select_card(&mut s, giants[3]);
    assert!(s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::PayCost { .. })));
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    for giant in giants {
        assert_eq!(zone_of(&s, giant), Some(ZoneType::Graveyard));
    }
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Battlefield));
}

/// The Dreadnought's own 12 power pays for itself, and declining sacrifices it.
#[test]
fn phyrexian_dreadnought_declines_or_sacrifices_itself() {
    use crate::support::inspect::zone_of;
    use crate::support::play::{choose, settle};
    use managym::agent::action::Action;
    use managym::state::zone::ZoneType;

    let (mut s, giants, spell) = dreadnought_asking(1);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, giants[0]), Some(ZoneType::Battlefield));
}

/// 2004-10-04 ruling: if the Dreadnought has left the battlefield before its
/// entry trigger resolves, the controller still chooses to sacrifice or not.
#[test]
fn phyrexian_dreadnought_still_asks_after_leaving_the_battlefield() {
    use crate::support::game::{five_color_setup, move_card};
    use crate::support::inspect::zone_of;
    use crate::support::play::{
        cast, choose, pass_until, resolve_top, select_card, settle, spend_colorless,
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Phyrexian Dreadnought", "Hill Giant"]);
    let giants: Vec<_> = (0..4)
        .map(|_| {
            let id = s.force_permanent_on_battlefield(0, "Hill Giant");
            s.game().state.permanents[id].as_ref().unwrap().object
        })
        .collect();
    let spell = cast(&mut s, "Phyrexian Dreadnought");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    // The entry trigger is on the stack; bounce the Dreadnought in response.
    assert!(!s.game().state.stack_objects.is_empty());
    move_card(&mut s, spell, ZoneType::Hand);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    for &giant in &giants[..4] {
        select_card(&mut s, giant);
    }
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    for giant in giants {
        assert_eq!(zone_of(&s, giant), Some(ZoneType::Graveyard));
    }
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Hand));
}

/// 2004-10-04 ruling, CR 702.26d: phasing in is no zone change, so the entry
/// trigger doesn't ask for the sacrifice again.
#[test]
fn phyrexian_dreadnought_phasing_back_in_does_not_trigger_again() {
    use crate::support::play::{choose, select_card, settle};
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::flow::turn::StepKind;

    let (mut s, giants, spell) = dreadnought_asking(4);
    for &giant in &giants {
        select_card(&mut s, giant);
    }
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    let dreadnought = s.battlefield_permanents_named(0, "Phyrexian Dreadnought")[0];
    let _ = spell;
    s.game_mut().phase_out([dreadnought]);
    s.advance_to_active_step(0, StepKind::Main);
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    let permanent = s.game().state.permanents[dreadnought].as_ref().unwrap();
    assert!(!permanent.phased_out, "phased back in at its untap step");
    assert_ne!(
        s.action_space().kind,
        ActionSpaceKind::LookAndSelect,
        "phasing in asks for no second sacrifice"
    );
}

/// With two giants (6 power) the Dreadnought's own 12 is needed to finish, so
/// it is the only creature left once both giants are chosen.
#[test]
fn phyrexian_dreadnought_offers_only_creatures_that_can_still_reach_twelve() {
    use crate::support::play::select_card;
    use managym::agent::action::Action;

    let (mut s, giants, spell) = dreadnought_asking(2);
    let spell = crate::support::inspect::now(&s, spell);
    let offered: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::SelectCard { object, .. } => Some(*object),
            _ => None,
        })
        .collect();
    // 3 + 3 + 12 reaches 12, so a giant (identical giants share one offer)
    // and the Dreadnought are both legal first picks.
    assert_eq!(offered.len(), 2);
    assert!(offered.contains(&spell));
    select_card(&mut s, giants[0]);
    select_card(&mut s, giants[1]);
    // Owed 6; only the Dreadnought remains and it covers the rest.
    let rest: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::SelectCard { object, .. } => Some(*object),
            _ => None,
        })
        .collect();
    assert_eq!(rest, vec![spell]);
}

/// Negative control: 9 power from three giants is short of 12, so the payment
/// cannot finish until the Dreadnought itself is added.
#[test]
fn phyrexian_dreadnought_cannot_finish_below_twelve_power() {
    use crate::support::play::select_card;
    use managym::agent::action::Action;

    let (mut s, giants, spell) = dreadnought_asking(3);
    for &giant in &giants {
        select_card(&mut s, giant);
    }
    let actions = &s.action_space().actions;
    assert!(!actions.iter().any(|a| matches!(a, Action::PayCost { .. })));
    let spell = crate::support::inspect::now(&s, spell);
    assert!(actions
        .iter()
        .any(|a| matches!(a, Action::SelectCard { object, .. } if *object == spell)));
}

/// CR 101.2, 701.21a: a creature that can't be sacrificed is neither offered
/// nor counted toward the 12 power, so only the other creatures can pay.
#[test]
fn phyrexian_dreadnought_never_offers_a_creature_that_cant_be_sacrificed() {
    use crate::support::{
        game::{five_color_setup, until_end_of_turn},
        inspect::now,
        play::{cast, pass_until, resolve_top, spend_colorless},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{
            card::{Restriction, StaticAbility, StaticScope},
            effect::Modification,
        },
    };

    let mut s = five_color_setup(&["Phyrexian Dreadnought", "Hill Giant", "Gray Ogre"]);
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Hill Giant");
    }
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre_object = s.game().state.permanents[ogre].as_ref().unwrap().object;
    let ability = StaticAbility::restriction(StaticScope::This, Restriction::CantBeSacrificed);
    until_end_of_turn(&mut s, ogre, Modification::GrantStatic(Box::new(ability)));
    s.game_mut().scenario_refresh_priority().unwrap();
    let spell = cast(&mut s, "Phyrexian Dreadnought");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let ogre_object = now(&s, ogre_object);
    let offered: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::SelectCard { object, .. } => Some(*object),
            _ => None,
        })
        .collect();
    assert!(!offered.contains(&ogre_object));
    assert!(offered.contains(&now(&s, spell)));
}

const DIAMOND: &str = "Lion's Eye Diamond";

#[test]
fn lions_eye_diamond_funds_flashback_only_after_discarding_the_hand() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::{can_activate, can_cast, card_of, hand, library, top_spell, zone_of},
        play::{activate, cast_card, choose_mode, pay_rest},
    };
    use managym::{
        agent::observation::Observation,
        state::{
            game_object::PlayerId,
            mana::Mana,
            player::{ManaFloats, ManaPayment},
            zone::ZoneType,
        },
    };

    for payment in [ManaPayment::Manual, ManaPayment::Auto] {
        for floats in [ManaFloats::Off, ManaFloats::Usable, ManaFloats::All] {
            let mut s = five_color_unfunded_setup(&[DIAMOND, "Think Twice", "Shivan Dragon"]);
            s.game_mut().mana_payment = [payment; 2];
            s.game_mut().mana_floats = [floats; 2];
            let diamond = s.force_permanent_on_battlefield(0, DIAMOND);
            let source = card_of(&s, diamond);
            let dragon = s.force_permanent_on_battlefield(0, "Shivan Dragon");
            let draw = move_to_hand(&mut s, "Think Twice");
            let land = move_to_hand(&mut s, "Island");
            let deck = library(&s, 0);
            s.game_mut().scenario_refresh_priority().unwrap();
            assert!(can_activate(&s, diamond));
            assert!(!can_activate(&s, dragon));
            assert!(!can_cast(&s, draw));
            let opponent = |s: &crate::support::game::Scenario| {
                Observation::for_player(s.game(), PlayerId(1)).opponent_cards
            };
            assert!(!opponent(&s).iter().any(|c| c.zone == ZoneType::Hand));

            s.assert_exact_restore(|s| activate(s, diamond, 0));
            assert!(hand(&s, 0).is_empty());
            assert_eq!(library(&s, 0), deck);
            for card in [draw, land, source] {
                assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
            }
            assert_eq!(
                opponent(&s)
                    .iter()
                    .filter(|c| c.zone == ZoneType::Graveyard)
                    .count(),
                3
            );
            assert!(s.game().state.stack_objects.is_empty());
            assert_eq!(s.action_space().actions.len(), 5);
            s.assert_exact_restore(|s| choose_mode(s, 1));
            assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("UUU"));
            assert!(s.game().state.stack_objects.is_empty());
            cast_card(&mut s, draw);
            pay_rest(&mut s);
            assert_eq!(top_spell(&s).cast_from, Some(ZoneType::Graveyard));
            assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("0"));
        }
    }
}

#[test]
fn lions_eye_diamond_responds_with_an_empty_hand_before_sacrifice_triggers() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::hand,
        play::{activate, cast, choose_mode},
    };
    use managym::{agent::action::ActionSpaceKind, state::mana::Mana};

    let mut s = five_color_unfunded_setup(&[DIAMOND, "Mayhem Devil"]);
    let diamond = s.force_permanent_on_battlefield(1, DIAMOND);
    s.force_permanent_on_battlefield(1, "Mayhem Devil");
    cast(&mut s, DIAMOND);
    s.pass_priority();
    assert!(hand(&s, 1).is_empty());
    activate(&mut s, diamond, 0);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    choose_mode(&mut s, 3);
    assert_eq!(s.game().state.players[1].mana_pool, Mana::parse("RRR"));
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
}

#[test]
fn lions_eye_diamond_ignores_spyglass_but_obeys_clarion_conqueror() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_entry_value, offers_ability, resolve_top, spend_colorless},
    };

    let mut s = five_color_setup(&[DIAMOND, "Sorcerous Spyglass", "Clarion Conqueror"]);
    let diamond = s.force_permanent_on_battlefield(0, DIAMOND);
    cast(&mut s, "Sorcerous Spyglass");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, DIAMOND);
    assert!(offers_ability(&mut s, diamond, 0));
    s.force_permanent_on_battlefield(1, "Clarion Conqueror");
    assert!(!offers_ability(&mut s, diamond, 0));
}

#[test]
fn lions_eye_diamond_cannot_pay_during_flash_resolution() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::{can_activate, zone_of},
        play::{cast, choose, pay_rest, resolve_top, select_card},
    };
    use managym::{
        agent::action::Action,
        state::{player::ManaPayment, zone::ZoneType},
    };

    for payment in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut s = five_color_unfunded_setup(&[DIAMOND, "Flash", "Mai, Jaded Edge"]);
        s.game_mut().mana_payment = [payment; 2];
        let diamond = s.force_permanent_on_battlefield(0, DIAMOND);
        let creature = move_to_hand(&mut s, "Mai, Jaded Edge");
        s.set_player_mana_pool(0, "1U");
        cast(&mut s, "Flash");
        pay_rest(&mut s);
        s.allow_priority_floats();
        for funded in [false, true] {
            let mut branch = s.clone();
            if funded {
                branch.force_permanent_on_battlefield(0, "Mountain");
            }
            resolve_top(&mut branch);
            select_card(&mut branch, creature);
            assert!(!can_activate(&branch, diamond));
            if funded {
                if payment == ManaPayment::Manual {
                    choose(&mut branch, |a| matches!(a, Action::TapForMana { .. }));
                }
                choose(&mut branch, |a| matches!(a, Action::PayCost { .. }));
                assert_eq!(zone_of(&branch, creature), Some(ZoneType::Battlefield));
            } else {
                assert!(matches!(
                    branch.action_space().actions.as_slice(),
                    [Action::Decline { .. }]
                ));
                branch.step_action(0);
                assert_eq!(zone_of(&branch, creature), Some(ZoneType::Graveyard));
            }
        }
    }
}

/// CR 701.24b: "shuffle and put that card on top" is one action, so with
/// Garruk's Horde revealing the library top, the opponent never sees an
/// intermediate card there: the found card is the top afterwards, and failing
/// to find still shuffles (25d85e1e5b9f).
#[test]
fn tutors_shuffle_and_place_in_one_action_under_a_revealed_library_top() {
    use crate::support::{
        game::five_color_setup,
        inspect::{library, library_card, library_top, now},
        play::{cast_owned, resolve_top, select_card, settle, spend_colorless},
    };
    use managym::agent::observation::Observation;
    use managym::state::{game_object::PlayerId, zone::ZoneType};

    for (tutor, found, life) in [
        ("Mystical Tutor", "Dark Ritual", 20),
        ("Enlightened Tutor", "Sol Ring", 20),
        ("Vampiric Tutor", "Craw Wurm", 18),
    ] {
        for find in [true, false] {
            let mut s = five_color_setup(&[tutor, found, "Garruk's Horde"]);
            s.force_permanent_on_battlefield(0, "Garruk's Horde");
            let card = library_card(&s, 0, found);
            cast_owned(&mut s, tutor);
            spend_colorless(&mut s);
            let before = library(&s, 0);
            resolve_top(&mut s);
            let tops = |s: &crate::support::game::Scenario| {
                Observation::for_player(s.game(), PlayerId(1))
                    .opponent_cards
                    .into_iter()
                    .filter(|c| c.zone == ZoneType::Library)
                    .count()
            };
            if find {
                select_card(&mut s, card);
            } else {
                let last = s.action_space().actions.len() - 1;
                s.step_action(last);
            }
            settle(&mut s);
            assert!(tops(&s) <= 1, "{tutor}: at most the top is revealed");
            s.assert_life(0, life);
            if find {
                assert_eq!(library_top(&s, 0), now(&s, card), "{tutor}");
            }
            assert_ne!(before, library(&s, 0), "{tutor} shuffled (find={find})");
        }
    }
}

#[test]
fn shallow_grave_and_corpse_dance_exile_only_the_returned_appearance() {
    use crate::support::{
        game::{five_color_setup, move_card, plant_in_graveyard},
        inspect::{keywords, permanent_of, zone_of},
        play::{cast, pay_or_decline, settle, spend_colorless},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, zone::ZoneType},
    };

    for spell in ["Shallow Grave", "Corpse Dance"] {
        let mut s = five_color_setup(&[spell, "Gray Ogre", "Hill Giant"]);
        let other = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        let older = plant_in_graveyard(&mut s, 0, "Hill Giant");
        let newer = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let land = plant_in_graveyard(&mut s, 0, "Swamp");
        for card in [newer, older] {
            cast(&mut s, spell);
            if spell == "Corpse Dance" {
                pay_or_decline(&mut s, false);
            }
            spend_colorless(&mut s);
            settle(&mut s);
            assert!(keywords(&s, permanent_of(&s, card).unwrap()).has(Keyword::Haste));
        }
        assert_eq!(zone_of(&s, land), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, other), Some(ZoneType::Graveyard));
        let gone = move_card(&mut s, newer, ZoneType::Exile);
        move_card(&mut s, gone, ZoneType::Battlefield);
        s.advance_to_active_step(1, StepKind::Main);
        assert_eq!(zone_of(&s, newer), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, older), Some(ZoneType::Exile));
    }
}

#[test]
fn shallow_grave_ignores_opposing_creatures() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::zone_of,
        play::{cast, settle, spend_colorless},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Shallow Grave", "Gray Ogre"]);
    let other = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    plant_in_graveyard(&mut s, 0, "Swamp");
    let spell = cast(&mut s, "Shallow Grave");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, other), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Graveyard));
}

#[test]
fn shallow_grave_returns_the_owner_choice_after_traumatize_or_lethal_damage() {
    use crate::support::{
        game::{five_color_setup, move_card, move_to_hand, pin_top},
        inspect::{card_of, library, zone_of},
        play::{cast, cast_card, resolve_top, select_card, settle, spend_colorless},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };

    for effect in ["Traumatize", "Pyroclasm", "Wrath of God"] {
        let names = ["Gray Ogre", "Llanowar Elves"];
        let mut s = five_color_setup(&["Shallow Grave", effect, names[0], names[1]]);
        let grave = move_to_hand(&mut s, "Shallow Grave");
        let cards = if effect == "Traumatize" {
            let spell = move_to_hand(&mut s, effect);
            let cards = pin_top(&mut s, &[names[0], names[1], "Forest", "Forest"]);
            for id in library(&s, 0) {
                if !cards.contains(&id) {
                    move_card(&mut s, id, ZoneType::Exile);
                }
            }
            cast_card(&mut s, spell);
            assert!(s.choose_target(Target::Player(PlayerId(0))));
            spend_colorless(&mut s);
            [cards[0], cards[1]]
        } else {
            let cards = names.map(|name| {
                let id = s.force_permanent_on_battlefield(0, name);
                card_of(&s, id)
            });
            cast(&mut s, effect);
            spend_colorless(&mut s);
            cards
        };
        resolve_top(&mut s);
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        assert_eq!(s.action_space().actions.len(), 2);
        s.assert_exact_restore(|s| {
            select_card(s, cards[1]);
            select_card(s, cards[0]);
            settle(s);
            cast_card(s, grave);
            spend_colorless(s);
            settle(s);
            assert_eq!(zone_of(s, cards[1]), Some(ZoneType::Battlefield));
            assert_eq!(zone_of(s, cards[0]), Some(ZoneType::Graveyard));
        });
    }
}

mod worldly_tutor {
    use crate::support::{
        game::five_color_setup,
        inspect::{library_card, library_top, now, offered_cards},
        play::{cast_owned, resolve_top, select_card, settle, spend_colorless},
    };

    #[test]
    fn puts_a_found_creature_on_top_and_offers_only_creatures() {
        let mut s = five_color_setup(&["Worldly Tutor", "Gray Ogre", "Sol Ring"]);
        let ogre = library_card(&s, 0, "Gray Ogre");
        let ring = library_card(&s, 0, "Sol Ring");
        cast_owned(&mut s, "Worldly Tutor");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        let offered = offered_cards(&s);
        assert!(offered.contains(&ogre));
        assert!(!offered.contains(&ring));
        select_card(&mut s, ogre);
        settle(&mut s);
        assert_eq!(library_top(&s, 0), now(&s, ogre));
    }
}

#[test]
fn one_dreadnought_pays_for_another() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{cast, choose, pass_until, resolve_top, select_card, settle, spend_colorless},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::zone::ZoneType,
    };
    let mut s = five_color_setup(&["Phyrexian Dreadnought"]);
    let old = s.force_permanent_on_battlefield(0, "Phyrexian Dreadnought");
    let old = card_of(&s, old);
    let new = cast(&mut s, "Phyrexian Dreadnought");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, old);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, old), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, new), Some(ZoneType::Battlefield));
}

/// Rampant Growth finds only a basic land, puts it onto the battlefield
/// tapped without using the land drop, and may find nothing.
#[test]
fn rampant_growth_fetches_a_tapped_basic_land() {
    use crate::support::{
        game::five_color_setup,
        inspect::{offered_cards, tapped},
        play::{cast, pass_until, select_card, settle, spend_colorless},
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&["Rampant Growth", "Forest", "Stomping Ground"]);
    cast(&mut s, "Rampant Growth");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let offered = offered_cards(&s);
    assert!(!offered.is_empty());
    assert!(offered
        .iter()
        .all(|id| s.game().state[*id].name != "Stomping Ground"));
    select_card(&mut s, offered[0]);
    settle(&mut s);
    let forests = s.battlefield_permanents_named(0, "Forest");
    let fetched = *forests.last().unwrap();
    assert!(tapped(&s, fetched));
    assert!(s
        .battlefield_permanents_named(0, "Stomping Ground")
        .is_empty());
}

/// Rampant Growth's land does not use the land drop, and finding nothing
/// declines the choice yet still shuffles the library.
#[test]
fn rampant_growth_keeps_the_land_drop_and_may_find_nothing() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{can_play_land, library, offered_cards},
        play::{cast, choose, pass_until, select_card, settle, spend_colorless},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    let mut s = five_color_setup(&["Rampant Growth", "Forest", "Forest", "Forest"]);
    let land = force_new_card_in_hand(&mut s, 0, "Forest");
    let mut declined = s.clone();
    cast(&mut s, "Rampant Growth");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let offered = offered_cards(&s);
    select_card(&mut s, offered[0]);
    settle(&mut s);
    assert!(can_play_land(&s, land));

    cast(&mut declined, "Rampant Growth");
    spend_colorless(&mut declined);
    pass_until(&mut declined, ActionSpaceKind::LookAndSelect);
    let mut order = library(&declined, 0);
    choose(&mut declined, |a| matches!(a, Action::Decline { .. }));
    settle(&mut declined);
    assert!(declined
        .battlefield_permanents_named(0, "Forest")
        .is_empty());
    let mut shuffled = library(&declined, 0);
    assert_ne!(shuffled, order);
    order.sort();
    shuffled.sort();
    assert_eq!(shuffled, order);
}
