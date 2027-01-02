//! Tests for cards filed in `src/frf.rs`, in card order.

use crate::support::{
    game::{clear_summoning_sickness, five_color_setup},
    inspect::{can_activate, permanent},
    play::{activate, settle},
};
use managym::{
    flow::turn::StepKind,
    state::{game_object::PlayerId, zone::ZoneType},
};

#[test]
fn humble_defector_draws_two_then_its_target_opponent_gains_control_only_on_your_turn() {
    let mut s = five_color_setup(&["Humble Defector"]);
    let defector = s.force_permanent_on_battlefield(0, "Humble Defector");
    clear_summoning_sickness(&mut s, defector);
    s.game_mut().scenario_refresh_priority().unwrap();
    let hand = s.zone_size(0, ZoneType::Hand);
    activate(&mut s, defector, 0);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, hand + 2);
    assert_eq!(permanent(&s, defector).controller, PlayerId(1));
    s.advance_to_active_step(0, StepKind::Upkeep);
    while s.action_space().player != Some(PlayerId(1)) {
        s.advance_default_action();
    }
    assert!(
        !can_activate(&s, defector),
        "only during its controller's turn"
    );
}

#[test]
fn humble_defector_can_respond_and_draws_even_if_removed_before_resolution() {
    use crate::support::{
        game::move_card,
        inspect::{card_of, zone_of},
        play::{cast, resolve_top, target_opponent},
    };

    let mut s = five_color_setup(&["Humble Defector", "Lightning Bolt"]);
    let defector = s.force_permanent_on_battlefield(0, "Humble Defector");
    let card = card_of(&s, defector);
    clear_summoning_sickness(&mut s, defector);
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    let hand = s.zone_size(0, ZoneType::Hand);
    activate(&mut s, defector, 0);
    target_opponent(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    move_card(&mut s, card, ZoneType::Graveyard);
    resolve_top(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, hand + 2);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    s.assert_life(1, 20);
    settle(&mut s);
    s.assert_life(1, 17);
}

#[test]
fn foundations_5e_valorous_stance() {
    use crate::support::game::{five_color_setup, until_end_of_turn};
    use crate::support::inspect::{card_of, keywords, mode_labels, offered_targets, zone_of};
    use crate::support::play::{cast, choose_mode, settle};
    use managym::state::card::Keyword;
    use managym::state::effect::Modification;
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Valorous Stance", "Craw Wurm", "Hill Giant"]);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let grown = s.force_permanent_on_battlefield(1, "Hill Giant");
    until_end_of_turn(&mut s, grown, Modification::pump(0, 1));
    cast(&mut s, "Valorous Stance");
    assert_eq!(mode_labels(&s).len(), 2);
    let mut shield = s.clone();
    choose_mode(&mut shield, 0);
    assert!(shield.choose_target(Target::Permanent(giant)));
    settle(&mut shield);
    assert!(keywords(&shield, giant).has(Keyword::Indestructible));
    choose_mode(&mut s, 1);
    let offers = offered_targets(&s);
    assert!(offers.contains(&Target::Permanent(wurm)));
    assert!(
        offers.contains(&Target::Permanent(grown)),
        "effective toughness 4"
    );
    assert!(!offers.contains(&Target::Permanent(giant)));
    let card = card_of(&s, wurm);
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

#[test]
fn flamewake_phoenix_must_attack_and_returns_from_graveyard_on_ferocious() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::zone_of,
        play::{choose, pass_until},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::player::ManaPayment,
    };

    // Without a 4+ power creature: graveyard trigger does not fire.
    let mut s = five_color_setup(&["Flamewake Phoenix", "Gray Ogre", "Craw Wurm"]);
    let phoenix = plant_in_graveyard(&mut s, 0, "Flamewake Phoenix");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    assert_eq!(zone_of(&s, phoenix), Some(ZoneType::Graveyard));

    // With a 4+ power creature: triggers at beginning of combat, pays {R}, returns with haste and must attack.
    let mut s = five_color_setup(&["Flamewake Phoenix", "Craw Wurm"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let phoenix = plant_in_graveyard(&mut s, 0, "Flamewake Phoenix");
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    s.force_permanent_on_battlefield(0, "Mountain");
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    let mut lost_power = s.clone();
    let object = crate::support::inspect::card_of(&lost_power, wurm);
    crate::support::game::move_card(&mut lost_power, object, ZoneType::Hand);
    crate::support::play::resolve_top(&mut lost_power);
    assert_ne!(lost_power.action_space().kind, ActionSpaceKind::PayOrNot);
    assert!(lost_power.game().state.stack_objects.is_empty());
    assert_eq!(zone_of(&lost_power, phoenix), Some(ZoneType::Graveyard));
    pass_until(&mut s, ActionSpaceKind::PayOrNot);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, phoenix), Some(ZoneType::Battlefield));
    let phoenix_perm = s.battlefield_permanents_named(0, "Flamewake Phoenix")[0];
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    assert!(
        !s.action_space().actions.iter().any(|a| matches!(
            a,
            Action::DeclareAttacker {
                permanent,
                attack: None,
                ..
            } if *permanent == phoenix_perm
        )),
        "Flamewake Phoenix must attack if able"
    );
}

