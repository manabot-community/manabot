//! Tests for cards filed in `data/tmc.json`, in card order.

mod michelangelo {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::counters,
        play::{attack_with, settle},
    };
    use managym::flow::turn::StepKind;

    const MICHELANGELO: &str = "Michelangelo, the Heart";

    #[test]
    fn raid_in_the_second_main_phase_needs_an_attack_this_turn() {
        for (attacks, counters_expected, foods) in [(true, 1, 1), (false, 0, 0)] {
            let mut s = five_color_setup(&[MICHELANGELO]);
            let turtle = s.force_permanent_on_battlefield(0, MICHELANGELO);
            clear_summoning_sickness(&mut s, turtle);
            if attacks {
                s.advance_to_active_step(0, StepKind::DeclareAttackers);
                attack_with(&mut s, turtle);
                settle(&mut s);
            }
            s.advance_to_active_step(0, StepKind::PostcombatMain);
            settle(&mut s);
            assert_eq!(counters(&s, turtle), counters_expected, "attacks={attacks}");
            assert_eq!(
                s.battlefield_permanents_named(0, "Food Token").len(),
                foods,
                "attacks={attacks}"
            );
        }
    }
}
