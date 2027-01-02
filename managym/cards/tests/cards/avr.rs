#[test]
fn token_producer_maalfeld_twins() {
    use crate::support::{game::five_color_setup, play::enter_and_settle};
    let mut s = five_color_setup(&["Maalfeld Twins"]);
    let source = enter_and_settle(&mut s, "Maalfeld Twins");
    crate::support::play::move_and_settle(
        &mut s,
        source,
        managym::state::zone::ZoneType::Graveyard,
    );
    crate::assert_creature_tokens(
        &s,
        "Zombie",
        2,
        (2, 2),
        &[managym::state::mana::Color::Black],
        &[],
    );
}

/// When Driver of the Dead dies it returns a creature card with mana value 2
/// or less from its controller's graveyard, not a costlier one and not the
/// opponent's.
#[test]
fn driver_of_the_dead_returns_a_cheap_creature_from_its_own_graveyard() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{now, zone_of},
        play::{enter_and_settle, move_and_settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&[
        "Driver of the Dead",
        "Healer's Hawk",
        "Gray Ogre",
        "Healer's Hawk",
    ]);
    let driver = enter_and_settle(&mut s, "Driver of the Dead");
    let hawk = plant_in_graveyard(&mut s, 0, "Healer's Hawk");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let enemy_hawk = plant_in_graveyard(&mut s, 1, "Healer's Hawk");
    move_and_settle(&mut s, driver, ZoneType::Graveyard);
    assert_eq!(zone_of(&s, now(&s, hawk)), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, now(&s, enemy_hawk)), Some(ZoneType::Graveyard));
}

#[test]
fn driver_of_the_dead_can_return_a_simultaneous_death_including_its_own_copy() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::{card_of, find_owned_card, permanent_of, zone_of},
        play::{cast_card, play_and_settle, resolve_top, settle},
    };
    use managym::state::{game_object::Target, player::ManaPayment, zone::ZoneType};

    for copy in [false, true] {
        let mut s = five_color_setup(&[
            "Driver of the Dead",
            "Healer's Hawk",
            "Clone",
            "Day of Judgment",
        ]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let driver = s.force_permanent_on_battlefield(0, "Driver of the Dead");
        let cheap = if copy {
            // Give the cheap card Clone's entry-copy replacement for this fixture.
            let template = find_owned_card(&s, 0, "Clone");
            let entry_copy = s.game().state[template].replacement_effects.clone();
            let hawk = move_to_hand(&mut s, "Healer's Hawk");
            s.game_mut().state[hawk].replacement_effects = entry_copy;
            cast_card(&mut s, hawk);
            resolve_top(&mut s);
            assert!(s.choose_target(Target::Permanent(driver)));
            settle(&mut s);
            let permanent = permanent_of(&s, hawk).unwrap();
            assert_eq!(
                s.game().characteristics(permanent).name,
                "Driver of the Dead"
            );
            // Remove the original without a death trigger. The copy must target itself.
            let original = card_of(&s, driver);
            crate::support::game::move_card(&mut s, original, ZoneType::Hand);
            hawk
        } else {
            let hawk = s.force_permanent_on_battlefield(0, "Healer's Hawk");
            card_of(&s, hawk)
        };
        play_and_settle(&mut s, "Day of Judgment");
        assert_eq!(zone_of(&s, cheap), Some(ZoneType::Battlefield));
        assert_eq!(
            s.game()
                .characteristics(permanent_of(&s, cheap).unwrap())
                .name,
            "Healer's Hawk"
        );
    }
}

