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

/// Lands are never cast: playing a legendary land does not trigger Basim's historic-cast draw.
#[test]
fn basim_ibn_ishaq_does_not_draw_when_a_legendary_land_is_played() {
    use crate::support::play::{play_land, settle};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Basim Ibn Ishaq", "Karakas"]);
    s.force_permanent_on_battlefield(0, "Basim Ibn Ishaq");
    let library = s.zone_size(0, ZoneType::Library);
    play_land(&mut s, "Karakas");
    settle(&mut s);
    assert_eq!(
        s.zone_size(0, ZoneType::Library),
        library - 1,
        "only the land left the library; nothing was drawn"
    );
}

/// Basim's draw triggers once each turn, makes it unblockable, and combat damage grows it.
#[test]
fn basim_ibn_ishaq_draws_once_per_turn_and_grows_on_combat_damage() {
    use crate::support::game::clear_summoning_sickness;
    use crate::support::inspect::counters_of;
    use crate::support::play::{attack_with, cast, settle};
    use managym::flow::turn::StepKind;
    use managym::state::{permanent::CounterKind, zone::ZoneType};
    let mut s = five_color_setup(&["Basim Ibn Ishaq", "Council of Reeds", "Karn, Scion of Urza"]);
    let basim = s.force_permanent_on_battlefield(0, "Basim Ibn Ishaq");
    clear_summoning_sickness(&mut s, basim);
    let hand = s.zone_size(0, ZoneType::Hand);
    cast(&mut s, "Council of Reeds");
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    let hand = s.zone_size(0, ZoneType::Hand);
    cast(&mut s, "Karn, Scion of Urza");
    settle(&mut s);
    assert_eq!(
        s.zone_size(0, ZoneType::Hand),
        hand,
        "second historic cast: no draw"
    );
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, basim);
    s.advance_to_step(StepKind::CombatDamage);
    settle(&mut s);
    assert_eq!(counters_of(&s, basim, CounterKind::PlusOnePlusOne), 1);
}
