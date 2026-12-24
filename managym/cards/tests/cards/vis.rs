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
fn necromancy_sorcery_timing_returns_creature_without_cleanup_sacrifice() {
    use crate::support::{
        game::move_card,
        inspect::{library_card, permanent_of},
        play::{cast, resolve_top, spend_colorless},
    };
    use managym::{
        flow::turn::StepKind,
        state::game_object::{PlayerId, Target},
    };

    let mut s = five_color_setup(&["Necromancy", "Gray Ogre", "Disenchant"]);
    let ogre = library_card(&s, 1, "Gray Ogre");
    let graveyard = move_card(&mut s, ogre, ZoneType::Graveyard);
    let necromancy = cast(&mut s, "Necromancy");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    let aura = permanent_of(&s, necromancy).unwrap();
    assert!(!s.game().characteristics(aura).has_subtype("Aura"));
    assert!(s.choose_target(Target::GraveyardCard(graveyard)));
    settle(&mut s);
    assert!(s.game().characteristics(aura).has_subtype("Aura"));
    assert_eq!(
        s.game().state.permanents[permanent_of(&s, ogre).unwrap()]
            .as_ref()
            .unwrap()
            .controller,
        PlayerId(0)
    );
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(permanent_of(&s, necromancy).is_some());
    assert!(permanent_of(&s, ogre).is_some());

    s.set_player_mana_pool(0, "1W");
    s.pass_priority();
    cast(&mut s, "Disenchant");
    assert!(s.choose_target(Target::Permanent(aura)));
    settle(&mut s);
    for card in [necromancy, ogre] {
        assert_eq!(
            crate::support::inspect::zone_of(&s, card),
            Some(ZoneType::Graveyard)
        );
    }
}

#[test]
fn necromancy_own_flash_sacrifices_at_cleanup_and_grants_priority() {
    use crate::support::{
        game::move_card,
        inspect::{library_card, zone_of},
        play::{cast, resolve_top, spend_colorless},
    };
    use managym::{
        agent::{action::ActionSpaceKind, observation::Observation},
        flow::turn::StepKind,
        state::game_object::{PlayerId, Target},
    };

    let mut s = five_color_setup(&["Necromancy", "Gray Ogre"]);
    s.advance_to_active_step(0, StepKind::End);
    s.set_player_mana_pool(0, "2B");
    let ogre = library_card(&s, 1, "Gray Ogre");
    let graveyard = move_card(&mut s, ogre, ZoneType::Graveyard);
    let necromancy = cast(&mut s, "Necromancy");
    spend_colorless(&mut s);
    let observed = Observation::for_player(s.game(), PlayerId(0));
    assert!(observed.stack_objects[0].flash_cleanup_sacrifice);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::GraveyardCard(graveyard)));
    settle(&mut s);
    assert_eq!(zone_of(&s, necromancy), Some(ZoneType::Battlefield));
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    s.advance_to_active_step(0, StepKind::Cleanup);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert!(!s.game().state.stack_objects.is_empty());
    settle(&mut s);
    assert_eq!(zone_of(&s, necromancy), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    s.advance_to_active_step(1, StepKind::Upkeep);
}

