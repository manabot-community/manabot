//! Tests for cards filed in `src/m15.rs`, in card order.

use crate::support::inspect::permanent_of;
use crate::support::{
    game::five_color_setup,
    play::{activate, cast_owned, choose_mode, pass_until, settle, spend_colorless},
};
use managym::{
    agent::action::ActionSpaceKind,
    state::game_object::{PlayerId, Target},
};

#[test]
fn meteorite_deals_two_on_entry_and_taps_for_any_color() {
    let mut s = five_color_setup(&["Meteorite"]);
    s.allow_priority_floats();
    let object = cast_owned(&mut s, "Meteorite");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 18);
    let meteorite = permanent_of(&s, object).unwrap();
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, meteorite, 0);
    choose_mode(&mut s, 2);
    assert_eq!(
        s.game().state.players[0].mana_pool,
        managym::state::mana::Mana::parse("B")
    );
}

#[test]
fn return_to_the_ranks_returns_x_cheap_creatures() {
    use crate::support::play::{cast_owned, choose_mode, settle, spend_colorless};
    let mut s = crate::support::game::five_color_setup(&[
        "Return to the Ranks",
        "Llanowar Elves",
        "Gray Ogre",
    ]);
    let elves = crate::support::game::plant_in_graveyard(&mut s, 0, "Llanowar Elves");
    cast_owned(&mut s, "Return to the Ranks");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(managym::state::game_object::Target::GraveyardCard(elves)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Llanowar Elves").len(), 1);
}

/// Hushwing Gryff stops creature entry triggers, its own included.
#[test]
fn hushwing_gryff_suppresses_creature_entry_triggers() {
    use crate::support::{game::five_color_setup, play::enter_and_settle};
    let mut s = five_color_setup(&["Hushwing Gryff", "Weftstalker Ardent", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Weftstalker Ardent");
    enter_and_settle(&mut s, "Hushwing Gryff");
    enter_and_settle(&mut s, "Gray Ogre");
    s.assert_life(1, 20);
}

/// Ensoul Artifact makes an artifact a 5/5 creature in addition to its types.
#[test]
fn ensoul_artifact_makes_an_artifact_a_five_five_creature() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup, move_to_hand},
        play::{cast_card, settle, spend_colorless},
    };
    use managym::state::target::Target;

    let mut s = five_color_setup(&["Ensoul Artifact", "Sol Ring"]);
    let ring = enter_battlefield(&mut s, "Sol Ring");
    let spell = move_to_hand(&mut s, "Ensoul Artifact");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(ring)));
    spend_colorless(&mut s);
    settle(&mut s);
    let view = s.game().characteristics(ring);
    assert!(view.types.is_artifact() && view.types.is_creature());
    assert_eq!(view.pt(), (5, 5));
}

/// Ensoul Artifact sets base 5/5 (overwriting an existing creature's base size),
/// while counters apply on top no matter when they arrived (CR 613.4b-c).
#[test]
fn ensoul_artifact_overwrites_base_size_and_keeps_counters() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup, move_to_hand, set_counters},
        play::{cast_card, settle, spend_colorless},
    };
    use managym::state::{permanent::CounterKind, target::Target};

    let mut s = five_color_setup(&["Ensoul Artifact", "Walking Ballista"]);
    let ballista = enter_battlefield(&mut s, "Walking Ballista");
    set_counters(&mut s, ballista, CounterKind::PlusOnePlusOne, 1);
    assert_eq!(s.game().characteristics(ballista).pt(), (1, 1));
    let spell = move_to_hand(&mut s, "Ensoul Artifact");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(ballista)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ballista).pt(), (6, 6));
    set_counters(&mut s, ballista, CounterKind::PlusOnePlusOne, 2);
    assert_eq!(s.game().characteristics(ballista).pt(), (7, 7));
}

/// Ensoul Artifact ruling 2014-07-18: an Equipment that becomes an artifact
/// creature becomes unattached (CR 301.5c).
#[test]
fn ensoul_artifact_unattaches_an_equipment_that_becomes_a_creature() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::permanent,
        play::{cast_card, equip_hammer, settle, spend_colorless},
    };
    use managym::state::target::Target;

    let mut s = five_color_unfunded_setup(&["Ensoul Artifact", "Colossus Hammer", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let hammer = s.force_permanent_on_battlefield(0, "Colossus Hammer");
    equip_hammer(&mut s, hammer, ogre);
    assert!(permanent(&s, hammer).attached_to.is_some());
    s.set_player_mana_pool(0, "3UB");
    let spell = move_to_hand(&mut s, "Ensoul Artifact");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(hammer)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(permanent(&s, hammer).attached_to.is_none());
}

mod stoke_the_flames {
    use crate::support::{
        game::{five_color_setup, five_color_unfunded_setup, move_to_hand},
        inspect::can_cast,
        play::{cast, pass_until, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::game_object::{PlayerId, Target},
    };

    #[test]
    fn it_deals_four_damage_to_a_player() {
        let mut s = five_color_setup(&["Stoke the Flames"]);
        let life = s.game().state.players[1].life;
        cast(&mut s, "Stoke the Flames");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        assert_eq!(s.game().state.players[1].life, life - 4);
    }

    #[test]
    fn four_creatures_with_two_red_convoke_it() {
        let mut s = five_color_unfunded_setup(&[
            "Stoke the Flames",
            "Gray Ogre",
            "Hill Giant",
            "Fire Elemental",
        ]);
        let card = move_to_hand(&mut s, "Stoke the Flames");
        for _ in 0..2 {
            s.force_permanent_on_battlefield(0, "Gray Ogre");
        }
        s.force_permanent_on_battlefield(0, "Hill Giant");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, card));
        s.force_permanent_on_battlefield(0, "Fire Elemental");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, card));
    }
}

