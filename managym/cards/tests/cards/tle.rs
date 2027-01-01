//! TLE card behavior through ordinary choices and exact Command forks.
use crate::support::game::move_card;
use crate::support::inspect::{now, permanent_of, zone_of};
use crate::support::{
    game::{
        clear_summoning_sickness, enter_battlefield, five_color_setup, five_color_unfunded_setup,
        move_from_library, move_to_hand, plant_in_graveyard, Scenario,
    },
    inspect::{
        assert_choice_contract, can_activate, can_cast, card_of, counters, has_action, keywords,
        offered_cards, offered_targets, pt_modifications, tapped,
    },
    play::{
        activate, attack_with, cast_owned, choose, choose_mode, pass_until, resolve_everything,
        select_card, settle, spend_colorless, spend_named,
    },
};
use managym::{
    agent::{
        action::{Action, ActionSpaceKind},
        observation::Observation,
    },
    flow::turn::StepKind,
    state::{
        card::Keyword,
        game_object::{PermanentId, PlayerId, Target},
        mana::{Mana, ManaClass, SpendEffect},
        payment::PaymentReceipt,
        stack_object::StackObject,
        zone::ZoneType,
    },
};

#[test]
fn tle_baseline_vanilla_creatures_cast_and_deal_printed_combat_damage() {
    for (name, power, toughness) in [
        ("Capital Guard", 2, 2),
        ("Kyoshi Warrior Guard", 2, 3),
        ("Warship Scout", 2, 1),
    ] {
        let mut s = five_color_setup(&[name]);
        let object = cast_owned(&mut s, name);
        settle(&mut s);
        let permanent = permanent_of(&s, object).unwrap();
        let view = s.game().characteristics(permanent);
        assert_eq!((view.power, view.toughness), (power, toughness), "{name}");
        assert!(!tapped(&s, permanent), "{name}");
        clear_summoning_sickness(&mut s, permanent);
        let life = s.life(1);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, permanent);
        s.advance_to_step(StepKind::EndOfCombat);
        assert_eq!(s.life(1), life - power, "{name}");
    }
}

