//! Tests for cards filed in `data/mbc.json`.

use crate::support::{
    game::{five_color_setup, move_card, Scenario},
    inspect::{hand, library_card, observed},
    play::settle,
};
use managym::{flow::turn::StepKind, state::zone::ZoneType};

mod jet_collector {
    use super::*;

    fn fill_graveyard(s: &mut Scenario, count: usize) {
        for _ in 0..count {
            let card = library_card(s, 0, "Forest");
            move_card(s, card, ZoneType::Graveyard);
        }
    }

    fn mox_jets(s: &Scenario) -> usize {
        hand(s, 0)
            .iter()
            .filter(|&&o| s.game().state[o].name == "Mox Jet")
            .count()
    }

    fn to_second_main(s: &mut Scenario) {
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        settle(s);
    }

    /// The controller's next second main phase, after the opponent's turn.
    fn to_next_second_main(s: &mut Scenario) {
        s.advance_to_active_step(1, StepKind::Upkeep);
        to_second_main(s);
    }

    /// CR 603.4: the intervening "if" fails, so nothing triggers and the
    /// once-only limit is not spent (CR 603.2h).
    #[test]
    fn a_failed_condition_does_not_spend_the_only_trigger() {
        let mut s = five_color_setup(&["Jet Collector", "Forest"]);
        s.force_permanent_on_battlefield(0, "Jet Collector");
        fill_graveyard(&mut s, 3);
        to_second_main(&mut s);
        assert_eq!(mox_jets(&s), 0);
        fill_graveyard(&mut s, 1);
        to_next_second_main(&mut s);
        assert_eq!(mox_jets(&s), 1, "four cards in graveyard conjures Mox Jet");
    }

    /// A conjured Mox Jet is public: the opponent knows it sits in the hand.
    #[test]
    fn the_conjured_card_stays_in_the_known_hand() {
        let mut s = five_color_setup(&["Jet Collector", "Forest"]);
        s.force_permanent_on_battlefield(0, "Jet Collector");
        fill_graveyard(&mut s, 4);
        to_second_main(&mut s);
        assert_eq!(mox_jets(&s), 1);
        let known: u32 = s
            .game()
            .state
            .fixture_hand(0)
            .values()
            .map(|&count| count as u32)
            .sum();
        assert_eq!(known, 1, "{:?}", s.game().state.fixture_hand(0));
    }

    #[test]
    fn it_triggers_only_once_for_the_incarnation() {
        let mut s = five_color_setup(&["Jet Collector", "Forest"]);
        let collector = s.force_permanent_on_battlefield(0, "Jet Collector");
        fill_graveyard(&mut s, 4);
        assert_eq!(observed(&s, collector).once_triggers_used, 0);
        to_second_main(&mut s);
        assert_eq!(mox_jets(&s), 1);
        assert_eq!(observed(&s, collector).once_triggers_used, 1);
        to_next_second_main(&mut s);
        assert_eq!(mox_jets(&s), 1, "never triggers a second time");
    }

    /// CR 400.7: a flickered Jet Collector is a new object with a fresh limit.
    #[test]
    fn a_new_incarnation_triggers_again() {
        let mut s = five_color_setup(&["Jet Collector", "Forest"]);
        let collector = s.force_permanent_on_battlefield(0, "Jet Collector");
        fill_graveyard(&mut s, 4);
        to_second_main(&mut s);
        let object = s.game().permanent_object(collector).unwrap();
        let hand = s.game_mut().move_object(object, ZoneType::Hand);
        s.game_mut().move_object(hand, ZoneType::Battlefield);
        to_next_second_main(&mut s);
        assert_eq!(mox_jets(&s), 2);
    }

    /// `{X}{B}` returns a creature card with mana value exactly X, carrying a
    /// finality counter, and only at sorcery timing.
    #[test]
    fn reanimates_a_creature_with_mana_value_x_and_a_finality_counter() {
        use crate::support::{
            game::plant_in_graveyard,
            inspect::{counters_of, permanent_named},
            play::{activate, choose_mode},
        };
        use managym::state::{game_object::Target, permanent::CounterKind};
        let mut s = five_color_setup(&["Jet Collector", "Gray Ogre"]);
        let collector = s.force_permanent_on_battlefield(0, "Jet Collector");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        s.advance_to_step(StepKind::Main);
        activate(&mut s, collector, 0);
        choose_mode(&mut s, 3);
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        settle(&mut s);
        let returned = permanent_named(&s, "Gray Ogre");
        assert_eq!(counters_of(&s, returned, CounterKind::Finality), 1);
    }
}
