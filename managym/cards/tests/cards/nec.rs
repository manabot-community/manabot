//! Release to Memory: one graveyard exile and its plain Spirit tokens.
use crate::support::game::{move_card, move_to_hand};
use crate::support::inspect::zone_of;
use crate::support::{
    game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard},
    inspect::offered_targets,
    play::{attack_with, cast, pass_until, settle_targeting_opponent},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
    state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    },
};

#[test]
fn release_to_memory_exiles_only_the_opponents_graveyard_and_counts_creatures() {
    let mut s = five_color_setup(&["Release to Memory", "Gray Ogre", "Llanowar Elves"]);
    let own = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    let elf = plant_in_graveyard(&mut s, 1, "Llanowar Elves");
    let land = plant_in_graveyard(&mut s, 1, "Forest");
    s.set_player_mana_pool(0, "3W");
    cast(&mut s, "Release to Memory");
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        assert_eq!(offered_targets(&s), vec![Target::Player(PlayerId(1))]);
    }
    settle_targeting_opponent(&mut s);
    assert_eq!(zone_of(&s, own), Some(ZoneType::Graveyard));
    for card in [ogre, elf, land] {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), 0);
    let spirits = s.battlefield_permanents_named(0, "Spirit Token");
    assert_eq!(spirits.len(), 2);
    assert!(s.battlefield_permanents_named(1, "Spirit Token").is_empty());
    for id in spirits {
        let view = s.game().characteristics(id);
        assert_eq!(view.pt(), (1, 1));
        assert!(view.keywords.iter().next().is_none());
    }
}

#[test]
fn release_to_memory_counts_the_graveyard_at_resolution_and_not_preexisting_exile() {
    let mut s = five_color_setup(&["Release to Memory", "Gray Ogre", "Llanowar Elves"]);
    let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    s.set_player_mana_pool(0, "3W");
    cast(&mut s, "Release to Memory");
    // A response removes one creature and puts a different one in the graveyard.
    move_card(&mut s, ogre, ZoneType::Exile);
    let elf = plant_in_graveyard(&mut s, 1, "Llanowar Elves");
    settle_targeting_opponent(&mut s);
    assert_eq!(zone_of(&s, elf), Some(ZoneType::Exile));
    assert_eq!(s.battlefield_permanents_named(0, "Spirit Token").len(), 1);
}

#[test]
fn release_to_memory_accepts_an_empty_or_noncreature_graveyard_without_tokens() {
    for noncreature in [false, true] {
        let mut s = five_color_setup(&["Release to Memory"]);
        if noncreature {
            plant_in_graveyard(&mut s, 1, "Forest");
        }
        s.set_player_mana_pool(0, "3W");
        cast(&mut s, "Release to Memory");
        settle_targeting_opponent(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Graveyard), 0);
        assert!(s.battlefield_permanents_named(0, "Spirit Token").is_empty());
    }
}

#[test]
fn release_to_memory_spirits_block_and_are_blocked_by_nonspirits() {
    for spirit_attacking in [false, true] {
        let mut s = five_color_setup(&["Gray Ogre"]);
        let spirit = s
            .game_mut()
            .create_token(
                "token.plain_spirit",
                PlayerId(usize::from(!spirit_attacking)),
            )
            .unwrap();
        let ogre = s.force_permanent_on_battlefield(usize::from(spirit_attacking), "Gray Ogre");
        let (attacker, blocker) = if spirit_attacking {
            (spirit, ogre)
        } else {
            (ogre, spirit)
        };
        clear_summoning_sickness(&mut s, attacker);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, attacker);
        s.advance_to_active_step(0, StepKind::DeclareBlockers);
        assert!(s.action_space().actions.iter().any(|a| matches!(a,
            Action::DeclareBlocker { blocker: b, attacker: Some(a), .. } if *b == blocker && *a == attacker)));
    }
}