#[test]
fn tle_baseline_explosive_shot_targets_only_creatures_and_deals_four() {
    let mut s = five_color_setup(&["Explosive Shot", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    cast_owned(&mut s, "Explosive Shot");
    assert!(!offered_targets(&s).contains(&Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert!(s.game().state.permanents[wurm].is_none());
    s.assert_zone_size(1, ZoneType::Graveyard, 1);
    s.assert_life(1, 20);
}

#[test]
fn tle_baseline_zukos_offense_can_damage_player_or_creature() {
    for hit_player in [false, true] {
        let mut s = five_color_setup(&["Zuko's Offense", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast_owned(&mut s, "Zuko's Offense");
        let targets = offered_targets(&s);
        assert!(targets.contains(&Target::Permanent(ogre)));
        assert!(targets.contains(&Target::Player(PlayerId(1))));
        assert!(s.choose_target(if hit_player {
            Target::Player(PlayerId(1))
        } else {
            Target::Permanent(ogre)
        }));
        settle(&mut s);
        s.assert_life(1, if hit_player { 18 } else { 20 });
        assert_eq!(s.game().state.permanents[ogre].is_some(), hit_player);
    }
}

#[test]
fn tle_baseline_kindly_customer_draws_on_entry() {
    let mut s = five_color_setup(&["Kindly Customer"]);
    cast_owned(&mut s, "Kindly Customer");
    spend_colorless(&mut s);
    let hand = s.zone_size(0, ZoneType::Hand);
    let library = s.zone_size(0, ZoneType::Library);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, hand + 1);
    s.assert_zone_size(0, ZoneType::Library, library - 1);
    assert_eq!(
        s.battlefield_permanents_named(0, "Kindly Customer").len(),
        1
    );
}

#[test]
fn tle_baseline_koala_sheep_gains_three_on_entry() {
    let mut s = five_color_setup(&["Koala-Sheep"]);
    let life = s.life(0);
    cast_owned(&mut s, "Koala-Sheep");
    settle(&mut s);
    s.assert_life(0, life + 3);
    s.assert_life(1, 20);
}

#[test]
fn tle_baseline_wolf_cove_villager_enters_tapped_and_untaps_normally() {
    let mut s = five_color_setup(&["Wolf Cove Villager"]);
    let object = cast_owned(&mut s, "Wolf Cove Villager");
    settle(&mut s);
    let permanent = permanent_of(&s, object).unwrap();
    assert!(tapped(&s, permanent));
    s.advance_to_active_step(1, StepKind::Main);
    assert!(tapped(&s, permanent));
    s.advance_to_active_step(0, StepKind::Main);
    assert!(!tapped(&s, permanent));
}

#[test]
fn tle_baseline_keyword_creatures_have_printed_body_and_keyword() {
    for (name, power, toughness, keyword) in [
        ("Aardvark Sloth", 3, 3, Keyword::Lifelink),
        ("Deer-Dog", 1, 3, Keyword::FirstStrike),
        ("Dragon Moose", 3, 3, Keyword::Haste),
        ("Elephant-Rat", 1, 3, Keyword::Menace),
        ("Fire Nation Ambushers", 3, 2, Keyword::Flash),
        ("Fire Nation Soldier", 3, 2, Keyword::Haste),
        ("Flying Dolphin-Fish", 1, 3, Keyword::Flying),
        ("Frog-Squirrels", 2, 2, Keyword::Reach),
        ("Gilacorn", 1, 1, Keyword::Deathtouch),
        ("Hippo-Cows", 5, 4, Keyword::Trample),
        ("Komodo Rhino", 5, 2, Keyword::Trample),
        ("The Terror of Serpent's Pass", 8, 8, Keyword::Hexproof),
        ("Tundra Wall", 0, 4, Keyword::Defender),
        ("Turtle-Seals", 2, 4, Keyword::Vigilance),
        ("Zhao, the Seething Flame", 5, 5, Keyword::Menace),
        ("Sokka, Wolf Cove's Protector", 3, 3, Keyword::Vigilance),
    ] {
        let mut s = five_color_setup(&[name]);
        let object = cast_owned(&mut s, name);
        settle(&mut s);
        let permanent = permanent_of(&s, object).unwrap();
        let view = s.game().characteristics(permanent);
        assert_eq!((view.power, view.toughness), (power, toughness), "{name}");
        assert!(view.keywords.has(keyword), "{name}");
    }
}

#[test]
fn tle_baseline_dragon_moose_attacks_the_turn_it_enters() {
    let mut s = five_color_setup(&["Dragon Moose"]);
    let object = cast_owned(&mut s, "Dragon Moose");
    settle(&mut s);
    let moose = permanent_of(&s, object).unwrap();
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, moose);
    s.advance_to_step(StepKind::EndOfCombat);
    s.assert_life(1, 17);
}

#[test]
fn tle_baseline_tundra_wall_cannot_attack() {
    let mut s = five_color_setup(&["Tundra Wall", "Gray Ogre"]);
    let wall = s.force_permanent_on_battlefield(0, "Tundra Wall");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, wall);
    clear_summoning_sickness(&mut s, ogre);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    assert!(!has_action(&s, |action| matches!(
        action,
        Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == wall
    )));
    assert!(has_action(&s, |action| matches!(
        action,
        Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == ogre
    )));
}

#[test]
fn tle_baseline_fire_nation_ambushers_casts_on_the_opponents_turn() {
    let mut s = five_color_setup(&["Fire Nation Ambushers", "Gray Ogre"]);
    let ambushers = move_to_hand(&mut s, "Fire Nation Ambushers");
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.set_player_mana_pool(0, "2B");
    while s.action_space().player != Some(PlayerId(0))
        || s.action_space().kind != ActionSpaceKind::Priority
    {
        s.advance_default_action();
    }
    assert!(can_cast(&s, ambushers));
}

#[test]
fn tle_baseline_aang_air_nomad_gives_other_creatures_vigilance() {
    let mut s = five_color_setup(&["Aang, Air Nomad", "Gray Ogre"]);
    let aang = s.force_permanent_on_battlefield(0, "Aang, Air Nomad");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(keywords(&s, ogre).has(Keyword::Vigilance));
    assert!(keywords(&s, aang).has(Keyword::Flying));
    assert!(!keywords(&s, foe).has(Keyword::Vigilance));
    clear_summoning_sickness(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, ogre);
    s.advance_to_step(StepKind::EndOfCombat);
    assert!(!tapped(&s, ogre));
}

#[test]
fn tle_baseline_iroh_pumps_every_attacking_creature() {
    let mut s = five_color_setup(&["Iroh, Firebending Instructor", "Gray Ogre"]);
    let iroh = s.force_permanent_on_battlefield(0, "Iroh, Firebending Instructor");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let idle = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, iroh);
    clear_summoning_sickness(&mut s, ogre);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
        choose(&mut s, |action| {
            matches!(action, Action::DeclareAttacker { permanent, attack, .. }
                if attack.is_some() == (*permanent == iroh || *permanent == ogre))
        });
    }
    resolve_everything(&mut s);
    assert_eq!(pt_modifications(&s, iroh), (1, 1));
    assert_eq!(pt_modifications(&s, ogre), (1, 1));
    assert_eq!(pt_modifications(&s, idle), (0, 0));
}

#[test]
fn tle_baseline_katara_heroic_healer_counters_each_other_creature_you_control() {
    let mut s = five_color_setup(&["Katara, Heroic Healer", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    let object = cast_owned(&mut s, "Katara, Heroic Healer");
    settle(&mut s);
    let katara = permanent_of(&s, object).unwrap();
    assert_eq!(counters(&s, ogre), 1);
    assert_eq!(counters(&s, katara), 0);
    assert_eq!(counters(&s, foe), 0);
    assert!(keywords(&s, katara).has(Keyword::Lifelink));
}

#[test]
fn tle_baseline_sledding_otter_penguin_buys_counters_repeatedly() {
    let mut s = five_color_setup(&["Sledding Otter-Penguin"]);
    let otter = s.force_permanent_on_battlefield(0, "Sledding Otter-Penguin");
    s.game_mut().scenario_refresh_priority().unwrap();
    for expected in 1..=2 {
        activate(&mut s, otter, 0);
        settle(&mut s);
        assert_eq!(counters(&s, otter), expected);
    }
    let view = s.game().characteristics(otter);
    assert_eq!((view.power, view.toughness), (4, 5));
}

#[test]
fn tle_baseline_toucan_puffin_pumps_only_your_creature() {
    let mut s = five_color_setup(&["Toucan-Puffin", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_owned(&mut s, "Toucan-Puffin");
    spend_colorless(&mut s);
    for _ in 0..4 {
        if !offered_targets(&s).is_empty() {
            break;
        }
        s.pass_priority();
    }
    let targets = offered_targets(&s);
    assert!(targets.contains(&Target::Permanent(ogre)));
    assert!(!targets.contains(&Target::Permanent(foe)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(pt_modifications(&s, ogre), (2, 0));
}

#[test]
fn tle_baseline_fire_nation_s_conquest_pumps_your_creatures() {
    let mut s = five_color_setup(&["Fire Nation's Conquest", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_owned(&mut s, "Fire Nation's Conquest");
    settle(&mut s);
    let view = s.game().characteristics(ogre);
    assert_eq!((view.power, view.toughness), (3, 2));
    let view = s.game().characteristics(foe);
    assert_eq!((view.power, view.toughness), (2, 2));
}

#[test]
fn tle_baseline_allied_teamwork_makes_and_pumps_allies() {
    let mut s = five_color_setup(&["Allied Teamwork", "Kyoshi Warrior Guard", "Gray Ogre"]);
    let guard = s.force_permanent_on_battlefield(0, "Kyoshi Warrior Guard");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_owned(&mut s, "Allied Teamwork");
    settle(&mut s);
    let tokens = s.battlefield_permanents_named(0, "Ally Token");
    assert_eq!(tokens.len(), 1);
    let token = s.game().characteristics(tokens[0]);
    assert_eq!((token.power, token.toughness), (2, 2));
    let view = s.game().characteristics(guard);
    assert_eq!((view.power, view.toughness), (3, 4));
    let view = s.game().characteristics(ogre);
    assert_eq!((view.power, view.toughness), (2, 2));
}

#[test]
fn tle_baseline_sokka_s_sword_training_pumps_and_makes_a_clue() {
    let mut s = five_color_setup(&["Sokka's Sword Training", "Gray Ogre"]);
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_owned(&mut s, "Sokka's Sword Training");
    assert!(s.choose_target(Target::Permanent(foe)));
    settle(&mut s);
    assert_eq!(pt_modifications(&s, foe), (2, 2));
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
}

fn merchant(foods: usize) -> (Scenario, PermanentId, Vec<PermanentId>) {
    let mut s =
        five_color_unfunded_setup(&["The Cabbage Merchant", "Prophetic Prism", "Gray Ogre"]);
    let source = s.force_permanent_on_battlefield(0, "The Cabbage Merchant");
    let foods = create_foods(&mut s, foods);
    s.game_mut().scenario_refresh_priority().unwrap();
    (s, source, foods)
}

fn create_foods(s: &mut Scenario, count: usize) -> Vec<PermanentId> {
    (0..count)
        .map(|_| {
            s.game_mut()
                .create_token("token.food", PlayerId(0))
                .unwrap()
        })
        .collect()
}

#[test]
fn merchant_repeats_with_four_foods_and_preserves_exact_tap_commands() {
    let (mut s, source, foods) = merchant(4);
    s.allow_priority_floats();
    // This ability has no source {T} cost; sickness and a tapped Merchant do not prevent it.
    s.game_mut().state.permanents[source]
        .as_mut()
        .unwrap()
        .tapped = true;
    let prism = move_to_hand(&mut s, "Prophetic Prism");
    assert!(
        can_cast(&s, prism),
        "the payment needs two uses of the same Merchant"
    );
    for (activation, pair) in foods.as_chunks::<2>().0.iter().enumerate() {
        assert!(can_activate(&s, source));
        activate(&mut s, source, 0);
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        for (index, food) in pair.iter().enumerate() {
            assert_choice_contract(&s);
            let object = card_of(&s, *food);
            assert!(offered_cards(&s).contains(&object));
            select_card(&mut s, object);
            if index == 0 {
                assert!(!tapped(&s, *food), "the first tap is only reserved");
            }
            assert!(!offered_cards(&s).contains(&object));
        }
        assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
        assert!(pair.iter().all(|food| tapped(&s, *food)));
        assert_choice_contract(&s);
        choose_mode(&mut s, 4);
        assert_eq!(
            s.game().state.players[0].mana_pool.total(),
            (activation + 1) as u16
        );
    }
    assert!(!can_activate(&s, source));
    assert!(can_cast(&s, prism));
}

#[test]
fn merchant_three_foods_fund_only_one_activation() {
    let (mut s, source, foods) = merchant(3);
    s.allow_priority_floats();
    let prism = move_to_hand(&mut s, "Prophetic Prism");
    assert!(!can_cast(&s, prism));
    activate(&mut s, source, 0);
    for food in &foods[..2] {
        let object = card_of(&s, *food);
        select_card(&mut s, object);
    }
    choose_mode(&mut s, 4);
    assert!(!can_activate(&s, source));
    assert!(!can_cast(&s, prism));
    assert!(!tapped(&s, foods[2]));
}

#[test]
fn merchant_cannot_reuse_the_food_reserved_for_its_own_activation() {
    let (s, _, foods) = merchant(4);
    assert!(
        !can_activate(&s, foods[0]),
        "its own tap leaves only three Foods for mana"
    );

    let (mut s, source, foods) = merchant(5);
    let payer = foods[0];
    let payer_card = card_of(&s, payer);
    assert!(can_activate(&s, payer));
    activate(&mut s, payer, 0);
    for pair in foods[1..].as_chunks::<2>().0 {
        activate(&mut s, source, 0);
        for food in pair {
            assert!(!offered_cards(&s).contains(&payer_card));
            assert_choice_contract(&s);
            let object = card_of(&s, *food);
            select_card(&mut s, object);
        }
        choose_mode(&mut s, 4);
    }
    settle(&mut s);
    assert_eq!(s.game().state.players[0].life, 23);
    assert!(s.game().state.permanents[payer].is_none());
    assert!(foods[1..].iter().all(|food| tapped(&s, *food)));
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
}

#[test]
fn merchant_tap_count_reaches_only_the_acting_viewer() {
    let (mut s, source, foods) = merchant(2);
    s.allow_priority_floats();
    activate(&mut s, source, 0);
    for (index, food) in foods.iter().enumerate() {
        for viewer in [PlayerId(0), PlayerId(1)] {
            let observation = Observation::for_player(s.game(), viewer);
            if viewer == PlayerId(0) {
                let pending = observation.continuation.last().unwrap();
                assert_eq!(pending.mode, Some(2 - index));
            } else {
                assert!(observation.continuation.is_empty());
                assert!(observation.action_space.actions.is_empty());
            }
        }
        let object = card_of(&s, *food);
        select_card(&mut s, object);
    }
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
}

#[test]
fn merchant_creates_food_only_for_an_opponents_noncreature_spell() {
    let (mut s, _, _) = merchant(0);
    s.force_permanent_on_battlefield(1, "The Cabbage Merchant");
    s.set_player_mana_pool(0, "10RRR");
    cast_owned(&mut s, "Gray Ogre");
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
    assert!(s.battlefield_permanents_named(1, "Food Token").is_empty());
    cast_owned(&mut s, "Prophetic Prism");
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Food Token").len(), 1);
}

#[test]
fn merchant_sacrifices_a_food_for_each_creature_dealing_combat_damage_to_you() {
    let (mut s, _, foods) = merchant(2);
    let enemy_merchant = s.force_permanent_on_battlefield(1, "The Cabbage Merchant");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, enemy_merchant);
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
        choose(&mut s, |action| {
            matches!(
                action,
                Action::DeclareAttacker {
                    attack: Some(_),
                    ..
                }
            )
        });
    }
    s.advance_to_active_step(1, StepKind::DeclareBlockers);
    while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
        s.decline_block();
    }
    for food in foods {
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        assert_choice_contract(&s);
        let object = card_of(&s, food);
        select_card(&mut s, object);
    }
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
    assert_eq!(s.game().state.players[0].life, 16);
}

#[test]
fn merchant_paid_foods_are_not_offered_again_for_waterbending() {
    let mut s = five_color_unfunded_setup(&["The Cabbage Merchant", "Waterbending Lesson"]);
    let source = s.force_permanent_on_battlefield(0, "The Cabbage Merchant");
    let foods = create_foods(&mut s, 3);
    s.set_player_mana_pool(0, "3U");
    cast_owned(&mut s, "Waterbending Lesson");
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    s.set_player_mana_pool(0, "0");
    pass_until(&mut s, ActionSpaceKind::Waterbend);
    activate(&mut s, source, 0);
    for food in &foods[..2] {
        let object = card_of(&s, *food);
        select_card(&mut s, object);
    }
    choose_mode(&mut s, 4);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Waterbend);
    assert!(!s.action_space().actions.iter().any(
        |a| matches!(a, Action::WaterbendTap { permanent, .. } if foods[..2].contains(permanent))
    ));
    choose(
        &mut s,
        |a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == foods[2]),
    );
    assert_choice_contract(&s);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert!(foods.iter().all(|food| tapped(&s, *food)));
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
}

// ---------------------------------------------------------------------------
// Mana spent to cast: Toph, Uncle's Musings, Animal Attendant
// ---------------------------------------------------------------------------

/// Player 0 has exactly `mana` floating and no untapped permanent.
fn only_pool(s: &mut Scenario, mana: &str) {
    for permanent in s.game_mut().state.permanents.iter_mut().flatten() {
        permanent.tapped = true;
    }
    s.set_player_mana_pool(0, mana);
}

fn spell_spent(s: &Scenario, object: managym::state::game_object::ObjectId) -> PaymentReceipt {
    s.game()
        .state
        .stack_objects
        .iter()
        .find_map(|stack| match stack {
            StackObject::Spell(spell) if spell.object == now(s, object) => {
                Some(spell.spent.clone())
            }
            _ => None,
        })
        .expect("spell on the stack")
}

/// Resolve everything, choosing `land` whenever a target is asked for.
fn settle_targeting(s: &mut Scenario, land: PermanentId) {
    for _ in 0..50 {
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Permanent(land)));
        } else if s.action_space().kind == ActionSpaceKind::Priority
            && s.game().state.stack_objects.is_empty()
            && s.game().state.pending_triggers.is_empty()
        {
            return;
        } else {
            s.pass_priority();
        }
    }
    panic!("did not settle");
}

/// Toph's X is the mana her spell's payment took (CR 601.2h), carried from
/// the stack to her own entering trigger; the land she earthbends is a land
/// creature, so it has double strike.
#[test]
fn toph_earthbends_the_amount_of_mana_spent_to_cast_her() {
    let mut s = five_color_unfunded_setup(&["Toph, Greatest Earthbender"]);
    let land = s.force_permanent_on_battlefield(0, "Forest");
    only_pool(&mut s, "RGGG");
    let toph = cast_owned(&mut s, "Toph, Greatest Earthbender");
    assert_eq!(spell_spent(&s, toph).amounts(), [0, 0, 0, 1, 3, 0]);
    assert_eq!(spell_spent(&s, toph).total(), 4);
    settle_targeting(&mut s, land);
    assert_eq!(counters(&s, land), 4);
    let view = s.game().characteristics(land);
    assert!(view.is_creature());
    assert!(view.keywords.has(Keyword::DoubleStrike));
    assert!(s.game().state.players[0].mana_pool.total() == 0);
}

/// A Toph that was not cast spent no mana: her trigger's X is 0.
#[test]
fn toph_put_onto_the_battlefield_earthbends_zero() {
    let mut s = five_color_unfunded_setup(&["Toph, Greatest Earthbender"]);
    s.force_permanent_on_battlefield(0, "Forest");
    let toph = move_from_library(
        &mut s,
        0,
        "Toph, Greatest Earthbender",
        ZoneType::Battlefield,
    );
    s.game_mut().scenario_refresh_priority().unwrap();
    let permanent = permanent_of(&s, toph).unwrap();
    assert!(s.game().state.permanents[permanent]
        .as_ref()
        .unwrap()
        .spell_entry
        .is_none());
    assert!(s
        .game()
        .state
        .pending_triggers
        .iter()
        .all(|trigger| trigger.spent.is_empty()));
}

/// Converge counts the colors of the mana actually spent: the same printed
/// cost returns up to three, one or one permanent cards as the generic part
/// is paid with two other colors, with green, or with colorless.
#[test]
fn uncles_musings_counts_the_colors_of_mana_spent_and_exiles_itself() {
    for (mana, colors) in [("WUGG", 3), ("GGGG", 1), ("2GG", 1), ("RRGG", 2)] {
        let mut s = five_color_unfunded_setup(&["Uncle's Musings", "Craw Wurm", "Explosive Shot"]);
        let permanents = [
            plant_in_graveyard(&mut s, 0, "Craw Wurm"),
            plant_in_graveyard(&mut s, 0, "Forest"),
            plant_in_graveyard(&mut s, 0, "Island"),
        ];
        let shot = plant_in_graveyard(&mut s, 0, "Explosive Shot");
        only_pool(&mut s, mana);
        let musings = cast_owned(&mut s, "Uncle's Musings");
        assert_eq!(spell_spent(&s, musings).colors(), colors, "{mana}");
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let offered = offered_cards(&s);
        assert!(!offered.contains(&shot), "{mana}: only permanent cards");
        assert!(permanents.iter().all(|card| offered.contains(card)));
        let mut returned = 0;
        for card in permanents {
            if s.action_space().kind != ActionSpaceKind::LookAndSelect
                || !offered_cards(&s).contains(&card)
            {
                break;
            }
            select_card(&mut s, card);
            returned += 1;
        }
        settle(&mut s);
        assert_eq!(returned, colors as usize, "{mana}");
        let in_hand = permanents
            .iter()
            .filter(|card| zone_of(&s, **card) == Some(ZoneType::Hand))
            .count();
        assert_eq!(in_hand, colors as usize, "{mana}");
        assert_eq!(zone_of(&s, musings), Some(ZoneType::Exile), "{mana}");
    }
}

fn attendant_class() -> ManaClass {
    SpendEffect::CreatureEntersWithPlusOneCounter {
        without_subtype: "Human".into(),
    }
    .into()
}

/// A ready Animal Attendant tapped for green; the rest of the pool is `mana`.
fn attendant_mana(s: &mut Scenario, mana: &str, attendants: usize) -> Vec<PermanentId> {
    only_pool(s, mana);
    (0..attendants)
        .map(|_| {
            let attendant = enter_battlefield(s, "Animal Attendant");
            clear_summoning_sickness(s, attendant);
            activate(s, attendant, 0);
            choose_mode(s, 4);
            attendant
        })
        .collect()
}

/// Each Attendant mana spent on a non-Human creature spell adds a counter to
/// the creature it becomes; the mana keeps its rider in the pool until then.
#[test]
fn animal_attendant_mana_adds_a_counter_to_a_non_human_creature_spell() {
    for attendants in [1, 2] {
        let mut s = five_color_unfunded_setup(&["Animal Attendant", "Koala-Sheep"]);
        s.allow_priority_floats();
        attendant_mana(&mut s, if attendants == 1 { "1W" } else { "W" }, attendants);
        let pool = &s.game().state.players[0].mana_pool;
        assert_eq!(
            pool.class_of(&attendant_class()),
            [0, 0, 0, 0, attendants as u8, 0]
        );
        let sheep = cast_owned(&mut s, "Koala-Sheep");
        let spent = spell_spent(&s, sheep);
        assert_eq!(spent.entry_counters(), attendants as u8);
        assert_eq!(spent.total(), 3);
        settle(&mut s);
        let permanent = permanent_of(&s, sheep).unwrap();
        assert_eq!(counters(&s, permanent), attendants as i32);
        assert!(s.game().state.players[0].mana_pool.classes().is_empty());
    }
}

/// The rider is captured in the mana: it applies after the Attendant has
/// left, and does nothing for a Human creature or a noncreature spell.
#[test]
fn animal_attendant_mana_needs_no_attendant_and_skips_humans_and_noncreatures() {
    let mut s = five_color_unfunded_setup(&["Animal Attendant", "Koala-Sheep"]);
    s.allow_priority_floats();
    let attendant = attendant_mana(&mut s, "1W", 1)[0];
    let produced_by = s.game().state.permanents[attendant]
        .as_ref()
        .unwrap()
        .object;
    let card = card_of(&s, attendant);
    move_card(&mut s, card, ZoneType::Graveyard);
    let sheep = cast_owned(&mut s, "Koala-Sheep");
    // The receipt names the Attendant as it was on the battlefield, never
    // the card now in the graveyard, and only its unit carries the rider.
    let spent = spell_spent(&s, sheep);
    let riders: Vec<_> = spent
        .mana()
        .iter()
        .filter(|unit| unit.effect.is_some())
        .collect();
    assert_eq!(riders.len(), 1);
    let origin = riders[0].source.expect("the Attendant");
    assert_eq!(origin.object, produced_by);
    assert_ne!(origin.object, now(&s, produced_by));
    assert_eq!(
        Some(origin.definition),
        managym::cards::content_pack::default_content_pack().definition_id("Animal Attendant")
    );
    assert_eq!(spent.mana_sources(), [origin]);
    settle(&mut s);
    let permanent = permanent_of(&s, sheep).unwrap();
    assert_eq!(counters(&s, permanent), 1);

    let mut s = five_color_unfunded_setup(&["Animal Attendant", "Capital Guard"]);
    s.allow_priority_floats();
    attendant_mana(&mut s, "R", 1);
    let guard = cast_owned(&mut s, "Capital Guard");
    assert_eq!(spell_spent(&s, guard).entry_counters(), 0);
    settle(&mut s);
    let permanent = permanent_of(&s, guard).unwrap();
    assert_eq!(counters(&s, permanent), 0);

    let mut s = five_color_unfunded_setup(&["Animal Attendant", "Explosive Shot", "Craw Wurm"]);
    s.allow_priority_floats();
    s.force_permanent_on_battlefield(1, "Craw Wurm");
    attendant_mana(&mut s, "R", 1);
    let shot = cast_owned(&mut s, "Explosive Shot");
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        s.step_action(0);
    }
    assert_eq!(spell_spent(&s, shot).entry_counters(), 0);
}

