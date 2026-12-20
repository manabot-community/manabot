//! Teenage Mutant Ninja Turtles card behavior.

/// Roadkill Rodney's Squad copies enter once per payment.
#[test]
fn roadkill_rodney_squad_makes_a_copy_per_payment_and_has_deathtouch() {
    use crate::support::game::{five_color_unfunded_setup, move_to_hand};
    use crate::support::play::{cast_card, choose_mode, settle};
    use managym::state::card::Keyword;

    let mut s = five_color_unfunded_setup(&["Roadkill Rodney"]);
    let card = move_to_hand(&mut s, "Roadkill Rodney");
    s.set_player_mana_pool(0, "8");
    cast_card(&mut s, card);
    choose_mode(&mut s, 2);
    settle(&mut s);
    let bodies = s.battlefield_permanents_named(0, "Roadkill Rodney");
    assert_eq!(bodies.len(), 3);
    assert!(s
        .game()
        .characteristics(bodies[0])
        .keywords
        .has(Keyword::Deathtouch));
}

/// Squad's token copies are created even if Rodney leaves the battlefield
/// before the squad trigger resolves (it uses last known information).
#[test]
fn roadkill_rodney_squad_trigger_still_copies_after_rodney_leaves() {
    use crate::support::game::{five_color_unfunded_setup, move_card, move_to_hand};
    use crate::support::inspect::card_of;
    use crate::support::play::{cast_card, choose_mode, resolve_top, settle};
    use managym::state::zone::ZoneType;

    let mut s = five_color_unfunded_setup(&["Roadkill Rodney"]);
    let card = move_to_hand(&mut s, "Roadkill Rodney");
    s.set_player_mana_pool(0, "8");
    cast_card(&mut s, card);
    choose_mode(&mut s, 2);
    resolve_top(&mut s);
    let rodney = s.battlefield_permanents_named(0, "Roadkill Rodney")[0];
    let rodney_card = card_of(&s, rodney);
    move_card(&mut s, rodney_card, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Roadkill Rodney").len(),
        2
    );
}

/// Oracle ruling (2026-01-27): a permanent that has lost squad on the
/// battlefield does not trigger it. Dress Down strips Rodney's squad trigger
/// (CR 603.6a), so paying the squad cost twice still makes no copies.
#[test]
fn roadkill_rodney_entering_under_dress_down_makes_no_squad_copies() {
    use crate::support::game::{five_color_unfunded_setup, move_to_hand};
    use crate::support::play::{cast_card, choose_mode, settle};

    let mut s = five_color_unfunded_setup(&["Roadkill Rodney", "Dress Down"]);
    s.force_permanent_on_battlefield(1, "Dress Down");
    let card = move_to_hand(&mut s, "Roadkill Rodney");
    s.set_player_mana_pool(0, "8");
    cast_card(&mut s, card);
    choose_mode(&mut s, 2);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Roadkill Rodney").len(),
        1
    );
}
