use crate::support::{
    game::{five_color_unfunded_setup, force_new_card_in_hand},
    inspect::{card_of, zone_of},
    play::{cast_card, castable, settle},
};
use managym::state::{
    game_object::{PlayerId, Target},
    zone::ZoneType,
};

#[test]
fn goblin_grenade_requires_one_goblin_before_it_deals_five_damage() {
    let mut s =
        five_color_unfunded_setup(&["Goblin Grenade", "Boggart Mischief", "Goblin Sharpshooter"]);
    s.set_player_mana_pool(0, "R");
    let grenade = force_new_card_in_hand(&mut s, 0, "Goblin Grenade");
    assert!(!castable(&mut s, grenade));
    let goblin = s.force_permanent_on_battlefield(0, "Boggart Mischief");
    let card = card_of(&s, goblin);
    let second = s.force_permanent_on_battlefield(0, "Goblin Sharpshooter");
    cast_card(&mut s, grenade);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    crate::support::play::select_card(&mut s, card);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    settle(&mut s);
    assert_eq!(s.life(1), 15);
    assert!(s.game().state.permanents[second].is_some());
}

#[test]
fn hymn_to_tourach_discards_two_at_random_or_the_whole_hand() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };
    for (hand, left) in [(4usize, 2usize), (1, 0), (0, 0)] {
        let mut s = five_color_setup(&["Hymn to Tourach", "Gray Ogre"]);
        crate::support::game::clear_hand(&mut s, 1);
        for _ in 0..hand {
            crate::support::game::force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        }
        cast(&mut s, "Hymn to Tourach");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        s.assert_zone_size(1, ZoneType::Hand, left);
        s.assert_zone_size(1, ZoneType::Graveyard, hand - left);
    }
}
