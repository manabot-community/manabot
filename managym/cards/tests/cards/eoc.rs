//! Tests for cards filed in `data/eoc.json`, in card order.

/// Chrome Host Seedshark: casting a noncreature spell incubates for that
/// spell's mana value.
#[test]
fn chrome_host_seedshark_incubates_for_a_noncreature_spell() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle, spend_colorless},
    };

    let mut s = five_color_setup(&["Chrome Host Seedshark", "Skullclamp"]);
    s.force_permanent_on_battlefield(0, "Chrome Host Seedshark");
    s.set_player_mana_pool(0, "1");
    cast(&mut s, "Skullclamp");
    spend_colorless(&mut s);
    settle(&mut s);
    let tokens = s.battlefield_permanents_named(0, "Incubator Token");
    assert_eq!(tokens.len(), 1);
}