#[test]
fn craterhoof_behemoth_pumps_by_the_creature_count_and_grants_trample() {
    use crate::support::{
        game::five_color_setup,
        inspect::{keywords, permanent_of},
        play::{enter_and_settle, play_and_settle},
    };
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Craterhoof Behemoth", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let opponent = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let hoof = enter_and_settle(&mut s, "Craterhoof Behemoth");
    let hoof = permanent_of(&s, hoof).expect("Craterhoof entered");
    for (creature, size) in [(ogre, 5), (giant, 6), (hoof, 8)] {
        assert_eq!(s.game().characteristics(creature).pt(), (size, size));
        assert!(keywords(&s, creature).has(Keyword::Trample));
    }
    assert_eq!(s.game().characteristics(opponent).pt(), (2, 2));
    assert!(!keywords(&s, opponent).has(Keyword::Trample));
    // The set and X are fixed as the ability resolves (CR 611.2c).
    let late = play_and_settle(&mut s, "Hill Giant");
    let late = permanent_of(&s, late).expect("Hill Giant entered");
    assert_eq!(s.game().characteristics(late).pt(), (3, 3));
    assert!(!keywords(&s, late).has(Keyword::Trample));

    s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
    for (creature, size) in [(ogre, 2), (giant, 3), (hoof, 5)] {
        assert_eq!(s.game().characteristics(creature).pt(), (size, size));
        assert!(!keywords(&s, creature).has(Keyword::Trample));
    }
}

#[test]
fn cavern_of_souls_only_protects_spells_that_spend_its_restricted_mana() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, move_card, move_to_hand},
        inspect::{now, permanent_named, top_spell, zone_of},
        play::{
            activate, cast_card, castable, choose, choose_entry_value, choose_mode, pay_rest,
            resolve_top,
        },
    };
    use managym::{
        agent::{
            action::{Action, ActionSpaceKind},
            observation::Observation,
        },
        state::{
            game_object::{PlayerId, Target},
            mana::SpendEffect,
            zone::ZoneType,
        },
    };

    for protected in [false, true] {
        let mut s = five_color_unfunded_setup(&[
            "Cavern of Souls",
            "Gray Ogre",
            "Llanowar Elves",
            "Counterspell",
        ]);
        let land = move_to_hand(&mut s, "Cavern of Souls");
        choose(
            &mut s,
            |a| matches!(a, Action::PlayLand { object, .. } if *object == land),
        );
        choose_entry_value(&mut s, "Ogre");
        let cavern = permanent_named(&s, "Cavern of Souls");
        let elf = move_to_hand(&mut s, "Llanowar Elves");
        assert!(!castable(&mut s, elf));
        s.allow_priority_floats();
        if protected {
            activate(&mut s, cavern, 0);
            choose_mode(&mut s, 3);
            let observation = Observation::for_player(s.game(), PlayerId(1));
            assert_eq!(
                observation.opponent.pooled_mana_classes[0]
                    .effect
                    .as_deref(),
                Some("the spell can't be countered"),
            );
        } else {
            choose(
                &mut s,
                |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == cavern),
            );
        }

        let ogre = move_to_hand(&mut s, "Gray Ogre");
        // Keep the floated Cavern mana and add the rest with actual lands.
        s.force_permanent_on_battlefield(0, "Mountain");
        s.force_permanent_on_battlefield(0, "Mountain");
        let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
        s.set_player_mana_pool(1, "UU");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, ogre);
        pay_rest(&mut s);
        let spell = top_spell(&s);
        assert_eq!(
            spell
                .spent
                .mana()
                .iter()
                .any(|unit| { matches!(unit.effect, Some(SpendEffect::SpellCantBeCountered)) }),
            protected
        );
        let object = spell.object;
        s.pass_priority();
        cast_card(&mut s, counter);
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::StackSpell(object)));
        }
        pay_rest(&mut s);
        resolve_top(&mut s);
        if protected {
            assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Stack));
            resolve_top(&mut s);
        }
        assert_eq!(
            zone_of(&s, now(&s, ogre)),
            Some(if protected {
                ZoneType::Battlefield
            } else {
                ZoneType::Graveyard
            })
        );
        if protected {
            let bounced = move_card(&mut s, ogre, ZoneType::Hand);
            for _ in 0..2 {
                s.force_permanent_on_battlefield(0, "Island");
            }
            s.force_permanent_on_battlefield(0, "Mountain");
            cast_card(&mut s, bounced);
            pay_rest(&mut s);
            let recast = top_spell(&s).object;
            assert!(top_spell(&s)
                .spent
                .mana()
                .iter()
                .all(|unit| unit.effect.is_none()));
            let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
            s.set_player_mana_pool(1, "UU");
            s.pass_priority();
            cast_card(&mut s, counter);
            if s.action_space().kind == ActionSpaceKind::ChooseTarget {
                assert!(s.choose_target(Target::StackSpell(recast)));
            }
            pay_rest(&mut s);
            resolve_top(&mut s);
            assert_eq!(zone_of(&s, now(&s, bounced)), Some(ZoneType::Graveyard));
        }
    }
}

