//! Tests for cards filed in `src/c19.rs`, in card order.

use crate::support::{
    game::{
        clear_summoning_sickness, five_color_setup, five_color_unfunded_setup, force_lands,
        move_from_library, move_to_hand, player_effect, until_end_of_turn, Scenario,
    },
    inspect::{card_of, counters_of, top_spell, zone_of},
    play::{
        activate, activate_card, attack_with, cast, cast_card, cast_only, castable, pay_rest,
        resolve_top, select_card, settle,
    },
};

use managym::{
    agent::{
        action::{Action, ActionSpaceKind},
        observation::Observation,
    },
    flow::turn::StepKind,
    state::{
        ability::{Effect, EffectValue, PaymentCost},
        card::{ActivatedAbilityDefinition, SacrificeCost},
        effect::{EffectDuration, Modification},
        game_object::{PlayerId, Target},
        mana::{Color, Mana, ManaCost},
        permanent::CounterKind,
        player::ManaPayment,
        predicate::CardPredicate,
        zone::ZoneType,
    },
};

#[test]
fn dockside_extortionist_makes_a_treasure_per_opponent_artifact_and_enchantment() {
    let mut s = five_color_setup(&[
        "Dockside Extortionist",
        "Meteorite",
        "Beastmaster Ascension",
    ]);
    s.force_permanent_on_battlefield(1, "Meteorite");
    s.force_permanent_on_battlefield(1, "Meteorite");
    s.force_permanent_on_battlefield(1, "Beastmaster Ascension");
    let dual_type = s.force_permanent_on_battlefield(1, "Meteorite");
    crate::support::game::until_end_of_turn(
        &mut s,
        dual_type,
        managym::state::effect::Modification::AddTypes(vec![
            managym::state::card::CardType::Enchantment,
        ]),
    );
    // Your own artifacts do not count.
    s.force_permanent_on_battlefield(0, "Meteorite");
    cast(&mut s, "Dockside Extortionist");
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 4);
    assert!(s
        .battlefield_permanents_named(1, "Treasure Token")
        .is_empty());
}

const K_RRIK: &str = "K'rrik, Son of Yawgmoth";

fn choose_life(s: &mut Scenario, symbol: &str) {
    let label = format!("Pay 2 life for {symbol}");
    let actions = Observation::for_player(s.game(), PlayerId(0))
        .action_space
        .actions;
    let index = actions
        .iter()
        .position(|action| action.description.as_deref() == Some(&label))
        .unwrap_or_else(|| panic!("missing {label} in {actions:?}"));
    s.step_action(index);
}

#[test]
fn krrik_cast_keeps_black_and_mana_value_seven_for_every_payment_mix() {
    let mut root = five_color_unfunded_setup(&[K_RRIK]);
    root.game_mut().mana_payment[0] = ManaPayment::Auto;
    force_lands(&mut root, 0, "Plains", 4);
    force_lands(&mut root, 0, "Swamp", 3);
    for pips in 0..=3 {
        let mut s = root.clone();
        let object = cast(&mut s, K_RRIK);
        assert!(s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. })));
        for _ in 0..pips {
            choose_life(&mut s, "{B/P}");
        }
        pay_rest(&mut s);
        let spell = top_spell(&s);
        assert_eq!(s.life(0), 20 - 2 * pips);
        assert_eq!(spell.spent.life(), 2 * pips as u32);
        assert_eq!(spell.spent.mana().len(), (7 - pips) as usize);
        assert_eq!(
            s.game().state[object]
                .mana_cost
                .as_ref()
                .unwrap()
                .mana_value,
            7
        );
        assert_eq!(s.game().state[object].colors(), [Color::Black].into());
    }
}

#[test]
fn krrik_cast_obeys_life_floor_and_locked_life() {
    let mut root = five_color_unfunded_setup(&[K_RRIK]);
    let card = move_to_hand(&mut root, K_RRIK);
    root.set_player_mana_pool(0, "4BB");
    let mut locked = root.clone();
    player_effect(
        &mut locked,
        0,
        Modification::LifeTotalCantChange,
        EffectDuration::Indefinite,
    );
    assert!(!castable(&mut locked, card));
    root.game_mut().scenario_set_life(PlayerId(0), 1);
    assert!(!castable(&mut root, card));
    root.game_mut().scenario_set_life(PlayerId(0), 2);
    assert!(castable(&mut root, card));
    cast_card(&mut root, card);
    pay_rest(&mut root);
    assert_eq!(root.life(0), 0);
    assert!(root.game().is_game_over());
}

