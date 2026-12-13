use crate::support::{
    game::{five_color_setup, move_to_hand, set_counters},
    inspect::{card_of, permanent_named, tapped, top_spell},
    play::{cast_card, castable_with_pool, settle},
};
use managym::state::{permanent::CounterKind, player::ManaPayment};

#[test]
fn lumbering_megasloth_counts_every_counter_and_keeps_printed_mana_value() {
    let mut s = five_color_setup(&["Lumbering Megasloth", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Manual;
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    set_counters(&mut s, ogre, CounterKind::Shield, 2);
    s.game_mut().state.players[0]
        .counters
        .change(CounterKind::Poison, 1);
    s.game_mut().state.players[1]
        .counters
        .change(CounterKind::Poison, 2);
    let sloth = move_to_hand(&mut s, "Lumbering Megasloth");
    assert!(!castable_with_pool(&mut s, "4GG", sloth));
    assert!(castable_with_pool(&mut s, "5GG", sloth));
    cast_card(&mut s, sloth);
    assert_eq!(s.action_space().player.unwrap().0, 0);
    assert_eq!(top_spell(&s).spent.total(), 7);
    settle(&mut s);
    let sloth = permanent_named(&s, "Lumbering Megasloth");
    assert!(tapped(&s, sloth));
    assert_eq!(s.game().state[card_of(&s, sloth)].mana_value_with_x(0), 12);
}