/// Goblin Rabblemaster: a hasty Goblin arrives at the beginning of combat and
/// must attack, other Goblins are forced to attack but Rabblemaster itself is
/// not, and its attack trigger adds +1/+0 for each other attacking Goblin.
#[test]
fn goblin_rabblemaster_forces_goblins_and_grows_with_attacking_goblins() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::settle,
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
    };

    let mut s = five_color_setup(&["Goblin Rabblemaster"]);
    let master = s.force_permanent_on_battlefield(0, "Goblin Rabblemaster");
    clear_summoning_sickness(&mut s, master);
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    settle(&mut s);
    let goblins = s.battlefield_permanents_named(0, "Goblin Token");
    assert_eq!(goblins.len(), 1);
    let token = goblins[0];
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    // Attackers are offered one creature at a time.
    let (mut master_may_stay, mut token_may_stay) = (false, false);
    while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
        for a in &s.action_space().actions {
            if let Action::DeclareAttacker {
                permanent,
                attack: None,
                ..
            } = a
            {
                master_may_stay |= *permanent == master;
                token_may_stay |= *permanent == token;
            }
        }
        let attack = s.action_space().actions.iter().position(|a| {
            matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. }
                if *permanent == master || *permanent == token)
        });
        match attack {
            Some(i) => s.step_action(i),
            None => s.decline_attack(),
        }
    }
    assert!(master_may_stay, "Rabblemaster itself may stay home");
    assert!(!token_may_stay, "the Goblin attacks if able");
    settle(&mut s);
    assert_eq!(s.game().characteristics(master).power, 3);
}

/// Rabblemaster's bonus counts the other attacking Goblins as its trigger
/// resolves: removing one in response shrinks it, removing one afterwards
/// does not.
#[test]
fn goblin_rabblemaster_counts_attacking_goblins_as_the_trigger_resolves() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        play::{bolt, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
    };

    let mut s = combat_priority_setup(&["Goblin Rabblemaster", "Lightning Bolt"]);
    let master = s.force_permanent_on_battlefield(0, "Goblin Rabblemaster");
    clear_summoning_sickness(&mut s, master);
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    settle(&mut s);
    let token = s.battlefield_permanents_named(0, "Goblin Token")[0];
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
        let attack = s.action_space().actions.iter().position(|a| {
            matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. }
                if *permanent == master || *permanent == token)
        });
        match attack {
            Some(i) => s.step_action(i),
            None => s.decline_attack(),
        }
    }

    let mut in_response = s.clone();
    bolt(&mut in_response, token);
    settle(&mut in_response);
    assert!(in_response
        .battlefield_permanents_named(0, "Goblin Token")
        .is_empty());
    assert_eq!(in_response.game().characteristics(master).power, 2);

    settle(&mut s);
    assert_eq!(s.game().characteristics(master).power, 3);
    bolt(&mut s, token);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Goblin Token").is_empty());
    assert_eq!(s.game().characteristics(master).power, 3);
}

/// Two Goblin Rabblemasters are Goblins, so each forces the other to attack
/// while neither is forced by itself.
#[test]
fn two_goblin_rabblemasters_force_each_other_to_attack() {
    use crate::support::game::clear_summoning_sickness;
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Goblin Rabblemaster"]);
    let first = s.force_permanent_on_battlefield(0, "Goblin Rabblemaster");
    let second = s.force_permanent_on_battlefield(0, "Goblin Rabblemaster");
    assert_ne!(first, second);
    clear_summoning_sickness(&mut s, first);
    clear_summoning_sickness(&mut s, second);
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    let (forced, optional) = crate::support::play::attack_requirements(&mut s);
    assert!(forced.contains(&first) && forced.contains(&second));
    assert!(!optional.contains(&first) && !optional.contains(&second));
}

/// A summoning-sick Goblin cannot attack, so Rabblemaster's requirement does
/// not apply to it and combat proceeds without it.
#[test]
fn goblin_rabblemaster_does_not_force_a_summoning_sick_goblin() {
    use crate::support::game::clear_summoning_sickness;
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&[
        "Goblin Rabblemaster",
        "Goblin Glasswright",
        "Ajani Resolute",
    ]);
    crate::support::game::put_onto_battlefield(&mut s, 1, "Ajani Resolute");
    let master = s.force_permanent_on_battlefield(0, "Goblin Rabblemaster");
    clear_summoning_sickness(&mut s, master);
    let sick = s.force_permanent_on_battlefield(0, "Goblin Glasswright");
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    let (forced, optional) = crate::support::play::attack_requirements(&mut s);
    assert!(!forced.contains(&sick) && !optional.contains(&sick));
    assert_eq!(forced, s.battlefield_permanents_named(0, "Goblin Token"));
    assert_eq!(optional, [master]);
}
