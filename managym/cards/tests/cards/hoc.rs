//! Tests for cards filed in `data/hoc.json`, in card order.

mod bard {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::hand,
        play::{attack_with_group, settle},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};

    const BARD: &str = "Bard, Heir of Girion";

    #[test]
    fn other_creatures_get_plus_one_plus_one_but_bard_does_not() {
        let mut s = five_color_setup(&[BARD, "Gray Ogre"]);
        let bard = s.force_permanent_on_battlefield(0, BARD);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let rival = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let pt = |s: &crate::support::game::Scenario, id| {
            let view = s.game().characteristics(id);
            (view.power, view.toughness)
        };
        assert_eq!(pt(&s, bard), (4, 4));
        assert_eq!(pt(&s, ogre), (3, 3));
        assert_eq!(pt(&s, rival), (2, 2));
    }

    #[test]
    fn attacking_with_several_creatures_draws_exactly_one_card() {
        let mut s = five_color_setup(&[BARD, "Gray Ogre"]);
        let bard = s.force_permanent_on_battlefield(0, BARD);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, bard);
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        let before = hand(&s, 0).len();
        assert_eq!(s.action_space().kind, ActionSpaceKind::DeclareAttacker);
        attack_with_group(&mut s, &[bard, ogre]);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 1);
    }
}
