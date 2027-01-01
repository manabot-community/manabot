//! Commander 2013 card behavior.

#[test]
fn foundations_permanent_angel_of_finality() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast, pass_until, settle, spend_colorless};
    use managym::agent::action::ActionSpaceKind;
    use managym::state::game_object::{PlayerId, Target};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Angel of Finality", "Gray Ogre"]);
    let own = plant_in_graveyard(&mut s, 0, "Forest");
    let card = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    let land = plant_in_graveyard(&mut s, 1, "Forest");
    cast(&mut s, "Angel of Finality");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    let mut self_target = s.clone();
    assert!(self_target.choose_target(Target::Player(PlayerId(0))));
    settle(&mut self_target);
    assert_eq!(zone_of(&self_target, own), Some(ZoneType::Exile));
    assert_eq!(zone_of(&self_target, card), Some(ZoneType::Graveyard));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, own), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, land), Some(ZoneType::Exile));
}

/// Primal Vigor doubles tokens and +1/+1 counters for every player, not only
/// its controller (CR 614.1a).
#[test]
fn primal_vigor_doubles_tokens_for_any_player() {
    use crate::support::{game::five_color_setup, play::play_and_settle};
    let mut s = five_color_setup(&["Primal Vigor", "Dragon Fodder"]);
    s.force_permanent_on_battlefield(1, "Primal Vigor");
    play_and_settle(&mut s, "Dragon Fodder");
    crate::assert_creature_tokens(
        &s,
        "Goblin",
        4,
        (1, 1),
        &[managym::state::mana::Color::Red],
        &[],
    );
}

#[test]
fn primal_vigor_doubles_plus_one_counters_but_not_other_kinds() {
    use crate::support::{
        game::five_color_setup,
        inspect::counters_of,
        play::{activate, resolve_top},
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Primal Vigor", "Nesting Grounds", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Primal Vigor");
    let grounds = s.force_permanent_on_battlefield(0, "Nesting Grounds");
    let from = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let to = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::game::set_counters(&mut s, from, CounterKind::PlusOnePlusOne, 1);
    s.set_player_mana_pool(0, "1");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, grounds, 0);
    use managym::agent::action::ActionSpaceKind;
    use managym::state::game_object::Target;
    for t in [from, to] {
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Permanent(t)));
        }
    }
    resolve_top(&mut s);
    assert_eq!(counters_of(&s, from, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(counters_of(&s, to, CounterKind::PlusOnePlusOne), 2);
}

/// Each Primal Vigor doubles again: two make four times the tokens (CR 616.1).
#[test]
fn primal_vigor_stacks_multiplicatively() {
    use crate::support::{game::five_color_setup, play::play_and_settle};
    let mut s = five_color_setup(&["Primal Vigor", "Dragon Fodder"]);
    s.force_permanent_on_battlefield(1, "Primal Vigor");
    s.force_permanent_on_battlefield(0, "Primal Vigor");
    play_and_settle(&mut s, "Dragon Fodder");
    crate::assert_creature_tokens(
        &s,
        "Goblin",
        8,
        (1, 1),
        &[managym::state::mana::Color::Red],
        &[],
    );
}

/// A permanent that enters with +1/+1 counters enters with twice as many.
#[test]
fn primal_vigor_doubles_enters_with_counters() {
    use crate::support::{game::five_color_setup, inspect::counters_of, play::play_and_settle};
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Primal Vigor", "Mossborn Hydra"]);
    s.force_permanent_on_battlefield(1, "Primal Vigor");
    play_and_settle(&mut s, "Mossborn Hydra");
    let hydra = s.battlefield_permanents_named(0, "Mossborn Hydra")[0];
    assert_eq!(counters_of(&s, hydra, CounterKind::PlusOnePlusOne), 2);
}

/// True-Name Nemesis has protection from the chosen player (CR 702.16a): a
/// chosen opponent can't target it, and choosing yourself locks out your own
/// spells instead (CR 109.4).
fn nemesis_targetable_by_own_bolt(choice: usize) -> bool {
    use crate::support::{
        game::five_color_setup,
        inspect::{observed, offered_targets},
        play::{cast, choose_mode, resolve_top, spend_colorless},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["True-Name Nemesis", "Lightning Bolt"]);
    cast(&mut s, "True-Name Nemesis");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_mode(&mut s, choice);
    let nemesis = s.battlefield_permanents_named(0, "True-Name Nemesis")[0];
    let chosen = s.game().state.players[choice].id.0;
    assert_eq!(
        observed(&s, nemesis).protection_from,
        [format!("player {chosen}")]
    );
    cast(&mut s, "Lightning Bolt");
    offered_targets(&s).contains(&Target::Permanent(nemesis))
}

#[test]
fn true_name_nemesis_chosen_opponent_does_not_stop_its_controller() {
    assert!(nemesis_targetable_by_own_bolt(1));
}

#[test]
fn true_name_nemesis_chosen_self_stops_its_controllers_spells() {
    assert!(!nemesis_targetable_by_own_bolt(0));
}

/// Protection from the chosen player (CR 702.16b): that player's creatures
/// can't block True-Name Nemesis (CR 702.16f), damage from their sources is
/// prevented (CR 702.16e), and their Auras and Equipment can't be attached
/// (CR 702.16d). The unchosen player is unaffected.
fn nemesis_in_play(choice: usize) -> crate::support::game::Scenario {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_mode, resolve_top, spend_colorless},
    };
    let mut s = five_color_setup(&[
        "True-Name Nemesis",
        "Gray Ogre",
        "Pacifism",
        "Sword of Fire and Ice",
    ]);
    cast(&mut s, "True-Name Nemesis");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_mode(&mut s, choice);
    s
}