#[test]
fn cavern_of_souls_protects_a_free_creature_spell_when_its_mana_pays_kicker() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, move_to_hand},
        inspect::{top_spell, zone_of},
        play::{cast_card, choose, choose_entry_value, pay_rest, resolve_top, settle},
    };
    use managym::{
        agent::action::Action,
        flow::cast_permission::PlayRoute,
        state::{game_object::Target, mana::SpendEffect, zone::ZoneType},
    };

    let mut s = five_color_unfunded_setup(&[
        "Cavern of Souls",
        "Goblin Bushwhacker",
        "Omniscience",
        "Counterspell",
    ]);
    let land = move_to_hand(&mut s, "Cavern of Souls");
    choose(
        &mut s,
        |a| matches!(a, Action::PlayLand { object, .. } if *object == land),
    );
    choose_entry_value(&mut s, "Goblin");
    s.force_permanent_on_battlefield(0, "Omniscience");
    let bushwhacker = move_to_hand(&mut s, "Goblin Bushwhacker");
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    s.set_player_mana_pool(1, "UU");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(&mut s, |a| {
        matches!(a, Action::CastSpell { object, route: Some(route), .. }
        if *object == bushwhacker && *route != PlayRoute::Hand)
    });
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pay_rest(&mut s);
    let spell = top_spell(&s);
    assert!(spell.announced_costs.has_optional_additional_cost());
    assert!(matches!(
        spell.spent.mana(),
        [unit] if matches!(unit.effect, Some(SpendEffect::SpellCantBeCountered))
    ));
    let object = spell.object;
    s.pass_priority();
    cast_card(&mut s, counter);
    if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::StackSpell(object)));
    }
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, object), Some(ZoneType::Stack));
    settle(&mut s);
}

#[test]
fn cavern_of_souls_floated_mana_keeps_its_type_after_replaying_the_land() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_card, move_to_hand},
        inspect::permanent_named,
        play::{activate, cast_card, castable, choose, choose_entry_value, pay_rest, settle},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};

    let mut s = five_color_unfunded_setup(&[
        "Azusa, Lost but Seeking",
        "Cavern of Souls",
        "Llanowar Elves",
        "Bear Cub",
    ]);
    s.force_permanent_on_battlefield(0, "Azusa, Lost but Seeking");
    let land = move_to_hand(&mut s, "Cavern of Souls");
    choose(
        &mut s,
        |action| matches!(action, Action::PlayLand { object, .. } if *object == land),
    );
    choose_entry_value(&mut s, "Elf");
    let cavern = permanent_named(&s, "Cavern of Souls");
    s.allow_priority_floats();
    activate(&mut s, cavern, 0);
    crate::support::play::choose_mode(&mut s, 4);

    let bounced = move_card(&mut s, land, ZoneType::Hand);
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |action| matches!(action, Action::PlayLand { object, .. } if *object == bounced),
    );
    choose_entry_value(&mut s, "Bear");
    let new_cavern = permanent_named(&s, "Cavern of Souls");
    choose(
        &mut s,
        |action| matches!(action, Action::TapForMana { permanent, .. } if *permanent == new_cavern),
    );

    let elf = move_to_hand(&mut s, "Llanowar Elves");
    let bear = move_to_hand(&mut s, "Bear Cub");
    assert!(!castable(&mut s, bear));
    assert!(castable(&mut s, elf));
    cast_card(&mut s, elf);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s
        .game()
        .state
        .permanent_of(crate::support::inspect::now(&s, elf))
        .is_some());
}

