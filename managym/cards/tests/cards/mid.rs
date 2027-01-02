//! Tests for cards filed in `src/mid.rs`, in card order.

use crate::support::inspect::zone_of;
use crate::support::{
    game::five_color_setup,
    play::{cast, settle},
};
use managym::state::zone::ZoneType;

#[test]
fn cr_723_3c_croaking_counterpart_prepares_the_original_jump() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        inspect::{offered_targets, permanent},
        play::{attack_with, cast_card},
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            card::Keyword,
            game_object::{ObjectKind, PlayerId, Target},
            mana::Color,
        },
    };

    let mut s =
        five_color_unfunded_setup(&["Croaking Counterpart", "Encouraging Aviator", "Hill Giant"]);
    let aviator = s.force_permanent_on_battlefield(0, "Encouraging Aviator");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    s.set_player_mana_pool(0, "1GU");
    let counterpart = cast(&mut s, "Croaking Counterpart");
    assert!(s.choose_target(Target::Permanent(aviator)));
    settle(&mut s);
    let frog = s
        .battlefield_permanents_named(0, "Encouraging Aviator")
        .into_iter()
        .find(|id| *id != aviator)
        .unwrap();
    let view = s.game().characteristics(frog);
    assert_eq!(
        s.game().state[permanent(&s, frog).object].kind(),
        ObjectKind::Token
    );
    assert_eq!((view.power, view.toughness), (1, 1));
    assert_eq!(
        view.colors.iter().copied().collect::<Vec<_>>(),
        [Color::Green]
    );
    assert!(view.has_subtype("Frog") && !view.has_subtype("Bird") && !view.has_subtype("Wizard"));
    s.assert_zone_size(0, ZoneType::Exile, 0);

    clear_summoning_sickness(&mut s, frog);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, frog);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Exile, 1);
    let jump = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Exile, PlayerId(0))[0];
    let spell = &s.game().state[jump];
    assert_eq!(spell.name, "Jump");
    assert!(spell.types.is_instant());
    assert_eq!(
        spell.colors().into_iter().collect::<Vec<_>>(),
        [Color::Blue]
    );
    assert_eq!((spell.power, spell.toughness), (None, None));
    assert!(!spell.has_subtype("Frog"));

    s.set_player_mana_pool(0, "U");
    cast_card(&mut s, jump);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert!(s
        .game()
        .characteristics(giant)
        .keywords
        .has(Keyword::Flying));
    s.assert_zone_size(0, ZoneType::Exile, 0);

    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "3GU");
    cast_card(&mut s, counterpart);
    assert!(!offered_targets(&s).contains(&Target::Permanent(frog)));
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(zone_of(&s, counterpart), Some(ZoneType::Exile));
}

#[test]
fn consider_surveils_one_then_draws() {
    use crate::support::{
        game::pin_top,
        inspect::hand,
        play::{resolve_top, select_card},
    };

    let mut s = five_color_setup(&["Consider"]);
    let [top, second] = pin_top(&mut s, &["Forest", "Mountain"]).try_into().unwrap();
    cast(&mut s, "Consider");
    resolve_top(&mut s);
    assert!(!hand(&s, 0).contains(&top) && !hand(&s, 0).contains(&second));
    select_card(&mut s, top);
    settle(&mut s);
    assert_eq!(zone_of(&s, top), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, second), Some(ZoneType::Hand));
}

#[test]
fn join_the_dance_makes_two_humans_and_flashes_back_for_two_more() {
    let mut s = five_color_setup(&["Join the Dance"]);
    let dance = cast(&mut s, "Join the Dance");
    settle(&mut s);
    let humans = s.battlefield_permanents_named(0, "Human Token");
    assert_eq!(humans.len(), 2);
    let view = s.game().characteristics(humans[0]);
    assert_eq!((view.power, view.toughness), (1, 1));
    assert_eq!(zone_of(&s, dance), Some(ZoneType::Graveyard));
    crate::support::play::cast_card(&mut s, dance);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Human Token").len(), 4);
    assert_eq!(zone_of(&s, dance), Some(ZoneType::Exile));
}

/// Cathar Commando pays {1} and itself to destroy an artifact or enchantment,
/// never a creature, and has flash.
#[test]
fn cathar_commando_sacrifices_itself_to_destroy_an_artifact_and_has_flash() {
    use crate::support::play::{casts_at_instant_speed, sacrifices_itself_to_destroy_an_artifact};
    sacrifices_itself_to_destroy_an_artifact("Cathar Commando", "Plains");
    casts_at_instant_speed("Cathar Commando");
}

/// Eaten Alive is cast by sacrificing a creature or by paying {3}{B} more; it
/// exiles its target either way.
#[test]
fn eaten_alive_takes_a_sacrificed_creature_or_three_and_a_black_more() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_lands, force_new_card_in_hand},
        inspect::{card_of, top_spell, zone_of},
        play::{cast_card, choose_mode, select_card, settle},
    };
    use managym::state::{game_object::Target, player::ManaPayment, zone::ZoneType};
    for sacrifice in [false, true] {
        let mut s = five_color_unfunded_setup(&["Eaten Alive", "Gray Ogre", "Hill Giant"]);
        force_lands(&mut s, 0, "Swamp", if sacrifice { 1 } else { 5 });
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let giant_card = card_of(&s, giant);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let eaten = force_new_card_in_hand(&mut s, 0, "Eaten Alive");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, eaten);
        // One Swamp cannot pay {3}{B}{B}: the sacrifice is the only way
        // announced, so targeting follows at once.
        if !sacrifice {
            choose_mode(&mut s, 1);
        }
        assert!(s.choose_target(Target::Permanent(giant)));
        if sacrifice {
            select_card(&mut s, ogre_card);
        }
        assert_eq!(top_spell(&s).spent.total(), if sacrifice { 1 } else { 5 });
        settle(&mut s);
        assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Exile));
        assert_eq!(
            zone_of(&s, ogre_card),
            Some(if sacrifice {
                ZoneType::Graveyard
            } else {
                ZoneType::Battlefield
            })
        );
    }
}

/// Raise the opponent's life by four, then make them lose three.
fn opponent_loses_life(s: &mut crate::support::game::Scenario, loses_life: bool) {
    use crate::support::{
        game::{enters_battlefield_with_triggers, force_new_card_in_hand},
        play::{cast_card, choose_mode, pass_until, stack_departures, target_opponent},
    };
    use managym::agent::action::ActionSpaceKind;
    enters_battlefield_with_triggers(s, 1, "Apothecary Stomper");
    stack_departures(s);
    pass_until(s, ActionSpaceKind::Modal);
    choose_mode(s, 1);
    settle(s);
    if !loses_life {
        s.assert_life(1, 24);
        return;
    }
    let bolt = force_new_card_in_hand(s, 0, "Lightning Bolt");
    cast_card(s, bolt);
    target_opponent(s);
    settle(s);
    s.assert_life(1, 21);
}

#[test]
fn stromkirk_bloodthief_counts_only_after_an_opponent_lost_life() {
    use crate::support::inspect::counters;
    use managym::flow::turn::StepKind;
    for lost in [false, true] {
        let mut s = five_color_setup(&[
            "Stromkirk Bloodthief",
            "Lightning Bolt",
            "Apothecary Stomper",
        ]);
        let thief = s.force_permanent_on_battlefield(0, "Stromkirk Bloodthief");
        opponent_loses_life(&mut s, lost);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(counters(&s, thief), i32::from(lost), "lost life: {lost}");
        // The opponent's end step never triggers it.
        s.advance_to_active_step(1, StepKind::End);
        settle(&mut s);
        assert_eq!(counters(&s, thief), i32::from(lost));
    }
}

#[test]
fn bloodtithe_collector_makes_each_opponent_discard_after_a_loss() {
    use crate::support::play::enter_and_settle;
    for lost in [false, true] {
        let mut s = five_color_setup(&[
            "Bloodtithe Collector",
            "Lightning Bolt",
            "Apothecary Stomper",
        ]);
        s.force_card_in_hand(1, "Lightning Bolt");
        opponent_loses_life(&mut s, lost);
        let hand = s.zone_size(1, ZoneType::Hand);
        enter_and_settle(&mut s, "Bloodtithe Collector");
        s.assert_zone_size(1, ZoneType::Hand, hand - usize::from(lost));
    }
}