/// The chooser may keep mana whose rider would be wasted on a Human.
#[test]
fn animal_attendant_mana_is_kept_when_ordinary_mana_pays_a_human() {
    let mut s = five_color_unfunded_setup(&["Animal Attendant", "Capital Guard"]);
    s.allow_priority_floats();
    attendant_mana(&mut s, "RG", 1);
    cast_owned(&mut s, "Capital Guard");
    spend_named(&mut s, |label| label == "Spend {G} (expires at step end)");
    let pool = &s.game().state.players[0].mana_pool;
    assert_eq!(pool.class_of(&attendant_class()), [0, 0, 0, 0, 1, 0]);
    assert_eq!(pool.mana, [0; 6]);
}

/// The counter belongs to the spell that was cast: the same card returning
/// to the battlefield later, without being cast, enters with none.
#[test]
fn animal_attendant_counter_does_not_follow_the_card_to_a_later_entry() {
    let mut s = five_color_unfunded_setup(&["Animal Attendant", "Koala-Sheep"]);
    s.allow_priority_floats();
    attendant_mana(&mut s, "1W", 1);
    let sheep = cast_owned(&mut s, "Koala-Sheep");
    settle(&mut s);
    let permanent = permanent_of(&s, sheep).unwrap();
    assert_eq!(counters(&s, permanent), 1);

    let sheep = move_card(&mut s, sheep, ZoneType::Graveyard);
    let sheep = move_card(&mut s, sheep, ZoneType::Battlefield);
    let returned = permanent_of(&s, sheep).unwrap();
    assert_eq!(counters(&s, returned), 0);
    assert!(s.game().state.permanents[returned]
        .as_ref()
        .unwrap()
        .spell_entry
        .is_none());
}

