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

/// Calix at the combat-damage step with an enchantment to copy; `host` is
/// the creature that will attack, optionally enchanted by `aura_owner`'s Rancor.
fn calix_attack(
    aura_owner: Option<usize>,
    attacker: &str,
) -> (crate::support::game::Scenario, usize) {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::card_of,
        play::attack_with,
    };
    use managym::{flow::turn::StepKind, state::game_object::AttachmentTarget};
    let mut s = five_color_setup(&[
        "Calix, Guided by Fate",
        "Terrasymbiosis",
        "Rancor",
        "Gray Ogre",
    ]);
    let calix = s.force_permanent_on_battlefield(0, "Calix, Guided by Fate");
    s.force_permanent_on_battlefield(0, "Terrasymbiosis");
    let host = if attacker == "Calix, Guided by Fate" {
        calix
    } else {
        s.force_permanent_on_battlefield(0, "Gray Ogre")
    };
    clear_summoning_sickness(&mut s, host);
    if let Some(owner) = aura_owner {
        let rancor = s.force_permanent_on_battlefield(owner, "Rancor");
        let donor = card_of(&s, host);
        s.game_mut().state.permanents[rancor]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(donor));
    }
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, host);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    (s, 0)
}

fn accept_calix_copy(s: &mut crate::support::game::Scenario) {
    use crate::support::play::{choose, pass_until, settle};
    use managym::agent::action::{Action, ActionSpaceKind};
    pass_until(s, ActionSpaceKind::PayOrNot);
    choose(s, |a| matches!(a, Action::PayCost { .. }));
    if s.action_space().kind != ActionSpaceKind::Priority {
        choose(s, |_| true);
    }
    settle(s);
}