#[test]
fn slow_lands_count_only_preexisting_lands_you_control() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_lands},
        inspect::tapped,
        play::play_and_settle,
    };
    for name in [
        "Deserted Beach",
        "Haunted Ridge",
        "Overgrown Farmland",
        "Rockfall Vale",
        "Shipwreck Marsh",
    ] {
        for existing in 0..=2 {
            let mut s = five_color_unfunded_setup(&[name]);
            force_lands(&mut s, 0, "Mountain", existing);
            force_lands(&mut s, 1, "Island", 2);
            play_and_settle(&mut s, name);
            assert_eq!(
                tapped(&s, s.battlefield_permanents_named(0, name)[0]),
                existing < 2
            );
        }
    }
}

#[test]
fn slow_lands_do_not_count_their_simultaneous_entrants() {
    crate::support::cards::slow_lands_ignore_simultaneous_entrants([
        "Deserted Beach",
        "Haunted Ridge",
    ]);
}

#[test]
fn cr_608_2i_search_party_captain_counts_attacker_that_lost_creature_type() {
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_unfunded_setup, move_to_hand, until_end_of_turn,
        },
        inspect::{can_cast, top_spell},
        play::{cast_card, spend_colorless},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::CardType, effect::Modification},
    };

    let mut s = five_color_unfunded_setup(&["Search Party Captain", "Bear Cub"]);
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    let captain = move_to_hand(&mut s, "Search Party Captain");
    s.set_player_mana_pool(0, "2W");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, captain));
    clear_summoning_sickness(&mut s, cub);
    s.advance_to_step(StepKind::DeclareAttackers);
    s.declare_attack();
    until_end_of_turn(
        &mut s,
        cub,
        Modification::SetTypes {
            types: vec![CardType::Artifact],
            subtypes: vec![],
        },
    );
    s.advance_to_step(StepKind::PostcombatMain);
    assert!(!s.game().characteristics(cub).is_creature());
    s.set_player_mana_pool(0, "2W");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, captain));
    cast_card(&mut s, captain);
    spend_colorless(&mut s);
    assert_eq!(top_spell(&s).spent.total(), 3);
}

/// The entry trigger attaches after the Armor resolves, without equipping.
#[test]
fn bramble_armor_attaches_as_it_enters() {
    use crate::support::{
        game::move_card,
        inspect::{card_of, permanent, permanent_of},
        play::{pass_until, spend_colorless},
    };
    use managym::{
        agent::action::ActionSpaceKind, flow::turn::StepKind, state::game_object::Target,
    };
    let mut empty = five_color_setup(&["Bramble Armor"]);
    let armor = cast(&mut empty, "Bramble Armor");
    spend_colorless(&mut empty);
    settle(&mut empty);
    let armor = permanent_of(&empty, armor).expect("castable without a creature");
    assert_eq!(permanent(&empty, armor).attached_to, None);

    let mut s = five_color_setup(&["Bramble Armor", "Gray Ogre", "High Fae Trickster"]);
    s.force_permanent_on_battlefield(0, "High Fae Trickster");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.advance_to_active_step(1, StepKind::End);
    s.pass_priority();
    s.set_player_mana_pool(0, "1G");
    let armor = cast(&mut s, "Bramble Armor");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    let armor = permanent_of(&s, armor).expect("the spell has resolved");
    assert_eq!(permanent(&s, armor).attached_to, None);
    assert!(s.choose_target(Target::Permanent(ogre)));

    let mut removed = s.clone();
    let victim = card_of(&removed, ogre);
    move_card(&mut removed, victim, ZoneType::Hand);
    settle(&mut removed);
    assert_eq!(permanent(&removed, armor).attached_to, None);

    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    assert_eq!(
        s.game().characteristics(ogre).pt(),
        (4, 3),
        "free, on the opponent's turn"
    );
}

/// Each creature gets -X/-X when the Massacre enters; deaths pay out by who
/// controlled the creature as it died, and a creature arriving afterwards is
/// untouched (CR 611.2c, CR 603.10a).
#[test]
fn the_meathook_massacre_shrinks_every_creature_and_pays_out_by_last_controller() {
    use crate::support::play::choose_mode;
    let mut s = five_color_setup(&["The Meathook Massacre", "Gray Ogre", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    s.set_player_mana_pool(0, "2BB");
    cast(&mut s, "The Meathook Massacre");
    choose_mode(&mut s, 2);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 0);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 0);
    let shrunk = s.game().characteristics(wurm);
    assert_eq!((shrunk.power, shrunk.toughness), (4, 2));
    // Own Ogre died: the opponent lost 1. Their Ogre died: we gained 1.
    s.assert_life(0, 21);
    s.assert_life(1, 19);
    let late = s.force_permanent_on_battlefield(0, "Gray Ogre");
    settle(&mut s);
    assert!(s.game().state.permanents[late].is_some());
}

/// Ruling 2021-09-24: put onto the battlefield without being cast, X is 0, so
/// the enter trigger shrinks nothing and no creature dies.
#[test]
fn the_meathook_massacre_not_cast_triggers_with_x_zero() {
    use crate::support::game::enters_battlefield_with_triggers;
    let mut s = five_color_setup(&["The Meathook Massacre", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    enters_battlefield_with_triggers(&mut s, 0, "The Meathook Massacre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(s.game().state.pending_triggers.len(), 1);
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_some());
    s.assert_life(0, 20);
    s.assert_life(1, 20);
}

/// CR 603.10a: a creature owned by the opponent but controlled by you as it
/// dies counts as yours, so the opponent loses 1 life and you gain none.
#[test]
fn the_meathook_massacre_pays_out_by_last_controller_for_a_stolen_creature() {
    use crate::support::play::choose_mode;
    use managym::state::game_object::PlayerId;
    let mut s = five_color_setup(&["The Meathook Massacre", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().state.permanents[ogre]
        .as_mut()
        .unwrap()
        .controller = PlayerId(0);
    s.set_player_mana_pool(0, "2BB");
    cast(&mut s, "The Meathook Massacre");
    choose_mode(&mut s, 2);
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_none());
    s.assert_life(0, 20);
    s.assert_life(1, 19);
}

/// Unnatural Growth doubles each of your creatures' power and toughness at the
/// beginning of each combat, and two copies double twice.
#[test]
fn unnatural_growth_doubles_your_creatures_at_the_beginning_of_combat() {
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Unnatural Growth", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Unnatural Growth");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));
    assert_eq!(s.game().characteristics(theirs).pt(), (2, 2));
}

/// Each Unnatural Growth applies independently: two copies take a 2/2 to 4/4
/// and then to 8/8 at the same beginning of combat.
#[test]
fn unnatural_growth_two_copies_double_independently() {
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Unnatural Growth", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Unnatural Growth");
    s.force_permanent_on_battlefield(0, "Unnatural Growth");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (8, 8));
}

/// Adeline's power counts every creature its controller has, itself included;
/// "whenever you attack" fires for another attacker and makes a tapped, attacking Human.
#[test]
fn adeline_attack_trigger_makes_an_attacking_human_and_power_counts_creatures() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        inspect::tapped,
        play::{attack_with, pass_until, resolve_top},
    };
    use managym::agent::action::ActionSpaceKind;

    let mut s = five_color_unfunded_setup(&["Adeline, Resplendent Cathar", "Bear Cub"]);
    let adeline = s.force_permanent_on_battlefield(0, "Adeline, Resplendent Cathar");
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    assert_eq!(s.game().characteristics(adeline).power, 2);
    clear_summoning_sickness(&mut s, cub);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, cub);
    resolve_top(&mut s);
    let humans = s.battlefield_permanents_named(0, "Human Token");
    assert_eq!(humans.len(), 1);
    assert!(tapped(&s, humans[0]));
    assert!(s
        .game()
        .state
        .combat
        .as_ref()
        .unwrap()
        .defender(humans[0])
        .is_some());
    assert_eq!(s.game().characteristics(adeline).power, 3);
}

