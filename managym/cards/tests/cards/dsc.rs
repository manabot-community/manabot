use crate::support::{
    game::{five_color_unfunded_setup, force_new_card_in_hand},
    inspect::{now, top_spell, zone_of},
    play::{cast_card, castable, choose, settle},
};
use managym::state::{
    game_object::{PlayerId, Target},
    zone::ZoneType,
};

#[test]
fn ancient_cellarspawn_reads_the_receipt_of_a_countered_improvise_spell() {
    let mut s = five_color_unfunded_setup(&[
        "Ancient Cellarspawn",
        "Herald of Anguish",
        "Sol Ring",
        "Counterspell",
    ]);
    s.force_permanent_on_battlefield(0, "Ancient Cellarspawn");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let herald = force_new_card_in_hand(&mut s, 0, "Herald of Anguish");
    s.set_player_mana_pool(0, "BB");
    assert!(!castable(&mut s, herald));
    s.set_player_mana_pool(0, "3BB");
    cast_card(&mut s, herald);
    choose(
        &mut s,
        |action| matches!(action, managym::agent::action::Action::WaterbendTap { permanent, .. } if *permanent == ring),
    );
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let counterspell = force_new_card_in_hand(&mut s, 0, "Counterspell");
    s.set_player_mana_pool(0, "UU");
    cast_card(&mut s, counterspell);
    assert!(s.choose_target(Target::StackSpell(now(&s, herald))));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, herald)), Some(ZoneType::Graveyard));
    assert_eq!(s.life(1), 18);
}

#[test]
fn ancient_cellarspawn_counts_announced_x() {
    let mut s =
        five_color_unfunded_setup(&["Ancient Cellarspawn", "Whir of Invention", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Ancient Cellarspawn");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let whir = force_new_card_in_hand(&mut s, 0, "Whir of Invention");
    s.set_player_mana_pool(0, "UUU");
    cast_card(&mut s, whir);
    crate::support::play::choose_mode(&mut s, 1);
    choose(
        &mut s,
        |action| matches!(action, managym::agent::action::Action::WaterbendTap { permanent, .. } if *permanent == ring),
    );
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert_eq!(top_spell(&s).x, 1);
    crate::support::play::resolve_top(&mut s);
    assert_eq!(s.life(1), 19);
}

#[test]
fn ancient_cellarspawn_discounts_a_changeling_once() {
    use crate::support::play::castable_with_pool;
    let mut s = five_color_unfunded_setup(&["Ancient Cellarspawn", "Chameleon Colossus"]);
    let changeling = force_new_card_in_hand(&mut s, 0, "Chameleon Colossus");
    assert!(!castable_with_pool(&mut s, "1GG", changeling));
    s.force_permanent_on_battlefield(0, "Ancient Cellarspawn");
    assert!(!castable_with_pool(&mut s, "GG", changeling));
    assert!(castable_with_pool(&mut s, "1GG", changeling));
}