#[test]
fn krrik_substitutes_life_for_black_spell_pips() {
    let name = "K'rrik, Son of Yawgmoth";
    let mut root = five_color_unfunded_setup(&[name, "Reassembling Skeleton"]);
    let krrik = root.force_permanent_on_battlefield(0, name);
    let spell = move_to_hand(&mut root, "Reassembling Skeleton");
    for (cost, symbol) in [("{B}", "{B}"), ("{B/R}", "{B/R}"), ("{2/B}", "{B}")] {
        let mut s = root.clone();
        s.game_mut().state[spell].mana_cost = Some(ManaCost::parse(cost));
        assert!(castable(&mut s, spell), "{cost}");
        cast_card(&mut s, spell);
        choose_life(&mut s, symbol);
        assert_eq!(s.life(0), 18);
        assert_eq!(top_spell(&s).spent.life(), 2);
        assert!(top_spell(&s).spent.mana().is_empty());
    }

    let mut generic = root.clone();
    generic.game_mut().state[spell].mana_cost = Some(ManaCost::parse("{1}"));
    assert!(!castable(&mut generic, spell));
    until_end_of_turn(&mut root, krrik, Modification::LoseAllAbilities);
    root.game_mut().state[spell].mana_cost = Some(ManaCost::parse("{B}"));
    assert!(!castable(&mut root, spell));
    root.force_permanent_on_battlefield(1, name);
    assert!(!castable(&mut root, spell));
}

#[test]
fn krrik_keeps_life_payments_when_mana_can_be_spent_as_any_type() {
    let mut s =
        five_color_unfunded_setup(&[K_RRIK, "Vizier of the Menagerie", "Reassembling Skeleton"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Vizier of the Menagerie");
    force_lands(&mut s, 0, "Plains", 4);
    cast(&mut s, K_RRIK);
    pay_rest(&mut s);
    assert_eq!(s.life(0), 14);
    settle(&mut s);

    s.set_player_mana_pool(0, "W");
    cast(&mut s, "Reassembling Skeleton");
    choose_life(&mut s, "{P}");
    pay_rest(&mut s);
    assert_eq!(s.life(0), 12);
    assert_eq!(top_spell(&s).spent.life(), 2);
}

#[test]
fn krrik_pays_black_activation_fees() {
    let mut s = five_color_unfunded_setup(&[K_RRIK, "Reassembling Skeleton", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, K_RRIK);
    let source = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let object = card_of(&s, source);
    s.game_mut().state[object].activated_abilities = vec![
        ActivatedAbilityDefinition {
            mana_cost: ManaCost::parse("{B}"),
            effects: vec![Effect::add_mana(Mana::parse("R"))].into(),
            ..Default::default()
        },
        ActivatedAbilityDefinition {
            mana_cost: ManaCost::parse("{B}"),
            effects: vec![Effect::draw_cards(EffectValue::Fixed(1))].into(),
            ..Default::default()
        },
    ];
    s.allow_priority_floats();
    activate(&mut s, source, 0);
    choose_life(&mut s, "{B}");
    assert_eq!(s.life(0), 18);

    activate(&mut s, source, 1);
    choose_life(&mut s, "{B}");
    settle(&mut s);
    assert_eq!(s.life(0), 16);

    s.set_player_mana_pool(0, "1");
    let skeleton = move_from_library(&mut s, 0, "Reassembling Skeleton", ZoneType::Graveyard);
    activate_card(&mut s, skeleton, 0);
    choose_life(&mut s, "{B}");
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.life(0), 14);
    assert_eq!(
        s.battlefield_permanents_named(0, "Reassembling Skeleton")
            .len(),
        1
    );
}

#[test]
fn krrik_cannot_be_sacrificed_to_fund_a_selected_life_substitution() {
    let mut s =
        five_color_unfunded_setup(&[K_RRIK, "Gray Ogre", "Sol Ring", "Reassembling Skeleton"]);
    let krrik = s.force_permanent_on_battlefield(0, K_RRIK);
    let other = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let altar = s.force_permanent_on_battlefield(0, "Sol Ring");
    let object = card_of(&s, altar);
    s.game_mut().state[object].activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::Sacrifice(SacrificeCost {
            count: 1,
            predicate: CardPredicate::creature(),
            another: false,
            attached_to_source: false,
            distinct_names: false,
        })],
        effects: vec![Effect::add_mana(Mana::parse("2"))].into(),
        ..Default::default()
    }];
    force_lands(&mut s, 0, "Swamp", 1);
    cast(&mut s, "Reassembling Skeleton");
    let mut mana = s.clone();
    activate(&mut mana, altar, 0);
    select_card(&mut mana, card_of(&s, krrik));
    pay_rest(&mut mana);
    assert_eq!(mana.life(0), 20);
    assert!(mana.game().state.permanents[krrik].is_none());

    choose_life(&mut s, "{B}");
    assert_eq!(s.life(0), 20);
    activate(&mut s, altar, 0);
    if s.action_space().kind != ActionSpaceKind::PayOrNot {
        select_card(&mut s, card_of(&mana, other));
    }
    pay_rest(&mut s);
    assert_eq!(s.life(0), 18);
    assert!(s.game().state.permanents[krrik].is_some());
    assert!(s.game().state.permanents[other].is_none());
}