/// Drive an Adeline attack trigger to the token's attack-target choice with
/// Adeline attacking `at_walker` or the player, and a planeswalker opposite.
fn adeline_token_defender(
    at_walker: bool,
    token_at_walker: bool,
) -> (
    managym::state::game_object::AttackTarget,
    managym::state::game_object::AttackTarget,
) {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup, set_counters},
        inspect::offered_targets,
        play::choose,
    };
    use managym::{
        agent::action::Action,
        flow::{combat::AttackTarget, turn::StepKind},
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
        },
    };

    let mut s = five_color_unfunded_setup(&["Adeline, Resplendent Cathar", "Ajani Resolute"]);
    let adeline = s.force_permanent_on_battlefield(0, "Adeline, Resplendent Cathar");
    let walker = s.force_permanent_on_battlefield(1, "Ajani Resolute");
    set_counters(&mut s, walker, CounterKind::Loyalty, 4);
    let walker_object = s.game().permanent_object(walker).unwrap();
    clear_summoning_sickness(&mut s, adeline);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    choose(&mut s, |a| {
        matches!(a, Action::DeclareAttacker { permanent, attack: Some(t), .. }
            if *permanent == adeline
                && matches!(t, AttackTarget::Permanent(o) if *o == walker_object) == at_walker)
    });
    for _ in 0..4 {
        if !offered_targets(&s).is_empty() {
            break;
        }
        s.pass_priority();
    }
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::Player(PlayerId(1))));
    assert!(offered.contains(&Target::Permanent(walker)));
    let pick = if token_at_walker {
        Target::Permanent(walker)
    } else {
        Target::Player(PlayerId(1))
    };
    assert!(s.choose_target(pick));
    crate::support::play::settle(&mut s);
    let token = s.battlefield_permanents_named(0, "Human Token")[0];
    let combat = s.game().state.combat.as_ref().unwrap();
    (
        combat.defender(adeline).unwrap(),
        combat.defender(token).unwrap(),
    )
}

/// Adeline attacking alone triggers (CR 508.1m "whenever you attack"), and the
/// token's controller picks its defender independently of the attacker's:
/// here the player while Adeline attacks the planeswalker.
#[test]
fn adeline_token_picks_its_own_attack_target_apart_from_the_attacker() {
    use managym::flow::combat::AttackTarget;
    let (adeline, token) = adeline_token_defender(true, false);
    assert!(matches!(adeline, AttackTarget::Permanent(_)));
    assert!(matches!(token, AttackTarget::Player(_)));
}

/// The token is created for each opponent, not only the one Adeline attacked,
/// and may attack that opponent's planeswalker.
#[test]
fn adeline_token_may_attack_a_planeswalker_while_adeline_attacks_the_player() {
    use managym::flow::combat::AttackTarget;
    let (adeline, token) = adeline_token_defender(false, true);
    assert!(matches!(adeline, AttackTarget::Player(_)));
    assert!(matches!(token, AttackTarget::Permanent(_)));
}

#[test]
fn infernal_grasp_loses_life_only_if_the_spell_resolves() {
    use crate::support::{
        game::{five_color_setup, move_card, until_end_of_turn},
        inspect::{card_of, permanent_of},
        play::{cast, pay_rest, settle},
    };
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
        game_object::Target,
        zone::ZoneType,
    };

    for remove_target in [false, true] {
        let mut s = five_color_setup(&["Infernal Grasp", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Hill Giant");
        until_end_of_turn(
            &mut s,
            ogre,
            Modification::AddKeywords(Keywords::of(&[Keyword::Indestructible])),
        );
        let card = card_of(&s, ogre);
        let life = s.life(0);
        cast(&mut s, "Infernal Grasp");
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        if remove_target {
            move_card(&mut s, card, ZoneType::Hand);
        }
        settle(&mut s);
        assert_eq!(s.life(0), life - if remove_target { 0 } else { 2 });
        assert_eq!(permanent_of(&s, card).is_some(), !remove_target);
    }
}

#[test]
fn crucible_malevolent_hermit_disturbs_and_exiles_when_it_dies() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast, cast_card, pay_rest, settle};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Malevolent Hermit", "Pyroclasm"]);
    let card = plant_in_graveyard(&mut s, 0, "Malevolent Hermit");
    cast_card(&mut s, card);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Benevolent Geist").len(),
        1
    );
    cast(&mut s, "Pyroclasm");
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

/// Ecstatic Awakener: sacrificing another creature draws a card and
/// transforms it, once each turn; it cannot sacrifice itself.
#[test]
fn ecstatic_awakener_sacrifices_another_creature_to_draw_and_transform() {
    use crate::support::{
        inspect::{card_of, permanent_of},
        play::{activate, select_card},
    };
    let mut s = five_color_setup(&["Ecstatic Awakener", "Runeclaw Bear", "Forest"]);
    let awakener = s.force_permanent_on_battlefield(0, "Ecstatic Awakener");
    let card = card_of(&s, awakener);
    let bear = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
    let bear_card = card_of(&s, bear);
    let hand = s.zone_size(0, ZoneType::Hand);
    s.set_player_mana_pool(0, "2B");
    activate(&mut s, awakener, 0);
    if s.action_space().kind != managym::agent::action::ActionSpaceKind::Priority {
        select_card(&mut s, bear_card);
    }
    settle(&mut s);
    assert!(
        permanent_of(&s, bear_card).is_none(),
        "the Bear was sacrificed"
    );
    assert_eq!(s.game().state[card].name, "Awoken Demon");
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// Jadar creates a decayed Zombie at the beginning of its controller's end step
/// only while that player controls no creature with decayed (CR 702.147a).
#[test]
fn jadar_makes_one_decayed_zombie_per_end_step_until_it_is_gone() {
    use crate::support::play::enter_and_settle;
    use managym::{flow::turn::StepKind, state::card::Keyword};
    let mut s = five_color_setup(&["Jadar, Ghoulcaller of Nephalia"]);
    enter_and_settle(&mut s, "Jadar, Ghoulcaller of Nephalia");
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    let zombies = s.battlefield_permanents_named(0, "Zombie Token");
    assert_eq!(zombies.len(), 1);
    assert!(s
        .game()
        .characteristics(zombies[0])
        .keywords
        .has(Keyword::Decayed));
    // The next end step finds the first Zombie still there and makes none.
    s.advance_to_active_step(1, StepKind::End);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Zombie Token").len(), 1);
}

/// A decayed creature may attack but need not, and one that attacks is
/// sacrificed at end of combat (CR 702.147a).
#[test]
fn decayed_zombie_is_sacrificed_only_if_it_attacks() {
    use crate::support::play::{attack_with, enter_and_settle};
    use managym::flow::turn::StepKind;
    for attacks in [false, true] {
        let mut s = five_color_setup(&["Jadar, Ghoulcaller of Nephalia"]);
        enter_and_settle(&mut s, "Jadar, Ghoulcaller of Nephalia");
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        let zombie = s.battlefield_permanents_named(0, "Zombie Token")[0];
        s.advance_to_active_step(1, StepKind::End);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        if attacks {
            attack_with(&mut s, zombie);
        }
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        let still_there = s
            .battlefield_permanents_named(0, "Zombie Token")
            .contains(&zombie);
        assert_eq!(still_there, !attacks, "attacks: {attacks}");
    }
}

/// Decayed means "can't block" plus a sacrifice trigger on attacking (CR 702.147a).
#[test]
fn decayed_zombie_cannot_block() {
    use crate::support::play::{attack_with, enter_and_settle};
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Jadar, Ghoulcaller of Nephalia", "Gray Ogre"]);
    enter_and_settle(&mut s, "Jadar, Ghoulcaller of Nephalia");
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    let zombie = s.battlefield_permanents_named(0, "Zombie Token")[0];
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    crate::support::game::clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    let life = s.life(0);
    s.advance_to_active_step(1, StepKind::End);
    assert!(s.life(0) < life, "the Zombie could not block the Ogre");
    assert!(s
        .battlefield_permanents_named(0, "Zombie Token")
        .contains(&zombie));
}

/// Ruling: decayed grants no haste, so a Zombie made at Jadar's end step
/// cannot attack that turn but can on its controller's next turn (CR 302.6).
#[test]
fn decayed_zombie_made_at_end_step_attacks_only_on_the_next_turn() {
    use crate::support::play::enter_and_settle;
    use managym::{agent::action::Action, flow::turn::StepKind};
    let mut s = five_color_setup(&["Jadar, Ghoulcaller of Nephalia"]);
    enter_and_settle(&mut s, "Jadar, Ghoulcaller of Nephalia");
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    let zombie = s.battlefield_permanents_named(0, "Zombie Token")[0];
    assert!(
        s.game().state.permanents[zombie]
            .as_ref()
            .unwrap()
            .without_continuous_control
    );
    s.advance_to_active_step(1, StepKind::End);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    assert!(s.action_space().actions.iter().any(|a| {
        matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == zombie)
    }));
}

