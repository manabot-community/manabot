//! Tests for cards filed in `src/mb2.rs`.

use crate::support::{
    game::{enter_battlefield, five_color_setup},
    inspect::{library, library_card, zone_of},
    play::{resolve_top, settle},
};
use managym::state::zone::ZoneType;

const POWER_NINE: [&str; 9] = [
    "Black Lotus",
    "Mox Pearl",
    "Mox Sapphire",
    "Mox Jet",
    "Mox Ruby",
    "Mox Emerald",
    "Ancestral Recall",
    "Time Walk",
    "Timetwister",
];

mod oracle_of_the_alpha {
    use super::*;
    use crate::support::game::Scenario;

    fn enter_oracle(s: &mut Scenario) {
        enter_battlefield(s, "Oracle of the Alpha");
        resolve_top(s);
        settle(s);
    }

    /// Ruling 2024-11-08: the Power Nine are real cards in the controller's library.
    #[test]
    fn conjures_the_power_nine_into_the_controllers_library() {
        let mut s = five_color_setup(&["Oracle of the Alpha", "Gray Ogre"]);
        let before = library(&s, 0).len();
        enter_oracle(&mut s);
        assert_eq!(library(&s, 0).len(), before - 1 + 9);
        for name in POWER_NINE {
            let card = library_card(&s, 0, name);
            assert_eq!(zone_of(&s, card), Some(ZoneType::Library));
        }
    }

    /// A conjured card is an ordinary card for the rest of the game: it keeps
    /// existing through hand, battlefield and graveyard.
    #[test]
    fn conjured_cards_persist_across_zones() {
        let mut s = five_color_setup(&["Oracle of the Alpha"]);
        enter_oracle(&mut s);
        let lotus = library_card(&s, 0, "Black Lotus");
        let lotus = s.game_mut().move_object(lotus, ZoneType::Hand);
        assert_eq!(zone_of(&s, lotus), Some(ZoneType::Hand));
        let lotus = s.game_mut().move_object(lotus, ZoneType::Graveyard);
        assert_eq!(zone_of(&s, lotus), Some(ZoneType::Graveyard));
        let lotus = s.game_mut().move_object(lotus, ZoneType::Exile);
        let lotus = s.game_mut().move_object(lotus, ZoneType::Hand);
        assert_eq!(zone_of(&s, lotus), Some(ZoneType::Hand));
    }

    /// Whenever Oracle attacks, its controller scries 1.
    #[test]
    fn attacking_scries_one() {
        use crate::support::{
            game::clear_summoning_sickness,
            play::{attack_with, pass_until},
        };
        use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};
        let mut s = five_color_setup(&["Oracle of the Alpha"]);
        let oracle = s.force_permanent_on_battlefield(0, "Oracle of the Alpha");
        clear_summoning_sickness(&mut s, oracle);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, oracle);
        pass_until(&mut s, ActionSpaceKind::Scry);
    }

    /// Ruling 2024-11-08: a conjured card needs no copy in the deck. The opponent's
    /// hypothesis admits the conjured cards on top of the starting deck, and a
    /// deck without them is rejected.
    #[test]
    fn hypotheses_admit_conjured_cards_beyond_the_starting_deck() {
        use managym::state::{deck::Deck, game_object::PlayerId};
        let mut s = five_color_setup(&["Oracle of the Alpha"]);
        enter_oracle(&mut s);
        let known = s.game().known_decklist(PlayerId(1)).unwrap();
        for name in POWER_NINE {
            assert_eq!(known.known_main.get(name), Some(&1), "{name}");
        }
        let mut main: std::collections::BTreeMap<String, usize> =
            ["Plains", "Island", "Swamp", "Mountain", "Forest"]
                .map(|basic| (basic.to_string(), 16))
                .into();
        main.insert("Oracle of the Alpha".into(), 4);
        let without = Deck::new(main.clone(), Default::default());
        assert!(s.game().hypothesize_decklist(&known, &without, 3).is_err());
        for name in POWER_NINE {
            *main.entry(name.to_string()).or_default() += 1;
        }
        let with = Deck::new(main, Default::default());
        s.game().hypothesize_decklist(&known, &with, 3).unwrap();
    }

    /// Each entry conjures another set, so duplicates beyond four copies exist.
    #[test]
    fn entering_again_conjures_another_set() {
        let mut s = five_color_setup(&["Oracle of the Alpha", "Oracle of the Alpha"]);
        let before = library(&s, 0).len();
        enter_oracle(&mut s);
        enter_oracle(&mut s);
        assert_eq!(library(&s, 0).len(), before - 2 + 18);
    }
}