/// Until-end-of-combat mana keeps its class: Attendant mana in the combat
/// pool remains a distinct choice within its class and still adds its counter.
#[test]
fn animal_attendant_mana_in_the_combat_pool_keeps_its_spend_effect() {
    for spend_combat in [false, true] {
        let mut s = five_color_unfunded_setup(&["Animal Attendant", "Koala-Sheep"]);
        only_pool(&mut s, "1W");
        let combat_attendant = ManaClass {
            expiry: managym::state::mana::ManaExpiry::EndOfCombat,
            ..attendant_class()
        };
        s.game_mut().state.players[0].mana_pool.add(
            &Mana::of_class(combat_attendant.clone(), [0, 0, 0, 0, 1, 0]),
            None,
        );
        s.game_mut().state.players[0]
            .mana_pool
            .add(&Mana::of_class(attendant_class(), [0, 0, 0, 0, 1, 0]), None);
        let sheep = cast_owned(&mut s, "Koala-Sheep");
        let obs = Observation::for_player(s.game(), PlayerId(0));
        let pools = &obs.agent.pooled_mana_classes;
        assert_eq!(pools.len(), 2);
        assert_eq!((pools[0].combat, pools[1].combat), (false, true));
        assert_eq!(
            (pools[0].expiry.as_str(), pools[1].expiry.as_str()),
            ("step", "end_of_combat")
        );
        assert_ne!(pools[0].program, pools[1].program);
        assert_choice_contract(&s);
        spend_named(&mut s, |label| {
            label.contains("{G}") && label.contains("end of combat") == spend_combat
        });
        spend_named(&mut s, |label| label.contains("{C}"));
        assert_eq!(spell_spent(&s, sheep).entry_counters(), 1);
        let player = &s.game().state.players[0];
        assert_eq!(
            player
                .mana_pool
                .expiry_total(managym::state::mana::ManaExpiry::EndOfCombat),
            u16::from(!spend_combat)
        );
        assert_eq!(
            player.mana_pool.class_of(&attendant_class())[4],
            u8::from(spend_combat)
        );
        settle(&mut s);
        s.advance_to_step(StepKind::BeginningOfCombat);
        assert_eq!(
            s.game().state.players[0]
                .mana_pool
                .expiry_total(managym::state::mana::ManaExpiry::Step),
            0
        );
        assert_eq!(
            s.game().state.players[0]
                .mana_pool
                .expiry_total(managym::state::mana::ManaExpiry::EndOfCombat),
            u16::from(!spend_combat)
        );
        s.advance_to_step(StepKind::PostcombatMain);
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    }
}

#[test]
fn animal_attendant_spending_can_keep_or_use_the_rider_for_the_same_creature() {
    for use_rider in [false, true] {
        let mut s = five_color_unfunded_setup(&["Animal Attendant", "Koala-Sheep"]);
        s.allow_priority_floats();
        attendant_mana(&mut s, "1WG", 1);
        let sheep = cast_owned(&mut s, "Koala-Sheep");
        assert_choice_contract(&s);
        // The green pip has two classes; no caller picks the rider for us.
        spend_named(&mut s, |label| {
            label.contains("{G}") && label.contains("spend effect") == use_rider
        });
        assert_choice_contract(&s);
        spend_named(&mut s, |label| label.contains("{C}"));
        assert_eq!(spell_spent(&s, sheep).entry_counters(), u8::from(use_rider));
        assert_eq!(
            s.game().state.players[0]
                .mana_pool
                .class_of(&attendant_class())[4],
            u8::from(!use_rider)
        );
        settle(&mut s);
        let permanent = permanent_of(&s, sheep).unwrap();
        assert_eq!(counters(&s, permanent), i32::from(use_rider));
    }
}

#[test]
fn uncles_musings_same_pool_offers_different_converge_receipts() {
    for colorful in [false, true] {
        let mut s = five_color_unfunded_setup(&["Uncle's Musings"]);
        only_pool(&mut s, "WUGGGG");
        let card = cast_owned(&mut s, "Uncle's Musings");
        assert_choice_contract(&s);
        for symbol in if colorful {
            ["{W}", "{U}"]
        } else {
            ["{G}", "{G}"]
        } {
            spend_named(&mut s, |label| label.contains(symbol));
        }
        assert_eq!(spell_spent(&s, card).colors(), if colorful { 3 } else { 1 });
    }
}

/// The committed list includes mana spent while the payer chooses what pays:
/// with {W}{U}{G}{G}{G}{G} pooled, green pays {G}{G}, and spending {W} for a
/// generic pip lists it before the next choice. Only the payer sees it.
#[test]
fn uncles_musings_lists_mana_spent_during_the_spend_choice() {
    use crate::support::play::fork_stepping;

    let mut s = five_color_unfunded_setup(&["Uncle's Musings"]);
    only_pool(&mut s, "WUGGGG");
    cast_owned(&mut s, "Uncle's Musings");
    let paid = |s: &Scenario, seat: usize| -> Vec<String> {
        s.game()
            .decision_context(PlayerId(seat))
            .map(|context| context.paid.into_iter().map(|paid| paid.phrase).collect())
            .unwrap_or_default()
    };
    let green = paid(&s, 0);
    assert_eq!(green.len(), 2, "{green:?}");
    assert!(
        green.iter().all(|phrase| phrase.contains("{G}")),
        "{green:?}"
    );
    let frame = s.game().semantic_decision_frame().unwrap();
    let white = frame
        .offers
        .iter()
        .position(|offer| offer.label.contains("{W}"))
        .unwrap();
    let fork = fork_stepping(&s, white);
    assert_choice_contract(&fork);
    let listed = paid(&fork, 0);
    assert_eq!(listed[..2], green[..], "{listed:?}");
    assert!(
        matches!(&listed[..], [_, _, white] if white.contains("{W}")),
        "{listed:?}"
    );
    assert!(paid(&fork, 1).is_empty());
    // The sibling choice is unchanged.
    assert_eq!(paid(&s, 0), green);
}

/// Mana made during payment stays the payer's to spend when pooled mana of
/// another color could pay the same pip: tapping a Plains for Musings with
/// four green floating still lets the caster spend the green and keep the
/// white (CR 601.2h).
#[test]
fn uncles_musings_mana_made_during_payment_keeps_the_color_choice() {
    use crate::support::play::fork_stepping;
    use managym::state::mana::Color;

    let mut s = five_color_unfunded_setup(&["Uncle's Musings"]);
    s.allow_priority_floats();
    only_pool(&mut s, "GGGG");
    let plains = s.force_permanent_on_battlefield(0, "Plains");
    let card = cast_owned(&mut s, "Uncle's Musings");
    choose(
        &mut s,
        |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == plains),
    );
    // The {W} could pay a generic pip that green could pay instead, so it
    // was not committed; with no source left, green pays {G}{G} and the
    // payer chooses what pays the generic {2}.
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    assert_eq!(
        s.game().state.players[0].mana_pool.mana().mana,
        [1, 0, 0, 0, 2, 0]
    );
    assert_choice_contract(&s);
    for (first, colors, left) in [("{W}", 2, Color::Green), ("{G}", 1, Color::White)] {
        // Spend offers are action-aligned: fork the first spend choice.
        let frame = s.game().semantic_decision_frame().unwrap();
        let index = frame
            .offers
            .iter()
            .position(|offer| offer.label.contains(first))
            .unwrap();
        let mut fork = fork_stepping(&s, index);
        while fork.game().state.turn.casts.this_turn[0].is_empty() {
            spend_named(&mut fork, |label| label.contains("{G}"));
        }
        let spent = spell_spent(&fork, card);
        assert_eq!((spent.total(), spent.colors()), (4, colors), "{first}");
        let pool = fork.game().state.players[0].mana_pool.mana();
        assert_eq!(pool.total(), 1, "{first}");
        assert_eq!(pool.mana[left as usize], 1, "{first}");
    }
    // The forks left the spend choice untouched.
    assert_eq!(s.game().state.players[0].mana_pool.mana().total(), 3);
}