#[test]
fn necromancy_casting_permission_determines_cleanup_sacrifice() {
    use crate::support::{
        game::{move_card, move_to_hand},
        inspect::{library_card, now, permanent_of, zone_of},
        play::{command, resolve_top, spend_colorless},
    };
    use managym::{
        agent::{action::Action, observation::Observation},
        flow::turn::StepKind,
        state::game_object::{PlayerId, Target},
    };

    for own_flash in [false, true] {
        let mut s = five_color_setup(&["Necromancy", "Gray Ogre", "High Fae Trickster"]);
        s.force_permanent_on_battlefield(0, "High Fae Trickster");
        let necromancy = move_to_hand(&mut s, "Necromancy");
        let object = now(&s, necromancy);
        let ogre = library_card(&s, 1, "Gray Ogre");
        let graveyard = move_card(&mut s, ogre, ZoneType::Graveyard);
        s.set_player_mana_pool(0, "2B");
        s.game_mut().scenario_refresh_priority().unwrap();
        let is_cast = |action: &Action| matches!(action, Action::CastSpell { object: offered, .. } if *offered == object);
        let main_phase: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter(|a| is_cast(a))
            .collect();
        assert!(matches!(
            main_phase.as_slice(),
            [Action::CastSpell {
                route: None,
                flash_cleanup_sacrifice: false,
                ..
            }]
        ));

        s.advance_to_active_step(0, StepKind::End);
        s.set_player_mana_pool(0, "2B");
        s.game_mut().scenario_refresh_priority().unwrap();
        let observed = Observation::for_player(s.game(), PlayerId(0));
        let terms: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .zip(&observed.action_space.actions)
            .filter(|(action, _)| is_cast(action))
            .map(|(_, option)| option.description.as_deref().unwrap())
            .collect();
        assert_eq!(terms.len(), 2, "{terms:?}");
        assert_eq!(terms[0], "Cast Necromancy from hand");
        assert!(terms[1].contains("sacrifice at cleanup"), "{terms:?}");

        let snapshot = s.snapshot();
        let (mut fork, recorded) = command(&mut s, |action| {
            matches!(action, Action::CastSpell { flash_cleanup_sacrifice, .. }
                if is_cast(action) && *flash_cleanup_sacrifice == own_flash)
        });
        fork.restore(&snapshot);
        fork.game_mut().execute_semantic_command(&recorded).unwrap();
        for branch in [&mut s, &mut fork] {
            spend_colorless(branch);
            let observed = Observation::for_player(branch.game(), PlayerId(0));
            assert_eq!(observed.stack_objects[0].flash_cleanup_sacrifice, own_flash);
            resolve_top(branch);
            assert!(branch.choose_target(Target::GraveyardCard(graveyard)));
            settle(branch);
            branch.advance_to_active_step(1, StepKind::Upkeep);
            for card in [necromancy, ogre] {
                if own_flash {
                    assert_eq!(zone_of(branch, card), Some(ZoneType::Graveyard));
                } else {
                    assert!(permanent_of(branch, card).is_some());
                }
            }
        }
        assert_eq!(
            managym::search_state::witness(s.game()),
            managym::search_state::witness(fork.game())
        );
    }
}

#[test]
fn necromancy_completes_the_returned_creatures_entry_choice_before_attaching() {
    use crate::support::{
        game::move_card,
        inspect::{library_card, now, permanent_of},
        play::{cast, resolve_top, spend_colorless},
    };
    use managym::state::game_object::{AttachmentTarget, Target};

    let mut s = five_color_setup(&["Necromancy", "Gray Ogre", "Clone"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let clone = library_card(&s, 1, "Clone");
    let graveyard = move_card(&mut s, clone, ZoneType::Graveyard);
    let necromancy = cast(&mut s, "Necromancy");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::GraveyardCard(graveyard)));
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().state[now(&s, clone)].name, "Gray Ogre");
    let aura = permanent_of(&s, necromancy).unwrap();
    assert_eq!(
        s.game().state.permanents[aura]
            .as_ref()
            .unwrap()
            .attached_to,
        Some(AttachmentTarget::Permanent(now(&s, clone)))
    );
}

#[test]
fn necromancy_falls_off_and_sacrifices_a_creature_with_protection() {
    use crate::support::{
        game::move_card,
        inspect::{library_card, now, zone_of},
        play::{cast, resolve_top, spend_colorless},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Necromancy", "Gray Ogre", "Akroma's Memorial"]);
    s.force_permanent_on_battlefield(0, "Akroma's Memorial");
    let ogre = library_card(&s, 1, "Gray Ogre");
    let graveyard = move_card(&mut s, ogre, ZoneType::Graveyard);
    let necromancy = cast(&mut s, "Necromancy");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::GraveyardCard(graveyard)));
    settle(&mut s);
    assert_eq!(zone_of(&s, necromancy), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    assert_ne!(now(&s, ogre), graveyard);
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

#[test]
fn fireblast_deals_four_and_can_sacrifice_two_mountains_instead_of_paying() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{card_of, zone_of},
        play::{cast, settle},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_unfunded_setup(&["Fireblast", "Mountain"]);
    let m1 = s.force_permanent_on_battlefield(0, "Mountain");
    let m2 = s.force_permanent_on_battlefield(0, "Mountain");
    let mountains = [card_of(&s, m1), card_of(&s, m2)];
    s.set_player_mana_pool(0, "");
    cast(&mut s, "Fireblast");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 16);
    for mountain in mountains {
        assert_eq!(zone_of(&s, mountain), Some(ZoneType::Graveyard));
    }
}

