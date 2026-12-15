//! Adventures in the Forgotten Realms Commander card behavior.

use crate::support::{
    game::{clear_summoning_sickness, five_color_setup, set_counters, Scenario},
    play::{activate, attack_with, pay_rest, settle, spend_colorless},
};
use managym::{
    flow::turn::StepKind,
    state::{
        game_object::{PermanentId, Target},
        permanent::CounterKind,
    },
};

/// Robe of Stars attached to a Gray Ogre, both player 0's.
fn robed(extra: &[&str]) -> (Scenario, PermanentId, PermanentId) {
    let mut names = vec!["Robe of Stars", "Gray Ogre"];
    names.extend_from_slice(extra);
    let mut s = five_color_setup(&names);
    let robe = s.force_permanent_on_battlefield(0, "Robe of Stars");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, robe, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (2, 5));
    (s, robe, ogre)
}

fn project(s: &mut Scenario, robe: PermanentId) {
    s.set_player_mana_pool(0, "1W");
    activate(s, robe, 0);
    spend_colorless(s);
    pay_rest(s);
    settle(s);
}

/// Phased-in permanents of this name that player 0 controls.
fn phased_in(s: &Scenario, name: &str) -> usize {
    s.battlefield_permanents_named(0, name)
        .iter()
        .filter(|&&id| !s.game().state.permanents[id].as_ref().unwrap().phased_out)
        .count()
}

fn present(s: &Scenario) -> (usize, usize) {
    (phased_in(s, "Gray Ogre"), phased_in(s, "Robe of Stars"))
}

/// 2021-07-23 rulings: Robe phases with its creature, an attacker leaves
/// combat, and both return before their controller untaps with counters kept.
#[test]
fn robe_of_stars_phases_out_with_its_creature_until_untap() {
    let (mut s, robe, ogre) = robed(&[]);
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    project(&mut s, robe);
    assert_eq!(present(&s), (0, 0));
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(1, 20);
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(present(&s), (0, 0));
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert_eq!(present(&s), (1, 1));
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 6));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
}

/// 2021-07-23 ruling: an equip ability can't move a phased-out Robe.
#[test]
fn robe_of_stars_phased_out_ignores_its_pending_equip() {
    let (mut s, robe, ogre) = robed(&[]);
    let other = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "1");
    activate(&mut s, robe, 1);
    assert!(s.choose_target(Target::Permanent(other)));
    spend_colorless(&mut s);
    s.set_player_mana_pool(0, "1W");
    activate(&mut s, robe, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(other).pt(), (2, 2));
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert_eq!(s.game().characteristics(ogre).pt(), (2, 5));
}

/// 2021-07-23 rulings: phasing fires no enter or leave abilities, and a
/// phased-out creature cannot be targeted.
#[test]
fn robe_of_stars_phasing_is_not_a_zone_change() {
    let (mut s, robe, _) = robed(&["Helpful Hunter", "Lightning Bolt"]);
    let hunter = s.force_permanent_on_battlefield(0, "Helpful Hunter");
    s.set_player_mana_pool(0, "1");
    activate(&mut s, robe, 1);
    assert!(s.choose_target(Target::Permanent(hunter)));
    spend_colorless(&mut s);
    settle(&mut s);
    let hand = crate::support::inspect::hand(&s, 0).len();
    project(&mut s, robe);
    assert_eq!(phased_in(&s, "Helpful Hunter"), 0);
    let mut response = s.clone();
    let bolt = crate::support::game::force_new_card_in_hand(&mut response, 0, "Lightning Bolt");
    response.set_player_mana_pool(0, "R");
    response.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::cast_card(&mut response, bolt);
    assert!(
        !crate::support::inspect::offered_targets(&response).contains(&Target::Permanent(hunter))
    );
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert_eq!(phased_in(&s, "Helpful Hunter"), 1);
    assert!(s.game().state.pending_triggers.is_empty());
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), hand);
}

/// 2021-07-23 ruling: a stolen creature that phases out returns under its
/// owner's control once the control effect has expired.
#[test]
fn robe_of_stars_returns_a_stolen_creature_to_its_owner() {
    let (mut s, robe, ogre) = robed(&["Act of Treason"]);
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "2R");
    let treason = crate::support::game::force_new_card_in_hand(&mut s, 1, "Act of Treason");
    s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::cast_card(&mut s, treason);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre"), [ogre]);
    s.set_player_mana_pool(0, "1W");
    s.pass_priority();
    crate::support::play::choose(
        &mut s,
        |a| matches!(a, managym::agent::action::Action::ActivateAbility { permanent, ability_index: 0, .. } if *permanent == robe),
    );
    spend_colorless(&mut s);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(present(&s), (0, 0));
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(present(&s), (1, 1));
}

