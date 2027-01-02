use crate::support::{
    game::{clear_summoning_sickness, five_color_setup, Scenario},
    inspect::card_of,
    play::{attack_with, attack_with_group, choose, pass_until, settle},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
    state::game_object::{AttachmentTarget, PermanentId, Target},
};

#[test]
fn crucible_nashi_exiles_and_casts_a_legendary_permanent_copy() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard},
        inspect::{card_of, permanent_named, zone_of},
        play::{attack_with, choose, pay_rest, resolve_top, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            game_object::{ObjectKind, Target},
            zone::ZoneType,
        },
    };
    let mut s = five_color_setup(&["Nashi, Moon's Legacy", "Squee, the Immortal"]);
    let nashi = s.force_permanent_on_battlefield(0, "Nashi, Moon's Legacy");
    clear_summoning_sickness(&mut s, nashi);
    let squee = plant_in_graveyard(&mut s, 0, "Squee, the Immortal");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    s.set_player_mana_pool(0, "1RR");
    attack_with(&mut s, nashi);
    assert!(s.choose_target(Target::GraveyardCard(squee)));
    resolve_top(&mut s);
    choose(&mut s, |a| {
        matches!(a, managym::agent::action::Action::SelectCard { .. })
    });
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, squee), Some(ZoneType::Exile));
    let squee = permanent_named(&s, "Squee, the Immortal");
    assert_eq!(s.game().state[card_of(&s, squee)].kind(), ObjectKind::Token);
}

#[test]
fn crucible_nashi_offers_the_normal_x_cost_or_decline_during_resolution() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard},
        inspect::{counters, permanent_named, zone_of},
        play::{attack_with, choose, choose_mode, pay_rest, resolve_top, settle},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{game_object::Target, zone::ZoneType},
    };

    for cast_copy in [false, true] {
        let mut s = five_color_setup(&["Nashi, Moon's Legacy", "Mikaeus, the Lunarch"]);
        let nashi = s.force_permanent_on_battlefield(0, "Nashi, Moon's Legacy");
        clear_summoning_sickness(&mut s, nashi);
        let mikaeus = plant_in_graveyard(&mut s, 0, "Mikaeus, the Lunarch");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        s.set_player_mana_pool(0, "2W");
        attack_with(&mut s, nashi);
        assert!(s.choose_target(Target::GraveyardCard(mikaeus)));
        resolve_top(&mut s);
        choose(&mut s, |a| {
            if cast_copy {
                matches!(a, Action::SelectCard { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        if cast_copy {
            choose_mode(&mut s, 2);
            pay_rest(&mut s);
            settle(&mut s);
            assert_eq!(counters(&s, permanent_named(&s, "Mikaeus, the Lunarch")), 2);
        } else {
            settle(&mut s);
            assert!(s
                .battlefield_permanents_named(0, "Mikaeus, the Lunarch")
                .is_empty());
        }
        assert_eq!(zone_of(&s, mikaeus), Some(ZoneType::Exile));
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    }
}

/// Mana value 3 or less may enter the battlefield; a larger card goes to hand.
/// Either way its owner gains 3 life.
#[test]
fn cosmic_rebirth_returns_big_card_to_hand_and_gains_life() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::zone_of,
        play::{cast_card, pay_rest, resolve_everything},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Cosmic Rebirth", "Wurmcoil Engine"]);
    let engine = plant_in_graveyard(&mut s, 0, "Wurmcoil Engine");
    let card = force_new_card_in_hand(&mut s, 0, "Cosmic Rebirth");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::GraveyardCard(engine)));
    pay_rest(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, engine), Some(ZoneType::Hand));
    s.assert_life(0, 23);
}

/// Mana value 3 or less: the owner may put it onto the battlefield, and still gains 3.
#[test]
fn cosmic_rebirth_puts_a_small_card_onto_the_battlefield() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::zone_of,
        play::{cast_card, pay_rest, resolve_everything},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Cosmic Rebirth", "Gray Ogre"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let card = force_new_card_in_hand(&mut s, 0, "Cosmic Rebirth");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    pay_rest(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Battlefield));
    s.assert_life(0, 23);
}

/// Declining the optional put leaves a small card to go to hand instead.
#[test]
fn cosmic_rebirth_declined_small_card_goes_to_hand() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::zone_of,
        play::{cast_card, choose, pay_rest, resolve_everything},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Cosmic Rebirth", "Gray Ogre"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let card = force_new_card_in_hand(&mut s, 0, "Cosmic Rebirth");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    pay_rest(&mut s);
    crate::support::play::pass_until(&mut s, managym::agent::action::ActionSpaceKind::Modal);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
    s.assert_life(0, 23);
}