#[test]
fn cavern_of_souls_uses_intrinsic_mana_when_its_land_type_is_replaced() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::permanent_named,
        play::{castable, choose, choose_entry_value, tap_for_mana},
    };
    use managym::agent::action::Action;

    let mut s =
        five_color_unfunded_setup(&["Cavern of Souls", "Harbinger of the Seas", "Gray Ogre"]);
    let land = move_to_hand(&mut s, "Cavern of Souls");
    choose(
        &mut s,
        |action| matches!(action, Action::PlayLand { object, .. } if *object == land),
    );
    choose_entry_value(&mut s, "Ogre");
    let cavern = permanent_named(&s, "Cavern of Souls");
    s.force_permanent_on_battlefield(0, "Plains");
    s.force_permanent_on_battlefield(0, "Plains");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    assert!(castable(&mut s, ogre));

    s.force_permanent_on_battlefield(1, "Harbinger of the Seas");
    assert!(!castable(&mut s, ogre));
    s.allow_priority_floats();
    tap_for_mana(&mut s, cavern);
    assert!(s.game().state.players[0]
        .mana_pool
        .mana()
        .can_pay(&managym::state::mana::ManaCost::parse("U")));
}

#[test]
fn cavern_of_souls_gives_reflecting_pool_colors_without_a_spend_rider() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::{permanent_named, top_spell},
        play::{cast_card, castable, choose, choose_entry_value, pay_rest},
    };
    use managym::agent::action::Action;

    let mut s = five_color_unfunded_setup(&["Cavern of Souls", "Reflecting Pool", "Bear Cub"]);
    let land = move_to_hand(&mut s, "Cavern of Souls");
    choose(
        &mut s,
        |action| matches!(action, Action::PlayLand { object, .. } if *object == land),
    );
    choose_entry_value(&mut s, "Ogre");
    let cavern = permanent_named(&s, "Cavern of Souls");
    let bear = move_to_hand(&mut s, "Bear Cub");
    assert!(!castable(&mut s, bear));
    s.force_permanent_on_battlefield(0, "Reflecting Pool");
    assert!(castable(&mut s, bear));
    s.allow_priority_floats();
    choose(
        &mut s,
        |action| matches!(action, Action::TapForMana { permanent, .. } if *permanent == cavern),
    );
    cast_card(&mut s, bear);
    pay_rest(&mut s);
    let spent = top_spell(&s).spent.mana();
    assert_eq!(spent.len(), 2);
    assert!(spent.iter().all(|unit| unit.effect.is_none()));
}

#[test]
fn crucible_misthollow_griffin_casts_from_exile_at_normal_price() {
    use crate::support::game::{five_color_setup, move_card, plant_in_graveyard};
    use crate::support::inspect::permanent_of;
    use crate::support::play::{cast_card, castable, castable_with_pool, pay_rest, settle};
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Misthollow Griffin"]);
    let hand = crate::support::game::move_to_hand(&mut s, "Misthollow Griffin");
    assert!(castable(&mut s, hand));
    let card = plant_in_graveyard(&mut s, 0, "Misthollow Griffin");
    assert!(!castable(&mut s, card));
    move_card(&mut s, card, ZoneType::Exile);
    assert!(!castable_with_pool(&mut s, "2U", card));
    assert!(castable_with_pool(&mut s, "2UU", card));
    let mut combat = s.clone();
    combat.advance_to_active_step(0, StepKind::BeginningOfCombat);
    assert!(!castable_with_pool(&mut combat, "2UU", card));
    cast_card(&mut s, card);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(permanent_of(&s, card).is_some());
}