/// 2021-07-23 ruling: a choice made as a permanent entered is still there
/// when it phases back in.
#[test]
fn robe_of_stars_keeps_entry_choices() {
    let (mut s, robe, _) = robed(&["Adaptive Automaton"]);
    s.set_player_mana_pool(0, "3");
    let automaton = crate::support::play::cast(&mut s, "Adaptive Automaton");
    crate::support::play::resolve_top(&mut s);
    crate::support::play::choose_entry_value(&mut s, "Ogre");
    settle(&mut s);
    let automaton = s
        .game()
        .state
        .permanent_of(crate::support::inspect::now(&s, automaton))
        .unwrap();
    let chosen = |s: &Scenario| {
        s.game().state.permanents[automaton]
            .as_ref()
            .unwrap()
            .chosen
            .clone()
    };
    let before = chosen(&s);
    assert!(before.is_some());
    s.set_player_mana_pool(0, "1");
    activate(&mut s, robe, 1);
    assert!(s.choose_target(Target::Permanent(automaton)));
    spend_colorless(&mut s);
    settle(&mut s);
    project(&mut s, robe);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert_eq!(chosen(&s), before);
}

/// 2021-07-23 ruling: a "for as long as" duration ends when its object
/// phases out.
#[test]
fn robe_of_stars_ends_for_as_long_as_control() {
    let (mut s, robe, _) = robed(&["Master Thief", "Sol Ring"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let thief = crate::support::game::enter_battlefield(&mut s, "Master Thief");
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    assert!(s.choose_target(Target::Permanent(ring)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Sol Ring"), [ring]);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, robe, 1);
    assert!(s.choose_target(Target::Permanent(thief)));
    spend_colorless(&mut s);
    settle(&mut s);
    project(&mut s, robe);
    assert_eq!(s.battlefield_permanents_named(1, "Sol Ring"), [ring]);
}

/// Prosper, Tome-Bound rulings [2021-07-23]: the end-step trigger exiles the
/// top card of your library.
#[test]
fn prosper_exiles_the_top_card_at_your_end_step() {
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Prosper, Tome-Bound"]);
    s.force_permanent_on_battlefield(0, "Prosper, Tome-Bound");
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
}

/// Prosper, Tome-Bound [2021-07-23]: the Pact Boon trigger fires for any card
/// played from exile, here a land and a spell exiled by Reckless Impulse.
#[test]
fn prosper_makes_a_treasure_for_any_card_played_from_exile() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::{now, zone_of},
        play::{cast, cast_card, settle},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};
    let mut s = five_color_setup(&[
        "Prosper, Tome-Bound",
        "Gwen Stacy",
        "Appa, Steadfast Guardian",
        "Reckless Impulse",
        "Mountain",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Prosper, Tome-Bound");
    s.force_permanent_on_battlefield(0, "Appa, Steadfast Guardian");
    let ghost = s.force_permanent_on_battlefield(0, "Gwen Stacy");
    s.game_mut()
        .transform_permanent(ghost, managym::flow::zones::TransformCause::Instruction);
    let cards = pin_top(&mut s, &["Mountain", "Gray Ogre"]);
    s.set_player_mana_pool(0, "RR");
    cast(&mut s, "Reckless Impulse");
    settle(&mut s);
    assert_eq!(crate::support::inspect::counters(&s, ghost), 0);
    assert_eq!(s.battlefield_permanents_named(0, "Ally Token").len(), 0);
    for card in &cards {
        assert_eq!(zone_of(&s, *card), Some(ZoneType::Exile));
    }
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
    s.set_player_mana_pool(0, "2R");
    let ogre = now(&s, cards[1]);
    cast_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(crate::support::inspect::counters(&s, ghost), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Ally Token").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    let land = now(&s, cards[0]);
    let index = s
        .action_space()
        .actions
        .iter()
        .position(|action| matches!(action, Action::PlayLand { object, .. } if *object == land))
        .expect("the exiled land is playable");
    s.step_action(index);
    settle(&mut s);
    assert_eq!(crate::support::inspect::counters(&s, ghost), 2);
    assert_eq!(s.battlefield_permanents_named(0, "Ally Token").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 2);
}

/// Prosper, Tome-Bound [2021-07-23]: a card exiled by Prosper still costs its
/// mana cost and obeys normal timing.
#[test]
fn prosper_exiled_cards_keep_their_costs_and_timing() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::now,
        play::{castable, settle},
    };
    let mut s = five_color_setup(&["Prosper, Tome-Bound", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Prosper, Tome-Bound");
    let ogre = pin_top(&mut s, &["Gray Ogre"])[0];
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    s.set_player_mana_pool(0, "2R");
    let o = now(&s, ogre);
    assert!(!castable(&mut s, o), "end step is not sorcery timing");
    s.advance_to_active_step(0, StepKind::Main);
    settle(&mut s);
    s.set_player_mana_pool(0, "");
    let o = now(&s, ogre);
    assert!(!castable(&mut s, o), "its mana cost still applies");
    s.set_player_mana_pool(0, "2R");
    let o = now(&s, ogre);
    assert!(castable(&mut s, o));
}