/// Cyberdrive Awakener: noncreature artifacts become 4/4 artifact creatures
/// and, as artifact creatures, gain flying from the Awakener.
#[test]
fn cyberdrive_awakener_animates_noncreature_artifacts() {
    use crate::support::play::{cast, settle, spend_colorless};
    let mut s = five_color_setup(&["Cyberdrive Awakener", "Sol Ring", "Ice Cream Kitty"]);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let kitty = s.force_permanent_on_battlefield(0, "Ice Cream Kitty");
    s.set_player_mana_pool(0, "5U");
    cast(&mut s, "Cyberdrive Awakener");
    spend_colorless(&mut s);
    settle(&mut s);
    let view = s.game().characteristics(ring);
    assert!(view
        .types
        .types
        .contains(&managym::state::card::CardType::Creature));
    assert_eq!((view.power, view.toughness), (4, 4));
    assert!(view.keywords.has(managym::state::card::Keyword::Flying));
    // An artifact that is already a creature is not "becoming" one, so it
    // keeps its own 1/3 base power and toughness (CR 613.1d, 613.4b).
    let kitty_view = s.game().characteristics(kitty);
    assert_eq!((kitty_view.power, kitty_view.toughness), (1, 3));
    assert!(kitty_view
        .keywords
        .has(managym::state::card::Keyword::Flying));
}

#[test]
fn silkguard_applies_counters_before_selecting_modified_creatures() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::{card_of, counters, keywords},
        play::{cast, choose_mode, pay_rest, settle},
    };
    use managym::state::{
        card::Keyword,
        game_object::{AttachmentTarget, Target},
        permanent::CounterKind,
    };
    for x in [0, 1] {
        let mut s = five_color_setup(&["Silkguard", "Gray Ogre", "Colossus Hammer", "Rancor"]);
        let target = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let modified = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let plain = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let opposing = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let equipment = s.force_permanent_on_battlefield(0, "Colossus Hammer");
        let aura = s.force_permanent_on_battlefield(0, "Rancor");
        let enemy_aura = s.force_permanent_on_battlefield(1, "Rancor");
        let enemy_gear = s.force_permanent_on_battlefield(1, "Colossus Hammer");
        let equipped = s.force_permanent_on_battlefield(0, "Gray Ogre");
        for (attachment, host) in [
            (aura, opposing),
            (enemy_aura, plain),
            (enemy_gear, equipped),
        ] {
            let host = card_of(&s, host);
            s.game_mut().state.permanents[attachment]
                .as_mut()
                .unwrap()
                .attached_to = Some(AttachmentTarget::Permanent(host));
        }
        set_counters(&mut s, modified, CounterKind::Stun, 1);
        cast(&mut s, "Silkguard");
        choose_mode(&mut s, x);
        if x != 0 {
            assert!(!s.choose_target(Target::Permanent(opposing)));
            assert!(s.choose_target(Target::Permanent(target)));
        }
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(counters(&s, target), x as i32);
        assert_eq!(keywords(&s, target).has(Keyword::Hexproof), x != 0);
        assert!(keywords(&s, modified).has(Keyword::Hexproof));
        assert!(keywords(&s, equipment).has(Keyword::Hexproof));
        assert!(!keywords(&s, plain).has(Keyword::Hexproof));
        assert!(!keywords(&s, opposing).has(Keyword::Hexproof));
        assert!(keywords(&s, aura).has(Keyword::Hexproof));
        assert!(keywords(&s, equipped).has(Keyword::Hexproof));
        assert!(!keywords(&s, enemy_gear).has(Keyword::Hexproof));
        assert!(!keywords(&s, enemy_aura).has(Keyword::Hexproof));
    }
}

#[test]
fn swift_reconfiguration_strips_both_creature_subtypes_from_an_artifact() {
    use crate::support::play::{cast, settle};
    let mut s = five_color_setup(&["Swift Reconfiguration", "Wurmcoil Engine"]);
    let wurm = s.force_permanent_on_battlefield(1, "Wurmcoil Engine");
    cast(&mut s, "Swift Reconfiguration");
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    let view = s.game().characteristics(wurm);
    assert!(!view.is_creature());
    assert!(view
        .types
        .types
        .contains(&managym::state::card::CardType::Artifact));
    assert_eq!(view.subtypes, ["Vehicle"]);
}

