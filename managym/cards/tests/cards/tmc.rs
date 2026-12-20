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
