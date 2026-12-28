//! Planechase 2012 card behavior.

use crate::support::{
    game::five_color_setup,
    inspect::hand,
    play::{play_and_settle, settle},
};

/// Baleful Strix: its enters trigger draws a card (CR 121.1).
#[test]
fn baleful_strix_draws_a_card_when_it_enters() {
    let mut s = five_color_setup(&["Baleful Strix"]);
    let before = hand(&s, 0).len();
    play_and_settle(&mut s, "Baleful Strix");
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Baleful Strix").len(), 1);
    // The Strix left the library for the stack and battlefield; one card was drawn.
    assert_eq!(hand(&s, 0).len(), before + 1);
}

/// Baleful Strix is an artifact creature with flying and deathtouch: it kills
/// a bigger creature it blocks (CR 702.2b) and survives nothing larger.
#[test]
fn baleful_strix_is_a_flying_deathtouch_artifact_creature() {
    use crate::support::inspect::{keywords, permanent_named};
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Baleful Strix"]);
    play_and_settle(&mut s, "Baleful Strix");
    let strix = permanent_named(&s, "Baleful Strix");
    let k = keywords(&s, strix);
    assert!(k.has(Keyword::Flying));
    assert!(k.has(Keyword::Deathtouch));
    let types = s.game().characteristics(strix).types;
    assert!(types.is_artifact() && types.is_creature());
}
