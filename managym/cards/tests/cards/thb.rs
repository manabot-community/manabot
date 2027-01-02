//! Tests for cards filed in `src/thb.rs`, in card order.

#[test]
fn nessian_hornbeetle_excludes_itself_and_rechecks_other_power() {
    use crate::support::game::five_color_setup;
    use crate::support::game::move_card;
    use crate::support::inspect::card_of;
    use crate::support::play::settle;
    use crate::support::{game::set_counters, inspect::counters};
    use managym::flow::turn::StepKind;
    use managym::state::permanent::CounterKind;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Nessian Hornbeetle", "Gray Ogre", "Craw Wurm"]);
    let beetle = s.force_permanent_on_battlefield(0, "Nessian Hornbeetle");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    set_counters(&mut s, beetle, CounterKind::PlusOnePlusOne, 2);
    let root = s.game().clone();
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    assert!(s.game().state.stack_objects.is_empty());
    *s.game_mut() = root;
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 2);
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    let pending = s.game().clone();
    for (keep_ogre, add_wurm) in [(true, false), (false, false), (false, true), (true, true)] {
        *s.game_mut() = pending.clone();
        if !keep_ogre {
            let obj = card_of(&s, ogre);
            move_card(&mut s, obj, ZoneType::Hand);
        }
        if add_wurm {
            s.force_permanent_on_battlefield(0, "Craw Wurm");
        }
        settle(&mut s);
        assert_eq!(counters(&s, beetle), 2 + i32::from(keep_ogre || add_wurm));
    }
}

#[test]
fn foundations_permanent_soul_guide_lantern() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::inspect::{card_of, permanent_named, zone_of};
    use crate::support::play::{activate, cast, pass_until, settle, spend_colorless};
    use managym::agent::action::ActionSpaceKind;
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Soul-Guide Lantern", "Giant Growth"]);
    let card = plant_in_graveyard(&mut s, 0, "Giant Growth");
    cast(&mut s, "Soul-Guide Lantern");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::GraveyardCard(card)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    let lantern = permanent_named(&s, "Soul-Guide Lantern");
    let source = card_of(&s, lantern);
    let own = plant_in_graveyard(&mut s, 0, "Forest");
    let other = plant_in_graveyard(&mut s, 1, "Island");
    let mut fork = s.clone();
    activate(&mut s, lantern, 0);
    assert_eq!(zone_of(&s, source), Some(ZoneType::Graveyard));
    settle(&mut s);
    assert_eq!(zone_of(&s, other), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, own), Some(ZoneType::Graveyard));
    let hand = fork.zone_size(0, ZoneType::Hand);
    fork.set_player_mana_pool(0, "1");
    activate(&mut fork, lantern, 1);
    assert_eq!(zone_of(&fork, source), Some(ZoneType::Graveyard));
    settle(&mut fork);
    assert_eq!(fork.zone_size(0, ZoneType::Hand), hand + 1);
    assert_eq!(zone_of(&fork, other), Some(ZoneType::Graveyard));
}

/// "Creatures you control gain double strike until end of turn": the
/// controller's creatures, the Dragon included, for this turn only.
#[test]
fn foundations_5f_terror_of_mount_velus() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{keywords, permanent_of};
    use crate::support::play::enter_and_settle;
    use managym::flow::turn::StepKind;
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Terror of Mount Velus", "Gray Ogre"]);
    let ours = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = enter_and_settle(&mut s, "Terror of Mount Velus");
    let terror = permanent_of(&s, card).unwrap();
    assert!(keywords(&s, ours).has(Keyword::DoubleStrike));
    assert!(!keywords(&s, theirs).has(Keyword::DoubleStrike));
    let late = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert_ne!(late, ours);
    assert!(!keywords(&s, late).has(Keyword::DoubleStrike));
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!keywords(&s, ours).has(Keyword::DoubleStrike));
    assert!(keywords(&s, terror).has(Keyword::DoubleStrike));
    assert!(keywords(&s, terror).has(Keyword::Flying));
}

#[test]
fn terror_of_mount_velus_grants_no_extra_damage_steps_to_a_double_striker() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::permanent_of,
        play::{attack_with, enter_and_settle},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Terror of Mount Velus"]);
    let card = enter_and_settle(&mut s, "Terror of Mount Velus");
    let terror = permanent_of(&s, card).unwrap();
    clear_summoning_sickness(&mut s, terror);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, terror);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    s.assert_life(1, 10);
}

/// Nyxbloom Ancient triples a land's mana and a mana creature's mana alike.
#[test]
fn nyxbloom_ancient_triples_land_and_creature_mana() {
    use crate::support::game::{clear_summoning_sickness, five_color_unfunded_setup};
    use crate::support::play::choose;
    use managym::agent::action::Action;
    use managym::state::mana::Mana;
    let mut s = five_color_unfunded_setup(&["Nyxbloom Ancient", "Llanowar Elves", "Forest"]);
    for permanent in s.game_mut().state.permanents.iter_mut().flatten() {
        permanent.tapped = true;
    }
    s.force_permanent_on_battlefield(0, "Nyxbloom Ancient");
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    clear_summoning_sickness(&mut s, elves);
    s.allow_priority_floats();
    choose(
        &mut s,
        |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == forest),
    );
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("GGG"));
    choose(
        &mut s,
        |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == elves),
    );
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("GGGGGG"));
}

/// An opponent's Nyxbloom Ancient does not triple your mana.
#[test]
fn nyxbloom_ancient_only_triples_its_controllers_mana() {
    use crate::support::game::five_color_unfunded_setup;
    use crate::support::play::choose;
    use managym::agent::action::Action;
    use managym::state::mana::Mana;
    let mut s = five_color_unfunded_setup(&["Nyxbloom Ancient", "Forest"]);
    for permanent in s.game_mut().state.permanents.iter_mut().flatten() {
        permanent.tapped = true;
    }
    s.force_permanent_on_battlefield(1, "Nyxbloom Ancient");
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    s.allow_priority_floats();
    choose(
        &mut s,
        |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == forest),
    );
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("G"));
}

/// A Forest can pay {2}{R} with Chromatic Lantern's grant while its
/// controller has Nyxbloom. Removing that Nyxbloom in a fork leaves only
/// the opponent's replacement, so the same Forest produces one mana.
#[test]
fn nyxbloom_payment_offer_follows_the_replacement_in_each_game() {
    use crate::support::game::{five_color_unfunded_setup, move_card, move_to_hand};
    use crate::support::inspect::{can_cast, card_of};
    use managym::state::{game_object::PlayerId, mana::Mana, zone::ZoneType};

    let mut s = five_color_unfunded_setup(&["Nyxbloom Ancient", "Chromatic Lantern", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Chromatic Lantern");
    for permanent in s.game_mut().state.permanents.iter_mut().flatten() {
        permanent.tapped = true;
    }
    s.force_permanent_on_battlefield(0, "Forest");
    s.force_permanent_on_battlefield(1, "Nyxbloom Ancient");
    let nyxbloom = s.force_permanent_on_battlefield(0, "Nyxbloom Ancient");
    let source = card_of(&s, nyxbloom);
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    assert!(can_cast(&s, ogre));

    let mut fork = s.clone();
    move_card(&mut fork, source, ZoneType::Graveyard);
    fork.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&fork, ogre));
    assert_eq!(fork.game().producible_mana(PlayerId(0)), Mana::parse("G"));
    assert_eq!(s.game().producible_mana(PlayerId(0)), Mana::parse("GGG"));
}

/// CR 614.1: two Nyxbloom Ancients multiply, so one Forest taps for nine.
#[test]
fn two_nyxbloom_ancients_multiply_a_tap_ninefold() {
    use crate::support::game::five_color_unfunded_setup;
    use crate::support::play::choose;
    use managym::agent::action::Action;
    use managym::state::mana::Mana;
    let mut s = five_color_unfunded_setup(&["Nyxbloom Ancient", "Forest"]);
    for permanent in s.game_mut().state.permanents.iter_mut().flatten() {
        permanent.tapped = true;
    }
    s.force_permanent_on_battlefield(0, "Nyxbloom Ancient");
    s.force_permanent_on_battlefield(0, "Nyxbloom Ancient");
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    s.allow_priority_floats();
    choose(
        &mut s,
        |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == forest),
    );
    assert_eq!(
        s.game().state.players[0].mana_pool,
        Mana::parse("GGGGGGGGG")
    );
}

/// Kinnan's bonus is added after the tap's mana is tripled and is not
/// itself tripled (CR 106.12a): three from the elf plus one.
#[test]
fn nyxbloom_ancient_triples_before_kinnan_adds_its_bonus() {
    use crate::support::game::{clear_summoning_sickness, five_color_unfunded_setup};
    use crate::support::play::choose;
    use managym::agent::action::Action;
    let mut s = five_color_unfunded_setup(&[
        "Nyxbloom Ancient",
        "Kinnan, Bonder Prodigy",
        "Llanowar Elves",
    ]);
    for permanent in s.game_mut().state.permanents.iter_mut().flatten() {
        permanent.tapped = true;
    }
    s.force_permanent_on_battlefield(0, "Nyxbloom Ancient");
    s.force_permanent_on_battlefield(0, "Kinnan, Bonder Prodigy");
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    clear_summoning_sickness(&mut s, elves);
    s.allow_priority_floats();
    choose(
        &mut s,
        |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == elves),
    );
    assert_eq!(s.game().state.players[0].mana_pool.total(), 4);
}

/// CR 614.1: an automatic payment that taps a choice-mana source scales its
/// output once. One Nyxbloom Ancient turns Chromatic Lantern's mana into three,
/// so paying {G} leaves two, never eight.
#[test]
fn nyxbloom_ancient_scales_an_automatic_payment_once() {
    use crate::support::game::five_color_unfunded_setup;
    use crate::support::play::{cast, pay_rest};
    let mut s =
        five_color_unfunded_setup(&["Nyxbloom Ancient", "Chromatic Lantern", "Llanowar Elves"]);
    for permanent in s.game_mut().state.permanents.iter_mut().flatten() {
        permanent.tapped = true;
    }
    s.force_permanent_on_battlefield(0, "Nyxbloom Ancient");
    let birds = s.force_permanent_on_battlefield(0, "Chromatic Lantern");
    s.game_mut().state.permanents[birds]
        .as_mut()
        .unwrap()
        .tapped = false;
    s.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut s, "Llanowar Elves");
    pay_rest(&mut s);
    assert!(s.game().state.permanents[birds].as_ref().unwrap().tapped);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
}