#[test]
fn flamewake_phoenix_is_not_forced_to_attack_when_tapped_or_taxed() {
    use crate::support::{
        game::until_end_of_turn,
        play::{attack_with, pass_until},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{card::StaticAbility, effect::Modification, mana::ManaCost},
    };
    for taxed in [false, true] {
        let mut s = five_color_setup(&["Flamewake Phoenix", "Gray Ogre"]);
        let phoenix = s.force_permanent_on_battlefield(0, "Flamewake Phoenix");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        if taxed {
            let defender = s.force_permanent_on_battlefield(1, "Gray Ogre");
            until_end_of_turn(
                &mut s,
                defender,
                Modification::GrantStatic(Box::new(StaticAbility::AttackTax {
                    cost: ManaCost::parse("{1}"),
                    condition: None,
                    include_planeswalkers: false,
                })),
            );
            // The alternative attacker has enough mana for us to decline paying for Phoenix.
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            s.set_player_mana_pool(0, "2");
        } else {
            s.game_mut().state.permanents[phoenix]
                .as_mut()
                .unwrap()
                .tapped = true;
        }
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        if taxed {
            while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
                s.decline_attack();
            }
        } else {
            attack_with(&mut s, ogre);
        }
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        s.assert_life(1, if taxed { 20 } else { 18 });
    }
}