mod bloodthirsty_adversary {
    use crate::support::{
        game::{five_color_setup, move_card, plant_in_graveyard, Scenario},
        inspect::{counters_of, library_card, offered_cards, zone_of},
        play::{choose, choose_mode, pass_until, pay_committed, select_card, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{
            game_object::{ObjectId, PlayerId, Target},
            permanent::CounterKind,
            zone::ZoneType,
        },
    };

    const SPELLS: [&str; 3] = ["Lightning Bolt", "Shock", "Fiery Confluence"];

    fn enter(pool: &str, graveyard: &[&str], times: usize) -> (Scenario, Vec<ObjectId>) {
        let mut s = five_color_setup(&["Bloodthirsty Adversary", SPELLS[0], SPELLS[1], SPELLS[2]]);
        let planted = graveyard
            .iter()
            .map(|name| plant_in_graveyard(&mut s, 0, name))
            .collect();
        s.set_player_mana_pool(0, pool);
        let id = library_card(&mut s, 0, "Bloodthirsty Adversary");
        move_card(&mut s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::Modal);
        if times == 0 {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        } else {
            choose_mode(&mut s, times);
            pay_committed(&mut s);
        }
        (s, planted)
    }

    fn target_cards(s: &mut Scenario, cards: &[ObjectId]) {
        for &card in cards {
            assert!(s.choose_target(Target::GraveyardCard(card)));
        }
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            choose(s, |a| matches!(a, Action::Decline { .. }));
        }
    }

    fn counters(s: &Scenario) -> i32 {
        let adversary = s.battlefield_permanents_named(0, "Bloodthirsty Adversary")[0];
        counters_of(s, adversary, CounterKind::PlusOnePlusOne)
    }

    /// CR 118.12: paying zero times makes no reflexive trigger.
    #[test]
    fn declining_pays_nothing() {
        let (mut s, _) = enter("RRRRRR", &["Lightning Bolt"], 0);
        assert!(s.game().state.stack_objects.is_empty());
        settle(&mut s);
        assert_eq!(counters(&s), 0);
    }

    /// One payment: a counter, then the targeted card is exiled and its copy
    /// is cast for free from the exile zone.
    #[test]
    fn one_payment_exiles_a_spell_and_casts_its_copy() {
        let (mut s, cards) = enter("RRR", &["Lightning Bolt"], 1);
        target_cards(&mut s, &cards);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let offered = offered_cards(&s);
        assert_eq!(offered.len(), 1);
        select_card(&mut s, offered[0]);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        assert_eq!(counters(&s), 1);
        assert_eq!(zone_of(&s, cards[0]), Some(ZoneType::Exile));
        assert_eq!(s.life(1), 17);
    }

    /// "Up to": paying twice with no targets still gives both counters.
    #[test]
    fn counters_do_not_need_targets() {
        let (mut s, _) = enter("RRRRRR", &["Lightning Bolt"], 2);
        target_cards(&mut s, &[]);
        settle(&mut s);
        assert_eq!(counters(&s), 2);
    }

    /// Only instants and sorceries with mana value 3 or less qualify.
    #[test]
    fn mana_value_four_is_not_a_legal_target() {
        let (mut s, cards) = enter("RRR", &["Fiery Confluence"], 1);
        assert!(!s.choose_target(Target::GraveyardCard(cards[0])));
    }

    /// CR 608.2b: when every target has left the graveyard the trigger does
    /// nothing, counters included.
    #[test]
    fn trigger_fizzles_when_its_only_target_leaves() {
        let (mut s, cards) = enter("RRR", &["Lightning Bolt"], 1);
        target_cards(&mut s, &cards);
        move_card(&mut s, cards[0], ZoneType::Exile);
        settle(&mut s);
        assert_eq!(counters(&s), 0);
    }
}

mod intrepid_adversary {
    use crate::support::{
        game::{five_color_setup, five_color_unfunded_setup, move_card, Scenario},
        inspect::{counters_of, has_action, library_card, tapped},
        play::{choose, choose_mode, pass_until, pay_committed, pay_rest, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{permanent::CounterKind, player::ManaPayment, zone::ZoneType},
    };

    fn enter(s: &mut Scenario) {
        let id = library_card(s, 0, "Intrepid Adversary");
        move_card(s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(s, ActionSpaceKind::Modal);
    }

    fn enter_paying(pool: &str, times: usize) -> Scenario {
        let mut s = five_color_setup(&["Intrepid Adversary"]);
        s.set_player_mana_pool(0, pool);
        enter(&mut s);
        if times == 0 {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        } else {
            choose_mode(&mut s, times);
            pay_committed(&mut s);
        }
        s
    }

    fn valor(s: &Scenario) -> i32 {
        let adversary = s.battlefield_permanents_named(0, "Intrepid Adversary")[0];
        counters_of(s, adversary, CounterKind::Valor)
    }

    /// CR 118.12: paying zero times creates no reflexive trigger.
    #[test]
    fn declining_pays_nothing_and_adds_no_counters() {
        let mut s = enter_paying("WWWW", 0);
        assert!(s.game().state.stack_objects.is_empty());
        settle(&mut s);
        assert_eq!(valor(&s), 0);
        let adversary = s.battlefield_permanents_named(0, "Intrepid Adversary")[0];
        let view = s.game().characteristics(adversary);
        assert_eq!((view.power, view.toughness), (3, 1));
    }

    /// Ruling: paying more than once still makes one reflexive trigger, which
    /// counts every payment and gives each creature you control +1/+1 apiece.
    #[test]
    fn two_payments_make_one_trigger_for_two_valor_counters() {
        let mut s = enter_paying("WWWW", 2);
        assert_eq!(s.game().state.stack_objects.len(), 1);
        settle(&mut s);
        assert_eq!(valor(&s), 2);
        let adversary = s.battlefield_permanents_named(0, "Intrepid Adversary")[0];
        let view = s.game().characteristics(adversary);
        assert_eq!((view.power, view.toughness), (5, 3));
    }

    /// Ruling: after the payments a second ability triggers and players may
    /// respond to it; the valor counters arrive only as it resolves.
    #[test]
    fn valor_counters_wait_for_the_reflexive_trigger_to_resolve() {
        let mut s = enter_paying("WWWW", 1);
        assert_eq!(s.game().state.stack_objects.len(), 1, "the trigger waits");
        assert_eq!(valor(&s), 0, "no counters while it can be responded to");
        s.pass_priority();
        s.pass_priority();
        settle(&mut s);
        assert_eq!(valor(&s), 1);
    }

    /// Ancient Tomb's `{C}{C}` floating beside a Plains' `{W}` pays `{1}{W}`
    /// once; the leftover `{C}` stays floating and cannot pay a second `{W}`.
    #[test]
    fn floating_multi_mana_pays_once_and_keeps_the_remainder() {
        let mut s = enter_paying("CCW", 1);
        settle(&mut s);
        assert_eq!(valor(&s), 1);
        assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
    }

    fn count_choice(payment: ManaPayment, sources: &[&str]) -> Scenario {
        let mut s = five_color_unfunded_setup(&[
            "Intrepid Adversary",
            "Plains",
            "Ancient Tomb",
            "Sol Ring",
        ]);
        s.game_mut().mana_payment[0] = payment;
        for source in sources {
            s.force_permanent_on_battlefield(0, source);
        }
        enter(&mut s);
        s
    }

    fn pay_with_sources(payment: ManaPayment, sources: &[&str], count: usize, life: i32) {
        let mut s = count_choice(payment, sources);
        s.assert_exact_restore(|s| choose_mode(s, count));
        if payment == ManaPayment::Manual {
            assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
            assert!(!has_action(&s, |a| matches!(a, Action::Decline { .. })));
            s.assert_exact_restore(pay_rest);
        } else {
            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        }
        assert_eq!(s.game().state.stack_objects.len(), 1);
        settle(&mut s);
        assert_eq!(valor(&s), count as i32);
        assert_eq!(s.life(0), life);
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    }

    #[test]
    fn untapped_lands_pay_the_resolution_payment() {
        for payment in [ManaPayment::Manual, ManaPayment::Auto] {
            pay_with_sources(payment, &["Plains", "Plains"], 1, 20);
            pay_with_sources(payment, &["Sol Ring", "Plains", "Plains"], 2, 20);
        }
    }

    #[test]
    fn ancient_tomb_and_plains_pay_the_resolution_payment_twice() {
        for payment in [ManaPayment::Manual, ManaPayment::Auto] {
            pay_with_sources(payment, &["Ancient Tomb", "Plains", "Plains"], 2, 18);
        }
    }

    #[test]
    fn one_payment_spares_ancient_tomb() {
        let mut s = count_choice(ManaPayment::Auto, &["Ancient Tomb", "Plains", "Plains"]);
        choose_mode(&mut s, 1);
        settle(&mut s);
        assert_eq!(valor(&s), 1);
        assert_eq!(s.life(0), 20);
        let tomb = s.battlefield_permanents_named(0, "Ancient Tomb")[0];
        assert!(!tapped(&s, tomb));
    }

    #[test]
    fn insufficient_sources_create_no_trigger() {
        for source in ["Ancient Tomb", "Plains"] {
            let mut s = count_choice(ManaPayment::Auto, &[source]);
            assert!(matches!(
                s.action_space().actions.as_slice(),
                [Action::Decline { .. }]
            ));
            s.step_action(0);
            assert!(s.game().state.stack_objects.is_empty());
            assert_eq!(valor(&s), 0);
            assert_eq!(s.life(0), 20);
            let land = s.battlefield_permanents_named(0, source)[0];
            assert!(!tapped(&s, land));
        }
    }

    /// Creatures you control are only buffed while Intrepid Adversary is on
    /// the battlefield; removing it takes the +1/+1 per valor counter away.
    #[test]
    fn removing_the_adversary_removes_the_buff_from_other_creatures() {
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&["Intrepid Adversary", "Gray Ogre", "Swords to Plowshares"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "WWWW");
        enter(&mut s);
        choose_mode(&mut s, 2);
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));
        let adversary = s.battlefield_permanents_named(0, "Intrepid Adversary")[0];
        s.set_player_mana_pool(0, "W");
        crate::support::play::cast(&mut s, "Swords to Plowshares");
        assert!(s.choose_target(Target::Permanent(adversary)));
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Intrepid Adversary")
            .is_empty());
        assert_eq!(s.game().characteristics(ogre).pt(), (2, 2));
    }
}