/// CR 106.6 + 614.1: tripled mana keeps the tapped source's origin and its
/// spending restriction on every unit. A Powerstone under Nyxbloom Ancient
/// makes three restricted {C}, all credited to the Powerstone.
#[test]
fn nyxbloom_ancient_triples_restricted_mana_keeping_origin() {
    use crate::support::game::five_color_unfunded_setup;
    use managym::state::mana::Color;
    let mut s = five_color_unfunded_setup(&["Nyxbloom Ancient"]);
    for permanent in s.game_mut().state.permanents.iter_mut().flatten() {
        permanent.tapped = true;
    }
    let nyx = s.force_permanent_on_battlefield(0, "Nyxbloom Ancient");
    let stone = s
        .game_mut()
        .create_token("token.powerstone", managym::state::game_object::PlayerId(0))
        .unwrap();
    s.game_mut().state.permanents[stone]
        .as_mut()
        .unwrap()
        .tapped = false;
    s.game_mut().scenario_refresh_priority().unwrap();
    s.allow_priority_floats();
    crate::support::play::activate(&mut s, stone, 0);
    // A mana ability surfaces its single printed mode as a Modal choice.
    s.step_action(0);
    let pool = &s.game().state.players[0].mana_pool;
    assert_eq!(pool.total(), 3);
    assert_eq!(pool.unrestricted_colors()[Color::Colorless as usize], 0);
    let class = pool.classes()[0].0.clone();
    let origins: Vec<_> = pool.origins(Some(&class), Color::Colorless).collect();
    assert_eq!(origins.len(), 3);
    let stone_object = s.game().state.permanents[stone].as_ref().unwrap().object;
    let nyx_object = s.game().state.permanents[nyx].as_ref().unwrap().object;
    for origin in origins {
        let origin = origin.expect("every unit has an origin");
        assert_eq!(origin.object, stone_object);
        assert_ne!(origin.object, nyx_object);
    }
}

/// CR 106.12a: Nyxbloom Ancient affects only a permanent tapped for mana via
/// {T}. Ramos's counter-removal mana ability makes its printed ten mana.
#[test]
fn nyxbloom_ancient_does_not_multiply_a_non_tap_mana_ability() {
    use crate::support::game::five_color_unfunded_setup;
    use managym::state::permanent::CounterKind;
    let mut s = five_color_unfunded_setup(&["Nyxbloom Ancient", "Ramos, Dragon Engine"]);
    s.force_permanent_on_battlefield(0, "Nyxbloom Ancient");
    let ramos = s.force_permanent_on_battlefield(0, "Ramos, Dragon Engine");
    crate::support::game::set_counters(&mut s, ramos, CounterKind::PlusOnePlusOne, 5);
    s.allow_priority_floats();
    crate::support::play::activate(&mut s, ramos, 0);
    s.step_action(0);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 10);
}

/// CR 106.12a + 614.1: tapping an any-color source by hand under one
/// Nyxbloom Ancient asks for the color once and floats three of it.
#[test]
fn nyxbloom_ancient_manual_any_color_tap_floats_three_of_the_chosen_color() {
    use crate::support::game::five_color_unfunded_setup;
    use crate::support::play::choose;
    use managym::agent::action::Action;
    let mut s = five_color_unfunded_setup(&["Nyxbloom Ancient", "Chromatic Lantern"]);
    for permanent in s.game_mut().state.permanents.iter_mut().flatten() {
        permanent.tapped = true;
    }
    s.force_permanent_on_battlefield(0, "Nyxbloom Ancient");
    let lantern = s.force_permanent_on_battlefield(0, "Chromatic Lantern");
    s.game_mut().state.permanents[lantern]
        .as_mut()
        .unwrap()
        .tapped = false;
    s.game_mut().scenario_refresh_priority().unwrap();
    s.allow_priority_floats();
    crate::support::play::activate(&mut s, lantern, 0);
    // WUBRG order: mode 4 is green.
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 4, .. }));
    assert_eq!(
        s.game().state.players[0].mana_pool,
        managym::state::mana::Mana::parse("GGG")
    );
}

/// Shadowspear grants +1/+1, trample and lifelink to the equipped creature.
#[test]
fn shadowspear_equips_plus_one_trample_and_lifelink() {
    use crate::support::{
        game::five_color_setup,
        inspect::keywords,
        play::{activate, settle},
    };
    use managym::state::{card::Keyword, target::Target};
    let mut s = five_color_setup(&["Shadowspear", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let spear = s.force_permanent_on_battlefield(0, "Shadowspear");
    assert!(!keywords(&s, ogre).has(Keyword::Lifelink));
    s.set_player_mana_pool(0, "2");
    activate(&mut s, spear, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).power, 3);
    assert_eq!(s.game().characteristics(ogre).toughness, 3);
    assert!(keywords(&s, ogre).has(Keyword::Trample));
    assert!(keywords(&s, ogre).has(Keyword::Lifelink));
}

/// The {1} ability works unattached, strips indestructible from the
/// permanents opponents control at resolution so already-marked lethal damage
/// kills them, and leaves later entrants indestructible.
#[test]
fn shadowspear_removes_indestructible_from_opponent_permanents_at_resolution() {
    use crate::support::{
        game::five_color_setup,
        inspect::{keywords, permanent_of},
        play::{activate, bolt, settle},
    };
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Shadowspear", "Predator Ooze", "Lightning Bolt"]);
    let spear = s.force_permanent_on_battlefield(0, "Shadowspear");
    let ooze = s.force_permanent_on_battlefield(1, "Predator Ooze");
    let ooze_card = crate::support::inspect::card_of(&s, ooze);
    bolt(&mut s, ooze);
    settle(&mut s);
    assert!(
        permanent_of(&s, ooze_card).is_some(),
        "indestructible survives lethal damage"
    );
    s.set_player_mana_pool(0, "1");
    activate(&mut s, spear, 0);
    settle(&mut s);
    assert!(
        permanent_of(&s, ooze_card).is_none(),
        "losing indestructible with lethal damage marked destroys it"
    );
    let late = s.force_permanent_on_battlefield(1, "Predator Ooze");
    assert!(
        keywords(&s, late).has(Keyword::Indestructible),
        "later entrants are unaffected"
    );
}

/// CR 702.138a: Underworld Breach gives each nonland graveyard card escape,
/// its mana cost plus exiling three other graveyard cards; a card with no
/// mana cost can't pay it, and Breach is sacrificed at the end step.
#[test]
fn underworld_breach_grants_escape_for_mana_plus_three_other_cards() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::inspect::{can_cast, card_of, now, top_spell, zone_of};
    use crate::support::play::{cast_card, pay_rest, select_card, settle};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&[
        "Underworld Breach",
        "Lightning Bolt",
        "Gray Ogre",
        "Craw Wurm",
        "Hill Giant",
        "Forest",
    ]);
    s.force_permanent_on_battlefield(0, "Mountain");
    let breach = s.force_permanent_on_battlefield(0, "Underworld Breach");
    let breach_card = card_of(&s, breach);
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let wurm = plant_in_graveyard(&mut s, 0, "Craw Wurm");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, bolt), "only two other cards to exile");

    let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
    let land = plant_in_graveyard(&mut s, 0, "Forest");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, bolt));
    assert!(!can_cast(&s, land), "escape is granted to nonland cards");

    cast_card(&mut s, bolt);
    crate::support::play::target_opponent(&mut s);
    assert_eq!(top_spell(&s).cast_from, Some(ZoneType::Graveyard));

    // CR 601.2g–i. Losing Breach during payment cannot change the chosen keyword.
    let mut departed = s.clone();
    crate::support::game::move_card(&mut departed, breach_card, ZoneType::Graveyard);
    for viewer in [0, 1] {
        let view = managym::agent::observation::Observation::for_player(
            departed.game(),
            managym::state::game_object::PlayerId(viewer),
        );
        assert_eq!(view.stack_objects[0].cast_with.as_deref(), Some("Escape"));
    }
    pay_rest(&mut departed);
    assert!(top_spell(&departed)
        .spent
        .was_cast_with(managym::state::permission::PlayKeyword::Escape));

    for card in [ogre, wurm, giant] {
        select_card(&mut s, card);
    }
    pay_rest(&mut s);
    for card in [ogre, wurm, giant] {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }
    assert_eq!(zone_of(&s, land), Some(ZoneType::Graveyard));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, bolt)), Some(ZoneType::Graveyard));
    s.advance_to_step(managym::flow::turn::StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, breach_card), Some(ZoneType::Graveyard));
}

/// Escape's permission leaves timing alone: a graveyard creature is not
/// castable in combat even with Breach, while an instant is. The escaped
/// instant keeps its printed mana value and a permanent that escapes stays on
/// the battlefield and returns to the graveyard when it dies.
#[test]
fn underworld_breach_escape_keeps_timing_mana_value_and_zone_rules() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::inspect::{can_cast, now, zone_of};
    use crate::support::play::{bolt, cast_card, pay_rest, select_card, settle};
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&[
        "Underworld Breach",
        "Lightning Bolt",
        "Gray Ogre",
        "Craw Wurm",
        "Hill Giant",
        "Forest",
    ]);
    s.force_permanent_on_battlefield(0, "Mountain");
    s.force_permanent_on_battlefield(0, "Mountain");
    s.force_permanent_on_battlefield(0, "Mountain");
    s.force_permanent_on_battlefield(0, "Underworld Breach");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let bolt_card = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    let wurm = plant_in_graveyard(&mut s, 0, "Craw Wurm");
    let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
    let forest = plant_in_graveyard(&mut s, 0, "Forest");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.advance_to_step(StepKind::BeginningOfCombat);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, ogre), "escape does not grant flash");
    assert!(can_cast(&s, bolt_card), "instants stay castable");

    s.advance_to_step(StepKind::PostcombatMain);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, ogre);
    for card in [bolt_card, wurm, giant] {
        select_card(&mut s, card);
    }
    pay_rest(&mut s);
    assert_eq!(
        s.game().state[crate::support::inspect::top_spell(&s).object].mana_value_with_x(0),
        3,
        "spent cost does not change mana value"
    );
    settle(&mut s);
    let escaped = crate::support::inspect::permanent_of(&s, now(&s, ogre)).expect("ogre entered");
    bolt(&mut s, escaped);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Graveyard));
}

