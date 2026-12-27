//! Tests for cards filed in `src/drk.rs`, in card order.

/// "At the beginning of the end step, sacrifice this creature": any
/// player's end step, so it leaves on the turn it arrives either way.
#[test]
fn foundations_5f_ball_lightning() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{card_of, zone_of};
    use crate::support::play::attack_with;
    use managym::flow::turn::StepKind;
    use managym::state::card::Keyword;
    use managym::state::zone::ZoneType;
    for active in [0, 1] {
        let mut s = five_color_setup(&["Ball Lightning"]);
        s.advance_to_active_step(active, StepKind::Main);
        let ball = s.force_permanent_on_battlefield(0, "Ball Lightning");
        let card = card_of(&s, ball);
        let face = s.game().characteristics(ball);
        assert_eq!(face.pt(), (6, 1));
        assert!(face.keywords.has(Keyword::Haste) && face.keywords.has(Keyword::Trample));
        if active == 0 {
            // Haste: it attacks the turn it arrives.
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, ball);
            s.advance_to_active_step(0, StepKind::PostcombatMain);
            s.assert_life(1, 14);
        }
        s.advance_to_active_step(1 - active, StepKind::Upkeep);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }
}

/// Tormod's Crypt exiles the targeted player's whole graveyard and only theirs.
#[test]
fn tormods_crypt_exiles_the_targeted_graveyard() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::zone_of,
        play::{activate, resolve_top, settle},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };
    let mut s = five_color_setup(&["Tormod's Crypt", "Gray Ogre"]);
    let crypt = s.force_permanent_on_battlefield(0, "Tormod's Crypt");
    let theirs = [
        plant_in_graveyard(&mut s, 1, "Gray Ogre"),
        plant_in_graveyard(&mut s, 1, "Gray Ogre"),
    ];
    let mine = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    activate(&mut s, crypt, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    resolve_top(&mut s);
    settle(&mut s);
    for card in theirs {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }
    assert_eq!(zone_of(&s, mine), Some(ZoneType::Graveyard));
    assert!(s
        .battlefield_permanents_named(0, "Tormod's Crypt")
        .is_empty());
}

/// Blood Moon makes nonbasic lands Mountains that lose their abilities and
/// keeps basics and names (CR 305.7, 613.1d).
#[test]
fn blood_moon_makes_nonbasic_lands_mountains() {
    use crate::support::{game::five_color_setup, play::tap_for_mana};
    use managym::state::mana::Mana;

    let mut s = five_color_setup(&["Blood Moon", "Dark Depths", "Echoing Deeps", "Forest"]);
    let depths = s.force_permanent_on_battlefield(1, "Dark Depths");
    let deeps = s.force_permanent_on_battlefield(0, "Echoing Deeps");
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    s.force_permanent_on_battlefield(0, "Blood Moon");
    let types = |s: &crate::support::game::Scenario, id| {
        s.game()
            .characteristics(id)
            .subtypes
            .iter()
            .map(|subtype| subtype.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(types(&s, depths), ["Mountain"]);
    assert_eq!(types(&s, deeps), ["Mountain"]);
    assert_eq!(types(&s, forest), ["Forest"]);
    let view = s.game().characteristics(depths);
    assert_eq!(view.name, "Dark Depths");
    assert!(view.abilities_lost);
    s.set_player_mana_pool(0, "0");
    s.allow_priority_floats();
    s.game_mut().scenario_refresh_priority().unwrap();
    tap_for_mana(&mut s, deeps);
    assert_eq!(
        s.game().state.players[0].mana_pool.mana(),
        &Mana::parse("R")
    );
}

/// Elves of Deep Shadow's mana ability pings its controller (CR 605.1a).
mod elves_of_deep_shadow {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, settle, tap_for_mana},
    };

    #[test]
    fn tapping_for_black_deals_one_damage_to_you() {
        let mut s = five_color_unfunded_setup(&["Elves of Deep Shadow", "Dark Ritual"]);
        let elves = s.force_permanent_on_battlefield(0, "Elves of Deep Shadow");
        clear_summoning_sickness(&mut s, elves);
        let ritual = force_new_card_in_hand(&mut s, 0, "Dark Ritual");
        cast_card(&mut s, ritual);
        tap_for_mana(&mut s, elves);
        settle(&mut s);
        assert_eq!(s.life(0), 19);
        assert!(crate::support::inspect::tapped(&s, elves));
    }
}
