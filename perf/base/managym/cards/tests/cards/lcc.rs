#[test]
fn crucible_singer_gives_a_shield_and_only_merfolk_gain_flash_timing() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::{can_cast, offered_targets, permanent_of},
        play::{cast, pay_rest, resolve_top, settle, target_opponent},
    };
    use managym::state::{game_object::Target, permanent::CounterKind};
    let mut s = five_color_setup(&[
        "Singer of Swift Rivers",
        "Lord of Atlantis",
        "Gray Ogre",
        "Hill Giant",
        "Lightning Bolt",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Hill Giant");
    let singer = cast(&mut s, "Singer of Swift Rivers");
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(!offered_targets(&s).contains(&Target::Permanent(permanent_of(&s, singer).unwrap())));
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(
        s.game().state.permanents[ogre]
            .as_ref()
            .unwrap()
            .counters
            .get(CounterKind::Shield),
        1
    );
    let merfolk = move_to_hand(&mut s, "Lord of Atlantis");
    let nonmerfolk = move_to_hand(&mut s, "Gray Ogre");
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, merfolk));
    assert!(!can_cast(&s, nonmerfolk));
}

/// Broadside Bombardiers: boast needs an attack, sacrifices another creature
/// or artifact, and deals 2 plus its mana value.
#[test]
fn broadside_bombardiers_boast_deals_damage_from_the_sacrificed_value() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{activate, attack_with, offers_ability, settle, target_opponent},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Broadside Bombardiers", "Gray Ogre"]);
    let guns = s.force_permanent_on_battlefield(0, "Broadside Bombardiers");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, guns);
    assert!(!offers_ability(&mut s, guns, 0), "boast needs an attack");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, guns);
    settle(&mut s);
    let before = s.life(1);
    activate(&mut s, guns, 0);
    target_opponent(&mut s);
    settle(&mut s);
    // Gray Ogre has mana value 3.
    assert_eq!(s.life(1), before - 5);
    assert!(!offers_ability(&mut s, guns, 0), "once each turn");
}

/// Boast sacrifices an artifact too, never Bombardiers itself, and a
/// transformed double-faced permanent is worth its front face's mana value
/// (CR 712.8d).
#[test]
fn broadside_bombardiers_sacrifices_artifacts_and_transformed_permanents_but_not_itself() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::card_of,
        play::{
            activate, attack_with, choose, enter_and_settle, pass_until, select_cost_cards, settle,
            target_opponent,
        },
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::game_object::{PlayerId, Target},
    };

    let mut s = five_color_setup(&[
        "Broadside Bombardiers",
        "Huntmaster of the Fells",
        "Hill Giant",
        "Sol Ring",
    ]);
    let huntmaster = enter_and_settle(&mut s, "Huntmaster of the Fells");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    s.advance_to_active_step(1, StepKind::Upkeep);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    target_opponent(&mut s);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(s.game().state[huntmaster].name, "Ravager of the Fells");

    let guns = s.force_permanent_on_battlefield(0, "Broadside Bombardiers");
    clear_summoning_sickness(&mut s, guns);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, guns);
    settle(&mut s);

    let mut artifact = s.clone();
    let before = artifact.life(1);
    activate(&mut artifact, guns, 0);
    assert!(artifact.choose_target(Target::Player(PlayerId(1))));
    let guns_card = card_of(&artifact, guns);
    assert!(
        !artifact
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::SelectCard { object, .. } if *object == guns_card)),
        "Bombardiers cannot sacrifice itself"
    );
    let ring_card = card_of(&artifact, ring);
    choose(
        &mut artifact,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == ring_card),
    );
    select_cost_cards(&mut artifact);
    settle(&mut artifact);
    // Sol Ring has mana value 1.
    assert_eq!(artifact.life(1), before - 3);

    let before = s.life(1);
    activate(&mut s, guns, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    choose(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == huntmaster),
    );
    select_cost_cards(&mut s);
    settle(&mut s);
    // The back face shows Ravager of the Fells; its mana value is Huntmaster's 4.
    assert_eq!(s.life(1), before - 6);
}
