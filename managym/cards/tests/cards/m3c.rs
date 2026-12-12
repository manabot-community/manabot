//! Tests for cards filed in `src/m3c.rs`, in card order.

use crate::support::{
    game::{clear_summoning_sickness, five_color_setup, move_card, move_from_library},
    inspect::{card_of, permanent_named, zone_of},
    play::{attack_with_group, settle},
};
use managym::{
    flow::turn::StepKind,
    state::{game_object::ObjectKind, zone::ZoneType},
};

#[test]
fn cr_111_11_disa_creates_a_token_with_tarmogoyf_oracle_characteristics() {
    let mut s = five_color_setup(&[
        "Disa the Restless",
        "Tarmogoyf",
        "Gray Ogre",
        "Llanowar Elves",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Disa the Restless");
    let a = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let b = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    for attacker in [a, b] {
        clear_summoning_sickness(&mut s, attacker);
    }
    move_from_library(&mut s, 0, "Forest", ZoneType::Graveyard);
    move_from_library(&mut s, 1, "Lightning Bolt", ZoneType::Graveyard);

    s.advance_to_step(StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[a, b]);
    s.advance_to_step(StepKind::PostcombatMain);
    s.assert_life(1, 17);
    assert_eq!(s.battlefield_permanents_named(0, "Tarmogoyf").len(), 1);
    let goyf = permanent_named(&s, "Tarmogoyf");
    let token = &s.game().state[card_of(&s, goyf)];
    let catalog = managym::cards::content_pack::default_content_pack();
    let card = catalog
        .definition(catalog.definition_id("Tarmogoyf").unwrap())
        .unwrap();
    assert_eq!(token.kind(), ObjectKind::Token);
    assert_eq!(token.copiable_definition().as_ref(), card.printed.as_ref());
    assert_eq!(s.game().characteristics(goyf).pt(), (2, 3));

    move_from_library(&mut s, 1, "Gray Ogre", ZoneType::Graveyard);
    assert_eq!(s.game().characteristics(goyf).pt(), (3, 4));
}

#[test]
fn disa_returns_your_lhurgoyf_card_from_a_graveyard_move_except_from_the_battlefield() {
    let mut s = five_color_setup(&["Disa the Restless", "Tarmogoyf"]);
    s.force_permanent_on_battlefield(0, "Disa the Restless");
    let opponents = move_from_library(&mut s, 1, "Tarmogoyf", ZoneType::Graveyard);
    assert!(s.game().state.pending_triggers.is_empty());
    let own = move_from_library(&mut s, 0, "Tarmogoyf", ZoneType::Graveyard);
    assert_eq!(s.game().state.pending_triggers.len(), 1);
    s.pass_priority();
    assert_eq!(s.game().state.stack_objects.len(), 1);
    settle(&mut s);
    assert_eq!(zone_of(&s, opponents), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, own), Some(ZoneType::Battlefield));

    let goyf = permanent_named(&s, "Tarmogoyf");
    let card = card_of(&s, goyf);
    move_card(&mut s, card, ZoneType::Graveyard);
    assert!(s.game().state.pending_triggers.is_empty());
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// Discarding a hand puts each Tarmogoyf onto the battlefield through its own
/// Disa trigger, while the discarded non-Lhurgoyf cards stay in the graveyard.
#[test]
fn disa_returns_each_discarded_lhurgoyf() {
    use crate::support::{
        game::{clear_hand, force_new_card_in_hand},
        play::{cast, choose_mode},
    };
    use managym::state::game_object::{PlayerId, Target};

    let mut s = five_color_setup(&["Disa the Restless", "Tarmogoyf", "Gray Ogre", "Mind Twist"]);
    s.force_permanent_on_battlefield(0, "Disa the Restless");
    clear_hand(&mut s, 0);
    let goyfs = [0, 1].map(|_| force_new_card_in_hand(&mut s, 0, "Tarmogoyf"));
    let ogres = [0, 1].map(|_| force_new_card_in_hand(&mut s, 0, "Gray Ogre"));
    force_new_card_in_hand(&mut s, 0, "Mind Twist");
    s.set_player_mana_pool(0, "4B");
    cast(&mut s, "Mind Twist");
    choose_mode(&mut s, 4);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    for goyf in goyfs {
        assert_eq!(zone_of(&s, goyf), Some(ZoneType::Battlefield));
    }
    for ogre in ogres {
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    }
}

/// CR 602.2a, ruling 2024-06-07: the {4} ability works from hand at instant
/// speed without using a land play, reveals the card while it is on the
/// stack, and the land's entry trigger phases a creature out.
#[test]
fn talon_gates_of_madara_enters_from_hand_revealed_and_phases_a_creature_out() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{activate_card, target_opponent},
    };
    let mut s = five_color_setup(&["Talon Gates of Madara", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let gates = force_new_card_in_hand(&mut s, 0, "Talon Gates of Madara");
    s.set_player_mana_pool(0, "4");
    activate_card(&mut s, gates, 1);
    assert!(
        s.game()
            .state
            .events
            .iter()
            .any(|e| matches!(e, managym::flow::event::GameEvent::CardRevealed { .. })),
        "the card is revealed as the ability goes on the stack"
    );
    let _ = target_opponent;
    s.pass_priority();
    s.pass_priority();
    // Entry trigger: up to one target creature.
    assert!(s.choose_target(managym::state::target::Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Talon Gates of Madara")
            .len(),
        1
    );
    assert!(s.game().is_phased_out(ogre), "the target phased out");
}

/// Ruling 2024-06-07: if Talon Gates left the hand before the ability
/// resolves, the ability does nothing.
#[test]
fn talon_gates_of_madara_does_nothing_when_it_left_the_hand() {
    use crate::support::{game::force_new_card_in_hand, play::activate_card};
    let mut s = five_color_setup(&["Talon Gates of Madara"]);
    let gates = force_new_card_in_hand(&mut s, 0, "Talon Gates of Madara");
    s.set_player_mana_pool(0, "4");
    activate_card(&mut s, gates, 1);
    let gates = move_card(&mut s, gates, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(zone_of(&s, gates), Some(ZoneType::Graveyard));
}