#[test]
fn krrik_can_pay_life_and_be_sacrificed_for_the_same_spell() {
    let mut s = five_color_unfunded_setup(&[K_RRIK, "Eaten Alive", "Gray Ogre"]);
    let krrik = s.force_permanent_on_battlefield(0, K_RRIK);
    let sacrificed = card_of(&s, krrik);
    let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Eaten Alive");
    assert!(s.choose_target(Target::Permanent(target)));
    if s.game().pending_choice.is_some() {
        select_card(&mut s, sacrificed);
    }
    if s.game().pending_choice.is_some() {
        choose_life(&mut s, "{B}");
    }
    assert_eq!(top_spell(&s).spent.life(), 2);
    assert_eq!(s.life(0), 18);
    assert_eq!(zone_of(&s, sacrificed), Some(ZoneType::Graveyard));
}

#[test]
fn krrik_cast_trigger_resolves_even_if_the_spell_is_countered_and_lifelink_gains_life() {
    let mut s = five_color_unfunded_setup(&[K_RRIK, "Reassembling Skeleton", "Counterspell"]);
    let krrik = s.force_permanent_on_battlefield(0, K_RRIK);
    clear_summoning_sickness(&mut s, krrik);
    s.set_player_mana_pool(0, "1");
    s.set_player_mana_pool(1, "UU");
    let spell = cast(&mut s, "Reassembling Skeleton");
    choose_life(&mut s, "{B}");
    pay_rest(&mut s);
    let mut countered = s.clone();
    countered.force_card_in_hand(1, "Counterspell");
    s.game_mut().scenario_refresh_priority().unwrap();
    resolve_top(&mut s);
    assert_eq!(counters_of(&s, krrik, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(top_spell(&s).object, spell);

    countered.pass_priority();
    cast_only(&mut countered);
    assert!(countered.choose_target(Target::StackSpell(spell)));
    pay_rest(&mut countered);
    settle(&mut countered);
    assert_eq!(zone_of(&countered, spell), Some(ZoneType::Graveyard));
    assert_eq!(
        counters_of(&countered, krrik, CounterKind::PlusOnePlusOne),
        1
    );

    countered.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut countered, krrik);
    countered.advance_to_active_step(0, StepKind::EndOfCombat);
    assert_eq!(countered.life(0), 21);
    assert_eq!(countered.life(1), 17);
}

#[test]
fn krrik_can_pay_black_mana_after_choosing_a_teamwork_tap() {
    let mut s = five_color_unfunded_setup(&[
        K_RRIK,
        "Cruel Alliance",
        "Hill Giant",
        "Ironheart, Clever Champion",
    ]);
    s.force_permanent_on_battlefield(0, K_RRIK);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let target = s.force_permanent_on_battlefield(1, "Ironheart, Clever Champion");
    s.set_player_mana_pool(0, "2");
    cast(&mut s, "Cruel Alliance");
    assert!(s.choose_target(Target::Permanent(target)));
    let tapped = card_of(&s, giant);
    select_card(&mut s, tapped);
    crate::support::play::choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    choose_life(&mut s, "{B}");
    pay_rest(&mut s);
    assert_eq!(top_spell(&s).spent.life(), 2);
    settle(&mut s);
    assert!(s.game().state.permanents[target].is_none());
}

#[test]
fn krrik_can_pay_black_mana_to_turn_a_manifest_face_up() {
    let name = "Cecil, Dark Knight";
    let mut s = five_color_unfunded_setup(&[K_RRIK, name]);
    s.force_permanent_on_battlefield(0, K_RRIK);
    let card = crate::support::inspect::library_card(&s, 0, name);
    let object = s.game_mut().manifest(card, PlayerId(0));
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::choose(
        &mut s,
        |a| matches!(a, Action::TurnFaceUp { object: chosen, .. } if *chosen == object),
    );
    choose_life(&mut s, "{B}");
    assert_eq!(s.life(0), 18);
    assert!(!s.game().state[object].is_face_down());
}

/// Bone Miser reacts to each discarded card type; discarding as a cost
/// resolves its trigger before the spell.
#[test]
fn bone_miser_rewards_discarded_creature_land_and_other_cards() {
    use crate::support::{
        game::{clear_hand, force_new_card_in_hand},
        play::cast_card,
    };
    for (discard, zombies, hand_size) in
        [("Gray Ogre", 1, 0), ("Mountain", 0, 0), ("Sol Ring", 0, 1)]
    {
        let mut s = five_color_unfunded_setup(&["Bone Miser", "Thrill of Possibility", discard]);
        force_lands(&mut s, 0, "Mountain", 2);
        s.force_permanent_on_battlefield(0, "Bone Miser");
        clear_hand(&mut s, 0);
        let spell = force_new_card_in_hand(&mut s, 0, "Thrill of Possibility");
        let fodder = force_new_card_in_hand(&mut s, 0, discard);
        cast_card(&mut s, spell);
        select_card(&mut s, fodder);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Zombie Token").len(),
            zombies,
            "{discard}"
        );
        // Thrill draws two; a non-creature, non-land discard draws one more.
        assert_eq!(s.zone_size(0, ZoneType::Hand), 2 + hand_size, "{discard}");
        // CR 106.4: the {B}{B} from a discarded land waits in the pool.
        let black = s.game().state.players[0].mana_pool.total();
        assert_eq!(
            black,
            if discard == "Mountain" { 2 } else { 0 },
            "{discard}"
        );
    }
}

