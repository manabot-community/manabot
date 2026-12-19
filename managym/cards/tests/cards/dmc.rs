//! Dominaria United Commander card behavior.

use crate::support::{
    game::five_color_setup,
    inspect::{card_of, observed},
    play::{activate, settle},
};
use managym::state::ability::{Aggregate, ObjectProperty, ObjectSelector};
use managym::state::cost_modification::{CostModification, CostSubject};

#[test]
fn cr_201_5b_dane_keeps_its_self_reference_as_a_copy() {
    let mut s = five_color_setup(&["The Ever-Changing 'Dane", "Runeclaw Bear", "Hill Giant"]);
    let dane = s.force_permanent_on_battlefield(0, "The Ever-Changing 'Dane");
    let original = card_of(&s, dane);

    for (name, pt) in [("Runeclaw Bear", (2, 2)), ("Hill Giant", (3, 3))] {
        s.force_permanent_on_battlefield(0, name);
        s.set_player_mana_pool(0, "1");
        activate(&mut s, dane, 0);
        settle(&mut s);
        let view = s.game().characteristics(dane);
        assert_eq!(view.name, name);
        assert_eq!(view.pt(), pt);
        assert_eq!(card_of(&s, dane), original);
        // The retained ability is printed text: its policy row carries only
        // catalog tokens, not the activation's spending context.
        let copy = observed(&s, dane).copy.expect("copy row");
        assert_eq!(copy.name, name);
        assert_eq!(copy.exceptions.len(), 1);
    }
}

#[test]
fn dane_retains_its_written_cost_when_the_activation_was_discounted() {
    let mut s = five_color_setup(&["The Ever-Changing 'Dane", "Aegis Turtle"]);
    let dane = s.force_permanent_on_battlefield(0, "The Ever-Changing 'Dane");
    let source = card_of(&s, dane);
    // An injected source-power reduction can take the actual {1} all the
    // way to zero. Aegis Turtle's zero power leaves the copied cost unchanged.
    s.game_mut().state[source].activated_abilities[0].cost_modifications =
        vec![CostModification::reduce(
            CostSubject::This,
            ObjectSelector::This.property(ObjectProperty::Power, Aggregate::Sum),
        )]
        .into_boxed_slice();
    s.force_permanent_on_battlefield(0, "Aegis Turtle");
    s.set_player_mana_pool(0, "0");

    assert_eq!(
        s.game().characteristics(dane).activated_abilities[0]
            .mana_cost
            .generic(),
        0
    );
    activate(&mut s, dane, 0);
    settle(&mut s);

    let view = s.game().characteristics(dane);
    assert_eq!(view.name, "Aegis Turtle");
    assert_eq!(view.activated_abilities[0].mana_cost.generic(), 1);
}

#[test]
fn dane_retains_its_state_and_grants_a_copiable_activation() {
    use crate::support::{
        game::{set_counters, until_end_of_turn},
        inspect::{permanent_of, tapped},
        play::{cast_clone_as, choose},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{
            effect::Modification,
            game_object::{ObjectKind, PlayerId},
            permanent::CounterKind,
        },
    };

    let mut s = five_color_setup(&["The Ever-Changing 'Dane", "Clone", "Wall of Omens"]);
    let dane = s.force_permanent_on_battlefield(0, "The Ever-Changing 'Dane");
    let wall = s.force_permanent_on_battlefield(0, "Wall of Omens");
    let donor = cast_clone_as(&mut s, wall);
    let donor = permanent_of(&s, donor).unwrap();
    let saproling = s
        .game_mut()
        .create_token("token.saproling", PlayerId(0))
        .unwrap();
    let original = card_of(&s, dane);
    set_counters(&mut s, dane, CounterKind::PlusOnePlusOne, 1);
    set_counters(&mut s, saproling, CounterKind::PlusOnePlusOne, 2);
    until_end_of_turn(&mut s, saproling, Modification::pump(3, 3));
    assert_eq!(s.game().characteristics(saproling).pt(), (6, 6));
    let sacrifice = |s: &mut crate::support::game::Scenario, source, donor| {
        let object = card_of(s, donor);
        s.set_player_mana_pool(0, "1");
        activate(s, source, 0);
        if s.action_space().kind != managym::agent::action::ActionSpaceKind::Priority {
            choose(
                s,
                |action| matches!(action, Action::SelectCard { object: id, .. } if *id == object),
            );
        }
        settle(s);
    };

    sacrifice(&mut s, dane, saproling);
    assert_eq!(s.game().characteristics(dane).name, "Saproling Token");
    assert_eq!(s.game().characteristics(dane).pt(), (2, 2));
    assert_eq!(s.game().state[original].kind(), ObjectKind::Card);
    s.advance_to_active_step(0, StepKind::Main);
    assert_eq!(s.game().characteristics(dane).name, "Saproling Token");

    let before = s.zone_size(0, managym::state::zone::ZoneType::Hand);
    sacrifice(&mut s, dane, donor);
    assert_eq!(card_of(&s, dane), original);
    assert_eq!(s.game().characteristics(dane).name, "Wall of Omens");
    assert_eq!(s.game().characteristics(dane).pt(), (1, 5));
    assert_eq!(s.zone_size(0, managym::state::zone::ZoneType::Hand), before);

    s.set_player_mana_pool(0, "3U");
    let clone = cast_clone_as(&mut s, dane);
    let copy = permanent_of(&s, clone).unwrap();
    assert_eq!(s.game().characteristics(copy).name, "Wall of Omens");
    assert_eq!(s.game().characteristics(copy).pt(), (0, 4));
    assert_eq!(s.game().characteristics(copy).activated_abilities.len(), 1);
    assert!(!tapped(&s, copy));
}