#[test]
fn calix_copies_an_enchantment_when_a_creature_enchanted_by_your_aura_connects() {
    let (mut s, _) = calix_attack(Some(0), "Gray Ogre");
    accept_calix_copy(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Terrasymbiosis").len(), 2);
}

#[test]
fn calix_counts_an_aura_an_opponent_controls_as_enchanting() {
    let (mut s, _) = calix_attack(Some(1), "Gray Ogre");
    accept_calix_copy(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Terrasymbiosis").len(), 2);
}

#[test]
fn calix_itself_connecting_copies_an_enchantment() {
    let (mut s, _) = calix_attack(None, "Calix, Guided by Fate");
    accept_calix_copy(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Terrasymbiosis").len(), 2);
}

#[test]
fn calix_ignores_an_unenchanted_creature_connecting() {
    let (mut s, _) = calix_attack(None, "Gray Ogre");
    crate::support::play::settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Terrasymbiosis").len(), 1);
}

/// Pass priority through the damage step, reporting whether Calix ever
/// offered its optional copy.
fn calix_offers_copy(s: &mut crate::support::game::Scenario) -> bool {
    use managym::agent::action::ActionSpaceKind;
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
    use crate::support::game::five_color_setup;
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Calix, Guided by Fate"]);
    let calix = s.force_permanent_on_battlefield(0, "Calix, Guided by Fate");
    clear_summoning_sickness(&mut s, calix);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, calix);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    assert!(!calix_offers_copy(&mut s));
}

/// An equipped (not enchanted) creature is not "enchanted".
#[test]
fn calix_ignores_an_equipped_but_unenchanted_creature_connecting() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::card_of,
        play::attack_with,
    };
    use managym::{flow::turn::StepKind, state::game_object::AttachmentTarget};
    let mut s = five_color_setup(&[
        "Calix, Guided by Fate",
        "Terrasymbiosis",
        "Swiftfoot Boots",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Calix, Guided by Fate");
    s.force_permanent_on_battlefield(0, "Terrasymbiosis");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let boots = s.force_permanent_on_battlefield(0, "Swiftfoot Boots");
    let donor = card_of(&s, ogre);
    s.game_mut().state.permanents[boots]
        .as_mut()
        .unwrap()
        .attached_to = Some(AttachmentTarget::Permanent(donor));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    assert!(!calix_offers_copy(&mut s));
}

/// An enchanted Calix is one source, so it triggers once.
#[test]
fn calix_enchanted_and_connecting_triggers_once() {
    let (mut s, _) = calix_attack(Some(1), "Calix, Guided by Fate");
    accept_calix_copy(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Terrasymbiosis").len(), 2);
    assert!(!calix_offers_copy(&mut s));
}

/// Declining one of two simultaneous triggers leaves the other free to copy.
#[test]
fn calix_declining_one_simultaneous_trigger_lets_the_other_copy() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::card_of,
        play::{attack_with_group, choose, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::game_object::AttachmentTarget,
    };
    let mut s = five_color_setup(&[
        "Calix, Guided by Fate",
        "Terrasymbiosis",
        "Rancor",
        "Gray Ogre",
    ]);
    let calix = s.force_permanent_on_battlefield(0, "Calix, Guided by Fate");
    s.force_permanent_on_battlefield(0, "Terrasymbiosis");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    for id in [calix, ogre] {
        clear_summoning_sickness(&mut s, id);
    }
    let rancor = s.force_permanent_on_battlefield(1, "Rancor");
    let donor = card_of(&s, ogre);
    s.game_mut().state.permanents[rancor]
        .as_mut()
        .unwrap()
        .attached_to = Some(AttachmentTarget::Permanent(donor));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[calix, ogre]);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    assert!(calix_offers_copy(&mut s));
    choose(&mut s, |a| !matches!(a, Action::PayCost { .. }));
    assert!(calix_offers_copy(&mut s), "the second trigger still offers");
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    if s.action_space().kind != ActionSpaceKind::Priority {
        choose(&mut s, |_| true);
    }
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Terrasymbiosis").len(), 2);
}

/// CR 303.4f: a copied Aura attaches without targeting, so it works on a
/// hexproof host.
#[test]
fn calix_copy_of_an_aura_attaches_without_targeting() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::card_of,
        play::attack_with,
    };
    use managym::{flow::turn::StepKind, state::game_object::AttachmentTarget};
    let mut s = five_color_setup(&["Calix, Guided by Fate", "Rancor", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Calix, Guided by Fate");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let rancor = s.force_permanent_on_battlefield(0, "Rancor");
    let donor = card_of(&s, ogre);
    s.game_mut().state.permanents[rancor]
        .as_mut()
        .unwrap()
        .attached_to = Some(AttachmentTarget::Permanent(donor));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    accept_calix_copy(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Rancor").len(), 2);
}

/// Oracle ruling (2023-05-12): Calix is its own Constellation target when it
/// enters.
#[test]
fn calix_may_put_the_counter_on_itself_as_it_enters() {
    use crate::support::{
        game::five_color_setup,
        inspect::counters_of,
        play::{enter_and_settle, settle},
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Calix, Guided by Fate"]);
    enter_and_settle(&mut s, "Calix, Guided by Fate");
    settle(&mut s);
    let calix = s.battlefield_permanents_named(0, "Calix, Guided by Fate")[0];
    assert_eq!(counters_of(&s, calix, CounterKind::PlusOnePlusOne), 1);
}

/// Oracle ruling (2023-05-12): the copied enchantment is chosen on
/// resolution, not targeted.
#[test]
fn calix_chooses_its_copy_on_resolution_without_targeting() {
    use crate::support::play::{choose, pass_until, settle};
    use managym::agent::action::{Action, ActionSpaceKind};
    let (mut s, _) = calix_attack(Some(0), "Gray Ogre");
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
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::card_of,
        play::{attack_with_group, settle},
    };
    use managym::{flow::turn::StepKind, state::game_object::AttachmentTarget};
    let mut s = five_color_setup(&[
        "Calix, Guided by Fate",
        "Terrasymbiosis",
        "Rancor",
        "Gray Ogre",
    ]);
    let calix = s.force_permanent_on_battlefield(0, "Calix, Guided by Fate");
    s.force_permanent_on_battlefield(0, "Terrasymbiosis");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let rancor = s.force_permanent_on_battlefield(0, "Rancor");
    let donor = card_of(&s, ogre);
    s.game_mut().state.permanents[rancor]
        .as_mut()
        .unwrap()
        .attached_to = Some(AttachmentTarget::Permanent(donor));
    clear_summoning_sickness(&mut s, calix);
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[calix, ogre]);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    accept_calix_copy(&mut s);
    settle(&mut s);
    let copies = |s: &crate::support::game::Scenario| {
        ["Terrasymbiosis", "Rancor"]
            .iter()
            .map(|n| s.battlefield_permanents_named(0, n).len())
            .sum::<usize>()
    };
    assert_eq!(copies(&s), 3, "one copy from two triggers");
}