/// 2025-02-07: Bone Miser's abilities are triggered abilities, so a land
/// discarded as a cost puts the {B}{B} trigger on the stack above the spell
/// (not a mana ability); it resolves first, and Bone Miser has no activated
/// abilities to offer.
#[test]
fn bone_miser_discard_cost_triggers_above_the_spell_and_is_not_a_mana_ability() {
    use crate::support::{
        game::{clear_hand, force_new_card_in_hand},
        play::cast_card,
    };
    use managym::state::stack_object::StackObject;
    let mut s = five_color_unfunded_setup(&["Bone Miser", "Thrill of Possibility", "Mountain"]);
    force_lands(&mut s, 0, "Mountain", 2);
    s.force_permanent_on_battlefield(0, "Bone Miser");
    clear_hand(&mut s, 0);
    let spell = force_new_card_in_hand(&mut s, 0, "Thrill of Possibility");
    let fodder = force_new_card_in_hand(&mut s, 0, "Mountain");
    cast_card(&mut s, spell);
    select_card(&mut s, fodder);
    let stack = &s.game().state.stack_objects;
    assert!(
        matches!(
            stack.as_slice(),
            [StackObject::Spell(_), StackObject::TriggeredAbility(_)]
        ),
        "the trigger waits above the spell: {stack:?}"
    );
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
}

