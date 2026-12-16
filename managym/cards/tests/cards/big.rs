//! Big Score card behavior.

/// Simulacrum Synthesizer makes a Construct only for another artifact you
/// control with mana value 3 or greater; the Construct counts every artifact
/// you control, itself included, and keeps counting as artifacts come and go.
#[test]
fn simulacrum_synthesizer_makes_constructs_for_big_artifacts_only() {
    use crate::support::{game::five_color_setup, inspect::observed, play::enter_and_settle};

    let mut s = five_color_setup(&["Simulacrum Synthesizer", "Sol Ring", "Fireshrieker"]);
    s.force_permanent_on_battlefield(0, "Simulacrum Synthesizer");

    enter_and_settle(&mut s, "Sol Ring");
    assert!(s
        .battlefield_permanents_named(0, "Construct Token")
        .is_empty());

    enter_and_settle(&mut s, "Fireshrieker");
    let constructs = s.battlefield_permanents_named(0, "Construct Token");
    assert_eq!(constructs.len(), 1);
    // Synthesizer, Sol Ring, Fireshrieker and the Construct itself.
    let row = observed(&s, constructs[0]);
    assert_eq!((row.power, row.toughness), (4, 4));
}

/// An artifact cast with {X} has mana value 0 for X on the battlefield, so it
/// never meets Simulacrum Synthesizer's mana-value-3 threshold (CR 202.3e).
#[test]
fn simulacrum_synthesizer_reads_x_as_zero_for_an_artifact_cast_with_x() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_mode, settle},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&["Simulacrum Synthesizer", "Marketback Walker"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, "Simulacrum Synthesizer");
    s.set_player_mana_pool(0, "8");
    cast(&mut s, "Marketback Walker");
    choose_mode(&mut s, 3);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Marketback Walker").len(),
        1
    );
    assert!(s
        .battlefield_permanents_named(0, "Construct Token")
        .is_empty());
}
/// Generous Plunderer's attack deals damage equal to the artifacts the
/// defending player controls.
#[test]
fn generous_plunderer_deals_damage_for_each_artifact_the_defender_controls() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, settle},
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Generous Plunderer", "Sol Ring"]);
    let plunderer = s.force_permanent_on_battlefield(0, "Generous Plunderer");
    s.force_permanent_on_battlefield(1, "Sol Ring");
    s.force_permanent_on_battlefield(1, "Sol Ring");
    clear_summoning_sickness(&mut s, plunderer);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, plunderer);
    settle(&mut s);
    s.assert_life(1, 18);
}

/// Generous Plunderer ruling: no target is chosen when the first ability
/// triggers; creating the Treasure puts a separate reflexive ability on the
/// stack, targeted as it is put there, which the opponent may respond to.
#[test]
fn generous_plunderer_reflexive_trigger_targets_as_it_is_put_on_the_stack() {
    use crate::support::{game::five_color_setup, play::settle};
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::game_object::{PlayerId, Target},
    };
    let mut s = five_color_setup(&["Generous Plunderer"]);
    s.force_permanent_on_battlefield(0, "Generous Plunderer");
    s.advance_to_active_step(0, StepKind::Upkeep);
    // The triggered ability is on the stack without a target prompt.
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    s.step_action(0);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    // The reflexive ability is now its own stack object; the opponent has no Treasure yet.
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert!(s
        .battlefield_permanents_named(1, "Treasure Token")
        .is_empty());
    s.pass_priority();
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    s.pass_priority();
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Treasure Token").len(), 1);
}

/// Legion Extruder: two damage on entering, and a Golem for another artifact.
mod legion_extruder {
    use crate::support::{
        game::five_color_setup,
        inspect::{can_activate, permanent_named},
        play::{activate, enter_until_target, settle, target_opponent},
    };

    #[test]
    fn entering_deals_two_damage_to_any_target() {
        let mut s = five_color_setup(&["Legion Extruder"]);
        enter_until_target(&mut s, "Legion Extruder");
        target_opponent(&mut s);
        settle(&mut s);
        s.assert_life(1, 18);
    }

    #[test]
    fn cannot_sacrifice_itself_but_can_sacrifice_another_artifact() {
        let mut s = five_color_setup(&["Legion Extruder", "Sol Ring"]);
        enter_until_target(&mut s, "Legion Extruder");
        target_opponent(&mut s);
        settle(&mut s);
        let extruder = permanent_named(&s, "Legion Extruder");
        assert!(!can_activate(&s, extruder));
        s.force_permanent_on_battlefield(0, "Sol Ring");
        activate(&mut s, extruder, 0);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Golem Token").len(), 1);
        assert!(s
            .battlefield_permanents_named(0, "Sol Ring")
            .is_empty());
    }
}