/// Swift Reconfiguration (CR 205.1a, 613.1d): the enchanted creature is a
/// noncreature Vehicle artifact that keeps its abilities and crews at 5,
/// and an attacker is removed from combat (CR 506.4).
#[test]
fn swift_reconfiguration_makes_a_vehicle_and_removes_an_attacker_from_combat() {
    use crate::support::play::{cast_card, settle};
    use managym::state::card::CardType;

    let mut s = five_color_setup(&["Swift Reconfiguration", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    assert!(s
        .game()
        .state
        .combat
        .as_ref()
        .unwrap()
        .attackers()
        .any(|a| a == ogre));
    let swift = move_to_hand(&mut s, "Swift Reconfiguration");
    assert!(crate::support::play::castable_with_pool(&mut s, "W", swift));
    cast_card(&mut s, swift);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    let view = s.game().characteristics(ogre);
    assert!(view.types.types.contains(&CardType::Artifact));
    assert!(!view.types.types.contains(&CardType::Creature));
    assert_eq!(view.subtypes, vec!["Vehicle".to_string()]);
    assert!(view.activated_abilities.iter().any(|a| a
        .costs
        .contains(&managym::state::ability::PaymentCost::crew(5))));
    assert!(!s
        .game()
        .state
        .combat
        .as_ref()
        .unwrap()
        .attackers()
        .any(|a| a == ogre));
}

/// Swift Reconfiguration rulings 2022-02-18: enchanting an Equipment creature
/// makes it a Vehicle that loses the Equipment subtype (CR 205.3, 613.1d),
/// and its crew 5 is crewed by tapping creatures with total power 5 or more
/// (CR 702.122).
#[test]
fn swift_reconfiguration_on_an_equipment_creature_drops_equipment_and_crews_at_five() {
    use crate::support::inspect::{card_of, tapped};
    use crate::support::play::{activate, cast_card, select_card, settle, spend_colorless};
    use managym::state::card::CardType;

    let mut s = five_color_setup(&[
        "Swift Reconfiguration",
        "Tezzeret's Touch",
        "Colossus Hammer",
        "Gray Ogre",
    ]);
    let gear = s.force_permanent_on_battlefield(0, "Colossus Hammer");
    let ogres: Vec<_> = (0..3)
        .map(|_| s.force_permanent_on_battlefield(0, "Gray Ogre"))
        .collect();
    for &o in &ogres {
        clear_summoning_sickness(&mut s, o);
    }
    let touch = move_to_hand(&mut s, "Tezzeret's Touch");
    cast_card(&mut s, touch);
    assert!(s.choose_target(Target::Permanent(gear)));
    spend_colorless(&mut s);
    settle(&mut s);
    let animated = s.game().characteristics(gear);
    assert!(animated.is_creature());
    assert!(animated.subtypes.contains(&"Equipment".to_string()));

    let swift = move_to_hand(&mut s, "Swift Reconfiguration");
    assert!(crate::support::play::castable_with_pool(&mut s, "W", swift));
    cast_card(&mut s, swift);
    assert!(s.choose_target(Target::Permanent(gear)));
    settle(&mut s);
    let view = s.game().characteristics(gear);
    assert!(view.types.types.contains(&CardType::Artifact));
    assert!(!view.is_creature());
    assert_eq!(view.subtypes, vec!["Vehicle".to_string()]);

    let crew = view
        .activated_abilities
        .iter()
        .position(|a| {
            a.costs
                .contains(&managym::state::ability::PaymentCost::crew(5))
        })
        .expect("crew 5");
    // Three Ogres (power 6) pay crew 5.
    activate(&mut s, gear, crew);
    for &o in &ogres {
        let card = card_of(&s, o);
        select_card(&mut s, card);
    }
    settle(&mut s);
    assert!(ogres.iter().all(|&o| tapped(&s, o)));
    assert!(s.game().characteristics(gear).is_creature());
}

/// Kappa Cannoneer grows and becomes unblockable whenever it or another
/// artifact you control enters.
#[test]
fn kappa_cannoneer_triggers_for_itself_and_other_artifacts() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, enter_and_settle, settle},
    };
    use managym::state::{game_object::PlayerId, permanent::CounterKind};
    let mut s = five_color_setup(&["Kappa Cannoneer", "Sol Ring"]);
    cast(&mut s, "Kappa Cannoneer");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    settle(&mut s);
    let kappa = s.battlefield_permanents_named(0, "Kappa Cannoneer")[0];
    let counters = |s: &crate::support::game::Scenario| {
        s.game().state.permanents[kappa]
            .as_ref()
            .unwrap()
            .counter_count(CounterKind::PlusOnePlusOne)
    };
    assert_eq!(counters(&s), 1);
    enter_and_settle(&mut s, "Sol Ring");
    assert_eq!(counters(&s), 2);
    let _ = PlayerId(0);
}