const CALIX: &str = "Calix, Guided by Fate";

fn attach(s: &mut Scenario, attachment: PermanentId, host: PermanentId) {
    let target = AttachmentTarget::Permanent(card_of(s, host));
    s.game_mut().state.permanents[attachment]
        .as_mut()
        .unwrap()
        .attached_to = Some(target);
}

fn calix_attack(attacker: &str, attachment: Option<(usize, &str)>) -> Scenario {
    let mut s = five_color_setup(&[
        CALIX,
        "Terrasymbiosis",
        "Rancor",
        "Gray Ogre",
        "Swiftfoot Boots",
    ]);
    let calix = s.force_permanent_on_battlefield(0, CALIX);
    s.force_permanent_on_battlefield(0, "Terrasymbiosis");
    let host = if attacker == CALIX {
        calix
    } else {
        s.force_permanent_on_battlefield(0, attacker)
    };
    clear_summoning_sickness(&mut s, host);
    if let Some((owner, name)) = attachment {
        let id = s.force_permanent_on_battlefield(owner, name);
        attach(&mut s, id, host);
    }
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, host);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    s
}

fn accept_calix_copy(s: &mut Scenario) {
    pass_until(s, ActionSpaceKind::PayOrNot);
    choose(s, |a| matches!(a, Action::PayCost { .. }));
    if s.action_space().kind != ActionSpaceKind::Priority {
        choose(s, |_| true);
    }
    settle(s);
}