/// Restoration Angel blinks a non-Angel creature you control: the returned
/// card is a new object (counters gone), and Angels aren't offered.
#[test]
fn restoration_angel_blinks_a_non_angel_into_a_new_object() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::{card_of, counters, offered_targets, permanent_of, zone_of},
        play::{cast, pay_rest, resolve_top, settle},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};

    let mut s = five_color_setup(&["Restoration Angel", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 2);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let ogre_card = card_of(&s, ogre);
    let angel = cast(&mut s, "Restoration Angel");
    pay_rest(&mut s);
    resolve_top(&mut s);
    let angel_permanent = permanent_of(&s, angel).unwrap();
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::Permanent(ogre)));
    assert!(!offered.contains(&Target::Permanent(angel_permanent)));
    assert!(!offered.contains(&Target::Permanent(giant)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    let returned = s.battlefield_permanents_named(0, "Gray Ogre")[0];
    assert_eq!(counters(&s, returned), 0, "a new object");
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
}

/// The target is mandatory but the blink is a "may": declining at resolution
/// leaves the chosen creature exactly where it was (CR 603.3d, 608.2d).
#[test]
fn restoration_angel_may_decline_the_blink_after_choosing_its_target() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::{counters, now},
        play::{cast, command, pay_rest, resolve_everything, resolve_top},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, permanent::CounterKind},
    };

    let mut s = five_color_setup(&["Restoration Angel", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 2);
    let before = s.game().state.permanents[ogre].as_ref().unwrap().object;
    cast(&mut s, "Restoration Angel");
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    s.pass_priority();
    s.pass_priority();
    command(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
    resolve_everything(&mut s);
    assert_eq!(now(&s, before), before, "declined: same object");
    assert_eq!(counters(&s, ogre), 2);
}

/// A creature taken until end of turn and blinked by Restoration Angel comes
/// back under the Angel's controller for good (ruling 583ab99d0699).
#[test]
fn restoration_angel_keeps_a_temporarily_stolen_creature() {
    use crate::support::{
        game::five_color_setup,
        inspect::permanent,
        play::{cast, pay_rest, resolve_top, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::game_object::{PlayerId, Target},
    };

    let mut s = five_color_setup(&["Act of Treason", "Restoration Angel", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "2R");
    cast(&mut s, "Act of Treason");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(permanent(&s, ogre).controller, PlayerId(0));
    s.set_player_mana_pool(0, "3W");
    cast(&mut s, "Restoration Angel");
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Main);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

/// Griselbrand: paying 7 life draws seven cards; at 7 life the payment is
/// legal and leaves its controller at 0 (CR 119.4, 704.5a).
#[test]
fn griselbrand_pays_seven_life_to_draw_seven() {
    use crate::support::{
        game::five_color_setup,
        play::{activate, settle},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Griselbrand"]);
    let g = s.force_permanent_on_battlefield(0, "Griselbrand");
    let hand = s.zone_size(0, ZoneType::Hand);
    let life = s.life(0);
    activate(&mut s, g, 0);
    settle(&mut s);
    assert_eq!(s.life(0), life - 7);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 7);
}

/// Griselbrand's draw ability is not offered at 6 life: the life payment
/// cannot be made (CR 118.4; WotC 2012-05-01).
#[test]
fn griselbrand_ability_is_not_offered_at_six_life() {
    use crate::support::{game::five_color_setup, play::offers_ability};
    use managym::state::game_object::PlayerId;

    let mut s = five_color_setup(&["Griselbrand"]);
    let g = s.force_permanent_on_battlefield(0, "Griselbrand");
    s.game_mut().scenario_set_life(PlayerId(0), 6);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!offers_ability(&mut s, g, 0));
}

/// Griselbrand at 7 life: the payment is legal, the draw resolves, and the
/// controller loses to the 0-life state-based action (CR 119.4, 704.5a).
#[test]
fn griselbrand_activated_at_seven_life_loses_to_the_zero_life_state_based_action() {
    use crate::support::{
        game::five_color_setup,
        play::{activate, settle},
    };
    use managym::state::game_object::PlayerId;

    let mut s = five_color_setup(&["Griselbrand"]);
    let g = s.force_permanent_on_battlefield(0, "Griselbrand");
    s.game_mut().scenario_set_life(PlayerId(0), 7);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, g, 0);
    settle(&mut s);
    assert_eq!(s.life(0), 0);
    assert!(s.game().is_game_over());
}

/// Zealous Conscripts steals any permanent until end of turn, untaps it and
/// gives it haste.
#[test]
fn zealous_conscripts_steals_untaps_and_hastes_any_permanent() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup, put_onto_battlefield},
        play::settle,
    };
    use managym::state::{card::Keyword, game_object::Target};

    let mut s = five_color_setup(&["Zealous Conscripts", "Gray Ogre"]);
    let ogre = put_onto_battlefield(&mut s, 1, "Gray Ogre");
    s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
    enter_battlefield(&mut s, "Zealous Conscripts");
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Gray Ogre")
        .contains(&ogre));
    assert!(!crate::support::inspect::tapped(&s, ogre));
    assert!(s.game().characteristics(ogre).keywords.has(Keyword::Haste));
}

