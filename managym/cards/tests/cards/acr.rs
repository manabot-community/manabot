//! Tests for cards filed in `data/acr.json`, in card order.

use crate::support::game::five_color_setup;

/// Basim Ibn Ishaq draws a card when you cast a historic spell.
#[test]
fn basim_ibn_ishaq_draws_on_historic_cast() {
    use crate::support::play::{cast, settle};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Basim Ibn Ishaq", "Council of Reeds"]);
    s.force_permanent_on_battlefield(0, "Basim Ibn Ishaq");
    let hand = s.zone_size(0, ZoneType::Hand);
    cast(&mut s, "Council of Reeds");
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}
