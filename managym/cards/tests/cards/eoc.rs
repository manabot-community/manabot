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
    let life = s.life(0);
    for sacrifices in 1..=2 {
        activate(&mut s, prime, 0);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(count(&s), lands - sacrifices);
        assert_eq!(s.life(0), life + 2 * sacrifices as i32);
        let beasts = s.battlefield_permanents_named(0, "Beast Token");
        assert_eq!(beasts.len(), sacrifices);
        assert!(beasts.iter().all(|&beast| tapped(&s, beast)));
        assert_eq!(
            counters_of(&s, prime, CounterKind::Stun),
            6 - sacrifices as i32
        );
        assert!(tapped(&s, prime));
    }
}

/// Baloth Prime sees lands sacrificed in the same event that sacrifices it
/// (CR 603.10a): an opponent's Liliana -9 leaves one permanent of each type,
/// and the Prime still rewards its controller for the lands lost with it.
#[test]
fn baloth_prime_triggers_for_lands_sacrificed_alongside_itself() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::{card_of, offered_cards_with_aliases, tapped},
        play::{activate, choose, select_card, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::permanent::CounterKind,
    };

    let mut s = five_color_setup(&["Liliana, Dreadhorde General", "Baloth Prime", "Gray Ogre"]);
    let liliana = s.force_permanent_on_battlefield(0, "Liliana, Dreadhorde General");
    set_counters(&mut s, liliana, CounterKind::Loyalty, 10);
    let prime = s.force_permanent_on_battlefield(1, "Baloth Prime");
    let prime_card = card_of(&s, prime);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    for _ in 0..3 {
        s.force_permanent_on_battlefield(1, "Plains");
    }
    activate(&mut s, liliana, 2);
    while s.action_space().kind == ActionSpaceKind::Priority {
        choose(&mut s, |a| matches!(a, Action::PassPriority { .. }));
    }
    // Keep the Ogre (not the Prime) and one Plains.
    while s.action_space().kind == ActionSpaceKind::LookAndSelect {
        if offered_cards_with_aliases(&s).contains(&prime_card) {
            select_card(&mut s, ogre_card);
        } else {
            choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        }
    }
    settle(&mut s);
    assert!(
        s.game().state.permanents[prime].is_none(),
        "Prime was sacrificed"
    );
    assert!(s.game().state.permanents[ogre].is_some());
    assert_eq!(s.battlefield_permanents_named(1, "Plains").len(), 1);
    let beasts = s.battlefield_permanents_named(1, "Beast Token");
    assert_eq!(
        beasts.len(),
        2,
        "one Beast per land sacrificed with the Prime"
    );
    assert!(beasts.iter().all(|&b| tapped(&s, b)));
}