/// With Breach and a flashback card in the graveyard, the card offers both
/// permissions as separate casts; choosing one leaves the other unused.
#[test]
fn underworld_breach_and_flashback_offer_separate_casts() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::inspect::now;
    use managym::agent::action::Action;

    let mut s = five_color_setup(&["Underworld Breach", "Bulk Up", "Gray Ogre", "Forest"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    for _ in 0..6 {
        s.force_permanent_on_battlefield(0, "Mountain");
    }
    s.force_permanent_on_battlefield(0, "Underworld Breach");
    let bulk = plant_in_graveyard(&mut s, 0, "Bulk Up");
    for _ in 0..3 {
        plant_in_graveyard(&mut s, 0, "Forest");
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    let _ = now(&s, bulk);
    let routes: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::CastSpell { route, .. } => Some(route.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        routes.len(),
        2,
        "escape and flashback are separate casts: {routes:?}"
    );
    assert_ne!(routes[0], routes[1]);
}

#[test]
fn escape_and_an_equal_price_permission_record_different_casts() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{card_of, top_spell, zone_of},
        play::{choose, pay_rest},
    };
    use managym::{
        agent::action::Action,
        flow::cast_permission::PlayRoute,
        state::{card::StaticAbility, permission::PlayKeyword, zone::ZoneType},
    };
    use std::sync::Arc;

    let mut s = five_color_setup(&["Underworld Breach", "Gray Ogre", "Forest"]);
    let breach = s.force_permanent_on_battlefield(0, "Underworld Breach");
    let source = card_of(&s, breach);
    let statics = &mut s.game_mut().state[source].statics;
    let escape = statics
        .iter()
        .find_map(StaticAbility::play_permission)
        .unwrap();
    let mut unmarked = escape.clone();
    unmarked.keyword = None;
    statics.insert(0, StaticAbility::PlayPermission(Arc::new(unmarked)));
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let fuel = [(); 3].map(|_| plant_in_graveyard(&mut s, 0, "Forest"));
    s.set_player_mana_pool(0, "2R");
    s.game_mut().scenario_refresh_priority().unwrap();

    let slots: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::CastSpell {
                object,
                route: Some(PlayRoute::Static { slot, .. }),
                ..
            } if *object == ogre => Some(*slot),
            _ => None,
        })
        .collect();
    assert_eq!(slots, [0, 1]);
    for (slot, escaped) in [(0, false), (1, true)] {
        let mut branch = s.clone();
        choose(&mut branch, |action| {
            matches!(action, Action::CastSpell {
                object,
                route: Some(PlayRoute::Static { slot: offered, .. }),
                ..
            } if *object == ogre && *offered == slot)
        });
        pay_rest(&mut branch);
        assert_eq!(
            top_spell(&branch).spent.was_cast_with(PlayKeyword::Escape),
            escaped
        );
        for card in fuel {
            assert_eq!(zone_of(&branch, card), Some(ZoneType::Exile));
        }
    }
}

/// An adventurer card in the graveyard may escape as the creature or as its
/// Adventure half; each half pays its own mana cost plus the three exiles.
#[test]
fn underworld_breach_offers_each_half_of_an_adventure_card() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use managym::agent::action::Action;

    let mut s = five_color_setup(&["Underworld Breach", "Giant Killer", "Forest", "Craw Wurm"]);
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Plains");
    }
    s.force_permanent_on_battlefield(0, "Underworld Breach");
    s.force_permanent_on_battlefield(0, "Craw Wurm");
    plant_in_graveyard(&mut s, 0, "Giant Killer");
    for _ in 0..3 {
        plant_in_graveyard(&mut s, 0, "Forest");
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    let profiles: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::CastSpell { profile, .. } => Some(*profile),
            _ => None,
        })
        .collect();
    assert_eq!(profiles.len(), 2, "creature and Chop Down: {profiles:?}");
    assert_ne!(profiles[0], profiles[1]);
}

/// CR 601.2h: costs are paid in any order, so the card an escaped Thrill of
/// Possibility discards can be one of the three cards escape exiles.
#[test]
fn underworld_breach_escape_exiles_the_card_its_discard_cost_adds() {
    use crate::support::game::{
        five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard,
    };
    use crate::support::inspect::{can_cast, now, offered_cards, zone_of};
    use crate::support::play::{cast_card, pay_rest, select_card, settle};
    use managym::state::zone::ZoneType;

    let mut s = five_color_unfunded_setup(&[
        "Underworld Breach",
        "Thrill of Possibility",
        "Gray Ogre",
        "Craw Wurm",
        "Hill Giant",
    ]);
    s.force_permanent_on_battlefield(0, "Mountain");
    s.force_permanent_on_battlefield(0, "Mountain");
    s.force_permanent_on_battlefield(0, "Underworld Breach");
    let thrill = plant_in_graveyard(&mut s, 0, "Thrill of Possibility");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let wurm = plant_in_graveyard(&mut s, 0, "Craw Wurm");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, thrill), "nothing to discard");
    let giant = force_new_card_in_hand(&mut s, 0, "Hill Giant");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, thrill), "the discard is the third exiled card");

    cast_card(&mut s, thrill);
    select_card(&mut s, giant);
    for card in [ogre, wurm] {
        select_card(&mut s, card);
    }
    let offered = offered_cards(&s);
    assert_eq!(offered.len(), 1, "{offered:?}");
    select_card(&mut s, giant);
    pay_rest(&mut s);
    for card in [ogre, wurm, giant] {
        assert_eq!(
            zone_of(&s, now(&s, card)),
            Some(ZoneType::Exile),
            "{card:?}"
        );
    }
    settle(&mut s);
}

#[test]
fn arasta_triggers_for_an_opponents_cast_even_if_countered() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{keywords, top_spell},
        play::{cast, cast_card, pay_rest, resolve_top, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, game_object::Target},
    };

    let mut s = five_color_setup(&[
        "Arasta of the Endless Web",
        "Opt",
        "Counterspell",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Arasta of the Endless Web");
    let reply = force_new_card_in_hand(&mut s, 0, "Counterspell");
    let opt = force_new_card_in_hand(&mut s, 1, "Opt");
    let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    cast(&mut s, "Opt");
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Spider Token").is_empty());
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "2RU");
    cast_card(&mut s, ogre);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Spider Token").is_empty());
    s.set_player_mana_pool(1, "U");
    cast_card(&mut s, opt);
    pay_rest(&mut s);
    let spell = top_spell(&s).object;
    let triggered = s.snapshot();
    resolve_top(&mut s);
    assert_eq!(top_spell(&s).object, spell, "Opt has not resolved yet");
    assert_eq!(s.battlefield_permanents_named(0, "Spider Token").len(), 1);

    s.restore(&triggered);
    s.pass_priority();
    s.set_player_mana_pool(0, "UU");
    cast_card(&mut s, reply);
    assert!(s.choose_target(Target::StackSpell(spell)));
    pay_rest(&mut s);
    resolve_top(&mut s);
    let hands = [
        s.zone_size(0, managym::state::zone::ZoneType::Hand),
        s.zone_size(1, managym::state::zone::ZoneType::Hand),
    ];
    settle(&mut s);
    let spiders = s.battlefield_permanents_named(0, "Spider Token");
    assert_eq!(spiders.len(), 1);
    assert!(keywords(&s, spiders[0]).has(Keyword::Reach));
    assert_eq!(s.game().characteristics(spiders[0]).pt(), (1, 2));
    assert_eq!(
        s.zone_size(0, managym::state::zone::ZoneType::Hand),
        hands[0]
    );
    assert_eq!(
        s.zone_size(1, managym::state::zone::ZoneType::Hand),
        hands[1]
    );
}

#[test]
fn crucible_kroxa_sacrifices_after_normal_cast_but_still_triggers_discard() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast, pay_rest, settle};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Kroxa, Titan of Death's Hunger", "Hill Giant"]);
    let giant = crate::support::game::move_from_library(&mut s, 1, "Hill Giant", ZoneType::Hand);
    let card = cast(&mut s, "Kroxa, Titan of Death's Hunger");
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Graveyard));
    s.assert_life(1, 20);
}

#[test]
fn crucible_kroxa_escapes_using_five_other_cards() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard};
    use crate::support::inspect::{permanent_of, top_spell, zone_of};
    use crate::support::play::{cast_card, castable, pay_rest, select_card, settle};
    use managym::state::{
        ability::{CopyTargets, Effect, ObjectSelector, TargetSpec},
        game_object::Target,
        zone::ZoneType,
    };

    let mut s = five_color_setup(&[
        "Kroxa, Titan of Death's Hunger",
        "Hill Giant",
        "Lightning Bolt",
    ]);
    let kroxa = plant_in_graveyard(&mut s, 0, "Kroxa, Titan of Death's Hunger");
    let mut fodder: Vec<_> = (0..4)
        .map(|_| plant_in_graveyard(&mut s, 0, "Hill Giant"))
        .collect();
    assert!(!castable(&mut s, kroxa));
    fodder.push(plant_in_graveyard(&mut s, 0, "Forest"));
    assert!(castable(&mut s, kroxa));
    cast_card(&mut s, kroxa);
    for &card in &fodder {
        select_card(&mut s, card);
    }
    pay_rest(&mut s);
    for card in fodder {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }
    let mut copied = s.clone();
    let original = top_spell(&copied).object;
    let copier = force_new_card_in_hand(&mut copied, 0, "Lightning Bolt");
    copied.game_mut().state[copier].spell_effects = vec![Effect::CopySpell {
        what: ObjectSelector::target(TargetSpec::spell()),
        targets: CopyTargets::MayChooseNew,
        exceptions: Vec::new(),
    }]
    .into();
    cast_card(&mut copied, copier);
    assert!(copied.choose_target(Target::StackSpell(original)));
    pay_rest(&mut copied);
    settle(&mut copied);
    assert!(permanent_of(&copied, kroxa).is_some());
    assert_eq!(
        copied
            .battlefield_permanents_named(0, "Kroxa, Titan of Death's Hunger")
            .len(),
        1
    );
    copied.assert_life(1, 14);

    settle(&mut s);
    assert!(permanent_of(&s, kroxa).is_some());
    s.assert_life(1, 17);
}

#[test]
fn crucible_kroxa_loses_life_for_land_or_no_discard() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand};
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast, pay_rest, settle};
    use managym::state::zone::ZoneType;

    let mut empty = five_color_setup(&["Kroxa, Titan of Death's Hunger"]);
    let mut land = empty.clone();
    let forest = force_new_card_in_hand(&mut land, 1, "Forest");
    for s in [&mut empty, &mut land] {
        cast(s, "Kroxa, Titan of Death's Hunger");
        pay_rest(s);
        settle(s);
        s.assert_life(1, 17);
    }
    assert_eq!(zone_of(&land, forest), Some(ZoneType::Graveyard));
}