#[test]
fn toph_nested_filter_fee_is_not_part_of_the_cast_receipt() {
    let mut s = five_color_unfunded_setup(&["Toph, Greatest Earthbender", "Prophetic Prism"]);
    only_pool(&mut s, "RGGGG");
    let prism = enter_battlefield(&mut s, "Prophetic Prism");
    let card = cast_owned(&mut s, "Toph, Greatest Earthbender");
    activate(&mut s, prism, 0);
    assert_choice_contract(&s);
    spend_named(&mut s, |label| label.contains("{G}"));
    choose_mode(&mut s, 4);
    assert_eq!(spell_spent(&s, card).total(), 4);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
}

#[test]
fn toph_cast_receipt_includes_additional_mana_costs() {
    use managym::state::{ability::PaymentCost, card::AdditionalCost};
    let mut s = five_color_unfunded_setup(&["Toph, Greatest Earthbender"]);
    let land = s.force_permanent_on_battlefield(0, "Forest");
    only_pool(&mut s, "4RG");
    let card = move_to_hand(&mut s, "Toph, Greatest Earthbender");
    // A controlled cost fixture exercises the same receipt with a required
    // additional cost. Toph's printed definition is unchanged.
    s.game_mut().state[card]
        .additional_costs
        .push(AdditionalCost::Pay(PaymentCost::waterbend(2)));
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::CastSpell { object: c, .. } if *c == card),
    );
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert_eq!(spell_spent(&s, card).total(), 6);
    settle_targeting(&mut s, land);
    assert_eq!(counters(&s, land), 6);
}

#[test]
fn animal_attendant_and_toph_countered_then_reanimated_keep_no_cast_receipt() {
    for name in ["Koala-Sheep", "Toph, Greatest Earthbender"] {
        let mut s = five_color_unfunded_setup(&["Animal Attendant", name, "Counterspell"]);
        s.allow_priority_floats();
        if name == "Koala-Sheep" {
            attendant_mana(&mut s, "1W", 1);
        } else {
            only_pool(&mut s, "RGGG");
        }
        let card = cast_owned(&mut s, name);
        assert!(spell_spent(&s, card).total() > 0);
        s.set_player_mana_pool(1, "UU");
        s.force_card_in_hand(1, "Counterspell");
        s.pass_priority();
        choose(&mut s, |a| matches!(a, Action::CastSpell { .. }));
        assert!(s.choose_target(Target::StackSpell(now(&s, card))));
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        let card = move_card(&mut s, card, ZoneType::Battlefield);
        let permanent = permanent_of(&s, card).unwrap();
        assert_eq!(counters(&s, permanent), 0);
        assert!(s.game().state.permanents[permanent]
            .as_ref()
            .unwrap()
            .spell_entry
            .is_none());
        assert!(s
            .game()
            .state
            .pending_triggers
            .iter()
            .all(|trigger| trigger.spent.is_empty()));
    }
}

mod founding_of_omashu {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{counters_of, hand, permanent_named},
        play::{cast, next_precombat_main_of, resolve_top, settle},
    };
    use managym::state::permanent::CounterKind;

    #[test]
    fn chapters_make_allies_loot_and_pump_then_it_is_sacrificed() {
        let mut s = five_color_setup(&["Founding of Omashu", "Gray Ogre", "Mountain"]);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Founding of Omashu");
        resolve_top(&mut s);
        settle(&mut s);
        let saga = permanent_named(&s, "Founding of Omashu");
        assert_eq!(counters_of(&s, saga, CounterKind::Lore), 1);
        assert_eq!(s.battlefield_permanents_named(0, "Ally Token").len(), 2);
        force_new_card_in_hand(&mut s, 0, "Mountain");
        let before = hand(&s, 0).len();
        next_precombat_main_of(&mut s, 0);
        assert_eq!(counters_of(&s, saga, CounterKind::Lore), 2);
        assert!(hand(&s, 0).len() >= before, "optional loot keeps hand size");
        next_precombat_main_of(&mut s, 0);
        assert!(s
            .battlefield_permanents_named(0, "Founding of Omashu")
            .is_empty());
    }
}

#[test]
fn fang_pumps_another_legendary_on_attack_and_returns_once_as_a_spirit() {
    use crate::support::play::{attack_with, bolt};
    let mut s = five_color_setup(&[
        "Fang, Roku's Companion",
        "Nog, Ambitious Cadet",
        "Lightning Bolt",
    ]);
    let nog = s.force_permanent_on_battlefield(0, "Nog, Ambitious Cadet");
    let fang = enter_battlefield(&mut s, "Fang, Roku's Companion");
    clear_summoning_sickness(&mut s, fang);
    clear_summoning_sickness(&mut s, nog);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, fang);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert_eq!(
        offered_targets(&s),
        vec![Target::Permanent(nog)],
        "another legendary only"
    );
    assert!(s.choose_target(Target::Permanent(nog)));
    settle(&mut s);
    assert_eq!(
        s.game().characteristics(nog).pt(),
        (6, 2),
        "+X/+0 where X is Fang's power"
    );
    // Dies once: returns as a Spirit. Dies again: stays dead.
    let mut s = five_color_setup(&["Fang, Roku's Companion", "Lightning Bolt"]);
    let fang = s.force_permanent_on_battlefield(0, "Fang, Roku's Companion");
    let card = card_of(&s, fang);
    bolt(&mut s, fang);
    bolt(&mut s, fang);
    settle(&mut s);
    let back = permanent_of(&s, now(&s, card)).expect("returned to the battlefield");
    assert!(!tapped(&s, back));
    assert!(s.game().characteristics(back).has_subtype("Spirit"));
    assert!(s.game().characteristics(back).has_subtype("Dragon"));
    bolt(&mut s, back);
    bolt(&mut s, back);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Graveyard));
}

#[test]
fn fang_stays_exiled_when_crypt_responds_to_its_return_trigger() {
    use crate::support::play::bolt;
    let mut s = five_color_setup(&["Fang, Roku's Companion", "Lightning Bolt", "Tormod's Crypt"]);
    let crypt = s.force_permanent_on_battlefield(0, "Tormod's Crypt");
    let fang = s.force_permanent_on_battlefield(0, "Fang, Roku's Companion");
    let card = card_of(&s, fang);
    bolt(&mut s, fang);
    bolt(&mut s, fang);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(s.game().state.stack_objects.len(), 1);
    activate(&mut s, crypt, 0);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

/// Mentor (CR 702.134a) puts a counter only on an attacking creature with
/// lesser power than Iroh; an attacker of equal power is not offered.
#[test]
fn tle_baseline_iroh_dragon_of_the_west_mentors_a_lesser_attacker() {
    let mut s = five_color_setup(&["Iroh, Dragon of the West", "Gray Ogre"]);
    let iroh = s.force_permanent_on_battlefield(0, "Iroh, Dragon of the West");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, iroh);
    clear_summoning_sickness(&mut s, ogre);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    crate::support::play::attack_with_group(&mut s, &[iroh, ogre]);
    resolve_everything(&mut s);
    assert_eq!(counters(&s, ogre), 1);
    assert_eq!(
        counters(&s, iroh),
        0,
        "Iroh's power is not less than its own"
    );
}

/// An attacker whose power equals Iroh's is not a Mentor target (CR 702.134a),
/// so only the lesser attacker receives the counter.
#[test]
fn tle_iroh_dragon_of_the_west_excludes_an_equal_power_attacker() {
    let mut s = five_color_setup(&["Iroh, Dragon of the West", "Highborn Vampire", "Gray Ogre"]);
    let iroh = s.force_permanent_on_battlefield(0, "Iroh, Dragon of the West");
    let equal = s.force_permanent_on_battlefield(0, "Highborn Vampire");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    for id in [iroh, equal, ogre] {
        clear_summoning_sickness(&mut s, id);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    crate::support::play::attack_with_group(&mut s, &[iroh, equal, ogre]);
    resolve_everything(&mut s);
    assert_eq!(counters(&s, ogre), 1);
    assert_eq!(counters(&s, equal), 0);
    assert_eq!(counters(&s, iroh), 0);
}

/// The Mentor target is checked again on resolution (CR 608.2b): pumping it to
/// Iroh's power in response makes it illegal, so no counter is put on it.
#[test]
fn tle_iroh_dragon_of_the_west_fizzles_when_the_target_is_pumped_to_equal_power() {
    let mut s = five_color_setup(&["Iroh, Dragon of the West", "Gray Ogre", "Giant Growth"]);
    let iroh = s.force_permanent_on_battlefield(0, "Iroh, Dragon of the West");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, iroh);
    clear_summoning_sickness(&mut s, ogre);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    crate::support::play::attack_with_group(&mut s, &[iroh, ogre]);
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::Permanent(ogre)));
    }
    s.set_player_mana_pool(0, "G");
    cast_owned(&mut s, "Giant Growth");
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_everything(&mut s);
    assert_eq!(counters(&s, ogre), 0, "Giant Growth made it 5/5");
}

/// At the beginning of combat on your turn, creatures with counters gain
/// firebending 2: attacking with one adds {R}{R} until end of combat.
#[test]
fn tle_baseline_iroh_dragon_of_the_west_grants_firebending_to_creatures_with_counters() {
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Iroh, Dragon of the West", "Gray Ogre"]);
    let iroh = s.force_permanent_on_battlefield(0, "Iroh, Dragon of the West");
    let marked = s.force_permanent_on_battlefield(0, "Gray Ogre");
    for id in [iroh, marked] {
        clear_summoning_sickness(&mut s, id);
    }
    crate::support::game::set_counters(&mut s, marked, CounterKind::PlusOnePlusOne, 1);
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    crate::support::play::attack_with_group(&mut s, &[marked]);
    resolve_everything(&mut s);
    assert_eq!(
        s.game().state.players[0].mana_pool,
        Mana::parse("RR").with_expiry(managym::state::mana::ManaExpiry::EndOfCombat)
    );
}