#[test]
fn calix_copies_an_enchantment_when_a_creature_enchanted_by_your_aura_connects() {
    let mut s = calix_attack("Gray Ogre", Some((0, "Rancor")));
    accept_calix_copy(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Terrasymbiosis").len(), 2);
}

#[test]
fn calix_counts_an_aura_an_opponent_controls_as_enchanting() {
    let mut s = calix_attack("Gray Ogre", Some((1, "Rancor")));
    accept_calix_copy(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Terrasymbiosis").len(), 2);
}

#[test]
fn calix_itself_connecting_copies_an_enchantment() {
    let mut s = calix_attack(CALIX, None);
    accept_calix_copy(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Terrasymbiosis").len(), 2);
}

#[test]
fn calix_ignores_an_unenchanted_creature_connecting() {
    let mut s = calix_attack("Gray Ogre", None);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Terrasymbiosis").len(), 1);
}

/// Pass priority through the damage step, reporting whether Calix ever
/// offered its optional copy.
fn calix_offers_copy(s: &mut Scenario) -> bool {
    for _ in 0..8 {
        match s.action_space().kind {
            ActionSpaceKind::PayOrNot => return true,
            ActionSpaceKind::OrderTriggers => s.step_action(0),
            _ => s.pass_priority(),
        }
    }
    false
}

/// Oracle ruling (2023-05-12): "a nonlegendary enchantment you control" —
/// Calix alone gives nothing to copy, so no offer is made and the
/// once-each-turn cap stays unspent.
#[test]
fn calix_controlling_only_legendary_enchantments_offers_no_copy() {
    let mut s = five_color_setup(&[CALIX]);
    let calix = s.force_permanent_on_battlefield(0, CALIX);
    clear_summoning_sickness(&mut s, calix);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, calix);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    assert!(!calix_offers_copy(&mut s));
}

/// An equipped (not enchanted) creature is not "enchanted".
#[test]
fn calix_ignores_an_equipped_but_unenchanted_creature_connecting() {
    let mut s = calix_attack("Gray Ogre", Some((0, "Swiftfoot Boots")));
    assert!(!calix_offers_copy(&mut s));
}

/// An enchanted Calix is one source, so it triggers once.
#[test]
fn calix_enchanted_and_connecting_triggers_once() {
    let mut s = calix_attack(CALIX, Some((1, "Rancor")));
    accept_calix_copy(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Terrasymbiosis").len(), 2);
    assert!(!calix_offers_copy(&mut s));
}

fn calix_and_enchanted_ogre_attack(aura_owner: usize) -> Scenario {
    let mut s = five_color_setup(&[CALIX, "Terrasymbiosis", "Rancor", "Gray Ogre"]);
    let calix = s.force_permanent_on_battlefield(0, CALIX);
    s.force_permanent_on_battlefield(0, "Terrasymbiosis");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    for id in [calix, ogre] {
        clear_summoning_sickness(&mut s, id);
    }
    let rancor = s.force_permanent_on_battlefield(aura_owner, "Rancor");
    attach(&mut s, rancor, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[calix, ogre]);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    s
}

/// Declining one of two simultaneous triggers leaves the other free to copy.
#[test]
fn calix_declining_one_simultaneous_trigger_lets_the_other_copy() {
    let mut s = calix_and_enchanted_ogre_attack(1);
    pass_until(&mut s, ActionSpaceKind::PayOrNot);
    choose(&mut s, |a| !matches!(a, Action::PayCost { .. }));
    accept_calix_copy(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Terrasymbiosis").len(), 2);
}

/// CR 303.4f: a copied Aura attaches without targeting, so it can enchant a
/// hexproof creature an opponent controls.
#[test]
fn calix_copy_of_an_aura_attaches_without_targeting() {
    let mut s = five_color_setup(&[CALIX, "Rancor", "Gray Ogre", "Slippery Bogle"]);
    s.force_permanent_on_battlefield(0, CALIX);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let bogle = s.force_permanent_on_battlefield(1, "Slippery Bogle");
    let rancor = s.force_permanent_on_battlefield(0, "Rancor");
    attach(&mut s, rancor, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    pass_until(&mut s, ActionSpaceKind::PayOrNot);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    choose(&mut s, |_| true);
    choose(
        &mut s,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == bogle),
    );
    settle(&mut s);
    let copy = s
        .battlefield_permanents_named(0, "Rancor")
        .into_iter()
        .find(|p| *p != rancor)
        .expect("the copy entered");
    assert_eq!(
        s.game().state.permanents[copy]
            .as_ref()
            .unwrap()
            .attached_to,
        Some(AttachmentTarget::Permanent(card_of(&s, bogle)))
    );
}

/// Oracle ruling (2023-05-12): Calix is its own Constellation target when it
/// enters.
#[test]
fn calix_may_put_the_counter_on_itself_as_it_enters() {
    use crate::support::{inspect::counters_of, play::enter_and_settle};
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&[CALIX]);
    enter_and_settle(&mut s, CALIX);
    settle(&mut s);
    let calix = s.battlefield_permanents_named(0, CALIX)[0];
    assert_eq!(counters_of(&s, calix, CounterKind::PlusOnePlusOne), 1);
}

/// Oracle ruling (2023-05-12): the copied enchantment is chosen on
/// resolution, not targeted.
#[test]
fn calix_chooses_its_copy_on_resolution_without_targeting() {
    let mut s = calix_attack("Gray Ogre", Some((0, "Rancor")));
    pass_until(&mut s, ActionSpaceKind::PayOrNot);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert_ne!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    choose(&mut s, |_| true);
    settle(&mut s);
}

/// Oracle ruling (2023-05-12): once a token is made, the other queued
/// triggers that turn do nothing.
#[test]
fn calix_copies_only_once_per_turn_across_simultaneous_triggers() {
    let mut s = calix_and_enchanted_ogre_attack(0);
    accept_calix_copy(&mut s);
    let enchantments = s.battlefield_permanents_named(0, "Terrasymbiosis").len()
        + s.battlefield_permanents_named(0, "Rancor").len();
    assert_eq!(enchantments, 3, "one copy from two triggers");
}

/// Nissa, Resurgent Animist: each landfall adds one mana of the chosen color.
#[test]
fn nissa_resurgent_animist_landfall_adds_one_chosen_mana() {
    use crate::support::{
        game::five_color_setup,
        play::{enter_and_settle, settle},
    };
    let mut s = five_color_setup(&["Nissa, Resurgent Animist", "Forest"]);
    s.force_permanent_on_battlefield(0, "Nissa, Resurgent Animist");
    s.set_player_mana_pool(0, "");
    s.allow_priority_floats();
    enter_and_settle(&mut s, "Forest");
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
}

const NISSA_RESURGENT: &str = "Nissa, Resurgent Animist";

/// Nissa's landfall ability uses the stack (it is not a mana ability), reveals only on its
/// second resolution each turn, and from the third resolution on just adds mana.
#[test]
fn nissa_resurgent_animist_landfall_uses_the_stack_and_reveals_only_on_the_second_resolution() {
    use crate::support::{
        game::five_color_setup,
        play::{enter_and_settle, move_and_settle, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&[NISSA_RESURGENT, "Forest"]);
    s.force_permanent_on_battlefield(0, NISSA_RESURGENT);
    s.set_player_mana_pool(0, "");
    s.allow_priority_floats();

    let land = crate::support::inspect::library_card(&s, 0, "Forest");
    crate::support::game::move_card(&mut s, land, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(
        s.game().state.players[0].mana_pool.total(),
        0,
        "the ability waits on the stack and can be responded to"
    );
    assert!(
        !s.game().state.pending_triggers.is_empty() || !s.game().state.stack_objects.is_empty()
    );
    s.pass_priority();
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 1);

    let hand = s.zone_size(0, ZoneType::Hand);
    enter_and_settle(&mut s, "Forest");
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
    assert_eq!(
        s.zone_size(0, ZoneType::Hand),
        hand + 1,
        "second resolution reveals"
    );

    let (hand, library) = (
        s.zone_size(0, ZoneType::Hand),
        s.zone_size(0, ZoneType::Library),
    );
    let third = crate::support::inspect::library_card(&s, 0, "Forest");
    move_and_settle(&mut s, third, ZoneType::Battlefield);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 3);
    assert_eq!(
        s.zone_size(0, ZoneType::Hand),
        hand,
        "third resolution only adds mana"
    );
    assert_eq!(
        s.zone_size(0, ZoneType::Library),
        library - 1,
        "only the land left"
    );
}

/// With no Elf or Elemental in the library, the second resolution reveals the whole library
/// and puts every card back: no card reaches the hand and none is lost.
#[test]
fn nissa_resurgent_animist_without_an_elf_or_elemental_returns_the_whole_library() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        play::{enter_and_settle, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&[NISSA_RESURGENT, "Forest"]);
    s.force_permanent_on_battlefield(0, NISSA_RESURGENT);
    for _ in 0..3 {
        plant_in_graveyard(&mut s, 0, NISSA_RESURGENT);
    }
    s.set_player_mana_pool(0, "");
    s.allow_priority_floats();
    enter_and_settle(&mut s, "Forest");
    settle(&mut s);
    let (hand, library) = (
        s.zone_size(0, ZoneType::Hand),
        s.zone_size(0, ZoneType::Library),
    );
    enter_and_settle(&mut s, "Forest");
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
    assert_eq!(
        s.zone_size(0, ZoneType::Hand),
        hand,
        "no Elf or Elemental to take"
    );
    assert_eq!(
        s.zone_size(0, ZoneType::Library),
        library - 1,
        "library intact but the land"
    );
}

/// Karn's power and toughness equal the greatest mana value among artifacts
/// its controller controls, itself included.
#[test]
fn karn_legacy_reforged_is_as_big_as_the_greatest_artifact() {
    use crate::support::game::five_color_setup;
    let mut s = five_color_setup(&["Karn, Legacy Reforged", "Ichor Wellspring"]);
    let karn = s.force_permanent_on_battlefield(0, "Karn, Legacy Reforged");
    s.force_permanent_on_battlefield(0, "Ichor Wellspring");
    let c = s.game().characteristics(karn);
    assert_eq!((c.power, c.toughness), (5, 5));
}

/// Karn adds `{C}` for each artifact at upkeep, and the mana survives the
/// steps that follow until end of turn.
#[test]
fn karn_legacy_reforged_upkeep_mana_persists_through_the_turn() {
    use crate::support::{game::five_color_unfunded_setup, play::settle};
    use managym::flow::turn::StepKind;

    let mut s = five_color_unfunded_setup(&["Karn, Legacy Reforged", "Ichor Wellspring"]);
    s.force_permanent_on_battlefield(0, "Karn, Legacy Reforged");
    s.force_permanent_on_battlefield(0, "Ichor Wellspring");
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle(&mut s);
    s.advance_to_step(StepKind::Main);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
}

/// Karn, Legacy Reforged rulings 2023-05-12: the upkeep ability uses the
/// stack and counts artifacts as it resolves, and its mana pays for
/// artifact spells but not nonartifact spells.
#[test]
fn karn_legacy_reforged_counts_on_resolution_and_only_pays_for_artifacts() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{castable, settle},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_unfunded_setup(&[
        "Karn, Legacy Reforged",
        "Ichor Wellspring",
        "Mox Amber",
        "Changeling Wayfinder",
        "Fire Nation Cadets",
    ]);
    s.force_permanent_on_battlefield(0, "Karn, Legacy Reforged");
    s.force_permanent_on_battlefield(0, "Ichor Wellspring");
    let cadets = s.force_permanent_on_battlefield(0, "Fire Nation Cadets");
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "an ability, not a mana ability"
    );
    s.force_permanent_on_battlefield(0, "Mox Amber");
    settle(&mut s);
    s.advance_to_step(StepKind::Main);
    assert_eq!(
        s.game().state.players[0].mana_pool.total(),
        3,
        "counted on resolution"
    );
    let wayfinder = force_new_card_in_hand(&mut s, 0, "Changeling Wayfinder");
    let artifact = force_new_card_in_hand(&mut s, 0, "Ichor Wellspring");
    assert!(!castable(&mut s, wayfinder), "no nonartifact spells");
    assert!(castable(&mut s, artifact));
    // Ruling: the mana also pays for activated abilities of nonartifacts.
    s.allow_priority_floats();
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(crate::support::play::offers_ability(&mut s, cadets, 0));
    crate::support::play::activate(&mut s, cadets, 0);
    settle(&mut s);
    assert_eq!(
        s.game().state.players[0].mana_pool.total(),
        1,
        "{{2}} paid from the restricted pool"
    );
}