/// Uro is sacrificed on entering unless it escaped; either way its enter
/// trigger gains 3 life, draws, and may put a land from hand onto the battlefield.
#[test]
fn uro_gains_draws_and_sacrifices_itself_unless_escaped() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::zone_of,
        play::{cast, pay_rest, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Uro, Titan of Nature's Wrath"]);
    let land = force_new_card_in_hand(&mut s, 0, "Forest");
    let hand_before = crate::support::inspect::hand(&s, 0).len();
    let card = cast(&mut s, "Uro, Titan of Nature's Wrath");
    pay_rest(&mut s);
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::LookAndSelect,
    );
    crate::support::play::select_card(&mut s, land);
    settle(&mut s);
    s.assert_life(0, 23);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, land), Some(ZoneType::Battlefield));
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), hand_before);
}

#[test]
fn two_dryads_of_the_ilysian_grove_stack_extra_land_plays() {
    use crate::support::{game::five_color_setup, play::play_land};
    let mut s = five_color_setup(&["Dryad of the Ilysian Grove", "Forest", "Swamp", "Island"]);
    s.force_permanent_on_battlefield(0, "Dryad of the Ilysian Grove");
    s.force_permanent_on_battlefield(0, "Dryad of the Ilysian Grove");
    play_land(&mut s, "Forest");
    play_land(&mut s, "Swamp");
    play_land(&mut s, "Island");
}

#[test]
fn dryad_of_the_ilysian_grove_makes_your_lands_every_basic_type_and_allows_two_land_plays() {
    use crate::support::{game::five_color_setup, play::play_land};
    let mut s = five_color_setup(&["Dryad of the Ilysian Grove", "Forest", "Swamp"]);
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    let theirs = s.force_permanent_on_battlefield(1, "Island");
    s.force_permanent_on_battlefield(0, "Dryad of the Ilysian Grove");
    let c = s.game().characteristics(forest);
    for t in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
        assert!(c.has_subtype(t), "{t}");
    }
    assert!(
        !s.game().characteristics(theirs).has_subtype("Swamp"),
        "opponent's lands unaffected"
    );
    play_land(&mut s, "Forest");
    play_land(&mut s, "Swamp");
}

/// Uro's land is put onto the battlefield, not played (CR 305.1): it works
/// off-turn-order limits and does not use the turn's land play.
#[test]
fn uro_puts_a_land_onto_the_battlefield_without_using_the_land_play() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::zone_of,
        play::{cast, pass_until, pay_rest, select_card, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Uro, Titan of Nature's Wrath"]);
    let land = force_new_card_in_hand(&mut s, 0, "Forest");
    s.game_mut().state.turn.lands_played = 1;
    cast(&mut s, "Uro, Titan of Nature's Wrath");
    pay_rest(&mut s);
    pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::LookAndSelect,
    );
    select_card(&mut s, land);
    settle(&mut s);
    assert_eq!(zone_of(&s, land), Some(ZoneType::Battlefield));
    assert_eq!(s.game().state.turn.lands_played, 1);
}

#[test]
fn thassas_oracle_wins_when_devotion_reaches_the_library_size_and_not_otherwise() {
    use crate::support::{
        game::{five_color_setup, move_to_hand, shorten_library},
        play::{cast_card, settle},
    };
    for (keep, wins) in [(2usize, true), (3, false)] {
        let mut s = five_color_setup(&["Thassa's Oracle"]);
        let oracle = move_to_hand(&mut s, "Thassa's Oracle");
        shorten_library(&mut s, 0, keep);
        cast_card(&mut s, oracle);
        crate::support::play::resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(s.game().is_game_over(), wins, "library {keep}");
    }
}