/// Anje's Ravager: attacking discards the whole hand and then draws three,
/// even when the hand was empty.
#[test]
fn anjes_ravager_discards_its_hand_then_draws_three() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand},
        inspect::hand,
        play::{attack_with, settle},
    };
    use managym::flow::turn::StepKind;

    for held in [2, 0] {
        let mut s = five_color_setup(&["Anje's Ravager", "Gray Ogre"]);
        let ravager = s.force_permanent_on_battlefield(0, "Anje's Ravager");
        clear_summoning_sickness(&mut s, ravager);
        for _ in 0..held {
            force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ravager);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 3, "held {held}");
    }
}

/// Anje's Ravager's own attack trigger discards a madness card: the three
/// cards are drawn before the madness cast is offered (CR 702.35a, 117.3).
#[test]
fn anjes_ravager_draws_three_before_the_madness_cast_is_offered() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{hand, offer_labels},
    };

    let mut s = five_color_unfunded_setup(&["Anje's Ravager", "Fiery Temper", "Gray Ogre"]);
    let ravager = s.force_permanent_on_battlefield(0, "Anje's Ravager");
    clear_summoning_sickness(&mut s, ravager);
    let temper = force_new_card_in_hand(&mut s, 0, "Fiery Temper");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    s.set_player_mana_pool(0, "R");
    attack_with(&mut s, ravager);
    resolve_top(&mut s);
    assert_eq!(hand(&s, 0).len(), 3, "three cards drawn before the offer");
    assert_eq!(zone_of(&s, temper), Some(ZoneType::Exile));
    resolve_top(&mut s);
    assert!(
        offer_labels(&s)
            .iter()
            .any(|l| l.contains("Fiery Temper") && l.contains("madness")),
        "{:?}",
        offer_labels(&s)
    );
}

/// Anje's Ravager attacks each combat if able; a summoning-sick or tapped
/// Ravager cannot attack, so the requirement is ignored and no attack is offered.
#[test]
fn anjes_ravager_requirement_is_ignored_when_it_cannot_attack() {
    use crate::support::play::attack_requirements;

    let mut ready = five_color_setup(&["Anje's Ravager"]);
    let ravager = ready.force_permanent_on_battlefield(0, "Anje's Ravager");
    clear_summoning_sickness(&mut ready, ravager);
    ready.advance_to_active_step(0, StepKind::DeclareAttackers);
    let (forced, optional) = attack_requirements(&mut ready);
    assert!(forced.contains(&ravager) && !optional.contains(&ravager));

    let mut sick = five_color_setup(&["Anje's Ravager"]);
    let ravager = sick.force_permanent_on_battlefield(0, "Anje's Ravager");
    sick.advance_to_active_step(0, StepKind::DeclareAttackers);
    let (forced, optional) = attack_requirements(&mut sick);
    assert!(!forced.contains(&ravager) && !optional.contains(&ravager));

    let mut tapped = five_color_setup(&["Anje's Ravager"]);
    let ravager = tapped.force_permanent_on_battlefield(0, "Anje's Ravager");
    clear_summoning_sickness(&mut tapped, ravager);
    tapped.game_mut().state.permanents[ravager]
        .as_mut()
        .unwrap()
        .tapped = true;
    tapped.advance_to_active_step(0, StepKind::DeclareAttackers);
    let (forced, optional) = attack_requirements(&mut tapped);
    assert!(!forced.contains(&ravager) && !optional.contains(&ravager));
}

/// Anje's Ravager discarded to Thrill of Possibility goes to exile and may be
/// cast for its madness cost {1}{R}; declining puts it into the graveyard.
#[test]
fn anjes_ravager_madness_casts_for_its_madness_cost_or_falls_to_the_graveyard() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{offer_labels, zone_of},
        play::{cast, choose, resolve_top, select_card, settle, spend_colorless},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};

    for decline in [false, true] {
        let mut s = five_color_unfunded_setup(&["Anje's Ravager", "Thrill of Possibility"]);
        let card = force_new_card_in_hand(&mut s, 0, "Anje's Ravager");
        s.set_player_mana_pool(0, "3RR");
        cast(&mut s, "Thrill of Possibility");
        select_card(&mut s, card);
        spend_colorless(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        resolve_top(&mut s);
        assert!(offer_labels(&s)
            .iter()
            .any(|l| l.contains("Anje's Ravager") && l.contains("madness")));
        if decline {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        } else {
            select_card(&mut s, card);
            resolve_top(&mut s);
            settle(&mut s);
            assert_eq!(s.battlefield_permanents_named(0, "Anje's Ravager").len(), 1);
        }
    }
}