#[test]
fn natural_order_sacrifices_a_green_creature_to_put_a_green_creature_from_the_library_onto_the_battlefield(
) {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{cast, resolve_top, select_card, settle, spend_colorless},
    };
    let mut s = five_color_setup(&["Natural Order", "Llanowar Elves", "Craw Wurm"]);
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let elves = card_of(&s, elves);
    let wurm = crate::support::inspect::library_card(&s, 0, "Craw Wurm");
    cast(&mut s, "Natural Order");
    select_card(&mut s, elves);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, wurm);
    settle(&mut s);
    assert_eq!(zone_of(&s, elves), Some(ZoneType::Graveyard));
    assert_eq!(s.battlefield_permanents_named(0, "Craw Wurm").len(), 1);
}

#[test]
fn natural_order_cannot_be_cast_without_a_green_creature_to_sacrifice() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::castable,
    };
    let mut s = five_color_setup(&["Natural Order", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let order = force_new_card_in_hand(&mut s, 0, "Natural Order");
    assert!(!castable(&mut s, order));
}

#[test]
fn natural_order_sacrifice_is_paid_before_anyone_can_respond() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{cast, select_card, spend_colorless},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Natural Order", "Llanowar Elves", "Craw Wurm"]);
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let elves = card_of(&s, elves);
    cast(&mut s, "Natural Order");
    select_card(&mut s, elves);
    spend_colorless(&mut s);
    assert_eq!(
        zone_of(&s, elves),
        Some(ZoneType::Graveyard),
        "the sacrifice is a cost, paid while Natural Order is still being cast"
    );
    assert_eq!(s.zone_size(0, ZoneType::Stack), 1);
}

/// CR 106.7, 608.2h: the sacrificed land's own producible types fund the
/// payment, read from the land as it stood before it left, even though the
/// ability only names "that land".
#[test]
fn squandered_resources_pays_with_the_sacrificed_lands_types() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::zone_of,
        play::{cast_card, castable, pay_rest, settle},
    };
    use managym::state::player::ManaPayment;

    let cases: &[(&[&str], &str, bool)] = &[
        (&[], "Llanowar Elves", false),
        (&["Forest"], "Llanowar Elves", true),
        (&["Plains"], "Llanowar Elves", false),
        (&["Wastes"], "Llanowar Elves", false),
        (&["Plaza of Heroes"], "Llanowar Elves", true),
        (&["Mana Confluence"], "Llanowar Elves", true),
        (&["Reflecting Pool", "Forest"], "Llanowar Elves", true),
        (&["Reflecting Pool", "Plains"], "Llanowar Elves", false),
        (&["Reflecting Pool"], "Llanowar Elves", false),
    ];
    for &(lands, spell, payable) in cases {
        let names = [&["Squandered Resources", spell][..], lands].concat();
        let mut s = five_color_unfunded_setup(&names);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        s.force_permanent_on_battlefield(0, "Squandered Resources");
        // Tapped lands cannot pay directly: only the sacrifice funds the spell.
        let ids: Vec<_> = lands
            .iter()
            .map(|&land| s.force_permanent_on_battlefield(0, land))
            .collect();
        for &id in &ids {
            s.game_mut().state.permanents[id].as_mut().unwrap().tapped = true;
        }
        let card = force_new_card_in_hand(&mut s, 0, spell);
        assert_eq!(castable(&mut s, card), payable, "{lands:?} {spell}");
        if payable {
            let objects: Vec<_> = ids
                .iter()
                .map(|&id| s.game().permanent_object(id).unwrap())
                .collect();
            cast_card(&mut s, card);
            pay_rest(&mut s);
            settle(&mut s);
            assert_eq!(s.battlefield_permanents_named(0, spell).len(), 1);
            let sacrificed = objects
                .iter()
                .filter(|&&o| zone_of(&s, o) == Some(ZoneType::Graveyard))
                .count();
            assert_eq!(sacrificed, 1, "{lands:?}: exactly one land is the cost");
        }
    }
}