#[test]
fn true_name_nemesis_cannot_be_blocked_by_the_chosen_players_creatures() {
    use crate::support::cards::blocks_against;
    let mut s = nemesis_in_play(1);
    let nemesis = s.battlefield_permanents_named(0, "True-Name Nemesis")[0];
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    assert_eq!(blocks_against(&mut s, nemesis), [(ogre, vec![])]);
}

#[test]
fn true_name_nemesis_can_be_blocked_when_its_controller_is_the_chosen_player() {
    use crate::support::cards::blocks_against;
    let mut s = nemesis_in_play(0);
    let nemesis = s.battlefield_permanents_named(0, "True-Name Nemesis")[0];
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    assert_eq!(blocks_against(&mut s, nemesis), [(ogre, vec![nemesis])]);
}

#[test]
fn true_name_nemesis_takes_no_damage_from_the_chosen_players_creatures() {
    use crate::support::{game::clear_summoning_sickness, inspect::permanent, play::attack_with};
    use managym::flow::turn::StepKind;
    let mut s = nemesis_in_play(1);
    let nemesis = s.battlefield_permanents_named(0, "True-Name Nemesis")[0];
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(1, StepKind::DeclareBlockers);
    s.declare_block();
    s.advance_to_active_step(1, StepKind::PostcombatMain);
    assert_eq!(permanent(&s, nemesis).damage, 0);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

#[test]
fn true_name_nemesis_cannot_be_enchanted_or_equipped_by_the_chosen_player() {
    use crate::support::{
        inspect::offered_targets,
        play::{activate, cast},
    };
    use managym::state::game_object::Target;
    let mut s = nemesis_in_play(0);
    let nemesis = s.battlefield_permanents_named(0, "True-Name Nemesis")[0];
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let sword = s.force_permanent_on_battlefield(0, "Sword of Fire and Ice");
    let mut equip = s.clone();
    activate(&mut equip, sword, 0);
    let equip_targets = offered_targets(&equip);
    assert!(equip_targets.contains(&Target::Permanent(ogre)));
    assert!(!equip_targets.contains(&Target::Permanent(nemesis)));
    cast(&mut s, "Pacifism");
    let aura_targets = offered_targets(&s);
    assert!(aura_targets.contains(&Target::Permanent(ogre)));
    assert!(!aura_targets.contains(&Target::Permanent(nemesis)));
}

mod unexpectedly_absent {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::library,
        play::{cast_card, choose_mode, pay_rest, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    /// Cast with `x`, returning the library (bottom first) and the card's index.
    fn absent(x: usize, library_size: usize) -> (Vec<String>, Option<usize>) {
        let mut s = five_color_setup(&["Unexpectedly Absent", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        while s.zone_size(1, ZoneType::Library) > library_size {
            let top = *library(&s, 1).last().unwrap();
            crate::support::game::move_card(&mut s, top, ZoneType::Graveyard);
        }
        let card = move_to_hand(&mut s, "Unexpectedly Absent");
        cast_card(&mut s, card);
        choose_mode(&mut s, x);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        settle(&mut s);
        let names: Vec<String> = library(&s, 1)
            .iter()
            .map(|&id| s.game().state[id].name.to_string())
            .collect();
        let index = names.iter().rposition(|name| name == "Gray Ogre");
        (names, index)
    }

    #[test]
    fn x_zero_goes_on_top_and_x_two_goes_beneath_two_cards() {
        let (names, _) = absent(0, 5);
        assert_eq!(names.last().unwrap(), "Gray Ogre");
        let (names, _) = absent(2, 5);
        assert_eq!(names.len(), 6);
        assert_eq!(names[names.len() - 3], "Gray Ogre", "third from the top");
    }

    #[test]
    fn a_short_library_puts_it_on_the_bottom() {
        let (names, _) = absent(9, 3);
        assert_eq!(names[0], "Gray Ogre");
    }
}

/// Toxic Deluge: X life is paid as the spell is cast, then every creature
/// (yours included) gets -X/-X until end of turn; one entering later is
/// unaffected (CR 611.2c).
#[test]
fn toxic_deluge_pays_x_life_and_shrinks_only_creatures_present_at_resolution() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::pt_modifications,
        play::{cast, choose_mode, settle},
    };
    let mut s = five_color_unfunded_setup(&["Toxic Deluge", "Gray Ogre", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "2B");
    cast(&mut s, "Toxic Deluge");
    choose_mode(&mut s, 2);
    s.assert_life(0, 18);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert_eq!(pt_modifications(&s, giant), (-2, -2));
    let late = s.force_permanent_on_battlefield(1, "Gray Ogre");
    assert_eq!(pt_modifications(&s, late), (0, 0));
}

/// X may be 0 and may be the controller's whole life total (CR 118.4).
#[test]
fn toxic_deluge_offers_every_x_up_to_the_life_total() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::mode_labels,
        play::{cast, choose_mode, settle},
    };
    let mut s = five_color_unfunded_setup(&["Toxic Deluge"]);
    s.set_player_mana_pool(0, "2B");
    cast(&mut s, "Toxic Deluge");
    assert_eq!(mode_labels(&s).len(), 21, "X from 0 through 20");
    choose_mode(&mut s, 20);
    s.assert_life(0, 0);
    settle(&mut s);
}

/// Ruling 2020-08-07: cast for free (Omniscience), Toxic Deluge still has its
/// controller choose X and pay that much life (CR 601.2b, 601.2f).
#[test]
fn toxic_deluge_cast_for_free_still_chooses_x_and_pays_life() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::top_spell,
        play::{choose, choose_mode, settle},
    };
    use managym::{agent::action::Action, flow::cast_permission::PlayRoute};
    let mut s = five_color_unfunded_setup(&["Omniscience", "Toxic Deluge", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Omniscience");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let deluge = force_new_card_in_hand(&mut s, 0, "Toxic Deluge");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(&mut s, |a| {
        matches!(a, Action::CastSpell { object, route: Some(route), .. }
            if *object == deluge && *route != PlayRoute::Hand)
    });
    choose_mode(&mut s, 3);
    assert_eq!(top_spell(&s).spent.total(), 0, "no mana was paid");
    s.assert_life(0, 17);
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_none());
}

