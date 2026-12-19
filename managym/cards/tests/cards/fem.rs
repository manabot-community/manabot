use crate::support::{
    game::{five_color_unfunded_setup, force_new_card_in_hand, Scenario},
    inspect::{card_of, zone_of},
    play::{cast_card, castable, pay_rest, settle, tap_for_mana},
};
use managym::state::{
    game_object::{PlayerId, Target},
    mana::Mana,
    player::{ManaFloats, ManaPayment},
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

/// Resolve High Tide from a floating `{U}` and leave player 0 at main-phase
/// priority with an empty pool.
fn resolve_high_tide(s: &mut Scenario) {
    let tide = force_new_card_in_hand(s, 0, "High Tide");
    s.set_player_mana_pool(0, "U");
    cast_card(s, tide);
    pay_rest(s);
    settle(s);
    s.set_player_mana_pool(0, "");
}

/// High Tide adds an additional {U} whenever an Island is tapped for mana,
/// including an Island that entered after it resolved (the effect watches taps, not
/// the board), and ignores other lands.
#[test]
fn high_tide_adds_blue_for_each_island_tapped_until_cleanup() {
    let tap_refreshed = |s: &mut Scenario, p| {
        s.game_mut().scenario_refresh_priority().unwrap();
        tap_for_mana(s, p);
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_unfunded_setup(&["High Tide", "Breeding Pool"]);
    s.game_mut().mana_floats[0] = ManaFloats::All;
    resolve_high_tide(&mut s);
    let mountain = s.force_permanent_on_battlefield(0, "Mountain");
    tap_refreshed(&mut s, mountain);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("R"));
    s.set_player_mana_pool(0, "");
    // An Island that arrives after High Tide resolved still triggers it.
    let island = s.force_permanent_on_battlefield(0, "Island");
    tap_refreshed(&mut s, island);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("UU"));
    s.set_player_mana_pool(0, "");
    // A nonbasic land with the Island subtype triggers it too.
    let pool = s.force_permanent_on_battlefield(0, "Breeding Pool");
    tap_refreshed(&mut s, pool);
    let mana = &s.game().state.players[0].mana_pool;
    assert_eq!(mana.total(), 2, "{mana:?}");
    assert!(mana.mana[managym::state::mana::Color::Blue as usize] >= 1);
    // The effect ends in the cleanup step.
    s.set_player_mana_pool(0, "");
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    let fresh = s.force_permanent_on_battlefield(0, "Island");
    tap_refreshed(&mut s, fresh);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("U"));
}

/// High Tide's additional mana makes a spell affordable that two Islands
/// alone could not pay for.
#[test]
fn high_tide_funds_a_cast_two_islands_could_not_pay() {
    let mut s = five_color_unfunded_setup(&["High Tide", "Divination"]);
    s.force_permanent_on_battlefield(0, "Island");
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let divination = force_new_card_in_hand(&mut s, 0, "Divination");
    assert!(!castable(&mut s, divination));
    resolve_high_tide(&mut s);
    assert!(
        !castable(&mut s, divination),
        "{{U}} + {{U}} is only two mana"
    );
    s.force_permanent_on_battlefield(0, "Island");
    assert!(castable(&mut s, divination));
}

/// Two resolved High Tides each add `{U}`, so one Island tap makes `{U}{U}{U}`.
#[test]
fn two_high_tides_stack_on_each_island_tap() {
    use crate::support::play::{activate, choose_mode};

    let mut s = five_color_unfunded_setup(&["High Tide", "Gray Ogre", "Prophetic Prism"]);
    s.game_mut().mana_payment[0] = ManaPayment::Manual;
    s.game_mut().mana_floats[0] = ManaFloats::All;
    let island = s.force_permanent_on_battlefield(0, "Island");
    let prism = s.force_permanent_on_battlefield(0, "Prophetic Prism");
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    resolve_high_tide(&mut s);
    assert!(!castable(&mut s, ogre));
    resolve_high_tide(&mut s);
    assert!(castable(&mut s, ogre));
    tap_for_mana(&mut s, island);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("UUU"));
    activate(&mut s, prism, 0);
    choose_mode(&mut s, 3);
    pay_rest(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("UUR"));
    cast_card(&mut s, ogre);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Battlefield));
}

/// High Tide watches the Island subtype, not the color: a nonbasic land that
/// taps for `{U}` without being an Island adds nothing extra.
#[test]
fn high_tide_ignores_a_non_island_land_that_taps_for_blue() {
    let mut s = five_color_unfunded_setup(&["High Tide", "Otawara, Soaring City"]);
    s.game_mut().mana_floats[0] = ManaFloats::All;
    resolve_high_tide(&mut s);
    let otawara = s.force_permanent_on_battlefield(0, "Otawara, Soaring City");
    s.game_mut().scenario_refresh_priority().unwrap();
    tap_for_mana(&mut s, otawara);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("U"));
}

/// High Tide watches every player's Islands: the opponent's Island tap adds
/// `{U}` to the opponent's pool, and nothing reaches High Tide's controller.
#[test]
fn high_tide_adds_blue_when_an_opponent_taps_an_island() {
    let mut s = five_color_unfunded_setup(&["High Tide"]);
    resolve_high_tide(&mut s);
    let island = s.force_permanent_on_battlefield(1, "Island");
    s.game_mut().mana_floats[1] = ManaFloats::All;
    s.pass_priority();
    tap_for_mana(&mut s, island);
    assert_eq!(s.game().state.players[1].mana_pool, Mana::parse("UU"));
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse(""));
}

/// High Tide pays for Prophetic Prism's filter, turning one Island into {1}{R}.
#[test]
fn high_tide_funds_prophetic_prism_under_auto_and_manual_payment() {
    use crate::support::{
        inspect::tapped,
        play::{activate, choose_mode, target_opponent},
    };
    for payment in [ManaPayment::Auto, ManaPayment::Manual] {
        let mut s =
            five_color_unfunded_setup(&["High Tide", "Prophetic Prism", "Lightning Strike"]);
        let island = s.force_permanent_on_battlefield(0, "Island");
        let prism = s.force_permanent_on_battlefield(0, "Prophetic Prism");
        s.game_mut().mana_payment[0] = payment;
        let strike = force_new_card_in_hand(&mut s, 0, "Lightning Strike");
        assert!(
            !castable(&mut s, strike),
            "one Island cannot pay {{1}}{{R}}"
        );
        resolve_high_tide(&mut s);
        assert!(!tapped(&s, island) && !tapped(&s, prism));
        assert!(
            castable(&mut s, strike),
            "Island UU, Prism turns one into R"
        );
        if payment == ManaPayment::Manual {
            s.game_mut().mana_floats[0] = ManaFloats::All;
            s.game_mut().scenario_refresh_priority().unwrap();
            tap_for_mana(&mut s, island);
            assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("UU"));
            activate(&mut s, prism, 0);
            choose_mode(&mut s, 3);
            pay_rest(&mut s);
            assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("UR"));
        }
        cast_card(&mut s, strike);
        target_opponent(&mut s);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(s.life(1), 17);
    }
}
