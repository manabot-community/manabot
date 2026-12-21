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