/// CR 608.2d: declining to put a looked-at card on top still puts the rest on
/// the bottom, so none of the X looked-at cards stays on top.
#[test]
fn thassas_oracle_declining_sends_every_looked_at_card_to_the_bottom() {
    use crate::support::{
        game::{five_color_setup, move_to_hand, shorten_library},
        inspect::{library, now},
        play::{cast_card, choose, pass_until, resolve_top, settle},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    let mut s = five_color_setup(&["Thassa's Oracle"]);
    let oracle = move_to_hand(&mut s, "Thassa's Oracle");
    shorten_library(&mut s, 0, 6);
    let before = library(&s, 0);
    let (looked, kept) = (before[4..].to_vec(), before[3]);
    cast_card(&mut s, oracle);
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert!(!s.game().is_game_over());
    let after = library(&s, 0);
    assert_eq!(after.len(), 6);
    assert_eq!(*after.last().unwrap(), now(&s, kept));
    let bottom: Vec<_> = after[..2].to_vec();
    for card in looked {
        assert!(bottom.contains(&now(&s, card)));
    }
}

/// Devotion is read as the trigger resolves (ruling b9a5711c49f3), so removing
/// the Oracle in response leaves devotion 0: no card moves, and an empty
/// library still wins (2e23ffa16400).
#[test]
fn thassas_oracle_reads_devotion_at_resolution_and_zero_devotion_moves_nothing() {
    use crate::support::{
        game::{five_color_setup, move_card, move_to_hand, shorten_library},
        inspect::library,
        play::{cast_card, resolve_top, settle},
    };
    use managym::state::zone::ZoneType;
    for (keep, wins) in [(4usize, false), (0, true)] {
        let mut s = five_color_setup(&["Thassa's Oracle"]);
        let oracle = move_to_hand(&mut s, "Thassa's Oracle");
        shorten_library(&mut s, 0, keep);
        cast_card(&mut s, oracle);
        resolve_top(&mut s);
        let before = library(&s, 0);
        move_card(&mut s, oracle, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(s.game().is_game_over(), wins, "library {keep}");
        assert_eq!(library(&s, 0).len(), before.len());
    }
}

/// An Aura you control on an opponent's permanent counts toward your devotion
/// (ec487d397273): Oracle {U}{U} plus Witness Protection {U} makes 3.
#[test]
fn thassas_oracle_counts_a_blue_aura_you_control_on_an_opponents_permanent() {
    use crate::support::{
        game::{five_color_setup, move_to_hand, shorten_library},
        play::{cast, cast_card, resolve_top, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Thassa's Oracle", "Witness Protection", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Witness Protection");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Witness Protection")
            .len(),
        1
    );
    let oracle = move_to_hand(&mut s, "Thassa's Oracle");
    shorten_library(&mut s, 0, 3);
    cast_card(&mut s, oracle);
    resolve_top(&mut s);
    settle(&mut s);
    assert!(s.game().is_game_over(), "devotion 3 reaches library size 3");
}

/// Aphemia exiles an enchantment card from its controller's graveyard at their
/// end step to make a 2/2 Zombie, and makes nothing when declined.
#[test]
fn aphemia_the_cacophony_trades_graveyard_enchantments_for_zombies() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::inspect::{offered_cards, zone_of};
    use crate::support::play::{choose, select_card, settle};
    use managym::{agent::action::Action, flow::turn::StepKind, state::zone::ZoneType};
    let mut s = five_color_setup(&[
        "Aphemia, the Cacophony",
        "Aphemia, the Cacophony",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Aphemia, the Cacophony");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let other = plant_in_graveyard(&mut s, 0, "Aphemia, the Cacophony");

    s.advance_to_active_step(0, StepKind::End);
    crate::support::play::resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Zombie Token").is_empty());
    assert_eq!(zone_of(&s, other), Some(ZoneType::Graveyard));

    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::End);
    crate::support::play::resolve_top(&mut s);
    assert!(
        !offered_cards(&s).contains(&ogre),
        "only enchantment cards qualify"
    );
    select_card(&mut s, other);
    settle(&mut s);
    let zombies = s.battlefield_permanents_named(0, "Zombie Token");
    assert_eq!(zombies.len(), 1);
    assert_eq!(s.game().characteristics(zombies[0]).pt(), (2, 2));
    assert_eq!(zone_of(&s, other), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
}

/// Oracle rulings (2020-01-24): at most one enchantment card is exiled, and
/// Aphemia dying in response may exile itself.
#[test]
fn aphemia_exiles_at_most_one_card_and_may_exile_itself_after_dying() {
    use crate::support::game::{five_color_setup, move_card, plant_in_graveyard};
    use crate::support::inspect::{card_of, zone_of};
    use crate::support::play::{resolve_top, select_card, settle};
    use managym::{flow::turn::StepKind, state::zone::ZoneType};
    let mut s = five_color_setup(&["Aphemia, the Cacophony"]);
    s.force_permanent_on_battlefield(0, "Aphemia, the Cacophony");
    let a = plant_in_graveyard(&mut s, 0, "Aphemia, the Cacophony");
    let b = plant_in_graveyard(&mut s, 0, "Aphemia, the Cacophony");
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    select_card(&mut s, a);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Zombie Token").len(), 1);
    assert_eq!(zone_of(&s, b), Some(ZoneType::Graveyard));

    let mut s = five_color_setup(&["Aphemia, the Cacophony"]);
    let aphemia_perm = s.force_permanent_on_battlefield(0, "Aphemia, the Cacophony");
    let card = card_of(&s, aphemia_perm);
    s.advance_to_active_step(0, StepKind::End);
    let dead = move_card(&mut s, card, ZoneType::Graveyard);
    resolve_top(&mut s);
    select_card(&mut s, dead);
    settle(&mut s);
    assert_eq!(zone_of(&s, dead), Some(ZoneType::Exile));
    assert_eq!(s.battlefield_permanents_named(0, "Zombie Token").len(), 1);
}

mod the_akroan_war {
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_setup, five_color_unfunded_setup, set_counters,
        },
        inspect::{card_of, permanent_of},
        play::{attack_offers, reach_chapter, resolve_everything, resolve_top, settle, tap},
    };
    use managym::{
        flow::{combat::AttackTarget, turn::StepKind},
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
        },
    };

    #[test]
    fn chapter_one_steals_only_while_the_saga_remains() {
        let mut s = five_color_setup(&["Lightning Bolt", "The Akroan War", "Gray Ogre"]);
        let war = s.force_permanent_on_battlefield(0, "The Akroan War");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        reach_chapter(&mut s, war, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        assert_eq!(
            s.game().state.permanents[ogre].as_ref().unwrap().controller,
            PlayerId(0)
        );
    }

    /// CR 601.2c / 115.1: a mandatory target can't be declined while a legal one exists.
    #[test]
    fn chapter_one_offers_only_targets_and_no_decline() {
        let mut s = five_color_setup(&["Lightning Bolt", "The Akroan War", "Gray Ogre"]);
        let war = s.force_permanent_on_battlefield(0, "The Akroan War");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        reach_chapter(&mut s, war, 1);
        let actions = &s.action_space().actions;
        assert!(!actions.is_empty());
        assert!(actions
            .iter()
            .all(|a| matches!(a, managym::agent::action::Action::ChooseTarget { .. })));
    }

    #[test]
    fn chapter_two_forces_the_opponents_creatures_including_later_arrivals_until_my_next_turn() {
        let mut s = five_color_unfunded_setup(&["Lightning Bolt", "The Akroan War", "Gray Ogre"]);
        let war = s.force_permanent_on_battlefield(0, "The Akroan War");
        reach_chapter(&mut s, war, 2);
        resolve_top(&mut s);
        let late = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, late);
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        assert_eq!(
            attack_offers(&s),
            vec![Some(AttackTarget::Player(PlayerId(0)))],
            "no decline is offered"
        );

        let mut s = five_color_unfunded_setup(&["Lightning Bolt", "The Akroan War", "Gray Ogre"]);
        let war = s.force_permanent_on_battlefield(0, "The Akroan War");
        reach_chapter(&mut s, war, 2);
        resolve_top(&mut s);
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        settle(&mut s);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        assert_eq!(attack_offers(&s).len(), 2, "free again after my turn began");
    }

    /// CR 508.1d: a requirement never obliges paying an attack cost.
    #[test]
    fn an_attack_tax_excuses_the_requirement_unless_a_planeswalker_can_be_attacked_free() {
        let mut s = five_color_unfunded_setup(&[
            "Lightning Bolt",
            "Chandra, Chill of Compliance",
            "The Akroan War",
            "Summon: Yojimbo",
            "Gray Ogre",
            "Plains",
        ]);
        let war = s.force_permanent_on_battlefield(0, "The Akroan War");
        let yojimbo = s.force_permanent_on_battlefield(0, "Summon: Yojimbo");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.force_permanent_on_battlefield(1, "Plains");
        s.force_permanent_on_battlefield(1, "Plains");
        reach_chapter(&mut s, war, 2);
        resolve_top(&mut s);
        reach_chapter(&mut s, yojimbo, 2);
        resolve_top(&mut s);
        let mut free = s.clone();
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        assert!(
            attack_offers(&s).contains(&None),
            "paying {{2}} isn't forced"
        );

        let walker = free.force_permanent_on_battlefield(0, "Chandra, Chill of Compliance");
        set_counters(&mut free, walker, CounterKind::Loyalty, 3);
        free.advance_to_active_step(1, StepKind::DeclareAttackers);
        let offers = attack_offers(&free);
        assert!(
            !offers.contains(&None),
            "an untaxed attack exists, so no decline"
        );
        assert!(
            offers.contains(&Some(AttackTarget::Permanent(card_of(&free, walker)))),
            "the untaxed planeswalker may be attacked"
        );
    }

    /// Removing lore counters triggers nothing; the chapter fires again when
    /// the counter returns (CR 714.2c).
    #[test]
    fn removing_lore_counters_triggers_nothing_and_a_chapter_fires_again() {
        let mut s = five_color_setup(&["Lightning Bolt", "The Akroan War", "Gray Ogre"]);
        let war = s.force_permanent_on_battlefield(0, "The Akroan War");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        reach_chapter(&mut s, war, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        set_counters(&mut s, war, CounterKind::Lore, 0);
        settle(&mut s);
        assert!(
            s.game().state.stack_objects.is_empty(),
            "removal triggers nothing"
        );
        let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
        reach_chapter(&mut s, war, 1);
        assert!(s.choose_target(Target::Permanent(second)));
        resolve_top(&mut s);
        assert_eq!(
            s.game().state.permanents[second]
                .as_ref()
                .unwrap()
                .controller,
            PlayerId(0),
            "chapter I triggered again"
        );
    }

    /// If the Saga leaves before chapter I resolves, nothing is stolen.
    #[test]
    fn chapter_one_steals_nothing_when_the_saga_has_left() {
        let mut s = five_color_setup(&["Lightning Bolt", "The Akroan War", "Gray Ogre"]);
        let war = s.force_permanent_on_battlefield(0, "The Akroan War");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        reach_chapter(&mut s, war, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        let war_card = card_of(&s, war);
        crate::support::game::move_card(
            &mut s,
            war_card,
            managym::state::zone::ZoneType::Graveyard,
        );
        resolve_top(&mut s);
        assert_eq!(
            s.game().state.permanents[ogre].as_ref().unwrap().controller,
            PlayerId(1)
        );
    }

    /// A creature stolen by chapter I and tapped is hit by chapter III as well.
    #[test]
    fn chapter_three_hits_a_tapped_creature_stolen_by_chapter_one() {
        let mut s = five_color_setup(&["Lightning Bolt", "The Akroan War", "Gray Ogre"]);
        let war = s.force_permanent_on_battlefield(0, "The Akroan War");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        reach_chapter(&mut s, war, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        tap(&mut s, ogre);
        reach_chapter(&mut s, war, 3);
        resolve_everything(&mut s);
        assert!(permanent_of(&s, ogre_card).is_none(), "2 damage kills it");
    }

    /// Rulings 7d7307877d24 / b89358e03c67: the Saga is sacrificed only after
    /// its last chapter resolves, and the stolen creature then returns.
    #[test]
    fn the_saga_is_sacrificed_after_chapter_three_and_the_stolen_creature_returns() {
        let mut s = five_color_setup(&["Lightning Bolt", "The Akroan War", "Gray Ogre"]);
        let war = s.force_permanent_on_battlefield(0, "The Akroan War");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let (war_card, ogre_card) = (card_of(&s, war), card_of(&s, ogre));
        reach_chapter(&mut s, war, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        assert_eq!(
            s.game().state.permanents[ogre].as_ref().unwrap().controller,
            PlayerId(0)
        );
        reach_chapter(&mut s, war, 3);
        resolve_everything(&mut s);
        assert!(permanent_of(&s, war_card).is_none(), "sacrificed");
        let back = permanent_of(&s, ogre_card).expect("the untapped Ogre survives");
        assert_eq!(
            s.game().state.permanents[back].as_ref().unwrap().controller,
            PlayerId(1)
        );
    }

    /// Ruling b89358e03c67: sacrificing The Akroan War is a sacrifice by its
    /// controller, and a stolen Pirate Peddlers still sees it under that control.
    #[test]
    fn a_stolen_pirate_peddlers_grows_when_the_saga_is_sacrificed() {
        let mut s = five_color_setup(&["Lightning Bolt", "The Akroan War", "Pirate Peddlers"]);
        let war = s.force_permanent_on_battlefield(0, "The Akroan War");
        let peddlers = s.force_permanent_on_battlefield(1, "Pirate Peddlers");
        let peddlers_card = card_of(&s, peddlers);
        reach_chapter(&mut s, war, 1);
        assert!(s.choose_target(Target::Permanent(peddlers)));
        resolve_top(&mut s);
        reach_chapter(&mut s, war, 3);
        resolve_everything(&mut s);
        let back = permanent_of(&s, peddlers_card).expect("untapped, so it survives chapter III");
        let permanent = s.game().state.permanents[back].as_ref().unwrap();
        assert_eq!(permanent.controller, PlayerId(1));
        assert_eq!(permanent.counter_count(CounterKind::PlusOnePlusOne), 1);
    }

    /// Ruling b89358e03c67: control returns as the Saga leaves, so the Saga
    /// entering its owner's graveyard is not "your graveyard" for a Moonshadow
    /// it stole from the opponent.
    #[test]
    fn a_stolen_moonshadow_keeps_its_counters_when_the_saga_hits_its_owners_graveyard() {
        let mut s = five_color_setup(&["Lightning Bolt", "The Akroan War", "Moonshadow"]);
        let war = s.force_permanent_on_battlefield(0, "The Akroan War");
        let moonshadow = s.force_permanent_on_battlefield(1, "Moonshadow");
        let moonshadow_card = card_of(&s, moonshadow);
        set_counters(&mut s, moonshadow, CounterKind::MinusOneMinusOne, 6);
        reach_chapter(&mut s, war, 1);
        assert!(s.choose_target(Target::Permanent(moonshadow)));
        resolve_top(&mut s);
        reach_chapter(&mut s, war, 3);
        resolve_everything(&mut s);
        let back = permanent_of(&s, moonshadow_card).expect("untapped, so it survives");
        let permanent = s.game().state.permanents[back].as_ref().unwrap();
        assert_eq!(permanent.controller, PlayerId(1));
        assert_eq!(permanent.counter_count(CounterKind::MinusOneMinusOne), 6);
    }

    #[test]
    fn chapter_three_has_each_tapped_creature_deal_its_power_to_itself() {
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "The Akroan War",
            "Gray Ogre",
            "Hill Giant",
            "Craw Wurm",
        ]);
        let war = s.force_permanent_on_battlefield(0, "The Akroan War");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let (ogre_card, giant_card) = (card_of(&s, ogre), card_of(&s, giant));
        tap(&mut s, ogre);
        tap(&mut s, giant);
        reach_chapter(&mut s, war, 3);
        resolve_everything(&mut s);
        assert!(
            permanent_of(&s, ogre_card).is_none(),
            "2 damage kills the Ogre"
        );
        assert!(
            permanent_of(&s, giant_card).is_none(),
            "3 damage kills the Giant"
        );
        assert_eq!(
            s.game().state.permanents[wurm].as_ref().unwrap().damage,
            0,
            "untapped"
        );
    }
}

mod elspeth_conquers_death {
    use crate::support::{
        game::{five_color_setup, move_card, plant_in_graveyard},
        inspect::{can_cast, card_of, counters_of, zone_of},
        play::{
            choose_mode, next_precombat_main_of, reach_chapter, resolve_everything, resolve_top,
        },
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};

    /// Chapter I: mana value 3 or greater only.
    #[test]
    fn exiles_a_permanent_with_mana_value_three_or_greater() {
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "Elspeth Conquers Death",
            "Gray Ogre",
            "Sol Ring",
        ]);
        let saga = s.force_permanent_on_battlefield(0, "Elspeth Conquers Death");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        reach_chapter(&mut s, saga, 1);
        let mut probe = s.clone();
        assert!(
            !probe.choose_target(Target::Permanent(ring)),
            "mana value 1"
        );
        let card = card_of(&s, ogre);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }

    /// Chapter II taxes opposing noncreature spells through the opponent's
    /// next turn, even after the Saga is gone; creature spells are untouched.
    #[test]
    fn taxes_opposing_noncreature_spells_after_the_saga_leaves() {
        let mut s = five_color_setup(&["Lightning Bolt", "Elspeth Conquers Death", "Gray Ogre"]);
        let saga = s.force_permanent_on_battlefield(0, "Elspeth Conquers Death");
        reach_chapter(&mut s, saga, 2);
        resolve_top(&mut s);
        let saga_card = card_of(&s, saga);
        move_card(&mut s, saga_card, ZoneType::Graveyard);
        next_precombat_main_of(&mut s, 1);
        let bolt = crate::support::game::force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
        let ogre = crate::support::game::force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        s.set_player_mana_pool(1, "R");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, bolt), "{{R}} no longer pays for Bolt");
        s.set_player_mana_pool(1, "RRR");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, bolt));
        s.set_player_mana_pool(1, "RRR");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            can_cast(&s, ogre),
            "creature spells cost their printed price"
        );
    }

    /// Ruling 0442975e49c4: cost increases apply before reductions, so with
    /// the {2} tax and a {1} generic reduction Lightning Bolt costs {1}{R}
    /// (reducing first would leave {R} to be taxed up to {2}{R}).
    #[test]
    fn tax_applies_before_a_generic_reduction() {
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "Elspeth Conquers Death",
            "Artist's Talent",
        ]);
        let saga = s.force_permanent_on_battlefield(0, "Elspeth Conquers Death");
        reach_chapter(&mut s, saga, 2);
        resolve_top(&mut s);
        next_precombat_main_of(&mut s, 1);
        let talent = s.force_permanent_on_battlefield(1, "Artist's Talent");
        s.set_player_mana_pool(1, "2R");
        crate::support::play::activate(&mut s, talent, 0);
        crate::support::play::settle(&mut s);
        let bolt = crate::support::game::force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
        s.set_player_mana_pool(1, "R");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, bolt), "{{R}} cannot pay {{1}}{{R}}");
        s.set_player_mana_pool(1, "1R");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, bolt), "tax {{2}} then reduction {{1}}");
    }

    /// Chapter III returns a creature or planeswalker card and either counter
    /// kind is the controller's choice for either type.
    #[test]
    fn returns_a_creature_with_a_chosen_counter() {
        for (mode, kind) in [(0, CounterKind::PlusOnePlusOne), (1, CounterKind::Loyalty)] {
            let mut s =
                five_color_setup(&["Lightning Bolt", "Elspeth Conquers Death", "Gray Ogre"]);
            let saga = s.force_permanent_on_battlefield(0, "Elspeth Conquers Death");
            let dead = plant_in_graveyard(&mut s, 0, "Gray Ogre");
            reach_chapter(&mut s, saga, 3);
            assert!(s.choose_target(Target::GraveyardCard(dead)));
            resolve_top(&mut s);
            choose_mode(&mut s, mode);
            resolve_everything(&mut s);
            let back = crate::support::inspect::permanent_of(&s, dead).expect("returned");
            assert_eq!(counters_of(&s, back, kind), 1);
        }
    }
}

