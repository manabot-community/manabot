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
