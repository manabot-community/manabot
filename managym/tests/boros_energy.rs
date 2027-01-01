//! Representative Modern Boros Energy mirror, based on MTGO deck 858906.
//! Battlefield Forge supplies {C} for Charmaw. Soul-Guide Lantern and a
//! second High Noon fill the Vexing Bauble and Damping Sphere slots.

use managym::{
    flow::turn::StepKind,
    state::{
        card::SpellProfile,
        game_object::{PlayerId, Target},
        permanent::CounterKind,
        player::{GameSetup, ManaPayment, PlayerConfig},
        zone::ZoneType,
    },
    Game,
};
use managym_test_support::{
    game::{clear_hand, clear_summoning_sickness, deck, move_to_hand, Scenario},
    inspect::{card_of, top_spell, zone_of},
    play::{
        cast, cast_card, cast_profile, castable_with_pool, offers_attack, pay_or_decline, pay_rest,
        resolve_top, settle,
    },
};

fn mirror(payment: ManaPayment, boarded: bool) -> GameSetup {
    let mut main = deck(&[
        ("Ajani, Nacatl Pariah", 4),
        ("Arena of Glory", 1),
        ("Arid Mesa", 4),
        ("Battlefield Forge", 1),
        ("Blood Moon", 1),
        ("Dalkovan Encampment", 1),
        ("Elegant Parlor", 2),
        ("Galvanic Discharge", 4),
        ("Goblin Bombardment", 3),
        ("Guide of Souls", 4),
        ("Marsh Flats", 3),
        ("Mountain", 1),
        ("Ocelot Pride", 4),
        ("Plains", 3),
        ("Ragavan, Nimble Pilferer", 4),
        ("Ranger-Captain of Eos", 2),
        ("Sacred Foundry", 3),
        ("Seasoned Pyromancer", 3),
        ("Static Prison", 1),
        ("The Legend of Roku", 1),
        ("Thraben Charm", 3),
        ("Voice of Victory", 3),
        ("Windswept Heath", 4),
    ]);
    let mut side = deck(&[
        ("Blood Moon", 1),
        ("Celestial Purge", 1),
        ("Clarion Conqueror", 1),
        ("High Noon", 2),
        ("Obsidian Charmaw", 2),
        ("Orim's Chant", 1),
        ("Rest in Peace", 1),
        ("Soul-Guide Lantern", 2),
        ("Wear // Tear", 2),
        ("Wrath of the Skies", 2),
    ]);
    if boarded {
        for name in [
            "Ragavan, Nimble Pilferer",
            "Voice of Victory",
            "Static Prison",
        ] {
            side.insert(name.into(), main.remove(name).unwrap());
        }
        for name in [
            "Celestial Purge",
            "Obsidian Charmaw",
            "Orim's Chant",
            "Soul-Guide Lantern",
            "Wear // Tear",
        ] {
            main.insert(name.into(), side.remove(name).unwrap());
        }
    }
    assert_eq!(main.values().sum::<usize>(), 60);
    assert_eq!(side.values().sum::<usize>(), 15);
    let players = ["left", "right"].map(|name| {
        PlayerConfig::new(name, main.clone())
            .with_sideboard(side.clone())
            .submit_to_world()
    });
    let mut setup = GameSetup::from(Vec::from(players));
    setup.mana_payment = [payment; 2];
    setup
}

#[test]
fn mirror_completes_with_both_payment_modes() {
    for (payment, seed) in [(ManaPayment::Auto, 75), (ManaPayment::Manual, 76)] {
        let mut game = Game::new(mirror(payment, false), seed, true);
        for player in &game.state.players {
            assert_eq!(player.sideboard.len(), 15);
        }
        game.random_playout(5000, None).unwrap();
        assert!(game.is_game_over(), "{payment:?}, seed {seed}");
    }
}

#[test]
fn guide_rewards_ajani_and_both_cats_after_a_kicked_chant() {
    let mut s = Scenario::opening_with_setup(mirror(ManaPayment::Auto, true), 161);
    s.keep_opening_hands();
    s.advance_to_active_step(0, StepKind::Main);
    clear_hand(&mut s, 0);
    let guide = s.force_permanent_on_battlefield(0, "Guide of Souls");
    clear_summoning_sickness(&mut s, guide);
    for (mana, name) in [("W", "Ocelot Pride"), ("CW", "Ajani, Nacatl Pariah")] {
        s.set_player_mana_pool(0, mana);
        cast(&mut s, name);
        settle(&mut s);
    }
    assert_eq!(
        s.battlefield_permanents_named(0, "Cat Warrior Token").len(),
        1
    );
    s.assert_life(0, 23);
    s.set_player_mana_pool(0, "WW");
    cast(&mut s, "Orim's Chant");
    pay_or_decline(&mut s, true);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert!(!offers_attack(&mut s, guide));
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Cat Token").len(), 1);
    s.assert_life(0, 24);
    assert_eq!(
        s.game().state.players[0].counters.get(CounterKind::Energy),
        4
    );
}

#[test]
fn fusing_away_blood_moon_restores_charmaws_discount_and_exposes_arena() {
    for payment in [ManaPayment::Auto, ManaPayment::Manual] {
        let mut s = Scenario::opening_with_setup(mirror(payment, true), 161);
        s.keep_opening_hands();
        s.advance_to_active_step(0, StepKind::Main);
        clear_hand(&mut s, 0);
        s.force_permanent_on_battlefield(1, "Battlefield Forge");
        let arena = s.force_permanent_on_battlefield(1, "Arena of Glory");
        let lantern = s.force_permanent_on_battlefield(1, "Soul-Guide Lantern");
        let moon = s.force_permanent_on_battlefield(1, "Blood Moon");
        let dragon = move_to_hand(&mut s, "Obsidian Charmaw");
        assert!(!castable_with_pool(&mut s, "CCRR", dragon));

        s.set_player_mana_pool(0, "CRW");
        let wear = move_to_hand(&mut s, "Wear // Tear");
        cast_profile(&mut s, wear, SpellProfile::SplitFused);
        for target in [lantern, moon] {
            assert!(s.choose_target(Target::Permanent(target)));
        }
        settle(&mut s);
        for target in [lantern, moon] {
            assert!(s.game().permanent_object(target).is_none());
        }
        assert!(castable_with_pool(&mut s, "CCRR", dragon));
        cast_card(&mut s, dragon);
        pay_rest(&mut s);
        assert_eq!(top_spell(&s).spent.total(), 4);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(arena)));
        settle(&mut s);
        assert!(s.game().permanent_object(arena).is_none());

        let bombardment = s.force_permanent_on_battlefield(1, "Goblin Bombardment");
        let object = card_of(&s, bombardment);
        s.set_player_mana_pool(0, "CW");
        cast(&mut s, "Celestial Purge");
        assert!(s.choose_target(Target::Permanent(bombardment)));
        settle(&mut s);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
    }
}
