//! Big Score card behavior.

/// Simulacrum Synthesizer makes a Construct only for another artifact you
/// control with mana value 3 or greater; the Construct counts every artifact
/// you control, itself included, and keeps counting as artifacts come and go.
#[test]
fn simulacrum_synthesizer_makes_constructs_for_big_artifacts_only() {
    use crate::support::{game::five_color_setup, inspect::observed, play::enter_and_settle};

    let mut s = five_color_setup(&["Simulacrum Synthesizer", "Sol Ring", "Fireshrieker"]);
    s.force_permanent_on_battlefield(0, "Simulacrum Synthesizer");

    enter_and_settle(&mut s, "Sol Ring");
    assert!(s
        .battlefield_permanents_named(0, "Construct Token")
        .is_empty());

    enter_and_settle(&mut s, "Fireshrieker");
    let constructs = s.battlefield_permanents_named(0, "Construct Token");
    assert_eq!(constructs.len(), 1);
    // Synthesizer, Sol Ring, Fireshrieker and the Construct itself.
    let row = observed(&s, constructs[0]);
    assert_eq!((row.power, row.toughness), (4, 4));
}

/// An artifact cast with {X} has mana value 0 for X on the battlefield, so it
/// never meets Simulacrum Synthesizer's mana-value-3 threshold (CR 202.3e).
#[test]
fn simulacrum_synthesizer_reads_x_as_zero_for_an_artifact_cast_with_x() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_mode, settle},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&["Simulacrum Synthesizer", "Marketback Walker"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, "Simulacrum Synthesizer");
    s.set_player_mana_pool(0, "8");
    cast(&mut s, "Marketback Walker");
    choose_mode(&mut s, 3);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Marketback Walker").len(),
        1
    );
    assert!(s
        .battlefield_permanents_named(0, "Construct Token")
        .is_empty());
}

/// Harvester of Misery's enter trigger gives every other creature -2/-2 until
/// end of turn, and only those already on the battlefield (CR 611.2c); its
/// hand ability discards it to give one target -2/-2.
#[test]
fn harvester_of_misery_shrinks_only_creatures_already_present() {
    use crate::support::{
        game::five_color_setup,
        inspect::{observed, permanent_of},
        play::{enter_and_settle, play_and_settle},
    };

    let mut s = five_color_setup(&["Harvester of Misery", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let harvester = play_and_settle(&mut s, "Harvester of Misery");
    assert!(s.game().state.permanents[ogre].is_none(), "2/2 dies");
    let row = observed(&s, giant);
    assert_eq!((row.power, row.toughness), (1, 1));
    let row = observed(&s, permanent_of(&s, harvester).unwrap());
    assert_eq!((row.power, row.toughness), (5, 4));
    let later = enter_and_settle(&mut s, "Gray Ogre");
    let row = observed(&s, permanent_of(&s, later).unwrap());
    assert_eq!(
        (row.power, row.toughness),
        (2, 2),
        "entered after the trigger"
    );
}

#[test]
fn harvester_of_misery_discards_itself_from_hand_for_minus_two() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{observed, zone_of},
        play::{activate_card, settle},
    };
    use managym::state::{game_object::Target, player::ManaPayment, zone::ZoneType};

    let mut s = five_color_unfunded_setup(&["Harvester of Misery", "Hill Giant"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let card = force_new_card_in_hand(&mut s, 0, "Harvester of Misery");
    s.set_player_mana_pool(0, "1B");
    activate_card(&mut s, card, 0);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    let row = observed(&s, giant);
    assert_eq!((row.power, row.toughness), (1, 1));
    assert_eq!(
        crate::support::inspect::zone_of(&s, card),
        Some(ZoneType::Graveyard)
    );
    let _ = zone_of;
}
