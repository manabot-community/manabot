use crate::support::{
    game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
    inspect::{card_of, now, zone_of},
    play::{cast_card, castable, settle},
};
use managym::state::{
    game_object::{PlayerId, Target},
    zone::ZoneType,
};

#[test]
fn lava_dart_flashback_sacrifices_a_mountain_and_exiles_on_stack_departure() {
    for countered in [false, true] {
        let mut s = five_color_unfunded_setup(&["Lava Dart", "Mountain", "Counterspell"]);
        let dart = plant_in_graveyard(&mut s, 0, "Lava Dart");
        assert!(!castable(&mut s, dart));
        let mountain = s.force_permanent_on_battlefield(0, "Mountain");
        let land = card_of(&s, mountain);
        cast_card(&mut s, dart);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        crate::support::play::choose(&mut s, |action| {
            matches!(action, managym::agent::action::Action::SelectCard { .. })
        });
        assert_eq!(zone_of(&s, land), Some(ZoneType::Graveyard));
        assert_eq!(s.game().state[now(&s, dart)].mana_value_with_x(0), 1);
        if countered {
            let counter = force_new_card_in_hand(&mut s, 0, "Counterspell");
            s.set_player_mana_pool(0, "UU");
            cast_card(&mut s, counter);
            assert!(s.choose_target(Target::StackSpell(now(&s, dart))));
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, dart)), Some(ZoneType::Exile));
        assert_eq!(s.life(1), if countered { 20 } else { 19 });
    }
}

#[test]
fn lava_dart_flashback_includes_a_tax_without_changing_mana_value() {
    let mut s = five_color_unfunded_setup(&["Lava Dart", "Thalia, Guardian of Thraben"]);
    let dart = plant_in_graveyard(&mut s, 0, "Lava Dart");
    let mountain = s.force_permanent_on_battlefield(0, "Mountain");
    let land = card_of(&s, mountain);
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    assert!(
        castable(&mut s, dart),
        "the Mountain can make mana before it is sacrificed"
    );
    s.allow_priority_floats();
    crate::support::play::tap_for_mana(&mut s, mountain);
    s.set_player_mana_pool(0, "");
    assert!(
        !castable(&mut s, dart),
        "a tapped Mountain cannot fund the tax"
    );
    s.set_player_mana_pool(0, "1");
    cast_card(&mut s, dart);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    crate::support::play::select_card(&mut s, land);
    assert_eq!(crate::support::inspect::top_spell(&s).spent.total(), 1);
    assert_eq!(s.game().state[now(&s, dart)].mana_value_with_x(0), 1);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, dart)), Some(ZoneType::Exile));
}