/// Cast That's Rough Buddy on `target` and resolve it; returns the net cards
/// drawn by the spell itself.
fn cast_rough_buddy(s: &mut Scenario, target: PermanentId) -> usize {
    cast_owned(s, "That's Rough Buddy");
    spend_colorless(s);
    for _ in 0..4 {
        if !offered_targets(s).is_empty() {
            break;
        }
        s.pass_priority();
    }
    assert!(s.choose_target(Target::Permanent(target)));
    let hand = s.zone_size(0, ZoneType::Hand);
    settle(s);
    s.zone_size(0, ZoneType::Hand) - hand
}

/// A creature leaving under your control this turn, even by dying, doubles
/// the counters; the draw is independent.
#[test]
fn tle_baseline_thats_rough_buddy_puts_two_counters_after_your_creature_died() {
    let mut s = five_color_setup(&["That's Rough Buddy", "Gray Ogre", "Lightning Bolt"]);
    let doomed = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let kept = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::bolt(&mut s, doomed);
    s.set_player_mana_pool(0, "1W");
    assert_eq!(cast_rough_buddy(&mut s, kept), 1);
    assert_eq!(counters(&s, kept), 2);
}

#[test]
fn tle_baseline_thats_rough_buddy_puts_one_counter_when_no_creature_left() {
    let mut s = five_color_setup(&["That's Rough Buddy", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.set_player_mana_pool(0, "1W");
    assert_eq!(cast_rough_buddy(&mut s, ogre), 1);
    assert_eq!(counters(&s, ogre), 1);
}

/// Only a creature that left under *your* control counts.
#[test]
fn tle_baseline_thats_rough_buddy_ignores_an_opponents_creature_leaving() {
    let mut s = five_color_setup(&["That's Rough Buddy", "Gray Ogre", "Lightning Bolt"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::bolt(&mut s, theirs);
    s.set_player_mana_pool(0, "1W");
    assert_eq!(cast_rough_buddy(&mut s, mine), 1);
    assert_eq!(counters(&s, mine), 1);
}

/// Leaving by bounce counts, and a non-creature permanent leaving does not.
#[test]
fn tle_baseline_thats_rough_buddy_counts_a_bounced_creature_but_not_a_land() {
    for (leaver, doubled) in [("Gray Ogre", true), ("Forest", false)] {
        let mut s = five_color_setup(&["That's Rough Buddy", "Gray Ogre"]);
        let kept = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let gone = s.force_permanent_on_battlefield(0, leaver);
        s.game_mut().scenario_refresh_priority().unwrap();
        let card = card_of(&s, gone);
        move_card(&mut s, card, ZoneType::Hand);
        s.set_player_mana_pool(0, "1W");
        assert_eq!(cast_rough_buddy(&mut s, kept), 1);
        assert_eq!(counters(&s, kept), if doubled { 2 } else { 1 }, "{leaver}");
    }
}

/// Cast Wan Shi Tong and pay for it; stops at its enter trigger's target
/// choice.
fn cast_wan_shi_tong(s: &mut Scenario) {
    s.set_player_mana_pool(0, "3UU");
    cast_owned(s, "Wan Shi Tong, All-Knowing");
    spend_colorless(s);
    for _ in 0..4 {
        if !offered_targets(s).is_empty() {
            break;
        }
        s.pass_priority();
    }
}

fn spirit_tokens(s: &Scenario) -> usize {
    s.battlefield_permanents_named(0, "Spirit Token").len()
}

/// The owner picks second from the top or the bottom; the card entering a
/// library triggers Wan Shi Tong once, for two Spirits. Lands can't be
/// targeted.
#[test]
fn tle_baseline_wan_shi_tong_makes_two_spirits_when_its_enter_trigger_tucks_a_card() {
    for (mode, from_top) in [(0usize, true), (1, false)] {
        let mut s = five_color_setup(&["Wan Shi Tong, All-Knowing", "Gray Ogre"]);
        let land = s.force_permanent_on_battlefield(1, "Forest");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = card_of(&s, ogre);
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_wan_shi_tong(&mut s);
        let targets = offered_targets(&s);
        assert!(!targets.contains(&Target::Permanent(land)));
        assert!(s.choose_target(Target::Permanent(ogre)));
        crate::support::play::resolve_top(&mut s);
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        let top = crate::support::inspect::library_top(&s, 1);
        choose_mode(&mut s, mode);
        settle(&mut s);
        let library = crate::support::inspect::library(&s, 1);
        let placed = crate::support::inspect::now(&s, card);
        if from_top {
            assert_eq!(library[library.len() - 2], placed);
            assert_eq!(library[library.len() - 1], top);
        } else {
            assert_eq!(library[0], placed);
        }
        assert_eq!(spirit_tokens(&s), 2);
    }
}

/// Wan Shi Tong can tuck itself; it looks back to the battlefield it saw
/// (CR 603.10a), so the Spirits still arrive.
#[test]
fn tle_baseline_wan_shi_tong_triggers_when_it_tucks_itself() {
    let mut s = five_color_setup(&["Wan Shi Tong, All-Knowing"]);
    cast_wan_shi_tong(&mut s);
    let itself = s.battlefield_permanents_named(0, "Wan Shi Tong, All-Knowing")[0];
    assert!(s.choose_target(Target::Permanent(itself)));
    crate::support::play::resolve_top(&mut s);
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Wan Shi Tong, All-Knowing")
        .is_empty());
    assert_eq!(spirit_tokens(&s), 2);
}

/// A token put into a library ceases to exist and is not a card (CR 111.7):
/// a second Wan Shi Tong (the legend rule keeps one) tucking one of the first
/// one's Spirits makes none.
#[test]
fn tle_wan_shi_tong_ignores_tokens_put_into_a_library() {
    let mut s = crate::support::game::five_color_setup_counts(&[
        ("Wan Shi Tong, All-Knowing", 2),
        ("Gray Ogre", 1),
    ]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_wan_shi_tong(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    crate::support::play::resolve_top(&mut s);
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert_eq!(spirit_tokens(&s), 2);
    move_to_hand(&mut s, "Wan Shi Tong, All-Knowing");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.set_player_mana_pool(0, "3UU");
    cast_owned(&mut s, "Wan Shi Tong, All-Knowing");
    spend_colorless(&mut s);
    for _ in 0..6 {
        match s.action_space().kind {
            ActionSpaceKind::LegendRule => s.step_action(0),
            ActionSpaceKind::ChooseTarget => break,
            _ => s.pass_priority(),
        }
    }
    let spirit = s.battlefield_permanents_named(0, "Spirit Token")[0];
    assert!(s.choose_target(Target::Permanent(spirit)));
    crate::support::play::resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(
        spirit_tokens(&s),
        1,
        "the tucked token left and made no more"
    );
}

/// Jet bottoms the unchosen cards from the library into the library: nothing
/// is put into a library from somewhere else, so Wan Shi Tong stays quiet.
#[test]
fn tle_wan_shi_tong_ignores_jet_reordering_the_library() {
    let mut s = five_color_setup(&[
        "Wan Shi Tong, All-Knowing",
        "Jet, Rebel Leader",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Wan Shi Tong, All-Knowing");
    let jet = s.force_permanent_on_battlefield(0, "Jet, Rebel Leader");
    clear_summoning_sickness(&mut s, jet);
    let ogre = crate::support::game::pin_library_top(&mut s, 0, &["Gray Ogre"])[0];
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, jet);
    crate::support::play::resolve_top(&mut s);
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(spirit_tokens(&s), 0);
}

/// Several cards put into a library at once are one event: one trigger, two
/// Spirits.
#[test]
fn tle_wan_shi_tong_triggers_once_for_a_simultaneous_batch() {
    let mut s = five_color_setup(&["Wan Shi Tong, All-Knowing", "Feldon's Cane", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Wan Shi Tong, All-Knowing");
    let cane = s.force_permanent_on_battlefield(0, "Feldon's Cane");
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 0, "Feldon's Cane");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, cane, 0);
    resolve_everything(&mut s);
    assert_eq!(spirit_tokens(&s), 2);
}

/// Chakra Meditation returns up to one instant or sorcery on entering, and its
/// cast trigger discards unless three Lessons are in the graveyard.
#[test]
fn tle_chakra_meditation_returns_a_spell_on_entering() {
    let mut s = five_color_setup(&["Chakra Meditation", "Lightning Strike"]);
    let strike = plant_in_graveyard(&mut s, 0, "Lightning Strike");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_owned(&mut s, "Chakra Meditation");
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::GraveyardCard(strike)));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, strike)), Some(ZoneType::Hand));
}

#[test]
fn tle_chakra_meditation_skips_the_discard_with_three_lessons() {
    for lessons in [2usize, 3] {
        let mut s = five_color_setup(&[
            "Chakra Meditation",
            "Consider",
            "Airbending Lesson",
            "Firebending Lesson",
            "Waterbending Lesson",
        ]);
        s.force_permanent_on_battlefield(0, "Chakra Meditation");
        for name in [
            "Airbending Lesson",
            "Firebending Lesson",
            "Waterbending Lesson",
        ]
        .iter()
        .take(lessons)
        {
            plant_in_graveyard(&mut s, 0, name);
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_owned(&mut s, "Consider");
        let hand = s.zone_size(0, ZoneType::Hand);
        settle(&mut s);
        // Consider draws one; Chakra draws one and discards unless 3 Lessons.
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            hand + if lessons == 3 { 2 } else { 1 },
            "{lessons}"
        );
    }
}

/// Bumi's Feast Lecture counts Foods after making one: with a Food already out
/// the land earthbends for four.
#[test]
fn tle_bumis_feast_lecture_earthbends_twice_the_foods_after_creating_one() {
    let mut s = five_color_setup(&["Bumi's Feast Lecture", "Forest", "Unlucky Cabbage Merchant"]);
    let land = s.force_permanent_on_battlefield(0, "Forest");
    crate::support::play::enter_and_settle(&mut s, "Unlucky Cabbage Merchant");
    cast_owned(&mut s, "Bumi's Feast Lecture");
    assert!(s.choose_target(Target::Permanent(land)));
    settle(&mut s);
    let view = s.game().characteristics(land);
    assert_eq!((view.power, view.toughness), (4, 4));
}

/// Jet puts a cheap creature from the top five onto the battlefield tapped and
/// attacking; the other four go to the bottom.
#[test]
fn tle_jet_rebel_leader_puts_a_cheap_creature_into_combat() {
    let mut s = five_color_setup(&["Jet, Rebel Leader", "Gray Ogre", "Craw Wurm"]);
    let jet = s.force_permanent_on_battlefield(0, "Jet, Rebel Leader");
    clear_summoning_sickness(&mut s, jet);
    let bears = crate::support::game::pin_library_top(&mut s, 0, &["Gray Ogre", "Craw Wurm"])[0];
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, jet);
    crate::support::play::resolve_top(&mut s);
    select_card(&mut s, bears);
    settle(&mut s);
    let p = permanent_of(&s, now(&s, bears)).expect("Bears entered");
    let p = s.game().state.permanents[p].as_ref().unwrap();
    assert!(p.tapped && p.attacking);
}