/// Blood Artist triggers once for each creature that dies, itself and
/// opposing creatures included, in one simultaneous wipe; each trigger
/// targets a player (2012 ruling: it sees the creatures dying together).
#[test]
fn blood_artist_drains_once_for_each_simultaneous_death() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, resolve_top, settle_targeting_opponent, spend_colorless},
    };
    use managym::state::player::ManaPayment;
    let mut s = five_color_setup(&[
        "Blood Artist",
        "Gray Ogre",
        "Savannah Lions",
        "Day of Judgment",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Blood Artist");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Savannah Lions");
    cast(&mut s, "Day of Judgment");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    settle_targeting_opponent(&mut s);
    // Blood Artist, Gray Ogre and the Lions all died: three drains.
    s.assert_life(0, 23);
    s.assert_life(1, 17);
}

/// The trigger's target is any player, so its controller may drain themselves.
#[test]
fn blood_artist_offers_both_players_as_targets() {
    use crate::support::{
        game::five_color_setup,
        inspect::offered_targets,
        play::{bolt, settle},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_setup(&["Blood Artist", "Lightning Bolt"]);
    let artist = s.force_permanent_on_battlefield(0, "Blood Artist");
    bolt(&mut s, artist);
    let targets = offered_targets(&s);
    assert!(targets.contains(&Target::Player(PlayerId(0))));
    assert!(targets.contains(&Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 19);
    s.assert_life(0, 21);
}

#[test]
fn cavern_of_souls_colorless_mana_does_not_protect_a_sorcery() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, move_to_hand},
        inspect::{permanent_named, top_spell, zone_of},
        play::{cast_card, choose, choose_entry_value, pay_rest, settle},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, zone::ZoneType},
    };

    let mut s = five_color_unfunded_setup(&[
        "Cavern of Souls",
        "Return to the Ranks",
        "Llanowar Elves",
        "Counterspell",
    ]);
    let land = move_to_hand(&mut s, "Cavern of Souls");
    choose(
        &mut s,
        |a| matches!(a, Action::PlayLand { object, .. } if *object == land),
    );
    choose_entry_value(&mut s, "Elf");
    let cavern = permanent_named(&s, "Cavern of Souls");
    let ranks = move_to_hand(&mut s, "Return to the Ranks");
    let elf = crate::support::game::plant_in_graveyard(&mut s, 0, "Llanowar Elves");
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    s.set_player_mana_pool(1, "UU");
    s.set_player_mana_pool(0, "WW");
    s.allow_priority_floats();
    choose(
        &mut s,
        |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == cavern),
    );
    cast_card(&mut s, ranks);
    crate::support::play::choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::GraveyardCard(elf)));
    pay_rest(&mut s);
    let spell = top_spell(&s).object;
    s.pass_priority();
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(spell)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, ranks), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, counter), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, elf), Some(ZoneType::Graveyard));
}