mod kiora_bests_the_sea_god {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::{keywords, permanent_named, tapped},
        play::{reach_chapter, resolve_top, tap},
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            card::Keyword,
            game_object::{PlayerId, Target},
        },
    };

    #[test]
    fn chapter_one_makes_a_hexproof_kraken() {
        let mut s = five_color_setup(&["Lightning Bolt", "Kiora Bests the Sea God"]);
        let saga = s.force_permanent_on_battlefield(0, "Kiora Bests the Sea God");
        reach_chapter(&mut s, saga, 1);
        resolve_top(&mut s);
        let kraken = permanent_named(&s, "Kraken Token");
        assert!(keywords(&s, kraken).has(Keyword::Hexproof));
        let _ = set_counters;
    }

    /// Chapter II taps every nonland permanent, leaves lands alone, and the
    /// frozen permanents skip exactly one untap step.
    #[test]
    fn chapter_two_taps_and_freezes_nonland_permanents() {
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "Kiora Bests the Sea God",
            "Gray Ogre",
            "Sol Ring",
            "Plains",
        ]);
        let saga = s.force_permanent_on_battlefield(0, "Kiora Bests the Sea God");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let plains = s.force_permanent_on_battlefield(1, "Plains");
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        tap(&mut s, plains);
        reach_chapter(&mut s, saga, 2);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        resolve_top(&mut s);
        assert!(tapped(&s, ogre) && tapped(&s, ring));
        assert!(!tapped(&s, mine), "only the target's permanents");
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        assert!(
            tapped(&s, ogre) && tapped(&s, ring),
            "frozen through the untap step"
        );
        assert!(!tapped(&s, plains), "the land untaps");
    }

    /// Already-tapped permanents don't untap next turn; the freeze outlives
    /// the Saga; later arrivals untap as normal.
    #[test]
    fn chapter_two_freeze_rulings() {
        let mut s = five_color_setup(&["Lightning Bolt", "Kiora Bests the Sea God", "Gray Ogre"]);
        let saga = s.force_permanent_on_battlefield(0, "Kiora Bests the Sea God");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        tap(&mut s, ogre);
        reach_chapter(&mut s, saga, 2);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        resolve_top(&mut s);
        let saga_card = crate::support::inspect::card_of(&s, saga);
        crate::support::game::move_card(
            &mut s,
            saga_card,
            managym::state::zone::ZoneType::Graveyard,
        );
        let late = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        assert!(tapped(&s, ogre), "already tapped, so it doesn't untap");
        assert!(!tapped(&s, late), "later arrivals untap as normal");
    }

    /// Chapter II targets the player, so a hexproof permanent is tapped too.
    #[test]
    fn chapter_two_taps_a_hexproof_permanent_of_the_target_player() {
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "Kiora Bests the Sea God",
            "Slippery Bogle",
        ]);
        let saga = s.force_permanent_on_battlefield(0, "Kiora Bests the Sea God");
        let bogle = s.force_permanent_on_battlefield(1, "Slippery Bogle");
        reach_chapter(&mut s, saga, 2);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        resolve_top(&mut s);
        assert!(tapped(&s, bogle));
    }

    /// Chapter III steals any permanent and untaps it.
    #[test]
    fn chapter_three_gains_control_and_untaps() {
        let mut s = five_color_setup(&["Lightning Bolt", "Kiora Bests the Sea God", "Gray Ogre"]);
        let saga = s.force_permanent_on_battlefield(0, "Kiora Bests the Sea God");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        tap(&mut s, ogre);
        reach_chapter(&mut s, saga, 3);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        assert_eq!(
            s.game().state.permanents[ogre].as_ref().unwrap().controller,
            PlayerId(0)
        );
        assert!(!tapped(&s, ogre));
    }
}

/// Woe Strider enters with a 0/1 Goat, and sacrificing another creature scries.
#[test]
fn woe_strider_makes_a_goat_that_can_be_sacrificed_to_scry() {
    use crate::support::play::{activate_named, cast, pay_rest, settle};

    let mut s = crate::support::game::five_color_setup(&["Woe Strider"]);
    cast(&mut s, "Woe Strider");
    pay_rest(&mut s);
    crate::support::play::resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Goat Token").len(), 1);
    activate_named(&mut s, "Woe Strider", 0);
    settle(&mut s);
    assert!(
        s.battlefield_permanents_named(0, "Goat Token").is_empty(),
        "sacrificed as cost"
    );
}

/// Escape: cast from the graveyard it enters with two +1/+1 counters, a
/// hard cast gets none, and it cannot sacrifice itself ("another creature").
#[test]
fn woe_strider_escapes_with_counters_only_when_escaped_and_cannot_sacrifice_itself() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::inspect::{can_cast, counters_of, permanent_named};
    use crate::support::play::{cast, cast_card, pay_rest, resolve_everything, select_card};
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&[
        "Woe Strider",
        "Gray Ogre",
        "Hill Giant",
        "Craw Wurm",
        "Forest",
    ]);
    cast(&mut s, "Woe Strider");
    pay_rest(&mut s);
    resolve_everything(&mut s);
    let hard = permanent_named(&s, "Woe Strider");
    assert_eq!(counters_of(&s, hard, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(s.game().characteristics(hard).pt(), (3, 2));

    let mut s = five_color_setup(&[
        "Woe Strider",
        "Gray Ogre",
        "Hill Giant",
        "Craw Wurm",
        "Forest",
    ]);
    let strider = plant_in_graveyard(&mut s, 0, "Woe Strider");
    for name in ["Gray Ogre", "Hill Giant", "Craw Wurm", "Forest"] {
        plant_in_graveyard(&mut s, 0, name);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, strider));
    cast_card(&mut s, strider);
    for card in crate::support::inspect::offered_cards(&s) {
        select_card(&mut s, card);
    }
    pay_rest(&mut s);
    resolve_everything(&mut s);
    let escaped = permanent_named(&s, "Woe Strider");
    assert_eq!(counters_of(&s, escaped, CounterKind::PlusOnePlusOne), 2);
    assert_eq!(s.game().characteristics(escaped).pt(), (5, 4));
    // The Goat is the only "another creature": the cost never takes Strider.
    crate::support::play::activate_named(&mut s, "Woe Strider", 0);
    crate::support::play::settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Goat Token").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Woe Strider").len(), 1);
}

