//! Tests for cards filed in `data/frc.json`, in card order.

use crate::support::{
    game::{enters_battlefield_with_triggers, five_color_setup},
    inspect::keywords,
    play::{settle, stack_departures},
};
use managym::{
    flow::turn::StepKind,
    state::{card::Keyword, game_object::PlayerId},
};

const GINGER: &str = "Ginger, Queen of Sweets";
const TOKEN: &str = "Gingerbrute";

/// CR 726.2: entering makes the controller the monarch; the game started
/// with none.
#[test]
fn ginger_crowns_her_controller_on_entry() {
    let mut s = five_color_setup(&[GINGER]);
    assert_eq!(s.game().state.monarch, None);
    enters_battlefield_with_triggers(&mut s, 0, GINGER);
    stack_departures(&mut s);
    settle(&mut s);
    assert_eq!(s.game().state.monarch, Some(PlayerId(0)));
}

/// "Each upkeep" is both players' upkeeps, and only while Ginger's
/// controller holds the crown at trigger time (CR 603.4).
#[test]
fn ginger_makes_a_gingerbrute_each_upkeep_only_while_her_controller_is_monarch() {
    let mut s = five_color_setup(&[GINGER]);
    s.force_permanent_on_battlefield(0, GINGER);
    s.game_mut().state.monarch = Some(PlayerId(0));
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, TOKEN).len(), 1);
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, TOKEN).len(), 2);

    s.game_mut().state.monarch = Some(PlayerId(1));
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, TOKEN).len(), 2);
    s.game_mut().state.monarch = None;
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, TOKEN).len(), 2);
}

/// CR 603.4: the intervening "if" is checked again on resolution.
#[test]
fn ginger_makes_no_token_when_the_crown_moves_while_the_trigger_waits() {
    let mut s = five_color_setup(&[GINGER]);
    s.force_permanent_on_battlefield(0, GINGER);
    s.game_mut().state.monarch = Some(PlayerId(0));
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(s.game().state.stack_objects.len(), 1);
    let tokens = s.battlefield_permanents_named(0, TOKEN).len();
    s.game_mut().state.monarch = Some(PlayerId(1));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, TOKEN).len(), tokens);
    assert!(s.game().state.stack_objects.is_empty());
}

/// CR 111.11: the token is a copy of the card Gingerbrute (named
/// "Gingerbrute"): a {1} 1/1 Food Golem artifact creature with haste, and
/// both of its abilities work.
#[test]
fn ginger_gingerbrute_token_copies_the_printed_creature() {
    use crate::support::play::{activate, spend_colorless};
    let mut s = five_color_setup(&[GINGER]);
    s.force_permanent_on_battlefield(0, GINGER);
    s.game_mut().state.monarch = Some(PlayerId(0));
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle(&mut s);
    let token = s.battlefield_permanents_named(0, TOKEN)[0];
    let characteristics = s.game().characteristics(token);
    assert_eq!(characteristics.name, "Gingerbrute");
    assert!(characteristics.is_creature());
    assert_eq!(characteristics.pt(), (1, 1));
    assert_eq!(
        s.game().state[crate::support::inspect::permanent(&s, token).object].mana_value_with_x(0),
        1
    );
    assert!(characteristics.subtypes.iter().any(|t| t == "Food"));
    assert!(characteristics.subtypes.iter().any(|t| t == "Golem"));
    assert!(keywords(&s, token).has(Keyword::Haste));

    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    // {1}: can't be blocked except by haste creatures (ability 0).
    activate(&mut s, token, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, TOKEN).contains(&token));

    // {2}, {T}, Sacrifice: gain 3 life (ability 1).
    let life = s.game().state.players[0].life;
    activate(&mut s, token, 1);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].life, life + 3);
    assert!(!s.battlefield_permanents_named(0, TOKEN).contains(&token));
}

/// Memnarch makes two Myr on entry and draws a card per artifact (itself and
/// the Myr) when it attacks.
#[test]
fn memnarch_makes_myr_and_draws_per_artifact_on_attack() {
    use crate::support::{game::clear_summoning_sickness, inspect::hand, play::attack_with};
    let mut s = five_color_setup(&["Memnarch, the Warden"]);
    let memnarch = enters_battlefield_with_triggers(&mut s, 0, "Memnarch, the Warden");
    stack_departures(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Myr Token").len(), 2);
    clear_summoning_sickness(&mut s, memnarch);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    let before = hand(&s, 0).len();
    attack_with(&mut s, memnarch);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len() - before, 3);
}

mod avacyn {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle},
    };
    use managym::{flow::turn::StepKind, state::game_object::Target};

    const AVACYN: &str = "Avacyn, Angel of Horror";

    #[test]
    fn a_dying_nontoken_creature_returns_at_the_next_end_step() {
        let mut s = five_color_setup(&[AVACYN, "Gray Ogre", "Explosive Shot"]);
        s.force_permanent_on_battlefield(0, AVACYN);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Explosive Shot");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    #[test]
    fn creatures_dying_together_with_avacyn_all_return() {
        let mut s = five_color_setup(&[AVACYN, "Gray Ogre", "Wrath of God"]);
        let avacyn = s.force_permanent_on_battlefield(0, AVACYN);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Wrath of God");
        crate::support::play::spend_colorless(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert!(s.game().state.permanents[avacyn].is_none());
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, AVACYN).len(), 1);
    }
}