#[test]
fn only_the_surviving_blood_artist_sees_the_next_death() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        play::{bolt, settle_targeting_opponent},
    };
    let mut s = five_color_setup(&["Blood Artist", "Gray Ogre", "Lightning Bolt"]);
    plant_in_graveyard(&mut s, 0, "Blood Artist");
    let artist = s.force_permanent_on_battlefield(0, "Blood Artist");
    s.force_permanent_on_battlefield(0, "Blood Artist");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    bolt(&mut s, artist);
    settle_targeting_opponent(&mut s);
    s.assert_life(1, 18);
    bolt(&mut s, ogre);
    settle_targeting_opponent(&mut s);
    s.assert_life(0, 23);
    s.assert_life(1, 17);
}

#[test]
fn blood_artist_sees_the_sacrifice_cost_and_only_sees_later_deaths_if_it_survives() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle_targeting_opponent, target_opponent},
    };
    use managym::state::game_object::Target;
    for (sacrifice, respond, drains) in [
        ("Gray Ogre", false, 2),
        ("Blood Artist", false, 1),
        ("Blood Artist", true, 1),
    ] {
        let mut s = five_color_setup(&[
            "Blood Artist",
            "Gray Ogre",
            "Hill Giant",
            "Bear Cub",
            "Bone Shards",
            "Lightning Bolt",
        ]);
        s.force_permanent_on_battlefield(0, "Blood Artist");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let bear = s.force_permanent_on_battlefield(1, "Bear Cub");
        cast(&mut s, "Bone Shards");
        assert!(s.choose_target(Target::Permanent(giant)));
        let choice = s
            .game()
            .semantic_decision_frame()
            .unwrap()
            .offers
            .iter()
            .position(|o| o.label == format!("Sacrifice {sacrifice}"))
            .unwrap();
        s.step_action(choice);
        assert!(s.battlefield_permanents_named(0, sacrifice).is_empty());
        target_opponent(&mut s);
        if respond {
            cast(&mut s, "Lightning Bolt");
            assert!(s.choose_target(Target::Permanent(bear)));
        }
        settle_targeting_opponent(&mut s);
        assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
        assert_eq!(
            s.battlefield_permanents_named(1, "Bear Cub").is_empty(),
            respond
        );
        s.assert_life(0, 20 + drains);
        s.assert_life(1, 20 - drains);
    }
}

/// A creature blinked in response is a new object: the spell that targeted
/// it fizzles (CR 400.7, 608.2b), while a non-targeting sweep still hits it.
#[test]
fn cloudshift_in_response_fizzles_a_targeting_spell_but_not_a_sweep() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, pay_rest, resolve_top, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Cloudshift", "Lightning Bolt", "Wrath of God", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(ogre)));
    cast(&mut s, "Cloudshift");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Gray Ogre").len(),
        1,
        "Bolt fizzled against the new object"
    );
    s.set_player_mana_pool(0, "2WW");
    cast(&mut s, "Wrath of God");
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
}

/// Cloudshift blinks a creature you control into a new object (counters
/// gone); a creature you only borrowed stays under your control afterwards
/// (ruling: it returns under your control).
#[test]
fn cloudshift_blinks_into_a_new_object_and_keeps_a_stolen_creature() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::{counters, permanent},
        play::{cast, pay_rest, resolve_top, settle},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        permanent::CounterKind,
    };
    let mut s = five_color_setup(&["Cloudshift", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    set_counters(&mut s, mine, CounterKind::PlusOnePlusOne, 2);
    cast(&mut s, "Cloudshift");
    assert!(s.choose_target(Target::Permanent(mine)));
    pay_rest(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    let [back] = s.battlefield_permanents_named(0, "Gray Ogre")[..] else {
        panic!("one Ogre returns");
    };
    assert_eq!(counters(&s, back), 0);

    let mut s = five_color_setup(&["Act of Treason", "Cloudshift", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(0, "2R");
    cast(&mut s, "Act of Treason");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(permanent(&s, ogre).controller, PlayerId(0));
    s.set_player_mana_pool(0, "W");
    cast(&mut s, "Cloudshift");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    // Control outlasts the turn Act of Treason's own effect would have ended.
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}