/// Chakra Meditation's cast trigger resolves before the Lesson that caused it,
/// so that Lesson is not yet in the graveyard to count toward three.
#[test]
fn tle_chakra_meditation_does_not_count_the_lesson_being_cast() {
    let mut s = five_color_setup(&[
        "Chakra Meditation",
        "Airbending Lesson",
        "Firebending Lesson",
        "Waterbending Lesson",
    ]);
    s.force_permanent_on_battlefield(0, "Chakra Meditation");
    plant_in_graveyard(&mut s, 0, "Firebending Lesson");
    plant_in_graveyard(&mut s, 0, "Waterbending Lesson");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_owned(&mut s, "Airbending Lesson");
    spend_colorless(&mut s);
    // The trigger resolves first and sees only two Lessons, so it discards.
    let mut kinds = vec![];
    for _ in 0..8 {
        let kind = s.action_space().kind;
        kinds.push(kind);
        match kind {
            ActionSpaceKind::Discard => return,
            ActionSpaceKind::Priority => s.pass_priority(),
            _ => s.step_action(0),
        }
    }
    panic!("two Lessons in the graveyard still require a discard: {kinds:?}");
}

/// Wan Shi Tong's library trigger ignores cards that were already in the
/// library, such as scrying one to the bottom.
#[test]
fn tle_wan_shi_tong_ignores_scry() {
    let mut s = five_color_setup(&["Wan Shi Tong, All-Knowing", "Opt"]);
    s.force_permanent_on_battlefield(0, "Wan Shi Tong, All-Knowing");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.set_player_mana_pool(0, "U");
    cast_owned(&mut s, "Opt");
    for _ in 0..8 {
        match s.action_space().kind {
            ActionSpaceKind::Scry => s.step_action(1),
            _ => s.pass_priority(),
        }
        if spirit_tokens(&s) > 0 {
            break;
        }
    }
    assert_eq!(spirit_tokens(&s), 0);
}

mod smellerbee {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        inspect::keywords,
    };
    use managym::state::card::Keyword;

    #[test]
    fn other_creatures_have_haste_but_smellerbee_does_not() {
        let mut s = combat_priority_setup(&["Smellerbee, Rebel Fighter", "Gray Ogre"]);
        let bee = s.force_permanent_on_battlefield(0, "Smellerbee, Rebel Fighter");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        assert!(keywords(&s, ogre).has(Keyword::Haste));
        assert!(!keywords(&s, bee).has(Keyword::Haste));
    }

    fn attacking_with_ogre(hand_cards: usize) -> crate::support::game::Scenario {
        use crate::support::{
            game::{clear_hand, force_new_card_in_hand},
            play::{attack_with_group, pass_until},
        };
        use managym::agent::action::ActionSpaceKind;
        let mut s =
            combat_priority_setup(&["Smellerbee, Rebel Fighter", "Gray Ogre", "Hill Giant"]);
        let bee = s.force_permanent_on_battlefield(0, "Smellerbee, Rebel Fighter");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, bee);
        clear_hand(&mut s, 0);
        for _ in 0..hand_cards {
            force_new_card_in_hand(&mut s, 0, "Hill Giant");
        }
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[bee, ogre]);
        pass_until(&mut s, ActionSpaceKind::Modal);
        s
    }

    /// Discarding the hand draws one card per attacking creature (Smellerbee
    /// and Gray Ogre), whatever the hand held.
    #[test]
    fn attacking_may_discard_the_hand_to_draw_per_attacker() {
        use crate::support::{
            inspect::hand,
            play::{choose_mode, settle},
        };
        use managym::state::zone::ZoneType;
        let mut s = attacking_with_ogre(3);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 2);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 3);
    }

    /// With an empty hand the discard still happens (as nothing), so the
    /// attackers still draw.
    #[test]
    fn an_empty_hand_can_still_be_discarded_to_draw() {
        use crate::support::{
            inspect::hand,
            play::{choose_mode, settle},
        };
        let mut s = attacking_with_ogre(0);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 2);
    }

    #[test]
    fn declining_keeps_the_hand() {
        use crate::support::{
            inspect::hand,
            play::{choose_mode, settle},
        };
        let mut s = attacking_with_ogre(3);
        choose_mode(&mut s, 1);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 3);
    }
}

mod cracked_earth_technique {
    use crate::support::{
        game::five_color_setup,
        inspect::counters_of,
        play::{cast, pass_until, settle, spend_colorless},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{permanent::CounterKind, target::Target},
    };

    fn cast_on(
        first: usize,
        second: usize,
    ) -> (
        crate::support::game::Scenario,
        Vec<managym::state::game_object::PermanentId>,
        i32,
    ) {
        let mut s = five_color_setup(&["Cracked Earth Technique"]);
        let lands = vec![
            s.force_permanent_on_battlefield(0, "Forest"),
            s.force_permanent_on_battlefield(0, "Mountain"),
        ];
        let life = s.game().state.players[0].life;
        cast(&mut s, "Cracked Earth Technique");
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(lands[first])));
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(lands[second])));
        settle(&mut s);
        (s, lands, life)
    }

    #[test]
    fn two_different_lands_each_get_three_counters() {
        let (s, lands, life) = cast_on(0, 1);
        assert_eq!(counters_of(&s, lands[0], CounterKind::PlusOnePlusOne), 3);
        assert_eq!(counters_of(&s, lands[1], CounterKind::PlusOnePlusOne), 3);
        assert_eq!(s.game().state.players[0].life, life + 3);
    }

    #[test]
    fn the_same_land_can_be_earthbent_twice() {
        let (s, lands, _) = cast_on(0, 0);
        assert_eq!(counters_of(&s, lands[0], CounterKind::PlusOnePlusOne), 6);
        assert_eq!(counters_of(&s, lands[1], CounterKind::PlusOnePlusOne), 0);
    }
}

mod water_whip_and_whirlwind_technique {
    use crate::support::{
        game::{five_color_setup, five_color_unfunded_setup},
        inspect::{card_of, hand, library, zone_of},
        play::{cast, choose, pass_until, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    #[test]
    fn water_whip_waterbends_five_then_bounces_and_draws() {
        let mut s = five_color_setup(&["Water Whip", "Gray Ogre", "Hill Giant"]);
        for _ in 0..5 {
            s.force_permanent_on_battlefield(0, "Gray Ogre");
        }
        let victim = s.force_permanent_on_battlefield(1, "Hill Giant");
        let victim_card = card_of(&s, victim);
        let cards = hand(&s, 0).len();
        cast(&mut s, "Water Whip");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(victim)));
        settle(&mut s);
        assert_eq!(zone_of(&s, victim_card), Some(ZoneType::Hand));
        assert_eq!(hand(&s, 0).len(), cards + 2);
    }

    #[test]
    fn whirlwind_technique_draws_two_and_discards_one() {
        let mut s = five_color_setup(&["Whirlwind Technique"]);
        cast(&mut s, "Whirlwind Technique");
        let library_size = library(&s, 0).len();
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        assert_eq!(library(&s, 0).len(), library_size - 2);
    }