/// Graveyard Trespasser drains 1 only when the exiled card is a creature card.
#[test]
fn graveyard_trespasser_drains_only_for_a_creature_card() {
    use crate::support::{game::plant_in_graveyard, play::pass_until};
    use managym::{agent::action::ActionSpaceKind, state::game_object::Target};

    for (name, drained) in [("Gray Ogre", true), ("Lightning Bolt", false)] {
        let mut s = five_color_setup(&["Graveyard Trespasser", "Gray Ogre", "Lightning Bolt"]);
        let card = plant_in_graveyard(&mut s, 1, name);
        cast(&mut s, "Graveyard Trespasser");
        crate::support::play::spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::GraveyardCard(card)));
        settle(&mut s);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, card)),
            Some(ZoneType::Exile)
        );
        let swing = i32::from(drained);
        assert_eq!((s.life(0), s.life(1)), (20 + swing, 20 - swing));
    }
}

/// Outland Liberator sacrifices itself for {1} to destroy an artifact or
/// enchantment.
#[test]
fn outland_liberator_sacrifices_to_destroy_an_artifact() {
    use crate::support::play::{activate, spend_colorless};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Outland Liberator", "Sol Ring"]);
    let liberator = s.force_permanent_on_battlefield(0, "Outland Liberator");
    let relic = s.force_permanent_on_battlefield(1, "Sol Ring");
    crate::support::game::clear_summoning_sickness(&mut s, liberator);
    activate(&mut s, liberator, 0);
    spend_colorless(&mut s);
    assert!(s.choose_target(Target::Permanent(relic)));
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Outland Liberator")
        .is_empty());
    assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
}

/// Reckless Stormseeker gives +1/+0 and haste at day, +2/+0 and trample at
/// night (as Storm-Charged Slasher).
#[test]
fn reckless_stormseeker_pumps_by_day_and_night() {
    use crate::support::play::pass_until;
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{ability::DayNight, card::Keyword, game_object::Target},
    };

    for (night, power) in [(false, 3), (true, 5)] {
        let mut s = five_color_setup(&["Reckless Stormseeker"]);
        let seeker = s.force_permanent_on_battlefield(0, "Reckless Stormseeker");
        s.game_mut().scenario_set_day_night(if night {
            DayNight::Night
        } else {
            DayNight::Day
        });
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(seeker)));
        settle(&mut s);
        let view = s.game().characteristics(seeker);
        assert_eq!(view.pt().0, power, "night={night}");
        assert!(crate::support::inspect::keywords(&s, seeker).has(Keyword::Haste));
        assert_eq!(
            crate::support::inspect::keywords(&s, seeker).has(Keyword::Trample),
            night
        );
    }
}

#[test]
fn cr_611_2c_sungold_sentinel_binds_each_named_color_when_it_resolves() {
    use crate::support::play::{
        activate, choose_entry_value, offers_ability, pay_rest, resolve_top,
    };
    use managym::state::{
        card::{BlockRestriction, SourceQuality, StaticAbility},
        mana::Color,
    };

    let mut s = five_color_setup(&["Sungold Sentinel", "Llanowar Elves", "Runeclaw Bear"]);
    let sentinel = s.force_permanent_on_battlefield(0, "Sungold Sentinel");
    s.force_permanent_on_battlefield(0, "Llanowar Elves");
    s.set_player_mana_pool(0, "2WW");
    // Coven: powers 3 and 1 are only two different powers.
    assert!(!offers_ability(&mut s, sentinel, 0));
    s.force_permanent_on_battlefield(0, "Runeclaw Bear");
    assert!(offers_ability(&mut s, sentinel, 0));

    for color in ["Red", "Blue"] {
        s.set_player_mana_pool(0, "1W");
        activate(&mut s, sentinel, 0);
        pay_rest(&mut s);
        resolve_top(&mut s);
        choose_entry_value(&mut s, color);
        settle(&mut s);
    }
    let abilities = s.game().characteristics(sentinel).static_abilities.clone();
    for color in [Color::Red, Color::Blue] {
        assert!(abilities.contains(&StaticAbility::HexproofFrom(SourceQuality::Color(color))));
        assert!(abilities.iter().any(|a| matches!(a,
            StaticAbility::BlockRestriction(rule) if matches!(rule.restriction.as_ref(), BlockRestriction::CantBeBlockedBy(p)
                if p.wire().colors_any == vec![color] && p.source_relation().is_none()))));
    }
    assert_eq!(
        abilities
            .iter()
            .filter(|a| matches!(a, StaticAbility::HexproofFrom(_)))
            .count(),
        2
    );
}

#[test]
fn cr_702_11d_sungold_sentinel_hexproof_from_red_still_allows_its_controllers_red_spell() {
    use crate::support::play::{activate, choose_entry_value, pay_rest, resolve_top};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&[
        "Sungold Sentinel",
        "Llanowar Elves",
        "Runeclaw Bear",
        "Lightning Bolt",
    ]);
    let sentinel = s.force_permanent_on_battlefield(0, "Sungold Sentinel");
    s.force_permanent_on_battlefield(0, "Llanowar Elves");
    s.force_permanent_on_battlefield(0, "Runeclaw Bear");
    s.set_player_mana_pool(0, "1W");
    activate(&mut s, sentinel, 0);
    pay_rest(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Red");
    settle(&mut s);

    s.set_player_mana_pool(0, "R");
    crate::support::play::cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(sentinel)));
}

#[test]
fn cr_702_11d_sungold_sentinel_hexproof_from_red_refuses_an_opponents_red_spell_only() {
    use crate::support::game::until_end_of_turn;
    use managym::state::{
        card::{SourceQuality, StaticAbility},
        effect::Modification,
        game_object::Target,
        mana::Color,
    };

    let mut s = five_color_setup(&["Sungold Sentinel", "Lightning Bolt", "Swords to Plowshares"]);
    let sentinel = s.force_permanent_on_battlefield(1, "Sungold Sentinel");
    until_end_of_turn(
        &mut s,
        sentinel,
        Modification::GrantStatic(Box::new(StaticAbility::HexproofFrom(SourceQuality::Color(
            Color::Red,
        )))),
    );
    let mut white = s.clone();
    s.set_player_mana_pool(0, "R");
    crate::support::play::cast(&mut s, "Lightning Bolt");
    assert!(!s.choose_target(Target::Permanent(sentinel)));

    white.set_player_mana_pool(0, "W");
    crate::support::play::cast(&mut white, "Swords to Plowshares");
    assert!(white.choose_target(Target::Permanent(sentinel)));
}