/// Shorikai works while it is not a creature, and its Pilots crew at power +2.
#[test]
fn shorikai_loots_for_a_pilot_that_crews_as_power_three() {
    use crate::support::inspect::{card_of, tapped};
    use crate::support::play::{activate, select_card, settle, spend_colorless};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Shorikai, Genesis Engine", "Gray Ogre"]);
    let shorikai = s.force_permanent_on_battlefield(0, "Shorikai, Genesis Engine");
    let hand = s.zone_size(0, ZoneType::Hand);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, shorikai, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(!s.game().characteristics(shorikai).is_creature());
    assert!(tapped(&s, shorikai));
    assert_eq!(
        s.zone_size(0, ZoneType::Hand),
        hand + 1,
        "drew two, discarded one"
    );
    let pilots = s.battlefield_permanents_named(0, "Pilot Token");
    assert_eq!(pilots.len(), 1);

    s.game_mut().state.permanents[shorikai]
        .as_mut()
        .unwrap()
        .tapped = false;
    let ogres: Vec<_> = (0..3)
        .map(|_| s.force_permanent_on_battlefield(0, "Gray Ogre"))
        .collect();
    for &p in pilots.iter().chain(&ogres) {
        clear_summoning_sickness(&mut s, p);
    }
    let crew = s
        .game()
        .characteristics(shorikai)
        .activated_abilities
        .iter()
        .position(|a| {
            a.costs
                .contains(&managym::state::ability::PaymentCost::crew(8))
        })
        .expect("crew 8");
    activate(&mut s, shorikai, crew);
    for &p in pilots.iter().chain(&ogres) {
        let card = card_of(&s, p);
        select_card(&mut s, card);
    }
    settle(&mut s);
    assert!(s.game().characteristics(shorikai).is_creature());
}

/// Crew 8 needs total power 8: two Pilots (power 2 + 2 = 6 with Shorikai's
/// bonus) cannot crew it.
#[test]
fn shorikai_two_pilots_cannot_crew_eight() {
    use crate::support::play::{activate, settle, spend_colorless};

    let mut s = five_color_setup(&["Shorikai, Genesis Engine"]);
    let shorikai = s.force_permanent_on_battlefield(0, "Shorikai, Genesis Engine");
    for _ in 0..2 {
        s.set_player_mana_pool(0, "1");
        activate(&mut s, shorikai, 0);
        spend_colorless(&mut s);
        settle(&mut s);
        s.game_mut().state.permanents[shorikai]
            .as_mut()
            .unwrap()
            .tapped = false;
    }
    let pilots = s.battlefield_permanents_named(0, "Pilot Token");
    assert_eq!(pilots.len(), 2);
    for &p in &pilots {
        clear_summoning_sickness(&mut s, p);
    }
    let crew = s
        .game()
        .characteristics(shorikai)
        .activated_abilities
        .iter()
        .position(|a| {
            a.costs
                .contains(&managym::state::ability::PaymentCost::crew(8))
        })
        .expect("crew 8");
    // Pilots' total power (6) cannot pay crew 8, so the ability is not offered.
    assert!(!crate::support::inspect::has_action(&s, |a| matches!(
        a,
        managym::agent::action::Action::ActivateAbility { ability_index, .. } if *ability_index == crew
    )));
    assert!(!s.game().characteristics(shorikai).is_creature());
}