/// CR 106.7: a sacrificed Forest and Island are different suppliers, and only
/// one land is sacrificed, so `{G}{G}` stays out of reach.
#[test]
fn squandered_resources_sacrifices_one_land_so_it_cannot_pay_two_green() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::castable,
    };
    use managym::state::player::ManaPayment;
    for lands in [&["Forest", "Island"][..], &["Forest", "Dark Depths"][..]] {
        let names = [&["Squandered Resources", "Keen-Eyed Curator"][..], lands].concat();
        for payment in [ManaPayment::Auto, ManaPayment::Manual] {
            let mut s = five_color_unfunded_setup(&names);
            s.game_mut().mana_payment = [payment; 2];
            s.force_permanent_on_battlefield(0, "Squandered Resources");
            for &land in lands {
                let id = s.force_permanent_on_battlefield(0, land);
                s.game_mut().state.permanents[id].as_mut().unwrap().tapped = true;
            }
            let card = force_new_card_in_hand(&mut s, 0, "Keen-Eyed Curator");
            assert!(!castable(&mut s, card), "{lands:?} {payment:?}");
        }
    }
}

/// Manual payment offers the land whose type pays `{G}`, not the Island.
#[test]
fn squandered_resources_manual_payment_offers_only_the_land_that_pays() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::cast_card,
    };
    use managym::{agent::action::Action, state::player::ManaPayment};
    let mut s =
        five_color_unfunded_setup(&["Squandered Resources", "Llanowar Elves", "Forest", "Island"]);
    s.game_mut().mana_payment[0] = ManaPayment::Manual;
    let squandered = s.force_permanent_on_battlefield(0, "Squandered Resources");
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    let island = s.force_permanent_on_battlefield(0, "Island");
    for id in [forest, island] {
        s.game_mut().state.permanents[id].as_mut().unwrap().tapped = true;
    }
    let card = force_new_card_in_hand(&mut s, 0, "Llanowar Elves");
    cast_card(&mut s, card);
    let island_object = s.game().permanent_object(island).unwrap();
    let offered_lands: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::SelectCard { object, .. } => Some(*object),
            _ => None,
        })
        .collect();
    assert!(!offered_lands.contains(&island_object), "{offered_lands:?}");
    let offered_sources: Vec<_> =
        s.action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::ActivateAbility { permanent, .. }
                | Action::TapForMana { permanent, .. } => Some(*permanent),
                _ => None,
            })
            .collect();
    assert!(
        offered_sources.contains(&squandered),
        "{:?}",
        s.action_space()
    );
}

/// CR 613.1d, 608.2h: the sacrificed dual land is read as it stood, so
/// Blood Moon leaves only the Mountain's `{R}`.
#[test]
fn squandered_resources_reads_the_sacrificed_dual_land_under_blood_moon() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::castable,
    };
    let mut s = five_color_unfunded_setup(&[
        "Squandered Resources",
        "Blood Moon",
        "Steam Vents",
        "Llanowar Elves",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Squandered Resources");
    s.force_permanent_on_battlefield(1, "Blood Moon");
    let vents = s.force_permanent_on_battlefield(0, "Steam Vents");
    s.game_mut().state.permanents[vents]
        .as_mut()
        .unwrap()
        .tapped = true;
    let elves = force_new_card_in_hand(&mut s, 0, "Llanowar Elves");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(castable(&mut s, bolt));
    assert!(!castable(&mut s, elves));
}

/// CR 605.3b: finalizing characteristics keeps the cost-dependent output
/// instead of flattening it to a concrete `Add {0}`.
#[test]
fn squandered_resources_characteristics_keep_the_paid_types_output() {
    use crate::support::game::five_color_unfunded_setup;
    use managym::state::ability::{Effect, ManaTypeSource};
    let mut s = five_color_unfunded_setup(&["Squandered Resources"]);
    let squandered = s.force_permanent_on_battlefield(0, "Squandered Resources");
    let view = s.game().characteristics(squandered);
    let (output, _) = view.activated_abilities[0].mana_parts().unwrap();
    assert!(matches!(
        output,
        Effect::AddManaOfType {
            of: ManaTypeSource::PaidCouldProduce(_)
        }
    ));
}

/// Oracle ruling (2004-10-04): a land that can't produce mana may still be
/// sacrificed, and the ability adds nothing.
#[test]
fn squandered_resources_sacrifices_a_land_that_makes_no_mana_for_nothing() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{choose, settle, tap_for_mana},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    let mut s = five_color_unfunded_setup(&["Squandered Resources", "Dark Depths"]);
    let squandered = s.force_permanent_on_battlefield(0, "Squandered Resources");
    s.force_permanent_on_battlefield(0, "Dark Depths");
    s.set_player_mana_pool(0, "0");
    s.allow_priority_floats();
    s.game_mut().scenario_refresh_priority().unwrap();
    tap_for_mana(&mut s, squandered);
    if s.action_space().kind != ActionSpaceKind::Priority {
        choose(&mut s, |a| !matches!(a, Action::PassPriority { .. }));
    }
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Dark Depths").is_empty());
    assert_eq!(
        s.game().state.players[0].mana_pool.mana(),
        &managym::state::mana::Mana::parse("0")
    );
}