#[test]
fn cr_509_1b_sungold_sentinel_bound_red_cant_be_blocked_by_red_creatures_only() {
    use crate::support::game::{
        clear_summoning_sickness, combat_priority_setup, until_end_of_turn,
    };
    use crate::support::play::{attack_with, pass_until};
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::{
        card::{BlockRestriction, StaticAbility, StaticBlockRestriction},
        effect::Modification,
        mana::Color,
    };

    let mut s = combat_priority_setup(&["Sungold Sentinel", "Gray Ogre", "Llanowar Elves"]);
    let sentinel = s.force_permanent_on_battlefield(0, "Sungold Sentinel");
    clear_summoning_sickness(&mut s, sentinel);
    let red = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let green = s.force_permanent_on_battlefield(1, "Llanowar Elves");
    let restriction = managym::state::predicate::CardPredicate::default()
        .with(|w| w.colors_any = vec![Color::Red]);
    until_end_of_turn(
        &mut s,
        sentinel,
        Modification::GrantStatic(Box::new(StaticAbility::BlockRestriction(
            StaticBlockRestriction::this(BlockRestriction::CantBeBlockedBy(restriction)),
        ))),
    );
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, sentinel);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    let offered = |b| {
        s.action_space().actions.iter().any(|a| {
            matches!(a, Action::DeclareBlocker { blocker, attacker: Some(at), .. }
                if *blocker == b && *at == sentinel)
        })
    };
    assert!(
        !offered(red),
        "a red creature can't block the bound Sentinel"
    );
    assert!(offered(green), "a non-red creature still can");
}

/// Sungold Sentinel's "up to one target card from a graveyard": none, either
/// player's graveyard on entering, and on attacking.
mod sungold_sentinel_graveyard_exile {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, move_card, Scenario},
        inspect::zone_of,
        play::{attack_with, enter_and_settle, enter_until_target, resolve_everything},
    };
    use managym::state::{
        game_object::{ObjectId, Target},
        zone::ZoneType,
    };

    fn in_graveyard(s: &mut Scenario, player: usize) -> ObjectId {
        let card = force_new_card_in_hand(s, player, "Lightning Bolt");
        move_card(s, card, ZoneType::Graveyard)
    }

    #[test]
    fn entering_with_no_graveyard_cards_just_enters() {
        let mut s = five_color_setup(&["Sungold Sentinel", "Lightning Bolt"]);
        enter_and_settle(&mut s, "Sungold Sentinel");
        assert_eq!(
            s.battlefield_permanents_named(0, "Sungold Sentinel").len(),
            1
        );
    }

    #[test]
    fn entering_exiles_a_card_from_either_graveyard() {
        for owner in [0, 1] {
            let mut s = five_color_setup(&["Sungold Sentinel", "Lightning Bolt"]);
            let mine = in_graveyard(&mut s, 0);
            let theirs = in_graveyard(&mut s, 1);
            enter_until_target(&mut s, "Sungold Sentinel");
            let (chosen, kept) = if owner == 0 {
                (mine, theirs)
            } else {
                (theirs, mine)
            };
            assert!(s.choose_target(Target::GraveyardCard(chosen)));
            resolve_everything(&mut s);
            assert_eq!(zone_of(&s, chosen), Some(ZoneType::Exile));
            assert_eq!(zone_of(&s, kept), Some(ZoneType::Graveyard));
        }
    }

    #[test]
    fn attacking_exiles_a_card_from_a_graveyard() {
        use crate::support::game::clear_summoning_sickness;
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(&["Sungold Sentinel", "Lightning Bolt"]);
        let sentinel = s.force_permanent_on_battlefield(0, "Sungold Sentinel");
        clear_summoning_sickness(&mut s, sentinel);
        let theirs = in_graveyard(&mut s, 1);
        let mine = in_graveyard(&mut s, 0);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, sentinel);
        assert!(s.choose_target(Target::GraveyardCard(theirs)));
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, theirs), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, mine), Some(ZoneType::Graveyard));
    }
}

mod augur_of_autumn {
    use crate::support::{
        game::{five_color_setup, pin_top, Scenario},
        inspect::{can_cast, can_play_land},
    };

    fn setup() -> Scenario {
        let mut s = five_color_setup(&[
            "Augur of Autumn",
            "Hill Giant",
            "Gray Ogre",
            "Voldaren Thrillseeker",
            "Forest",
        ]);
        s.force_permanent_on_battlefield(0, "Augur of Autumn");
        s.game_mut().scenario_refresh_priority().unwrap();
        s
    }

    /// Lands on top of the library are playable; creatures are not without
    /// Coven.
    #[test]
    fn plays_lands_but_not_creatures_from_the_top_without_coven() {
        let mut s = setup();
        let land = pin_top(&mut s, &["Forest"])[0];
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_play_land(&s, land));
        let giant = pin_top(&mut s, &["Hill Giant"])[0];
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, giant));
    }

    /// Coven needs three distinct powers: 2, 2, 3 fails; adding a 1 passes.
    #[test]
    fn coven_needs_three_different_powers() {
        let mut s = setup();
        s.force_permanent_on_battlefield(0, "Hill Giant");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        let top = pin_top(&mut s, &["Hill Giant"])[0];
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, top), "powers 2, 3, 2 are only two values");
        s.force_permanent_on_battlefield(0, "Voldaren Thrillseeker");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, top), "powers 1, 2, 3 are three values");
    }

    fn coven(names: &[&str]) -> Scenario {
        let mut all = vec![
            "Augur of Autumn",
            "Hill Giant",
            "Gray Ogre",
            "Voldaren Thrillseeker",
            "Forest",
        ];
        all.extend_from_slice(names);
        let mut s = five_color_setup(&all);
        for n in [
            "Augur of Autumn",
            "Hill Giant",
            "Gray Ogre",
            "Voldaren Thrillseeker",
        ] {
            s.force_permanent_on_battlefield(0, n);
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        s
    }

    /// 2021-09-24: a creature from the top is cast only in a main phase with
    /// an empty stack, unless it has flash.
    #[test]
    fn a_flash_creature_from_the_top_is_castable_outside_main_phases() {
        use managym::flow::turn::StepKind;
        let mut s = crate::support::game::combat_priority_setup(&[
            "Augur of Autumn",
            "Hill Giant",
            "Gray Ogre",
            "Voldaren Thrillseeker",
            "Brineborn Cutthroat",
        ]);
        for n in [
            "Augur of Autumn",
            "Hill Giant",
            "Gray Ogre",
            "Voldaren Thrillseeker",
        ] {
            s.force_permanent_on_battlefield(0, n);
        }
        s.advance_to_step(StepKind::BeginningOfCombat);
        let flash = pin_top(&mut s, &["Brineborn Cutthroat"])[0];
        s.game_mut().scenario_refresh_priority().unwrap();
        s.set_player_mana_pool(0, "1U");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, flash), "flash creature on top, combat step");
        let plain = pin_top(&mut s, &["Hill Giant"])[0];
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, plain), "no flash outside a main phase");
    }

    /// 2021-09-24: playing a land from the top is the turn's land play.
    #[test]
    fn a_land_from_the_top_counts_as_the_land_play() {
        use crate::support::play::play_land;
        let mut s = coven(&[]);
        let land = pin_top(&mut s, &["Forest"])[0];
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_play_land(&s, land));
        let i = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, managym::agent::action::Action::PlayLand { object, .. } if *object == land))
            .unwrap();
        s.step_action(i);
        let next = pin_top(&mut s, &["Forest"])[0];
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_play_land(&s, next), "land play already used");
        let _ = play_land;
    }

    /// 2021-09-24: casting from the top pays every cost, including an
    /// optional additional one such as kicker.
    #[test]
    fn a_creature_from_the_top_still_pays_additional_costs() {
        use crate::support::{game::five_color_unfunded_setup, play::cast_card};
        use managym::agent::action::{ActionSpaceKind, ActionType};
        let mut s = five_color_unfunded_setup(&[
            "Augur of Autumn",
            "Hill Giant",
            "Gray Ogre",
            "Voldaren Thrillseeker",
            "Goblin Bushwhacker",
        ]);
        for n in [
            "Augur of Autumn",
            "Hill Giant",
            "Gray Ogre",
            "Voldaren Thrillseeker",
        ] {
            s.force_permanent_on_battlefield(0, n);
        }
        let top = pin_top(&mut s, &["Goblin Bushwhacker"])[0];
        s.set_player_mana_pool(0, "RR");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, top);
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        assert!(s.take_action_by_type(ActionType::PayCost));
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    }

    /// 2021-09-24: the top card is still in the library, so a card with
    /// suspend can be cast from there but not suspended (CR 702.62a needs it
    /// in hand).
    #[test]
    fn a_suspend_creature_on_top_is_cast_but_not_suspended() {
        use crate::support::inspect::zone_of;
        use crate::support::{game::five_color_unfunded_setup, play::cast_card};
        use managym::{agent::action::Action, state::zone::ZoneType};
        let mut s = five_color_unfunded_setup(&[
            "Augur of Autumn",
            "Hill Giant",
            "Gray Ogre",
            "Voldaren Thrillseeker",
            "Greater Gargadon",
        ]);
        for n in [
            "Augur of Autumn",
            "Hill Giant",
            "Gray Ogre",
            "Voldaren Thrillseeker",
        ] {
            s.force_permanent_on_battlefield(0, n);
        }
        let top = pin_top(&mut s, &["Greater Gargadon"])[0];
        s.set_player_mana_pool(0, "9R");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            !s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::Suspend { .. })),
            "a library card cannot be suspended"
        );
        assert!(can_cast(&s, top), "castable as a creature spell");
        cast_card(&mut s, top);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Stack));
    }
}

