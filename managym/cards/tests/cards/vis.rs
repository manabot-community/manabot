//! Tests for cards filed in `src/vis.rs`, in card order.

use crate::support::{
    game::five_color_setup,
    play::{cast_owned, choose_mode, settle},
};
use managym::state::zone::ZoneType;

#[test]
fn prosperity_has_each_player_draw_x() {
    let mut s = five_color_setup(&["Prosperity"]);
    s.set_player_mana_pool(0, "2U");
    cast_owned(&mut s, "Prosperity");
    let hands = [
        s.zone_size(0, ZoneType::Hand),
        s.zone_size(1, ZoneType::Hand),
    ];
    choose_mode(&mut s, 2);
    settle(&mut s);
    // Prosperity left the hand as it was announced (CR 601.2a).
    s.assert_zone_size(0, ZoneType::Hand, hands[0] + 2);
    s.assert_zone_size(1, ZoneType::Hand, hands[1] + 2);
}

#[test]
fn prosperity_draws_the_game_when_both_libraries_run_out() {
    use crate::support::{
        game::{move_card, move_to_hand},
        inspect::library,
        play::cast_card,
    };

    let mut s = five_color_setup(&["Prosperity"]);
    let prosperity = move_to_hand(&mut s, "Prosperity");
    for player in 0..2 {
        for card in library(&s, player).into_iter().skip(1) {
            move_card(&mut s, card, ZoneType::Exile);
        }
    }
    s.set_player_mana_pool(0, "2U");
    cast_card(&mut s, prosperity);
    let hands = [0, 1].map(|player| s.zone_size(player, ZoneType::Hand));
    choose_mode(&mut s, 2);
    settle(&mut s);
    assert!(s.game().is_game_over());
    assert_eq!(s.game().winner_index(), None);
    for (player, before) in hands.into_iter().enumerate() {
        s.assert_zone_size(player, ZoneType::Hand, before + 1);
    }
}

/// Emerald Charm untaps a permanent, destroys a non-Aura enchantment (not an
/// Aura) or removes a creature's flying for the turn.
#[test]
fn emerald_charm_modes_untap_destroy_non_auras_and_remove_flying() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, keywords, tapped, zone_of},
        play::{cast, choose_mode, settle},
    };
    use managym::state::{card::Keyword, game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&[
        "Emerald Charm",
        "Wind Drake",
        "Intruder Alarm",
        "Pacifism",
        "Gray Ogre",
    ]);
    let drake = s.force_permanent_on_battlefield(1, "Wind Drake");
    let alarm = s.force_permanent_on_battlefield(1, "Intruder Alarm");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let pacifism = s.force_permanent_on_battlefield(1, "Pacifism");
    s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;

    cast(&mut s, "Emerald Charm");
    choose_mode(&mut s, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(!tapped(&s, ogre));

    cast(&mut s, "Emerald Charm");
    choose_mode(&mut s, 1);
    assert!(!s.choose_target(Target::Permanent(pacifism)));
    assert!(s.choose_target(Target::Permanent(alarm)));
    let alarm_card = card_of(&s, alarm);
    settle(&mut s);
    assert_eq!(zone_of(&s, alarm_card), Some(ZoneType::Graveyard));

    cast(&mut s, "Emerald Charm");
    choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(drake)));
    settle(&mut s);
    assert!(!keywords(&s, drake).has(Keyword::Flying));
}

/// Man-o'-War returns a creature to its owner's hand when it enters, itself
/// included when it is the only creature.
#[test]
fn man_o_war_bounces_a_creature_even_itself() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{enter_until_target, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Man-o'-War", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    enter_until_target(&mut s, "Man-o'-War");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Hand));

    let mut s = five_color_setup(&["Man-o'-War"]);
    let id = enter_until_target(&mut s, "Man-o'-War");
    let man = crate::support::inspect::permanent_of(&s, id).unwrap();
    assert!(s.choose_target(Target::Permanent(man)));
    settle(&mut s);
    assert_eq!(zone_of(&s, id), Some(ZoneType::Hand));
}

#[test]
fn vampiric_tutor_puts_the_found_card_on_top_and_costs_two_life() {
    use crate::support::play::{select_card, spend_colorless};
    let mut s = five_color_setup(&["Vampiric Tutor", "Craw Wurm"]);
    let wurm = crate::support::inspect::library_card(&s, 0, "Craw Wurm");
    cast_owned(&mut s, "Vampiric Tutor");
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    select_card(&mut s, wurm);
    settle(&mut s);
    assert_eq!(crate::support::inspect::library_top(&s, 0), wurm);
    assert_eq!(s.life(0), 18);
}

#[test]
fn relentless_assault_untaps_previous_attackers_and_adds_combat_and_main() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        inspect::tapped,
        play::{attack_with, cast, pay_rest},
    };
    use managym::flow::turn::StepKind;

    let mut s = combat_priority_setup(&["Relentless Assault", "Adeline, Resplendent Cathar"]);
    let ogre = s.force_permanent_on_battlefield(0, "Adeline, Resplendent Cathar");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert!(!tapped(&s, ogre), "vigilance");
    let first_tokens = s.battlefield_permanents_named(0, "Human Token");
    assert_eq!(first_tokens.len(), 1);
    assert!(tapped(&s, first_tokens[0]));
    assert_eq!(s.life(1), 17);
    s.set_player_mana_pool(0, "2RR");
    cast(&mut s, "Relentless Assault");
    pay_rest(&mut s);
    settle(&mut s);
    assert!(
        tapped(&s, first_tokens[0]),
        "the token entered attacking and never attacked"
    );
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.battlefield_permanents_named(0, "Human Token").len(), 2);
    assert_eq!(s.life(1), 13);
}

#[test]
fn relentless_assault_follows_the_active_players_main_phase_and_only_untaps_in_combat() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand},
        inspect::tapped,
        play::{attack_with, cast_card, pay_rest},
    };
    use managym::{flow::turn::StepKind, state::game_object::PlayerId};

    for in_main in [false, true] {
        let mut s = five_color_setup(&["Relentless Assault", "Gray Ogre", "High Fae Trickster"]);
        s.game_mut().skip_trivial = false;
        s.force_permanent_on_battlefield(0, "High Fae Trickster");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        let spell = force_new_card_in_hand(&mut s, 0, "Relentless Assault");
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        if in_main {
            s.advance_to_active_step(1, StepKind::PostcombatMain);
        } else {
            s.advance_to_active_step(1, StepKind::EndOfCombat);
        }
        assert!(tapped(&s, ogre));
        s.set_player_mana_pool(0, "2RR");
        if s.action_space().player == Some(PlayerId(1)) {
            s.pass_priority();
        }
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        settle(&mut s);
        assert!(!tapped(&s, ogre));
        assert_eq!(
            s.game().state.turn.additional_combats.len(),
            usize::from(in_main)
        );
        if in_main {
            s.advance_to_active_step(1, StepKind::DeclareAttackers);
            attack_with(&mut s, ogre);
            s.advance_to_active_step(1, StepKind::PostcombatMain);
            assert_eq!(s.life(0), 16);
        }
    }
}