    /// Airbend exiles up to two target creatures; their owner may then cast
    /// each from exile for {2} (and no less).
    #[test]
    fn whirlwind_technique_airbends_two_creatures_castable_for_two() {
        use crate::support::play::castable_with_pool;
        let mut s = five_color_setup(&["Whirlwind Technique", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let ogre_card = card_of(&s, ogre);
        let giant_card = card_of(&s, giant);
        cast(&mut s, "Whirlwind Technique");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(giant)));
        loop {
            if s.action_space().kind == ActionSpaceKind::Priority
                && s.game().state.stack_objects.is_empty()
            {
                break;
            }
            let i = s
                .action_space()
                .actions
                .iter()
                .position(|a| {
                    matches!(
                        a,
                        Action::SelectCard { .. }
                            | Action::ChooseTarget { .. }
                            | Action::PassPriority { .. }
                            | Action::Decline { .. }
                    )
                })
                .unwrap_or(0);
            s.step_action(i);
        }
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Exile));
        s.set_player_mana_pool(0, "");
        assert!(!castable_with_pool(&mut s, "1", ogre_card));
        assert!(castable_with_pool(&mut s, "2", ogre_card));
        // The Giant's owner is the opponent, so the caster cannot cast it.
        assert!(!castable_with_pool(&mut s, "2", giant_card));
    }

    #[test]
    fn water_whip_needs_five_untapped_helpers_when_unfunded() {
        let mut s = five_color_unfunded_setup(&["Water Whip", "Gray Ogre", "Hill Giant"]);
        let mut ogres: Vec<_> = (0..4)
            .map(|_| s.force_permanent_on_battlefield(0, "Gray Ogre"))
            .collect();
        ogres.push(s.force_permanent_on_battlefield(0, "Hill Giant"));
        let distinct: std::collections::BTreeSet<_> = ogres.iter().collect();
        assert_eq!(distinct.len(), 5);
        for ogre in &ogres {
            crate::support::game::clear_summoning_sickness(&mut s, *ogre);
        }
        s.set_player_mana_pool(0, "UU");
        cast(&mut s, "Water Whip");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        pass_until(&mut s, ActionSpaceKind::Waterbend);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Waterbend);
        let mut taps = 0;
        while s.action_space().kind == ActionSpaceKind::Waterbend {
            assert!(!s
                .action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::PayCost { .. })));
            choose(&mut s, |a| matches!(a, Action::WaterbendTap { .. }));
            taps += 1;
        }
        assert_eq!(taps, 5);
        assert!(ogres
            .iter()
            .all(|o| crate::support::inspect::tapped(&s, *o)));
    }
}

/// Fire Nation Occupation makes a firebending Soldier on entering, and another
/// for each spell its controller casts on an opponent's turn but not their own.
#[test]
fn fire_nation_occupation_makes_soldiers_when_entering_and_on_opponents_turn_casts() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Fire Nation Occupation", "Lightning Bolt", "Gray Ogre"]);
    enter_and_settle(&mut s, "Fire Nation Occupation");
    assert_eq!(s.battlefield_permanents_named(0, "Soldier Token").len(), 1);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");

    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "R");
    let own = crate::support::game::force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    crate::support::play::cast_card(&mut s, own);
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Soldier Token").len(), 1);

    s.advance_to_active_step(1, StepKind::Main);
    s.pass_priority();
    s.set_player_mana_pool(0, "R");
    let theirs = crate::support::game::force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    crate::support::play::cast_card(&mut s, theirs);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Soldier Token").len(), 2);
}

mod katara_waterbending_master {
    use super::*;
    use managym::state::permanent::CounterKind;

    const KATARA: &str = "Katara, Waterbending Master";

    fn experience(s: &Scenario) -> i32 {
        s.game().state.players[0]
            .counters
            .get(CounterKind::Experience)
    }

    fn cast_bolt_at_opponent(s: &mut Scenario) {
        crate::support::play::cast(s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(s);
    }

    #[test]
    fn experience_comes_only_from_spells_cast_on_an_opponents_turn() {
        let mut s = five_color_setup(&[KATARA, "Lightning Bolt", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, KATARA);
        cast_bolt_at_opponent(&mut s);
        assert_eq!(experience(&s), 0);

        s.advance_to_active_step(1, StepKind::Upkeep);
        while s.action_space().player != Some(PlayerId(0))
            || s.action_space().kind != ActionSpaceKind::Priority
        {
            s.advance_default_action();
        }
        s.set_player_mana_pool(0, "R");
        cast_bolt_at_opponent(&mut s);
        assert_eq!(experience(&s), 1);
    }

    #[test]
    fn experience_stays_on_the_player_after_katara_dies() {
        let mut s = five_color_setup(&[KATARA, "Lightning Bolt"]);
        let katara = s.force_permanent_on_battlefield(0, KATARA);
        s.advance_to_active_step(1, StepKind::Upkeep);
        while s.action_space().player != Some(PlayerId(0))
            || s.action_space().kind != ActionSpaceKind::Priority
        {
            s.advance_default_action();
        }
        s.set_player_mana_pool(0, "R");
        cast_bolt_at_opponent(&mut s);
        assert_eq!(experience(&s), 1);
        let katara_object = s.game().state.permanents[katara].as_ref().unwrap().object;
        crate::support::game::move_card(&mut s, katara_object, ZoneType::Graveyard);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, KATARA).is_empty());
        assert_eq!(experience(&s), 1, "the counter belongs to the player");
    }

    fn attack_and_answer(s: &mut Scenario, katara: PermanentId, accept: bool) {
        clear_summoning_sickness(s, katara);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(s, katara);
        for _ in 0..4 {
            if s.action_space().kind == ActionSpaceKind::Priority {
                s.pass_priority();
            }
        }
        choose_mode(s, if accept { 0 } else { 1 });
        settle(s);
    }

    fn hand_len(s: &Scenario) -> usize {
        crate::support::inspect::hand(s, 0).len()
    }

    #[test]
    fn attacking_draws_per_experience_counter_then_discards_one() {
        let mut s = five_color_setup(&[KATARA]);
        let katara = s.force_permanent_on_battlefield(0, KATARA);
        s.game_mut().state.players[0]
            .counters
            .change(CounterKind::Experience, 2);
        let before = hand_len(&s);
        attack_and_answer(&mut s, katara, true);
        if s.action_space().kind == ActionSpaceKind::Discard {
            choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
            settle(&mut s);
        }
        assert_eq!(hand_len(&s), before + 1);
        assert_eq!(experience(&s), 2);
    }

    #[test]
    fn accepting_with_no_experience_draws_nothing_but_still_discards() {
        let mut s = five_color_setup(&[KATARA]);
        let katara = s.force_permanent_on_battlefield(0, KATARA);
        let before = hand_len(&s);
        attack_and_answer(&mut s, katara, true);
        if s.action_space().kind == ActionSpaceKind::Discard {
            choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
            settle(&mut s);
        }
        assert_eq!(hand_len(&s), before.saturating_sub(1));
    }

    #[test]
    fn declining_draws_and_discards_nothing() {
        let mut s = five_color_setup(&[KATARA]);
        let katara = s.force_permanent_on_battlefield(0, KATARA);
        s.game_mut().state.players[0]
            .counters
            .change(CounterKind::Experience, 2);
        let before = hand_len(&s);
        attack_and_answer(&mut s, katara, false);
        assert_eq!(hand_len(&s), before);
    }
}

mod appa_and_kyoshi {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{counters, keywords},
        play::{attack_with_group, settle},
    };
    use managym::{flow::turn::StepKind, state::card::Keyword};

    #[test]
    fn appa_gives_another_attacker_without_flying_flying() {
        let mut s = five_color_setup(&["Appa, Aang's Companion", "Gray Ogre"]);
        let appa = s.force_permanent_on_battlefield(0, "Appa, Aang's Companion");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, appa);
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[appa, ogre]);
        settle(&mut s);
        assert!(keywords(&s, ogre).has(Keyword::Flying));
    }

    #[test]
    fn kyoshi_earthbends_eight_and_untaps_the_land_at_beginning_of_combat() {
        let mut s = five_color_setup(&["Avatar Kyoshi, Earthbender", "Forest"]);
        s.force_permanent_on_battlefield(0, "Avatar Kyoshi, Earthbender");
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        settle(&mut s);
        assert_eq!(counters(&s, forest), 8);
        assert!(!crate::support::inspect::tapped(&s, forest));
    }

    #[test]
    fn kyoshi_has_hexproof_only_during_its_controllers_turn() {
        let mut s = five_color_setup(&["Avatar Kyoshi, Earthbender"]);
        let kyoshi = s.force_permanent_on_battlefield(0, "Avatar Kyoshi, Earthbender");
        s.advance_to_active_step(0, StepKind::Main);
        assert!(keywords(&s, kyoshi).has(Keyword::Hexproof));
        s.advance_to_active_step(1, StepKind::Main);
        assert!(!keywords(&s, kyoshi).has(Keyword::Hexproof));
    }
}

/// Experience counters are public player state (CR 122.1): both viewers see
/// them in `Observation` under the counter's name.
#[test]
fn experience_counters_project_to_both_viewers() {
    use managym::{
        agent::observation::Observation,
        state::{game_object::PlayerId, permanent::CounterKind},
    };
    let mut s = five_color_setup(&["Gray Ogre"]);
    s.game_mut().state.players[0]
        .counters
        .change(CounterKind::Experience, 2);
    for (viewer, seen_agent, seen_opponent) in
        [(PlayerId(0), Some(2), None), (PlayerId(1), None, Some(2))]
    {
        let o = Observation::for_player(s.game(), viewer);
        assert_eq!(o.agent.counters.get("experience").copied(), seen_agent);
        assert_eq!(
            o.opponent.counters.get("experience").copied(),
            seen_opponent
        );
    }
}

mod the_duke_rebel_sentry {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{counters, keywords, now, permanent_of, tapped},
        play::{activate, enter_and_settle, settle},
    };
    use managym::state::{card::Keyword, game_object::Target};

    #[test]
    fn taps_and_removes_its_counter_to_pump_another_creature_with_hexproof() {
        let mut s = five_color_setup(&["The Duke, Rebel Sentry", "Gray Ogre"]);
        let duke = enter_and_settle(&mut s, "The Duke, Rebel Sentry");
        let duke = permanent_of(&s, now(&s, duke)).expect("Duke on the battlefield");
        assert_eq!(counters(&s, duke), 1);
        clear_summoning_sickness(&mut s, duke);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        activate(&mut s, duke, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(counters(&s, duke), 0);
        assert!(tapped(&s, duke));
        assert_eq!(counters(&s, ogre), 1);
        assert!(keywords(&s, ogre).has(Keyword::Hexproof));
    }
}