mod polukranos_unchained {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard, set_counters},
        inspect::{can_cast, counters_of, offered_cards, permanent_named},
        play::{
            activate_named, cast, cast_card, pay_rest, resolve_everything, select_card, settle,
        },
    };
    use managym::state::{game_object::Target, permanent::CounterKind};

    /// Hard cast: six counters. Escaped: twelve (CR 614.1c "instead").
    #[test]
    fn enters_with_six_counters_or_twelve_when_escaped() {
        let mut s = five_color_setup(&["Polukranos, Unchained"]);
        cast(&mut s, "Polukranos, Unchained");
        pay_rest(&mut s);
        resolve_everything(&mut s);
        let hard = permanent_named(&s, "Polukranos, Unchained");
        assert_eq!(counters_of(&s, hard, CounterKind::PlusOnePlusOne), 6);
        assert_eq!(s.game().characteristics(hard).pt(), (6, 6));

        let mut s = five_color_setup(&[
            "Polukranos, Unchained",
            "Gray Ogre",
            "Hill Giant",
            "Craw Wurm",
            "Forest",
            "Llanowar Elves",
            "Shivan Dragon",
        ]);
        let card = plant_in_graveyard(&mut s, 0, "Polukranos, Unchained");
        for name in [
            "Gray Ogre",
            "Hill Giant",
            "Craw Wurm",
            "Forest",
            "Llanowar Elves",
            "Shivan Dragon",
        ] {
            plant_in_graveyard(&mut s, 0, name);
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, card));
        cast_card(&mut s, card);
        for c in offered_cards(&s) {
            select_card(&mut s, c);
        }
        pay_rest(&mut s);
        resolve_everything(&mut s);
        let escaped = permanent_named(&s, "Polukranos, Unchained");
        assert_eq!(counters_of(&s, escaped, CounterKind::PlusOnePlusOne), 12);
        assert_eq!(s.game().characteristics(escaped).pt(), (12, 12));
    }

    /// "Another target creature" is mandatory (CR 602.2b, 115.1c): with no
    /// other creature on the battlefield the fight is not offered.
    #[test]
    fn fight_is_not_offered_without_another_creature() {
        let mut s = five_color_setup(&["Polukranos, Unchained"]);
        let hydra = s.force_permanent_on_battlefield(0, "Polukranos, Unchained");
        set_counters(&mut s, hydra, CounterKind::PlusOnePlusOne, 6);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!crate::support::inspect::can_activate(&s, hydra));
    }

    /// Damage dealt to it is prevented and removes that many counters; fighting
    /// a bigger creature prevents all of it and removes every counter, so it
    /// dies as a 0/0 (rulings 2020-01-24).
    #[test]
    fn fight_damage_is_prevented_and_removes_that_many_counters() {
        for (foe, counters_left, survives) in [("Gray Ogre", 4, true), ("Craw Wurm", 0, false)] {
            let mut s = five_color_setup(&["Polukranos, Unchained", foe]);
            let hydra = s.force_permanent_on_battlefield(0, "Polukranos, Unchained");
            set_counters(&mut s, hydra, CounterKind::PlusOnePlusOne, 6);
            let foe_id = s.force_permanent_on_battlefield(1, foe);
            activate_named(&mut s, "Polukranos, Unchained", 0);
            assert!(s.choose_target(Target::Permanent(foe_id)));
            settle(&mut s);
            assert!(s.game().state.permanents[foe_id].is_none(), "{foe} dies");
            let left = s.game().state.permanents[hydra].as_ref();
            assert_eq!(left.is_some(), survives, "{foe}");
            if let Some(left) = left {
                assert_eq!(left.damage, 0, "all damage was prevented");
                assert_eq!(
                    left.counter_count(CounterKind::PlusOnePlusOne),
                    counters_left
                );
            }
        }
    }

    /// If the target is gone when the fight resolves, or Polukranos is, no
    /// damage is dealt (ruling 2020-01-24).
    #[test]
    fn fight_does_nothing_when_a_fighter_left_before_resolution() {
        use crate::support::{game::move_card, inspect::card_of};
        use managym::state::zone::ZoneType;
        for target_leaves in [true, false] {
            let mut s = five_color_setup(&["Polukranos, Unchained", "Gray Ogre"]);
            let hydra = s.force_permanent_on_battlefield(0, "Polukranos, Unchained");
            set_counters(&mut s, hydra, CounterKind::PlusOnePlusOne, 6);
            let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let hydra_card = card_of(&s, hydra);
            let foe_card = card_of(&s, foe);
            activate_named(&mut s, "Polukranos, Unchained", 0);
            assert!(s.choose_target(Target::Permanent(foe)));
            pay_rest(&mut s);
            let gone = if target_leaves { foe_card } else { hydra_card };
            move_card(&mut s, gone, ZoneType::Graveyard);
            s.game_mut().scenario_refresh_priority().unwrap();
            settle(&mut s);
            if target_leaves {
                let left = s.game().state.permanents[hydra].as_ref().unwrap();
                assert_eq!(left.damage, 0);
                assert_eq!(left.counter_count(CounterKind::PlusOnePlusOne), 6);
            } else {
                let foe = s.game().state.permanents[foe].as_ref().unwrap();
                assert_eq!(foe.damage, 0, "Polukranos left, so nothing dealt damage");
            }
        }
    }

    /// Damage that can't be prevented is dealt and removes that many counters
    /// at once, so 3 damage on a 6/6 leaves a 3/3 with 3 damage: it dies.
    #[test]
    fn unpreventable_damage_is_dealt_while_removing_counters() {
        let mut s = five_color_setup(&["Polukranos, Unchained", "Impractical Joke"]);
        let hydra = s.force_permanent_on_battlefield(0, "Polukranos, Unchained");
        set_counters(&mut s, hydra, CounterKind::PlusOnePlusOne, 6);
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Impractical Joke");
        assert!(s.choose_target(Target::Permanent(hydra)));
        settle(&mut s);
        assert!(
            s.game().state.permanents[hydra].is_none(),
            "dealt 3 damage and lost 3 counters together"
        );
    }
}

mod heliod_sun_crowned {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters, tapped},
        play::{cast, settle},
    };
    use managym::state::{card::CardType, game_object::PermanentId};
    use managym::state::{game_object::Target, permanent::CounterKind};

    const HELIOD: &str = "Heliod, Sun-Crowned";

    fn is_creature(s: &crate::support::game::Scenario, id: PermanentId) -> bool {
        s.game().characteristics(id).is_creature()
    }

    /// CR 700.5: devotion to white counts every {W} among mana costs of
    /// permanents you control, Heliod's own included; the creature type is
    /// removed below five and restored at five (CR 613.1d).
    #[test]
    fn is_a_creature_only_at_five_devotion_to_white() {
        let mut s = five_color_setup(&[HELIOD, "Serra Angel", "Gray Ogre"]);
        let god = s.force_permanent_on_battlefield(0, HELIOD);
        assert!(!is_creature(&s, god));
        let chars = s.game().characteristics(god);
        assert!(chars.types.types.contains(&CardType::Enchantment));
        s.force_permanent_on_battlefield(0, "Serra Angel");
        // Heliod {W} + Serra Angel {W}{W} = 3.
        assert!(!is_creature(&s, god));
        // A non-white permanent adds nothing.
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        assert!(!is_creature(&s, god));
        s.force_permanent_on_battlefield(0, "Serra Angel");
        // 1 + 2 + 2 = 5.
        assert!(is_creature(&s, god));
        assert_eq!(s.game().characteristics(god).pt(), (5, 5));
    }

    /// Devotion counts only permanents you control: an opponent's white
    /// permanents do not turn Heliod into a creature.
    #[test]
    fn opponent_permanents_do_not_count_toward_devotion() {
        let mut s = five_color_setup(&[HELIOD, "Serra Angel"]);
        let god = s.force_permanent_on_battlefield(0, HELIOD);
        s.force_permanent_on_battlefield(1, "Serra Angel");
        s.force_permanent_on_battlefield(1, "Serra Angel");
        s.force_permanent_on_battlefield(1, "Serra Angel");
        assert!(!is_creature(&s, god));
    }

    /// Gaining life puts a +1/+1 counter on a creature or enchantment you
    /// control; as a noncreature Heliod is itself a legal enchantment target.
    #[test]
    fn life_gain_puts_a_counter_on_an_enchantment() {
        let mut s = five_color_setup(&[HELIOD, "Gray Ogre", "Swords to Plowshares"]);
        let god = s.force_permanent_on_battlefield(0, HELIOD);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        assert_eq!(s.life(0), 20);
        cast(&mut s, "Swords to Plowshares");
        assert!(s.choose_target(Target::Permanent(ogre)));
        s.pass_priority();
        s.pass_priority();
        // Swords exiles the Ogre, then its controller gains 2 life.
        let _ = s.choose_target(Target::Permanent(god));
        settle(&mut s);
        assert_eq!(s.life(0), 22);
        assert_eq!(counters(&s, god), 1);
        assert!(!tapped(&s, god));
        let _ = CounterKind::PlusOnePlusOne;
    }

    /// A +1/+1 counter on noncreature Heliod changes nothing until devotion
    /// makes it a creature, when the counter applies (CR 613.4c).
    #[test]
    fn a_counter_on_noncreature_heliod_applies_once_it_is_a_creature() {
        let mut s = five_color_setup(&[HELIOD, "Gray Ogre", "Swords to Plowshares", "Serra Angel"]);
        let god = s.force_permanent_on_battlefield(0, HELIOD);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Swords to Plowshares");
        assert!(s.choose_target(Target::Permanent(ogre)));
        s.pass_priority();
        s.pass_priority();
        let _ = s.choose_target(Target::Permanent(god));
        settle(&mut s);
        assert_eq!(counters(&s, god), 1);
        assert!(!is_creature(&s, god));
        s.force_permanent_on_battlefield(0, "Serra Angel");
        s.force_permanent_on_battlefield(0, "Serra Angel");
        assert!(is_creature(&s, god));
        assert_eq!(s.game().characteristics(god).pt(), (6, 6));
    }

    /// {1}{W}: another target creature gains lifelink until end of turn; the
    /// ability is not offered when the only creature is Heliod itself.
    #[test]
    fn the_activated_ability_gives_another_creature_lifelink() {
        use crate::support::{
            inspect::keywords,
            play::{activate, offers_ability, pay_rest},
        };
        use managym::state::card::Keyword;
        let mut s = five_color_setup(&[HELIOD, "Journey to Nowhere", "Gray Ogre"]);
        let god = s.force_permanent_on_battlefield(0, HELIOD);
        for _ in 0..4 {
            s.force_permanent_on_battlefield(0, "Journey to Nowhere");
        }
        assert!(is_creature(&s, god));
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            !offers_ability(&mut s, god, 0),
            "Heliod cannot target itself"
        );
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!keywords(&s, ogre).has(Keyword::Lifelink));
        activate(&mut s, god, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        settle(&mut s);
        assert!(keywords(&s, ogre).has(Keyword::Lifelink));
        assert!(!keywords(&s, god).has(Keyword::Lifelink));
    }
}

