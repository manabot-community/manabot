//! Homelands card behavior.

use crate::support::{
    game::{five_color_setup, force_new_card_in_hand, move_to_hand, Scenario},
    inspect::{hand, library_top, top_spell},
    play::{cast_card, pay_rest, settle},
};
use managym::state::{game_object::Target, zone::ZoneType};

/// Player 0 casts `spell`; player 1 answers with `counter`.
fn counter(s: &mut Scenario, spell: &str, counter: &str) {
    let card = move_to_hand(s, spell);
    let answer = force_new_card_in_hand(s, 1, counter);
    cast_card(s, card);
    pay_rest(s);
    let target = top_spell(s).object;
    s.pass_priority();
    cast_card(s, answer);
    assert!(s.choose_target(Target::StackSpell(target)));
    pay_rest(s);
    settle(s);
}

/// Memory Lapse (CR 701.6a, 614.1a): the countered spell goes on top of its
/// owner's library instead of the graveyard.
#[test]
fn memory_lapse_puts_the_countered_spell_on_top_of_its_owners_library() {
    let mut s = five_color_setup(&["Gray Ogre", "Memory Lapse"]);
    counter(&mut s, "Gray Ogre", "Memory Lapse");
    let top = library_top(&s, 0);
    assert_eq!(s.game().state[top].name, "Gray Ogre");
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 0);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
}

/// A spell that can't be countered resolves instead of being put back.
#[test]
fn memory_lapse_leaves_an_uncounterable_spell_to_resolve() {
    let mut s = five_color_setup(&["Thrun, Breaker of Silence", "Memory Lapse"]);
    counter(&mut s, "Thrun, Breaker of Silence", "Memory Lapse");
    assert_eq!(
        s.battlefield_permanents_named(0, "Thrun, Breaker of Silence")
            .len(),
        1
    );
}

/// Flashback exiles the spell wherever it would go (CR 702.34a).
#[test]
fn memory_lapse_cannot_put_a_flashbacked_spell_in_the_library() {
    use crate::support::game::move_from_library;
    let mut s = five_color_setup(&["Think Twice", "Memory Lapse"]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    let spell = move_from_library(&mut s, 0, "Think Twice", ZoneType::Graveyard);
    let answer = force_new_card_in_hand(&mut s, 1, "Memory Lapse");
    cast_card(&mut s, spell);
    pay_rest(&mut s);
    let target = top_spell(&s).object;
    s.pass_priority();
    cast_card(&mut s, answer);
    assert!(s.choose_target(Target::StackSpell(target)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    assert_eq!(hand(&s, 0).len(), 0);
}
