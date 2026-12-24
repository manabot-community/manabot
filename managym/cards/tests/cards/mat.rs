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