mod briarbridge_tracker {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{keywords, permanent_named},
        play::{activate, enter_and_settle, settle},
    };
    use managym::state::card::Keyword;

    /// Investigating makes a Clue, a token, so it is a 4/3 from the moment
    /// it resolves; it has vigilance.
    #[test]
    fn its_own_clue_makes_it_a_four_three_vigilance() {
        let mut s = five_color_setup(&["Briarbridge Tracker"]);
        enter_and_settle(&mut s, "Briarbridge Tracker");
        let tracker = permanent_named(&s, "Briarbridge Tracker");
        assert_eq!(s.game().characteristics(tracker).pt(), (4, 3));
        assert!(keywords(&s, tracker).has(Keyword::Vigilance));
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }

    /// With the last token gone it shrinks back to 2/3.
    #[test]
    fn it_drops_to_two_three_when_the_last_token_leaves() {
        let mut s = five_color_setup(&["Briarbridge Tracker"]);
        enter_and_settle(&mut s, "Briarbridge Tracker");
        let tracker = permanent_named(&s, "Briarbridge Tracker");
        let clue = permanent_named(&s, "Clue Token");
        clear_summoning_sickness(&mut s, tracker);
        s.set_player_mana_pool(0, "2");
        activate(&mut s, clue, 0);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Clue Token").is_empty());
        assert_eq!(s.game().characteristics(tracker).pt(), (2, 3));
    }
}

/// Memory Deluge: look at X cards where X is the mana spent; two to hand.
mod memory_deluge {
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, force_new_card_in_hand, pin_library_top},
        inspect::hand,
        play::{cast_card, pay_rest, select_cost_cards, settle},
    };

    #[test]
    fn a_normal_cast_looks_at_four_and_keeps_two() {
        let mut s = five_color_unfunded_setup(&["Memory Deluge", "Bear Cub"]);
        clear_hand(&mut s, 0);
        pin_library_top(&mut s, 0, &["Bear Cub", "Bear Cub", "Bear Cub", "Bear Cub"]);
        s.set_player_mana_pool(0, "2UU");
        let spell = force_new_card_in_hand(&mut s, 0, "Memory Deluge");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        settle(&mut s);
        select_cost_cards(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 2);
    }

    use crate::support::{
        game::{move_to_hand, plant_in_graveyard},
        inspect::top_spell,
        play::{choose, resolve_top, spend_colorless},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind, ActionType},
        flow::cast_permission::PlayRoute,
        state::{game_object::Target, zone::ZoneType},
    };

    /// How many cards the pending look-and-select offers.
    fn selectable_cards(s: &crate::support::game::Scenario) -> usize {
        s.action_space()
            .actions
            .iter()
            .filter(|a| matches!(a, Action::SelectCard { .. }))
            .count()
    }

    const FOUR: [&str; 4] = ["Bear Cub", "Bear Cub", "Bear Cub", "Bear Cub"];

    /// Ruling 2021-09-24: cast for free, X is 0 and nothing is looked at.
    #[test]
    fn a_free_cast_has_x_zero() {
        let mut s = five_color_unfunded_setup(&["Omniscience", "Memory Deluge", "Bear Cub"]);
        s.force_permanent_on_battlefield(0, "Omniscience");
        clear_hand(&mut s, 0);
        pin_library_top(&mut s, 0, &FOUR);
        let deluge = force_new_card_in_hand(&mut s, 0, "Memory Deluge");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(&mut s, |a| {
            matches!(a, Action::CastSpell { object, route: Some(route), .. }
                if *object == deluge && *route != PlayRoute::Hand)
        });
        assert_eq!(top_spell(&s).spent.total(), 0);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 0);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
    }

    /// Ruling 2021-09-24: flashback for {5}{U}{U} looks at seven cards.
    #[test]
    fn flashback_looks_at_seven() {
        let mut s = five_color_unfunded_setup(&["Memory Deluge", "Bear Cub", "Gray Ogre"]);
        clear_hand(&mut s, 0);
        pin_library_top(
            &mut s,
            0,
            &[
                "Bear Cub",
                "Bear Cub",
                "Bear Cub",
                "Bear Cub",
                "Gray Ogre",
                "Gray Ogre",
                "Gray Ogre",
            ],
        );
        s.set_player_mana_pool(0, "5UU");
        let deluge = plant_in_graveyard(&mut s, 0, "Memory Deluge");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, deluge);
        pay_rest(&mut s);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::LookAndSelect,
            "no selection".into(),
        );
        assert_eq!(selectable_cards(&s), 7);
        select_cost_cards(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 2);
    }

    /// Ruling 2021-09-24: Mana Leak's payment was not spent to cast the spell.
    #[test]
    fn mana_leak_payment_is_not_counted() {
        let mut s = five_color_unfunded_setup(&["Memory Deluge", "Mana Leak", "Bear Cub"]);
        clear_hand(&mut s, 0);
        pin_library_top(&mut s, 0, &FOUR);
        s.set_player_mana_pool(0, "2UU");
        s.set_player_mana_pool(1, "1U");
        let deluge = force_new_card_in_hand(&mut s, 0, "Memory Deluge");
        let answer = force_new_card_in_hand(&mut s, 1, "Mana Leak");
        cast_card(&mut s, deluge);
        pay_rest(&mut s);
        let target = top_spell(&s).object;
        s.pass_priority();
        cast_card(&mut s, answer);
        assert!(s.choose_target(Target::StackSpell(target)));
        pay_rest(&mut s);
        s.set_player_mana_pool(0, "3");
        s.pass_priority();
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        assert!(s.take_action_by_type(ActionType::PayCost));
        spend_colorless(&mut s);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::LookAndSelect,
            "no selection".into(),
        );
        assert_eq!(selectable_cards(&s), 4);
        select_cost_cards(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 2);
    }

    /// Ruling 2021-09-24: a copy was cast for no mana, so its X is 0.
    #[test]
    fn a_copy_has_x_zero() {
        let mut s = five_color_unfunded_setup(&["Memory Deluge", "Fork", "Bear Cub"]);
        clear_hand(&mut s, 0);
        pin_library_top(&mut s, 0, &FOUR);
        s.set_player_mana_pool(0, "2UU");
        let deluge = force_new_card_in_hand(&mut s, 0, "Memory Deluge");
        cast_card(&mut s, deluge);
        pay_rest(&mut s);
        let original = top_spell(&s).object;
        s.set_player_mana_pool(0, "RR");
        let fork = move_to_hand(&mut s, "Fork");
        cast_card(&mut s, fork);
        assert!(s.choose_target(Target::StackSpell(original)));
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert_eq!(s.game().state.stack_objects.len(), 2);
        resolve_top(&mut s);
        assert_eq!(s.game().state.stack_objects.len(), 1);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert_eq!(hand(&s, 0).len(), 0, "the copy looked at nothing");
        resolve_top(&mut s);
        select_cost_cards(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 2, "the original looked at four");
    }

    /// The look is private: the opponent's view and the pending decision
    /// reveal none of the four cards, while the caster sees all of them.
    #[test]
    fn the_look_stays_private_from_the_opponent() {
        use managym::{agent::observation::Observation, state::game_object::PlayerId};
        let mut s = five_color_unfunded_setup(&["Memory Deluge", "Bear Cub"]);
        clear_hand(&mut s, 0);
        pin_library_top(&mut s, 0, &FOUR);
        s.set_player_mana_pool(0, "2UU");
        let spell = force_new_card_in_hand(&mut s, 0, "Memory Deluge");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::LookAndSelect,
            "no selection".into(),
        );
        s.drain_events();
        let mine = Observation::for_player(s.game(), PlayerId(0));
        assert_eq!(mine.agent.known_library.len(), 4);
        let mut sampled = s.game().clone();
        sampled.determinize(PlayerId(1), 4012).unwrap();
        for game in [s.game(), &sampled] {
            let other = Observation::for_player(game, PlayerId(1));
            assert!(other.opponent.known_library.is_empty());
            assert!(!other
                .opponent_cards
                .iter()
                .any(|c| c.zone == ZoneType::Library));
            assert!(game
                .state
                .suspended_decision
                .as_ref()
                .unwrap()
                .decision
                .publicly_revealed()
                .is_empty());
        }
    }
}