/// CR 119.8: while a player's life total can't change they can't pay life, so
/// Toxic Deluge is castable with X = 0 only (CR 118.3).
#[test]
fn toxic_deluge_under_life_total_cant_change_allows_only_x_zero() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::mode_labels,
        play::{cast, choose_mode, settle},
    };
    use managym::state::{
        effect::{Affected, EffectDuration, Modification},
        game_object::PlayerId,
    };
    let mut s = five_color_unfunded_setup(&["Toxic Deluge", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().apply_continuous(
        None,
        PlayerId(0),
        [Affected::Player(PlayerId(0))],
        Modification::LifeTotalCantChange,
        EffectDuration::EndOfTurn,
    );
    s.set_player_mana_pool(0, "2B");
    cast(&mut s, "Toxic Deluge");
    if s.action_space().kind == managym::agent::action::ActionSpaceKind::Modal {
        assert_eq!(mode_labels(&s).len(), 1, "only X = 0 is payable");
        choose_mode(&mut s, 0);
    }
    s.assert_life(0, 20);
    settle(&mut s);
    assert!(
        s.game().state.permanents[ogre].is_some(),
        "-0/-0 kills nothing"
    );
}

/// Ophiomancer makes a deathtouch Snake at the beginning of each upkeep only
/// while its controller controls no Snake.
#[test]
fn ophiomancer_makes_one_snake_at_a_time_on_every_upkeep() {
    use crate::support::{game::five_color_setup, play::resolve_everything};
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Ophiomancer"]);
    s.force_permanent_on_battlefield(0, "Ophiomancer");
    s.advance_to_active_step(1, StepKind::Upkeep);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Snake Token").len(), 1);
    s.advance_to_active_step(0, StepKind::Upkeep);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Snake Token").len(), 1);
}

/// CR 109.2: a noncreature Snake permanent (Firdoch Core, an Artifact Kindred
/// with changeling) still counts as a Snake and suppresses Ophiomancer.
#[test]
fn ophiomancer_is_suppressed_by_noncreature_snake_permanent() {
    use crate::support::{game::five_color_setup, play::resolve_everything};
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Ophiomancer", "Firdoch Core"]);
    s.force_permanent_on_battlefield(0, "Ophiomancer");
    s.force_permanent_on_battlefield(0, "Firdoch Core");
    s.advance_to_active_step(1, StepKind::Upkeep);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Snake Token").len(), 0);
}

/// CR 603.4: the intervening "if" is rechecked on resolution, so a Snake
/// gained while the upkeep trigger waits on the stack stops the token.
#[test]
fn ophiomancer_trigger_rechecks_snake_on_resolution() {
    use crate::support::{game::five_color_setup, play::resolve_everything};
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Ophiomancer", "Firdoch Core"]);
    s.force_permanent_on_battlefield(0, "Ophiomancer");
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "Ophiomancer trigger waits on the stack"
    );
    s.force_permanent_on_battlefield(0, "Firdoch Core");
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Snake Token").len(), 0);
}