#[test]
fn shamanic_revelation_draws_per_creature_and_gains_four_per_ferocious_creature() {
    use crate::support::play::{cast_owned, settle, spend_colorless};
    let mut s = five_color_setup(&["Shamanic Revelation", "Gray Ogre", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Craw Wurm");
    cast_owned(&mut s, "Shamanic Revelation");
    let hand = s.zone_size(0, managym::state::zone::ZoneType::Hand);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        s.zone_size(0, managym::state::zone::ZoneType::Hand),
        hand + 2
    );
    assert_eq!(s.life(0), 24);
}

#[test]
fn shamanic_revelation_draw_triggers_wait_until_the_life_is_gained() {
    use crate::support::play::{cast_owned, settle, spend_colorless};
    let mut s = five_color_setup(&["Shamanic Revelation", "Clinquant Skymage", "Craw Wurm"]);
    let skymage = s.force_permanent_on_battlefield(0, "Clinquant Skymage");
    s.force_permanent_on_battlefield(0, "Craw Wurm");
    cast_owned(&mut s, "Shamanic Revelation");
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    // The spell is done and its life is gained; each draw's trigger is only now on the stack.
    assert_eq!(s.life(0), 24);
    assert_eq!(s.game().characteristics(skymage).pt(), (1, 1));
    settle(&mut s);
    assert_eq!(s.game().characteristics(skymage).pt(), (3, 3));
}

/// Crux of Fate's two modes split creatures by the Dragon subtype.
#[test]
fn crux_of_fate_destroys_dragons_or_non_dragons() {
    for (mode, dragon_survives) in [(0usize, false), (1, true)] {
        let mut s = five_color_setup(&["Crux of Fate", "Shivan Dragon", "Craw Wurm"]);
        let dragon = s.force_permanent_on_battlefield(1, "Shivan Dragon");
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        crate::support::play::cast_owned(&mut s, "Crux of Fate");
        crate::support::play::choose_mode(&mut s, mode);
        crate::support::play::settle(&mut s);
        assert_eq!(
            s.game().state.permanents[dragon].is_some(),
            dragon_survives,
            "{mode}"
        );
        assert_eq!(
            s.game().state.permanents[wurm].is_some(),
            !dragon_survives,
            "{mode}"
        );
    }
}

/// Monastery Mentor's Monk is created before the spell resolves, and the
/// Mentor itself prowesses; creature spells do neither.
#[test]
fn monastery_mentor_makes_a_monk_and_prowesses_on_noncreature_spells() {
    use crate::support::game::five_color_setup;
    use crate::support::{
        inspect::observed,
        play::{cast, enter_and_settle, settle_targeting_opponent, spend_colorless},
    };
    let mut s = five_color_setup(&["Monastery Mentor", "Lightning Bolt", "Gray Ogre"]);
    let mentor = enter_and_settle(&mut s, "Monastery Mentor");
    let mentor = crate::support::inspect::permanent_of(&s, mentor).expect("mentor");
    cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    settle_targeting_opponent(&mut s);
    assert!(s.battlefield_permanents_named(0, "Monk Token").is_empty());
    cast(&mut s, "Lightning Bolt");
    spend_colorless(&mut s);
    settle_targeting_opponent(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Monk Token").len(), 1);
    assert_eq!(observed(&s, mentor).power, 3);
}

fn monastery_mentor_cast_with_target(
    spell: &str,
    target_name: &str,
) -> (
    crate::support::game::Scenario,
    managym::state::game_object::PermanentId,
) {
    use crate::support::{
        inspect::permanent_of,
        play::{cast, enter_and_settle, spend_colorless},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Monastery Mentor", spell, target_name]);
    let mentor = enter_and_settle(&mut s, "Monastery Mentor");
    let mentor = permanent_of(&s, mentor).expect("mentor");
    let target = s.force_permanent_on_battlefield(1, target_name);
    cast(&mut s, spell);
    spend_colorless(&mut s);
    assert!(s.choose_target(Target::Permanent(target)));
    (s, mentor)
}

/// Oracle ruling: prowess triggers once for a spell with several card types.
#[test]
fn monastery_mentor_prowess_triggers_once_for_a_multi_type_spell() {
    use crate::support::{inspect::observed, play::settle};
    let (mut s, mentor) = monastery_mentor_cast_with_target("Nameless Inversion", "Gray Ogre");
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Monk Token").len(), 1);
    assert_eq!(observed(&s, mentor).power, 3);
}

/// Oracle rulings: both triggers can be ordered, and the Monk created by the
/// spell's trigger does not itself prowess for that spell.
#[test]
fn monastery_mentor_orders_both_triggers_and_the_new_monk_misses_the_spell() {
    use crate::support::{inspect::observed, play::settle};
    use managym::agent::action::ActionSpaceKind;
    let (mut s, mentor) = monastery_mentor_cast_with_target("Lightning Bolt", "Gray Ogre");
    assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
    settle(&mut s);
    let monk = s.battlefield_permanents_named(0, "Monk Token");
    assert_eq!(monk.len(), 1);
    assert_eq!(observed(&s, monk[0]).power, 1);
    assert_eq!(observed(&s, mentor).power, 3);
}

/// Temur Battle Rage grants double strike, and trample only if a creature with
/// power 4 or greater is controlled on resolution.
#[test]
fn temur_battle_rage_grants_trample_only_with_ferocious() {
    use crate::support::{
        game::five_color_setup,
        inspect::keywords,
        play::{cast, settle},
    };
    use managym::state::{card::Keyword, game_object::Target};
    for (big, trample) in [(false, false), (true, true)] {
        let mut s = five_color_setup(&["Temur Battle Rage", "Gray Ogre", "Craw Wurm"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        if big {
            s.force_permanent_on_battlefield(0, "Craw Wurm");
        }
        cast(&mut s, "Temur Battle Rage");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(keywords(&s, ogre).has(Keyword::DoubleStrike));
        assert_eq!(keywords(&s, ogre).has(Keyword::Trample), trample);
    }
}

/// Ferocious is checked as Temur Battle Rage resolves, not when it is cast.
#[test]
fn temur_battle_rage_checks_ferocious_on_resolution() {
    use crate::support::{
        game::five_color_setup,
        inspect::keywords,
        play::{cast, settle},
    };
    use managym::state::{card::Keyword, game_object::Target};
    let mut s = five_color_setup(&["Temur Battle Rage", "Gray Ogre", "Craw Wurm"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Temur Battle Rage");
    assert!(s.choose_target(Target::Permanent(ogre)));
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    settle(&mut s);
    assert!(keywords(&s, ogre).has(Keyword::Trample));
    // Ruling 93da9612a286: losing the power-4 creature later keeps the trample.
    let wurm_object = s.game().state.permanents[wurm].as_ref().unwrap().object;
    s.game_mut()
        .move_object(wurm_object, managym::state::zone::ZoneType::Hand);
    settle(&mut s);
    assert!(keywords(&s, ogre).has(Keyword::Trample));
    assert!(keywords(&s, ogre).has(Keyword::DoubleStrike));
}

mod mtgo_pioneer_3 {
    #[allow(unused_imports)]
    use crate::support::{game::*, inspect::*, play::*};
    #[allow(unused_imports)]
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    #[test]
    fn temporal_trespass_delves_generic_only_takes_a_turn_and_exiles_itself() {
        let mut s = five_color_setup(&["Temporal Trespass"]);
        for _ in 0..9 {
            plant_in_graveyard(&mut s, 0, "Forest");
        }
        let spell = move_to_hand(&mut s, "Temporal Trespass");
        assert!(!castable_with_pool(&mut s, "UU", spell), "delve never pays {{U}}");
        assert!(castable_with_pool(&mut s, "UUU", spell));
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
        settle(&mut s);
        assert_eq!(zone_of(&s, spell), Some(ZoneType::Exile));
        s.advance_to_step(StepKind::Cleanup);
        s.advance_to_step(StepKind::Upkeep);
        assert_eq!(s.active_player(), 0);
    }
}