/// Torsten (ETB): of the top seven cards, any chosen creature and land cards go
/// to hand; everything else goes to the library bottom. Dying makes seven
/// 1/1 white Soldiers.
#[test]
fn torsten_takes_chosen_creatures_and_lands_and_leaves_seven_soldiers() {
    use crate::support::{
        game::{enters_battlefield_with_triggers, pin_top},
        inspect::card_of,
        play::{select_card, settle},
    };
    use managym::state::zone::ZoneType;

    let mut s = crate::support::game::five_color_setup_counts(&[
        ("Torsten, Founder of Benalia", 1),
        ("Gray Ogre", 1),
        ("Lightning Bolt", 5),
    ]);
    let top = pin_top(
        &mut s,
        &[
            "Gray Ogre",
            "Forest",
            "Lightning Bolt",
            "Lightning Bolt",
            "Lightning Bolt",
            "Lightning Bolt",
            "Lightning Bolt",
        ],
    );
    let torsten = enters_battlefield_with_triggers(&mut s, 0, "Torsten, Founder of Benalia");
    let hand = s.zone_size(0, ZoneType::Hand);
    let library = s.zone_size(0, ZoneType::Library);
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::LookAndSelect,
    );
    select_card(&mut s, top[0]);
    select_card(&mut s, top[1]);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
    assert_eq!(s.zone_size(0, ZoneType::Library), library - 2);
    assert_eq!(
        crate::support::inspect::zone_of(&s, top[2]),
        Some(ZoneType::Library)
    );

    let card = card_of(&s, torsten);
    crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    s.pass_priority();
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Soldier Token").len(), 7);
}

/// Torsten (ETB): all seven revealed cards are public, only creature and land
/// cards are offered, and taking one or none leaves the rest on the bottom.
#[test]
fn torsten_reveals_all_seven_offers_only_creatures_and_lands_and_allows_partial_picks() {
    use crate::support::{
        game::{enters_battlefield_with_triggers, five_color_setup_counts, pin_top},
        inspect::{offered_cards, zone_of},
        play::{pass_until, select_card},
    };
    use managym::{
        agent::action::ActionSpaceKind, flow::event::GameEvent, state::game_object::PlayerId,
        state::zone::ZoneType,
    };

    for picks in [0usize, 1] {
        let mut s = five_color_setup_counts(&[
            ("Torsten, Founder of Benalia", 1),
            ("Gray Ogre", 1),
            ("Lightning Bolt", 5),
        ]);
        let top = pin_top(
            &mut s,
            &[
                "Gray Ogre",
                "Forest",
                "Lightning Bolt",
                "Lightning Bolt",
                "Lightning Bolt",
                "Lightning Bolt",
                "Lightning Bolt",
            ],
        );
        enters_battlefield_with_triggers(&mut s, 0, "Torsten, Founder of Benalia");
        let hand = s.zone_size(0, ZoneType::Hand);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let revealed = s
            .game()
            .state
            .events
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    GameEvent::CardRevealed {
                        owner: PlayerId(0),
                        ..
                    }
                )
            })
            .count();
        assert_eq!(revealed, 7);
        let mut offered = offered_cards(&s);
        offered.sort();
        let mut expected = vec![top[0], top[1]];
        expected.sort();
        assert_eq!(offered, expected);
        if picks == 1 {
            select_card(&mut s, top[1]);
        }
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + picks);
        assert_eq!(
            zone_of(&s, top[0]),
            Some(if picks == 0 {
                ZoneType::Library
            } else {
                ZoneType::Library
            })
        );
        if picks == 1 {
            assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Hand));
        }
    }
}