mod klothys_god_of_destiny {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        play::{choose_mode, settle},
    };
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;
    use managym::state::{card::CardType, game_object::PermanentId, game_object::Target};

    const KLOTHYS: &str = "Klothys, God of Destiny";

    fn is_creature(s: &crate::support::game::Scenario, id: PermanentId) -> bool {
        s.game().characteristics(id).is_creature()
    }

    /// Advance to the controller's next first main phase, stopping with the
    /// beginning-of-main trigger pending or on the stack.
    fn reach_klothys_trigger(s: &mut crate::support::game::Scenario) {
        s.advance_until(
            |s| {
                s.game().state.turn.turn_number > 1
                    && s.active_player() == 0
                    && s.current_step() == StepKind::Main
                    && (s.action_space().kind != managym::agent::action::ActionSpaceKind::Priority
                        || !s.game().state.stack_objects.is_empty())
            },
            "klothys trigger".to_string(),
        );
    }

    /// CR 700.5: Klothys is a creature only with seven devotion to red and
    /// green combined ({1}{R}{G} contributes 2).
    #[test]
    fn is_a_creature_only_at_seven_devotion_to_red_and_green() {
        let mut s = five_color_setup(&[
            KLOTHYS,
            "Redcap Gutter-Dweller",
            "Strongbox Raider",
            "Gray Ogre",
        ]);
        let god = s.force_permanent_on_battlefield(0, KLOTHYS);
        assert!(!is_creature(&s, god));
        assert!(s
            .game()
            .characteristics(god)
            .types
            .types
            .contains(&CardType::Enchantment));
        s.force_permanent_on_battlefield(0, "Redcap Gutter-Dweller");
        s.force_permanent_on_battlefield(0, "Strongbox Raider");
        // 2 + 2 + 2 = 6: one pip short.
        assert!(!is_creature(&s, god));
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        // {2}{R} adds one: 7.
        assert!(is_creature(&s, god));
        assert_eq!(s.game().characteristics(god).pt(), (4, 5));
    }

    /// A nonland card exiled this way drains: you gain 2 and each opponent
    /// takes 2.
    #[test]
    fn exiling_a_nonland_card_gains_two_and_deals_two() {
        let mut s = five_color_setup(&[KLOTHYS, "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, KLOTHYS);
        let dead = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        reach_klothys_trigger(&mut s);
        let _ = s.choose_target(Target::GraveyardCard(dead));
        settle(&mut s);
        assert_eq!(
            crate::support::inspect::zone_of(&s, dead),
            Some(ZoneType::Exile)
        );
        assert_eq!(s.life(0), 22);
        assert_eq!(s.life(1), 18);
    }

    /// A land card exiled this way adds {R} or {G} instead of draining.
    #[test]
    fn exiling_a_land_card_adds_red_or_green() {
        for mode in 0..2 {
            let mut s = five_color_setup(&[KLOTHYS, "Forest"]);
            s.force_permanent_on_battlefield(0, KLOTHYS);
            let land = plant_in_graveyard(&mut s, 1, "Forest");
            reach_klothys_trigger(&mut s);
            s.set_player_mana_pool(0, "");
            let _ = s.choose_target(Target::GraveyardCard(land));
            crate::support::play::resolve_top(&mut s);
            choose_mode(&mut s, mode);
            settle(&mut s);
            assert_eq!(
                crate::support::inspect::zone_of(&s, land),
                Some(ZoneType::Exile)
            );
            assert_eq!(s.life(0), 20);
            assert_eq!(s.life(1), 20);
            assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
        }
    }

    /// A land card that is also another type still only adds mana; it never
    /// drains.
    #[test]
    fn exiling_an_artifact_land_adds_mana_without_draining() {
        let mut s = five_color_setup(&[KLOTHYS, "Silverbluff Bridge"]);
        s.force_permanent_on_battlefield(0, KLOTHYS);
        let land = plant_in_graveyard(&mut s, 1, "Silverbluff Bridge");
        reach_klothys_trigger(&mut s);
        s.set_player_mana_pool(0, "");
        let _ = s.choose_target(Target::GraveyardCard(land));
        crate::support::play::resolve_top(&mut s);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(s.life(0), 20);
        assert_eq!(s.life(1), 20);
        assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
    }

    /// If the targeted card leaves the graveyard first, the ability does
    /// nothing: no mana, life, or damage (CR 608.2b).
    #[test]
    fn an_illegal_target_does_nothing() {
        let mut s = five_color_setup(&[KLOTHYS, "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, KLOTHYS);
        let dead = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        reach_klothys_trigger(&mut s);
        s.set_player_mana_pool(0, "");
        let _ = s.choose_target(Target::GraveyardCard(dead));
        crate::support::game::move_card(&mut s, dead, ZoneType::Exile);
        settle(&mut s);
        assert_eq!(s.life(0), 20);
        assert_eq!(s.life(1), 20);
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    }
}

#[test]
fn akroan_war_forces_an_attack_then_kills_the_attacker_and_returns_the_stolen_creature() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{card_of, permanent, zone_of},
        play::{attack_offers, attack_with, cast, pass_until, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::{combat::AttackTarget, turn::StepKind},
        state::{
            game_object::{PlayerId, Target},
            player::ManaPayment,
            zone::ZoneType,
        },
    };
    let mut s = five_color_unfunded_setup(&["The Akroan War", "Gray Ogre", "Llanowar Elves"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let elves = s.force_permanent_on_battlefield(1, "Llanowar Elves");
    let attacker = card_of(&s, elves);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "3R");
    cast(&mut s, "The Akroan War");
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    let war = card_of(&s, s.battlefield_permanents_named(0, "The Akroan War")[0]);
    assert_eq!(permanent(&s, ogre).controller, PlayerId(0));
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    assert_eq!(
        attack_offers(&s),
        vec![Some(AttackTarget::Player(PlayerId(0)))]
    );
    attack_with(&mut s, elves);
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert_eq!(s.life(0), 19);
    assert_eq!(permanent(&s, ogre).controller, PlayerId(0));
    s.advance_to_active_step(0, StepKind::Main);
    settle(&mut s);
    assert_eq!(zone_of(&s, attacker), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, war), Some(ZoneType::Graveyard));
    assert_eq!(permanent(&s, ogre).controller, PlayerId(1));
}

#[test]
fn setessan_champion_triggers_on_enchantments_only() {
    use crate::support::{
        game::five_color_setup,
        inspect::counters_of,
        play::{cast, resolve_everything, spend_colorless},
    };
    use managym::state::{permanent::CounterKind, zone::ZoneType};

    let mut s = five_color_setup(&["Setessan Champion", "Honor of the Pure", "Sol Ring"]);
    let champion = s.force_permanent_on_battlefield(0, "Setessan Champion");
    let hand = s.zone_size(0, ZoneType::Hand);
    cast(&mut s, "Sol Ring");
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, champion, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    cast(&mut s, "Honor of the Pure");
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, champion, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// Oracle ruling: the constellation draw still happens when Setessan Champion
/// has left the battlefield before its trigger resolves.
#[test]
fn setessan_champion_still_draws_after_it_leaves_with_its_trigger_on_the_stack() {
    use crate::support::{
        game::five_color_setup,
        play::{bolt, cast, resolve_top, settle, spend_colorless},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Setessan Champion", "Honor of the Pure", "Lightning Bolt"]);
    let champion = s.force_permanent_on_battlefield(0, "Setessan Champion");
    cast(&mut s, "Honor of the Pure");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    let hand = s.zone_size(0, ZoneType::Hand);
    bolt(&mut s, champion);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Setessan Champion")
        .is_empty());
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// Oracle ruling: an Aura spell whose target is gone is put into the graveyard
/// without entering, so constellation does not trigger.
#[test]
fn setessan_champion_ignores_an_aura_with_an_illegal_target() {
    use crate::support::{
        game::five_color_setup,
        inspect::counters_of,
        play::{bolt, cast, pay_rest, settle},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};

    let mut s = five_color_setup(&[
        "Setessan Champion",
        "Pacifism",
        "Gray Ogre",
        "Lightning Bolt",
    ]);
    let champion = s.force_permanent_on_battlefield(0, "Setessan Champion");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Pacifism");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    let hand = s.zone_size(0, ZoneType::Hand);
    bolt(&mut s, ogre);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Pacifism").is_empty());
    assert_eq!(counters_of(&s, champion, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
}

/// Cling to Dust exiles a graveyard card: a creature card gains 3 life, any
/// other card draws one.
#[test]
fn cling_to_dust_gains_life_for_creatures_and_draws_otherwise() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::zone_of,
        play::{cast, pay_rest, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Cling to Dust", "Gray Ogre", "Lightning Bolt"]);
    let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    let bolt = plant_in_graveyard(&mut s, 1, "Lightning Bolt");
    let (life, hand) = (s.life(0), s.zone_size(0, ZoneType::Hand));
    cast(&mut s, "Cling to Dust");
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    assert_eq!(s.life(0), life + 3);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);

    let hand = s.zone_size(0, ZoneType::Hand);
    s.set_player_mana_pool(0, "B");
    cast(&mut s, "Cling to Dust");
    assert!(s.choose_target(Target::GraveyardCard(bolt)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
    assert_eq!(s.life(0), life + 3);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// If the targeted graveyard card leaves before Cling to Dust resolves, the
/// spell fizzles: no life and no card (CR 608.2b).
#[test]
fn cling_to_dust_fizzles_when_its_target_leaves_the_graveyard() {
    use crate::support::{
        game::{five_color_setup, move_card, plant_in_graveyard},
        play::{cast, pay_rest, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Cling to Dust", "Gray Ogre"]);
    let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    let life = s.life(0);
    cast(&mut s, "Cling to Dust");
    let hand = s.zone_size(0, ZoneType::Hand);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    pay_rest(&mut s);
    move_card(&mut s, ogre, ZoneType::Exile);
    settle(&mut s);
    assert_eq!(s.life(0), life);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
}

/// Ruling 2020-01-24: an enchantment creature card is a creature card, so it
/// gains 3 life and does not draw.
#[test]
fn cling_to_dust_treats_an_enchantment_creature_as_a_creature() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        play::{cast, pay_rest, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Cling to Dust", "Aphemia, the Cacophony"]);
    let card = plant_in_graveyard(&mut s, 1, "Aphemia, the Cacophony");
    let (life, hand) = (s.life(0), s.zone_size(0, ZoneType::Hand));
    cast(&mut s, "Cling to Dust");
    assert!(s.choose_target(Target::GraveyardCard(card)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.life(0), life + 3);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
}

/// Ruling 2020-01-24: Cling to Dust may target one of the five cards exiled to
/// pay its escape cost; the target is then illegal and the spell does not
/// resolve (CR 601.2c, 608.2b).
#[test]
fn cling_to_dust_escaped_targeting_a_card_it_exiles_as_cost_does_not_resolve() {
    use crate::support::{
        game::{five_color_unfunded_setup, plant_in_graveyard},
        inspect::{can_cast, now, offered_cards, zone_of},
        play::{cast_card, pay_rest, select_card, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_unfunded_setup(&[
        "Cling to Dust",
        "Gray Ogre",
        "Craw Wurm",
        "Hill Giant",
        "Lightning Bolt",
        "Giant Growth",
    ]);
    for _ in 0..4 {
        s.force_permanent_on_battlefield(0, "Swamp");
    }
    let cling = plant_in_graveyard(&mut s, 0, "Cling to Dust");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let others: Vec<_> = ["Craw Wurm", "Hill Giant", "Lightning Bolt", "Giant Growth"]
        .into_iter()
        .map(|name| plant_in_graveyard(&mut s, 0, name))
        .collect();
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, cling));
    let (life, hand) = (s.life(0), s.zone_size(0, ZoneType::Hand));

    cast_card(&mut s, cling);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    for card in std::iter::once(ogre).chain(others.iter().copied()) {
        assert!(offered_cards(&s).contains(&card), "{card:?} exilable");
        select_card(&mut s, card);
    }
    pay_rest(&mut s);
    assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Exile));
    settle(&mut s);
    assert_eq!(s.life(0), life);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
}
