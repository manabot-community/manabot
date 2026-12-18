//! Tests for cards filed in `src/eoc.rs`, in card order.

/// Baloth Prime: it enters tapped under six stun counters, and sacrificing a
/// land makes a tapped Beast while the untap only removes a stun counter
/// (CR 122.1d).
#[test]
fn baloth_prime_enters_stunned_and_rewards_land_sacrifice() {
    use crate::support::{
        game::{five_color_setup, force_lands},
        inspect::{counters_of, tapped},
        play::{activate, cast, resolve_top, settle, spend_colorless},
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Baloth Prime"]);
    cast(&mut s, "Baloth Prime");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    for land in ["Plains", "Island", "Swamp"] {
        force_lands(&mut s, 0, land, 2);
    }
    let prime = s.battlefield_permanents_named(0, "Baloth Prime")[0];
    assert!(tapped(&s, prime));
    assert_eq!(counters_of(&s, prime, CounterKind::Stun), 6);
    let count = |s: &crate::support::game::Scenario| {
        ["Plains", "Island", "Swamp", "Mountain", "Forest"]
            .iter()
            .map(|land| s.battlefield_permanents_named(0, land).len())
            .sum::<usize>()
    };
    let lands = count(&s);
    activate(&mut s, prime, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(count(&s), lands - 1);
    assert_eq!(s.battlefield_permanents_named(0, "Beast Token").len(), 1);
    assert_eq!(counters_of(&s, prime, CounterKind::Stun), 5);
    assert!(tapped(&s, prime));
}