/// Karn, Legacy Reforged ruling 2023-05-12: its characteristic-defining
/// power and toughness apply in every zone, counting the other artifacts
/// its controller has on the battlefield.
#[test]
fn karn_legacy_reforged_is_as_big_as_the_greatest_artifact_in_every_zone() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand, move_card};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Karn, Legacy Reforged", "Ichor Wellspring"]);
    s.force_permanent_on_battlefield(0, "Ichor Wellspring");
    let mut karn = force_new_card_in_hand(&mut s, 0, "Karn, Legacy Reforged");
    assert_eq!(s.game().object_pt(karn), (2, 2), "hand");
    for zone in [ZoneType::Graveyard, ZoneType::Exile, ZoneType::Library] {
        karn = move_card(&mut s, karn, zone);
        assert_eq!(s.game().object_pt(karn), (2, 2), "{zone:?}");
    }
}

mod pia_nalaar_consul_of_revival {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, pin_top},
        inspect::{keywords, now},
        play::{cast, cast_card, enter_and_settle, settle},
    };
    use managym::state::card::Keyword;

    #[test]
    fn thopters_you_control_have_haste() {
        let mut s = five_color_setup(&["Pia Nalaar, Consul of Revival", "Pia and Kiran Nalaar"]);
        s.force_permanent_on_battlefield(0, "Pia Nalaar, Consul of Revival");
        enter_and_settle(&mut s, "Pia and Kiran Nalaar");
        let thopters = s.battlefield_permanents_named(0, "Thopter Token");
        assert_eq!(thopters.len(), 2);
        for thopter in thopters {
            assert!(keywords(&s, thopter).has(Keyword::Haste));
        }
    }

    /// Ruling c6df7146: removing Pia after a Thopter attacked does not take
    /// that Thopter out of combat.
    #[test]
    fn an_attacking_thopter_stays_in_combat_after_pia_leaves() {
        use crate::support::play::attack_with;
        use managym::{flow::turn::StepKind, state::game_object::Target};
        let mut s = five_color_setup(&[
            "Pia Nalaar, Consul of Revival",
            "Pia and Kiran Nalaar",
            "Lightning Bolt",
        ]);
        let pia = s.force_permanent_on_battlefield(0, "Pia Nalaar, Consul of Revival");
        enter_and_settle(&mut s, "Pia and Kiran Nalaar");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        // Identical Thopters are offered as one interchangeable attacker.
        let thopter = match s.action_space().actions[0] {
            managym::agent::action::Action::DeclareAttacker { permanent, .. } => permanent,
            _ => panic!("attackers offered"),
        };
        attack_with(&mut s, thopter);
        s.set_player_mana_pool(0, "RR");
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Permanent(pia)));
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Pia Nalaar, Consul of Revival")
            .is_empty());
        assert!(!keywords(&s, thopter).has(Keyword::Haste));
        let combat = s.game().state.combat.as_ref().expect("still in combat");
        assert!(combat.attack_targets.iter().any(|(id, _)| *id == thopter));
    }

    #[test]
    fn casting_from_hand_makes_no_thopter() {
        let mut s = five_color_setup(&["Pia Nalaar, Consul of Revival", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Pia Nalaar, Consul of Revival");
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        s.set_player_mana_pool(0, "2R");
        cast_card(&mut s, ogre);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        assert!(s
            .battlefield_permanents_named(0, "Thopter Token")
            .is_empty());
    }

    #[test]
    fn casting_from_exile_makes_a_thopter() {
        let mut s = five_color_setup(&[
            "Pia Nalaar, Consul of Revival",
            "Reckless Impulse",
            "Gray Ogre",
            "Mountain",
        ]);
        s.force_permanent_on_battlefield(0, "Pia Nalaar, Consul of Revival");
        let cards = pin_top(&mut s, &["Mountain", "Gray Ogre"]);
        s.set_player_mana_pool(0, "RR");
        cast(&mut s, "Reckless Impulse");
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Thopter Token")
            .is_empty());
        s.set_player_mana_pool(0, "2R");
        let ogre = now(&s, cards[1]);
        cast_card(&mut s, ogre);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Thopter Token").len(), 1);
    }
}