/// CR 106.7. A color no sacrificed land could produce ends the payment search
/// at once, however many lands the sacrifice could take.
#[test]
fn squandered_resources_does_not_search_every_land_for_a_color_it_cannot_make() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::castable,
    };
    use managym::state::player::ManaPayment;

    let lands = ["Forest", "Mountain", "Island"].repeat(8);
    let names = [
        &[
            "Squandered Resources",
            "Squandered Resources",
            "Static Prison",
        ][..],
        &lands,
    ]
    .concat();
    let mut s = five_color_unfunded_setup(&names);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, "Squandered Resources");
    s.force_permanent_on_battlefield(0, "Squandered Resources");
    for land in &lands {
        s.force_permanent_on_battlefield(0, land);
    }
    let prison = force_new_card_in_hand(&mut s, 0, "Static Prison");
    assert!(!castable(&mut s, prison), "no land makes {{W}}");
}

mod quirion_ranger {
    use crate::support::{
        game::{five_color_setup, put_onto_battlefield},
        play::{activate_named, resolve_everything, select_cost_cards},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, zone::ZoneType},
    };

    /// Returning a Forest is the cost, so the ability resolves after the Forest
    /// is already in hand, may target an untapped creature, and is usable only
    /// once each turn even with a second Forest to return.
    #[test]
    fn returns_a_forest_to_untap_a_creature_once_each_turn() {
        let mut s = five_color_setup(&["Quirion Ranger", "Forest", "Gray Ogre"]);
        let ranger = put_onto_battlefield(&mut s, 0, "Quirion Ranger");
        put_onto_battlefield(&mut s, 0, "Forest");
        put_onto_battlefield(&mut s, 0, "Forest");
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let _ = ranger;
        s.game_mut().scenario_refresh_priority().unwrap();
        activate_named(&mut s, "Quirion Ranger", 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        select_cost_cards(&mut s);
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), 1);
        assert_eq!(s.zone_size(0, ZoneType::Hand), 1);
        assert!(
            !s.action_space().actions.iter().any(
                |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == ranger)
            ),
            "second activation offered"
        );
    }

    /// Any land with the Forest subtype pays the cost, not only one named Forest.
    #[test]
    fn a_dual_land_with_the_forest_subtype_can_be_returned() {
        let mut s = five_color_setup(&["Quirion Ranger", "Bayou", "Gray Ogre"]);
        put_onto_battlefield(&mut s, 0, "Quirion Ranger");
        put_onto_battlefield(&mut s, 0, "Bayou");
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate_named(&mut s, "Quirion Ranger", 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        select_cost_cards(&mut s);
        resolve_everything(&mut s);
        assert!(s.battlefield_permanents_named(0, "Bayou").is_empty());
        assert_eq!(s.zone_size(0, ZoneType::Hand), 1);
    }
}

#[test]
fn flashed_necromancy_returns_a_blocker_that_trades_in_combat() {
    use crate::support::{
        game::{
            clear_summoning_sickness, force_new_card_in_hand, plant_in_graveyard,
            response_priority_setup,
        },
        inspect::{card_of, zone_of},
        play::{attack_with, cast_card, pass_until, resolve_top},
    };
    use managym::{
        agent::action::ActionSpaceKind, flow::turn::StepKind, state::game_object::Target,
    };

    let mut s = response_priority_setup(&["Gray Ogre", "Necromancy"]);
    let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let attacking_card = card_of(&s, attacker);
    clear_summoning_sickness(&mut s, attacker);
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let blocker = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    let aura = force_new_card_in_hand(&mut s, 1, "Necromancy");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, attacker);
    s.pass_priority();
    s.set_player_mana_pool(1, "2B");
    cast_card(&mut s, aura);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::GraveyardCard(blocker)));
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    s.advance_to_step(StepKind::EndOfCombat);
    s.assert_life(1, 20);
    for card in [attacking_card, blocker, aura] {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }
}
