//! Phyrexia: All Will Be One Commander card behavior.

use crate::support::{
    game::five_color_setup,
    inspect::{counters_of, permanent_named},
    play::{activate, enter_and_settle, settle},
};
use managym::state::permanent::CounterKind;

/// Staff of the Storyteller: its own Spirit token counts, and the counter pays
/// for one draw.
#[test]
fn staff_of_the_storyteller_counts_its_own_token_and_draws() {
    let mut s = five_color_setup(&["Staff of the Storyteller"]);
    enter_and_settle(&mut s, "Staff of the Storyteller");
    let staff = permanent_named(&s, "Staff of the Storyteller");
    assert_eq!(s.battlefield_permanents_named(0, "Spirit Token").len(), 1);
    assert_eq!(counters_of(&s, staff, CounterKind::Story), 1);
    let hand_before = s.zone_size(0, managym::state::zone::ZoneType::Hand);
    activate(&mut s, staff, 0);
    settle(&mut s);
    assert_eq!(counters_of(&s, staff, CounterKind::Story), 0);
    assert_eq!(
        s.zone_size(0, managym::state::zone::ZoneType::Hand),
        hand_before + 1
    );
}