/// Sevinne's Reclamation: cast from hand it returns one permanent card with
/// mana value 3 or less and offers no copy; flashed back, it offers a copy
/// (which was not cast, so it never copies again).
#[test]
fn sevinnes_reclamation_copies_only_when_cast_from_a_graveyard() {
    use crate::support::{
        game::plant_in_graveyard,
        play::{choose_mode, resolve_everything},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&[
        "Sevinne's Reclamation",
        "Gray Ogre",
        "Savannah Lions",
        "Llanowar Elves",
    ]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let lions = plant_in_graveyard(&mut s, 0, "Savannah Lions");
    let elves = plant_in_graveyard(&mut s, 0, "Llanowar Elves");
    let spell = cast(&mut s, "Sevinne's Reclamation");
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Graveyard));

    s.set_player_mana_pool(0, "4W");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::GraveyardCard(lions)));
    resolve_top(&mut s);
    choose_mode(&mut s, 0); // copy it
    assert!(s.choose_target(Target::GraveyardCard(elves)));
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, lions), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, elves), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Exile));
}

/// Cast from the graveyard, Sevinne's Reclamation whose target has left does
/// not resolve, so it makes no copy and is still exiled by flashback.
#[test]
fn sevinnes_reclamation_with_an_illegal_target_makes_no_copy() {
    use crate::support::{
        game::{move_card, plant_in_graveyard},
        play::resolve_everything,
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Sevinne's Reclamation", "Gray Ogre", "Savannah Lions"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let lions = plant_in_graveyard(&mut s, 0, "Savannah Lions");
    let spell = crate::support::game::plant_in_graveyard(&mut s, 0, "Sevinne's Reclamation");
    s.set_player_mana_pool(0, "4W");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    let ogre = move_card(&mut s, ogre, ZoneType::Exile);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, lions), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Exile));
}

/// The returned permanent's enters trigger goes on the stack after the copy's
/// target is chosen, so it resolves first (CR 603.3b): Wall of Omens draws
/// while the copy still waits with Savannah Lions in the graveyard.
#[test]
fn sevinnes_reclamation_returned_permanents_trigger_resolves_before_the_copy() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::hand,
        play::{choose_mode, resolve_everything},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&[
        "Sevinne's Reclamation",
        "Wall of Omens",
        "Savannah Lions",
        "Gray Ogre",
    ]);
    let wall = plant_in_graveyard(&mut s, 0, "Wall of Omens");
    let lions = plant_in_graveyard(&mut s, 0, "Savannah Lions");
    let spell = plant_in_graveyard(&mut s, 0, "Sevinne's Reclamation");
    s.set_player_mana_pool(0, "4W");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::GraveyardCard(wall)));
    resolve_top(&mut s);
    choose_mode(&mut s, 0); // copy it
    assert!(s.choose_target(Target::GraveyardCard(lions)));
    let before = hand(&s, 0).len();
    // The first resolution is Wall of Omens' trigger, not the copy.
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, lions), Some(ZoneType::Graveyard));
    assert_eq!(hand(&s, 0).len(), before + 1);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, lions), Some(ZoneType::Battlefield));
}

/// A graveyard card's {X} counts as 0 (CR 107.3b), so Sevinne's Reclamation
/// may target Walking Ballista (mana value 0) and returns it.
#[test]
fn sevinnes_reclamation_treats_a_graveyard_x_card_as_mana_value_zero() {
    use crate::support::{game::plant_in_graveyard, play::resolve_everything};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Sevinne's Reclamation", "Walking Ballista"]);
    let ballista = plant_in_graveyard(&mut s, 0, "Walking Ballista");
    let spell = cast(&mut s, "Sevinne's Reclamation");
    assert!(s.choose_target(Target::GraveyardCard(ballista)));
    resolve_everything(&mut s);
    // Targeting succeeded and the spell resolved (it is in the graveyard).
    assert_eq!(
        zone_of(&s, spell),
        Some(managym::state::zone::ZoneType::Graveyard)
    );
}