mod tranquil_frillback {
    use crate::support::{
        game::{five_color_setup, move_card, Scenario},
        inspect::library_card,
        play::{choose, choose_mode, pass_until, pay_committed, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::zone::ZoneType,
    };

    fn enter(pool: &str) -> Scenario {
        let mut s = five_color_setup(&["Tranquil Frillback"]);
        s.set_player_mana_pool(0, pool);
        let id = library_card(&mut s, 0, "Tranquil Frillback");
        move_card(&mut s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::Modal);
        s
    }

    fn offered_counts(s: &Scenario) -> Vec<usize> {
        s.action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::ChooseMode { mode, .. } => Some(*mode),
                _ => None,
            })
            .collect()
    }

    /// CR 118.12: "up to three times" caps the count at 3 however much
    /// green mana is available.
    #[test]
    fn payment_count_is_capped_at_three() {
        let s = enter("GGGGG");
        assert_eq!(offered_counts(&s), vec![1, 2, 3]);
    }

    /// Only as many counts as can be paid are offered.
    #[test]
    fn payment_count_is_limited_by_available_mana() {
        let s = enter("G");
        assert_eq!(offered_counts(&s), vec![1]);
    }

    /// CR 603.12: declining the payment never creates the reflexive trigger.
    #[test]
    fn declining_makes_no_reflexive_trigger() {
        let mut s = enter("GGG");
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        assert!(s.game().state.stack_objects.is_empty());
        settle(&mut s);
        assert_eq!(s.life(0), 20);
    }

    /// CR 700.2: paying once chooses at most one mode; with no artifact or
    /// enchantment on the battlefield only the other two are offered.
    #[test]
    fn paying_once_chooses_up_to_one_mode() {
        let mut s = enter("G");
        choose_mode(&mut s, 1);
        pay_committed(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
        assert_eq!(offered_counts(&s), vec![1, 2]);
        choose_mode(&mut s, 2);
        settle(&mut s);
        assert_eq!(s.life(0), 24);
    }

    /// Paying twice allows two distinct modes, never the same mode twice.
    #[test]
    fn paying_twice_chooses_two_distinct_modes() {
        let mut s = enter("GG");
        choose_mode(&mut s, 2);
        pay_committed(&mut s);
        choose_mode(&mut s, 1);
        // Modes are chosen in printed order and never repeated.
        assert_eq!(offered_counts(&s), vec![2]);
        choose_mode(&mut s, 2);
        settle(&mut s);
        assert_eq!(s.life(0), 24);
    }
}

mod mtgo_pioneer_3 {
    #[allow(unused_imports)]
    use crate::support::{game::*, inspect::*, play::*};
    #[allow(unused_imports)]
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    #[test]
    fn coppercoat_vanguard_pumps_and_wards_only_other_humans() {
        let mut s = five_color_setup(&["Coppercoat Vanguard", "Shock"]);
        let first = s.force_permanent_on_battlefield(0, "Coppercoat Vanguard");
        assert_eq!(s.game().characteristics(first).power, 2);
        let second = s.force_permanent_on_battlefield(0, "Coppercoat Vanguard");
        assert_eq!(s.game().characteristics(first).power, 3);
        assert_eq!(s.game().characteristics(second).power, 3);
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(1, "RRR");
        force_new_card_in_hand(&mut s, 1, "Shock");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(&mut s, |a| matches!(a, Action::CastSpell { .. }));
        assert!(s.choose_target(Target::Permanent(first)));
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot, "ward asks");
    }
}
