//! Tests for cards filed in `data/leb.json`, in card order.

#[test]
fn volcanic_island_pays_blue_or_red() {
    crate::support::cards::untapped_dual_land_pays_either_color("Volcanic Island", "UR");
}