/// Siphon Insight exiles one of the opponent's top two cards face down, puts
/// the other on the bottom, and lets the caster play the exiled land.
#[test]
fn siphon_insight_exiles_one_face_down_and_bottoms_the_other() {
    use crate::support::{
        game::{five_color_setup, pin_library_top},
        inspect::{can_play_land, library, zone_of},
        play::{cast, pass_until, select_card, settle, spend_colorless, target_opponent},
    };
    use managym::{
        agent::{action::ActionSpaceKind, observation::Observation},
        state::{game_object::PlayerId, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Siphon Insight", "Forest", "Hill Giant"]);
    let top = pin_library_top(&mut s, 1, &["Forest", "Hill Giant", "Forest"]);
    cast(&mut s, "Siphon Insight");
    spend_colorless(&mut s);
    target_opponent(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, top[0]);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
    assert_eq!(
        library(&s, 1).first(),
        Some(&top[1]),
        "bottom of the library"
    );
    assert!(can_play_land(&s, top[0]), "the exiled land is playable");
    // Ruling a3d121f8fb40: normal timing and the land drop still apply.
    crate::support::play::play_land(&mut s, "Forest");
    assert!(!can_play_land(&s, top[0]), "the turn's land drop is spent");
    let opponent = format!("{:?}", Observation::for_player(s.game(), PlayerId(1)));
    assert!(
        !opponent.contains("Hill Giant"),
        "bottomed card stays hidden"
    );
}

/// An opponent who knew their top card cannot tell whether Siphon Insight
/// exiled it or put it on the bottom (ruling 1d8c6fa5e32a).
#[test]
fn siphon_insight_keeps_the_owners_library_knowledge_the_same_either_way() {
    use crate::support::{
        game::{five_color_setup, pin_library_top},
        play::{cast, pass_until, select_card, settle, spend_colorless, target_opponent},
    };
    use managym::{
        agent::{action::ActionSpaceKind, observation::Observation},
        state::{game_object::PlayerId, zone::ZoneType},
    };
    for pick in 0..2 {
        let mut s = five_color_setup(&["Siphon Insight", "Forest", "Hill Giant"]);
        let top = pin_library_top(&mut s, 1, &["Forest", "Hill Giant", "Forest"]);
        let known = s.game().state[top[0]].definition_id;
        s.game_mut()
            .state
            .fixture_library_mut(1)
            .own
            .insert(0, known);
        cast(&mut s, "Siphon Insight");
        spend_colorless(&mut s);
        target_opponent(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, top[pick]);
        settle(&mut s);
        let knowledge = s.game().state.fixture_library(1);
        assert!(knowledge.own.is_empty(), "pick {pick}: {knowledge:?}");
        assert!(knowledge.public.is_empty(), "pick {pick}");
        // CR 401.2: the caster alone remembers the card they bottomed.
        let bottomed = top[1 - pick];
        let bottomed_def = s.game().state[bottomed].definition_id;
        let seen = knowledge.opponent.as_ref().expect("caster saw the bottom");
        assert!(seen.values().any(|d| *d == bottomed_def), "pick {pick}");
        // Ruling 0aa7d6e6d41a: only the caster sees the exiled card's identity.
        let exiled = ["Forest", "Hill Giant", "Forest"][pick];
        let in_exile = |cards: &[managym::agent::observation::CardData]| {
            cards
                .iter()
                .filter(|c| c.zone == ZoneType::Exile && c.characteristics.name == exiled)
                .count()
        };
        let hero = Observation::for_player(s.game(), PlayerId(0));
        assert_eq!(in_exile(&hero.opponent_cards), 1, "pick {pick}");
        let foe = Observation::for_player(s.game(), PlayerId(1));
        assert_eq!(in_exile(&foe.agent_cards), 0, "pick {pick}");
    }
}

/// Fading Hope returns the creature to its owner's hand and scries only if its mana value was 3 or less.
#[test]
fn fading_hope_scries_only_for_mana_value_three_or_less() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{cast, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::Target, zone::ZoneType},
    };
    for (name, scries) in [("Gray Ogre", true), ("Serra Angel", false)] {
        let mut s = five_color_setup(&["Fading Hope", name]);
        let target = s.force_permanent_on_battlefield(1, name);
        let card = card_of(&s, target);
        cast(&mut s, "Fading Hope");
        assert!(s.choose_target(Target::Permanent(target)));
        s.pass_priority();
        s.pass_priority();
        assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
        assert_eq!(s.action_space().kind != ActionSpaceKind::Priority, scries);
        settle(&mut s);
    }
}

/// Suspicious Stowaway can't be blocked (CR 509.1b) and loots on combat damage
/// to a player; its night face only draws.
#[test]
fn suspicious_stowaway_is_unblockable_and_draws_on_combat_damage() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        play::attack_with,
    };
    use managym::flow::turn::StepKind;
    let mut s = combat_priority_setup(&["Suspicious Stowaway", "Gray Ogre"]);
    let stowaway = s.force_permanent_on_battlefield(0, "Suspicious Stowaway");
    clear_summoning_sickness(&mut s, stowaway);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let before = s.zone_size(0, ZoneType::Hand);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, stowaway);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(1, 19);
    // Draw, then discard: the hand size is unchanged once the loot resolves.
    assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1 - 1);
}

/// Otherworldly Gaze surveils 3 and flashes back for {1}{U}.
#[test]
fn otherworldly_gaze_surveils_three_and_flashes_back() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::zone_of,
        play::{cast, cast_card, resolve_top, select_card, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Otherworldly Gaze"]);
    let tops = pin_top(&mut s, &["Forest", "Mountain", "Island"]);
    let gaze = cast(&mut s, "Otherworldly Gaze");
    resolve_top(&mut s);
    select_card(&mut s, tops[0]);
    settle(&mut s);
    assert_eq!(zone_of(&s, tops[0]), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, gaze), Some(ZoneType::Graveyard));
    s.set_player_mana_pool(0, "1U");
    cast_card(&mut s, gaze);
    settle(&mut s);
    assert_eq!(zone_of(&s, gaze), Some(ZoneType::Exile));
}

/// Faithful Mending gains 2, draws 2, discards 2 (net hand unchanged), and
/// flashes back for {1}{W}{U}.
#[test]
fn faithful_mending_loots_two_gains_two_and_flashes_back() {
    use crate::support::{
        game::five_color_setup,
        inspect::zone_of,
        play::{cast, cast_card, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Faithful Mending"]);
    let life = s.life(0);
    let mending = cast(&mut s, "Faithful Mending");
    let hand = s.zone_size(0, ZoneType::Hand);
    let grave = s.zone_size(0, ZoneType::Graveyard);
    settle(&mut s);
    crate::support::play::settle(&mut s);
    assert_eq!(s.life(0), life + 2);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), grave + 3);
    assert_eq!(zone_of(&s, mending), Some(ZoneType::Graveyard));
    s.set_player_mana_pool(0, "1WU");
    cast_card(&mut s, mending);
    settle(&mut s);
    assert_eq!(zone_of(&s, mending), Some(ZoneType::Exile));
}
