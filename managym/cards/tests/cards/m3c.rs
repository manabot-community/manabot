//! Tests for cards filed in `src/m3c.rs`, in card order.

use crate::support::{
    game::{clear_summoning_sickness, five_color_setup, move_card, move_from_library, Scenario},
    inspect::{card_of, permanent_named, zone_of},
    play::{attack_with_group, settle},
};
use managym::{
    flow::turn::StepKind,
    state::{
        game_object::{ObjectKind, PermanentId, PlayerId},
        zone::ZoneType,
    },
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
    use crate::support::{game::force_new_card_in_hand, play::activate_card};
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

#[test]
fn cr_122_1_final_act_exiles_graveyards_and_strips_opponent_counters_only() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::zone_of,
        play::{cast, choose_mode, settle},
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Final Act", "Gray Ogre", "Llanowar Elves"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let grave = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    for (player, kind, n) in [
        (0, CounterKind::Poison, 2),
        (1, CounterKind::Poison, 3),
        (1, CounterKind::Fire, 4),
    ] {
        s.game_mut().state.players[player].counters.change(kind, n);
    }
    s.set_player_mana_pool(0, "4BB");
    cast(&mut s, "Final Act");
    choose_mode(&mut s, 3);
    choose_mode(&mut s, 4);
    settle(&mut s);
    assert_eq!(zone_of(&s, grave), Some(ZoneType::Exile));
    assert!(s.game().state.players[1].counters.is_empty());
    assert_eq!(
        s.game().state.players[0].counters.get(CounterKind::Poison),
        2
    );
    // Creatures were not a chosen mode.
    assert_eq!(permanent_named(&s, "Llanowar Elves"), elves);
    assert!(s.game().permanent_object(ogre).is_some());
}

/// Final Act performs chosen modes in the order written (CR 700.2): the
/// creature destroyed by the first mode is in the graveyard the fourth exiles.
#[test]
fn final_act_performs_chosen_modes_in_written_order() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_mode, settle},
    };
    let mut s = five_color_setup(&["Final Act", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "4BB");
    cast(&mut s, "Final Act");
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 3);
    settle(&mut s);
    let count = |zone| {
        s.game()
            .state
            .zone_cards(zone, managym::state::game_object::PlayerId(1))
            .count()
    };
    assert_eq!(count(ZoneType::Exile), 1);
    assert_eq!(count(ZoneType::Graveyard), 0);
}

/// Barrowgoyf and Pyrogoyf (CR 604.3 characteristic-defining ability): power is the
/// number of card types among cards in all graveyards, toughness one more.
mod goyfs {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, move_from_library, pin_library_top},
        inspect::{library, permanent_named, zone_of},
        play::{
            attack_with, choose_mode, enter_until_target, pass_until, select_card, settle,
            settle_targeting_opponent,
        },
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    #[test]
    fn size_counts_distinct_card_types_in_every_graveyard() {
        let mut s = five_color_setup(&[
            "Barrowgoyf",
            "Forest",
            "Forest",
            "Lightning Bolt",
            "Gray Ogre",
        ]);
        let goyf = s.force_permanent_on_battlefield(0, "Barrowgoyf");
        assert_eq!(s.game().characteristics(goyf).pt(), (0, 1));
        move_from_library(&mut s, 0, "Forest", ZoneType::Graveyard);
        move_from_library(&mut s, 1, "Forest", ZoneType::Graveyard);
        assert_eq!(s.game().characteristics(goyf).pt(), (1, 2));
        move_from_library(&mut s, 1, "Lightning Bolt", ZoneType::Graveyard);
        assert_eq!(s.game().characteristics(goyf).pt(), (2, 3));
    }

    /// Rulings 07f3da2ec3f4 / 62cd1de37504 (CR 205.2a): types count once each.
    #[test]
    fn an_artifact_creature_counts_two_types_and_a_second_adds_none() {
        for name in ["Barrowgoyf", "Pyrogoyf"] {
            let mut s = five_color_setup(&[name, "Juggernaut"]);
            let goyf = s.force_permanent_on_battlefield(0, name);
            assert_eq!(s.game().characteristics(goyf).pt(), (0, 1));
            move_from_library(&mut s, 0, "Juggernaut", ZoneType::Graveyard);
            assert_eq!(s.game().characteristics(goyf).pt(), (2, 3), "{name}");
            move_from_library(&mut s, 1, "Juggernaut", ZoneType::Graveyard);
            assert_eq!(s.game().characteristics(goyf).pt(), (2, 3), "{name}");
        }
    }

    /// Rulings c9256b8a113d / f8b96d12abcb (CR 604.3): the size is defined
    /// in every zone. A battlefield witness sums the goyf's own power and
    /// toughness while it sits in hand or in a graveyard.
    #[test]
    fn the_size_is_defined_in_hand_and_in_the_graveyard() {
        use crate::support::game::{clear_hand, force_new_card_in_hand, layer_fixture};
        use managym::state::{
            ability::{Aggregate, ObjectProperty, ObjectSelector},
            card::{CardType, CardTypes, PrintedCharacteristics, StaticAbility, StaticScope},
            effect::Modification,
        };
        for name in ["Barrowgoyf", "Pyrogoyf"] {
            for zone in [ZoneType::Hand, ZoneType::Graveyard] {
                let mut s = five_color_setup(&[name, "Gray Ogre", "Forest", "Lightning Bolt"]);
                clear_hand(&mut s, 0);
                clear_hand(&mut s, 1);
                let read = |property| ObjectSelector::Zone(zone).property(property, Aggregate::Sum);
                layer_fixture(
                    &mut s,
                    "Gray Ogre",
                    PrintedCharacteristics {
                        name: "Zone reader".into(),
                        types: CardTypes::new([CardType::Creature]),
                        statics: vec![StaticAbility::continuous(
                            StaticScope::This,
                            None,
                            vec![Modification::SetBasePt {
                                power: Some(read(ObjectProperty::Power)),
                                toughness: Some(read(ObjectProperty::Toughness)),
                            }],
                        )],
                        ..Default::default()
                    },
                );
                let reader = crate::support::inspect::permanent_named(&s, "Zone reader");
                if zone == ZoneType::Hand {
                    force_new_card_in_hand(&mut s, 0, name);
                } else {
                    move_from_library(&mut s, 0, name, ZoneType::Graveyard);
                }
                // A lone goyf in the graveyard counts its own creature type.
                let alone = if zone == ZoneType::Hand {
                    (0, 1)
                } else {
                    (1, 2)
                };
                assert_eq!(
                    s.game().characteristics(reader).pt(),
                    alone,
                    "{name} {zone:?}"
                );
                move_from_library(&mut s, 0, "Forest", ZoneType::Graveyard);
                let with_land = if zone == ZoneType::Hand {
                    (1, 2)
                } else {
                    (2, 3)
                };
                assert_eq!(
                    s.game().characteristics(reader).pt(),
                    with_land,
                    "{name} {zone:?}"
                );
            }
        }
    }

    /// Ruling b5e2a6579460 (CR 608.2h): if the entering Lhurgoyf leaves while
    /// the trigger is on the stack, use its power as it last existed.
    #[test]
    fn pyrogoyf_trigger_uses_the_last_known_power_of_a_departed_goyf() {
        use crate::support::{game::move_card, inspect::now, play::target_opponent};
        let mut s = five_color_setup(&["Pyrogoyf", "Tarmogoyf", "Forest", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Pyrogoyf");
        move_from_library(&mut s, 0, "Forest", ZoneType::Graveyard);
        move_from_library(&mut s, 1, "Lightning Bolt", ZoneType::Graveyard);
        let tarmogoyf = enter_until_target(&mut s, "Tarmogoyf");
        target_opponent(&mut s);
        // Leaving adds the creature type to the graveyards, so a live read
        // would be 3; the last-known power on the battlefield was 2.
        move_card(&mut s, tarmogoyf, ZoneType::Graveyard);
        let _ = now(&s, tarmogoyf);
        settle_targeting_opponent(&mut s);
        s.assert_life(1, 18);
    }

    #[test]
    fn barrowgoyf_mills_that_many_and_takes_a_milled_creature() {
        use crate::support::play::choose;
        use managym::agent::action::Action;
        for (mill, take, pt) in [
            (false, false, (2, 3)),
            (true, false, (4, 5)),
            (true, true, (3, 4)),
        ] {
            let mut s = five_color_setup(&["Barrowgoyf", "Bitterblossom", "Forest", "Gray Ogre"]);
            let goyf = s.force_permanent_on_battlefield(0, "Barrowgoyf");
            clear_summoning_sickness(&mut s, goyf);
            move_from_library(&mut s, 1, "Bitterblossom", ZoneType::Graveyard);
            let before = library(&s, 0).len();
            let milled = pin_library_top(&mut s, 0, &["Gray Ogre", "Forest"]);
            pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
            attack_with(&mut s, goyf);
            pass_until(&mut s, ActionSpaceKind::Modal);
            choose_mode(&mut s, usize::from(!mill));
            if mill {
                pass_until(&mut s, ActionSpaceKind::LookAndSelect);
                if take {
                    select_card(&mut s, milled[0]);
                } else {
                    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
                }
            }
            settle(&mut s);
            s.assert_life(1, 18);
            assert_eq!(library(&s, 0).len(), before - if mill { 2 } else { 0 });
            if mill {
                let zone = if take {
                    ZoneType::Hand
                } else {
                    ZoneType::Graveyard
                };
                assert_eq!(zone_of(&s, milled[0]), Some(zone));
                assert_eq!(zone_of(&s, milled[1]), Some(ZoneType::Graveyard));
            }
            assert_eq!(s.game().characteristics(goyf).pt(), pt);
        }
    }

    #[test]
    fn barrowgoyf_cannot_take_an_older_creature_after_milling_only_noncreatures() {
        let top = ["Lightning Bolt", "Forest", "Invasion of Gobakhan"];
        let mut s = five_color_setup(&[
            "Barrowgoyf",
            "Bitterblossom",
            "Gray Ogre",
            top[0],
            top[1],
            top[2],
        ]);
        let goyf = s.force_permanent_on_battlefield(0, "Barrowgoyf");
        clear_summoning_sickness(&mut s, goyf);
        move_from_library(&mut s, 1, "Bitterblossom", ZoneType::Graveyard);
        let older = move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        let milled = pin_library_top(&mut s, 0, &top);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, goyf);
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 0);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        settle(&mut s);
        s.assert_life(1, 17);
        for card in milled.into_iter().chain([older]) {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        }
        assert_eq!(s.game().characteristics(goyf).pt(), (6, 7));
    }

    #[test]
    fn pyrogoyf_reads_power_at_resolution_and_remembers_before_blink_or_death() {
        use crate::support::play::{activate, cast, pay_rest, target_opponent};
        use managym::state::game_object::Target;
        for response in ["Evolving Wilds", "Infernal Grasp", "Ephemerate"] {
            let mut s = five_color_setup(&[
                "Pyrogoyf",
                "Bitterblossom",
                "Evolving Wilds",
                "Infernal Grasp",
                "Ephemerate",
            ]);
            move_from_library(&mut s, 1, "Bitterblossom", ZoneType::Graveyard);
            let wilds = s.force_permanent_on_battlefield(0, "Evolving Wilds");
            cast(&mut s, "Pyrogoyf");
            pay_rest(&mut s);
            pass_until(&mut s, ActionSpaceKind::ChooseTarget);
            target_opponent(&mut s);
            let goyf = permanent_named(&s, "Pyrogoyf");
            assert_eq!(s.game().characteristics(goyf).pt(), (2, 3));
            if response != "Evolving Wilds" {
                cast(&mut s, response);
                assert!(s.choose_target(Target::Permanent(goyf)));
                pay_rest(&mut s);
                if response == "Infernal Grasp" {
                    settle(&mut s);
                    s.assert_life(1, 18);
                    assert!(s.battlefield_permanents_named(0, "Pyrogoyf").is_empty());
                    continue;
                }
                pass_until(&mut s, ActionSpaceKind::ChooseTarget);
                target_opponent(&mut s);
                assert_ne!(permanent_named(&s, "Pyrogoyf"), goyf);
            }
            // Fetch after the blink. Only the new object sees the extra land type.
            activate(&mut s, wilds, 0);
            settle(&mut s);
            s.assert_life(1, if response == "Ephemerate" { 15 } else { 17 });
        }
    }

    #[test]
    fn pyrogoyf_and_another_lhurgoyf_deal_damage_equal_to_their_power() {
        use crate::support::{inspect::permanent, play::enter_and_settle};
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&[
            "Pyrogoyf",
            "Tarmogoyf",
            "Forest",
            "Bitterblossom",
            "Juggernaut",
        ]);
        move_from_library(&mut s, 0, "Forest", ZoneType::Graveyard);
        move_from_library(&mut s, 1, "Bitterblossom", ZoneType::Graveyard);
        enter_until_target(&mut s, "Pyrogoyf");
        settle_targeting_opponent(&mut s);
        s.assert_life(1, 17);
        let pyro = permanent_named(&s, "Pyrogoyf");
        enter_until_target(&mut s, "Tarmogoyf");
        assert!(s.choose_target(Target::Permanent(pyro)));
        settle(&mut s);
        enter_and_settle(&mut s, "Juggernaut");
        assert_eq!(permanent(&s, pyro).damage, 3);
        s.assert_life(1, 17);
    }
}

/// Cast Bloodbraid Challenger (already castable) and pass until cascade's
/// reveal offers its hit above the Challenger on the stack.
fn cast_challenger_into_cascade(
    s: &mut crate::support::game::Scenario,
    challenger: managym::state::game_object::ObjectId,
    top: &[&str],
) -> Vec<managym::state::game_object::ObjectId> {
    use crate::support::{
        game::pin_top,
        play::{cast_card, pay_rest},
    };
    use managym::agent::action::ActionSpaceKind;
    let pinned = pin_top(s, top);
    cast_card(s, challenger);
    pay_rest(s);
    while s.action_space().kind == ActionSpaceKind::Priority
        && s.game().state.stack_objects.len() > 1
    {
        s.pass_priority();
    }
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    pinned
}

/// Cascade (CR 702.85a): the hit is cast free above the Challenger and
/// resolves first; the Challenger then enters with haste.
fn resolve_cascade_hit_then_challenger(
    s: &mut crate::support::game::Scenario,
    hit: managym::state::game_object::ObjectId,
) {
    use crate::support::{inspect::now, play::select_card};
    select_card(s, hit);
    assert_eq!(zone_of(s, now(s, hit)), Some(ZoneType::Stack));
    settle(s);
    assert_eq!(zone_of(s, now(s, hit)), Some(ZoneType::Battlefield));
    let on_battlefield = permanent_named(s, "Bloodbraid Challenger");
    assert!(s
        .game()
        .characteristics(on_battlefield)
        .keywords
        .has(managym::state::card::Keyword::Haste));
}

/// Cast from hand, Bloodbraid Challenger cascades past a land and a
/// mana-value-5 card to the first cheaper nonland card.
#[test]
fn bloodbraid_challenger_cascades_when_cast_from_hand() {
    use crate::support::game::move_to_hand;
    let mut s = five_color_setup(&["Bloodbraid Challenger", "Gray Ogre", "Forest"]);
    let challenger = move_to_hand(&mut s, "Bloodbraid Challenger");
    let pinned = cast_challenger_into_cascade(
        &mut s,
        challenger,
        &["Forest", "Bloodbraid Challenger", "Gray Ogre"],
    );
    for object in &pinned {
        assert_eq!(zone_of(&s, *object), Some(ZoneType::Exile));
    }
    resolve_cascade_hit_then_challenger(&mut s, pinned[2]);
}

/// Escape casts the Challenger from the graveyard, and it still cascades
/// (CR 702.85a: "when you cast this spell").
#[test]
fn bloodbraid_challenger_cascades_when_cast_with_escape() {
    use crate::support::{
        game::plant_in_graveyard,
        play::{castable, select_cost_cards},
    };
    let mut s = five_color_setup(&[
        "Bloodbraid Challenger",
        "Gray Ogre",
        "Hill Giant",
        "Llanowar Elves",
        "Forest",
    ]);
    let challenger = plant_in_graveyard(&mut s, 0, "Bloodbraid Challenger");
    for name in ["Gray Ogre", "Hill Giant", "Llanowar Elves"] {
        plant_in_graveyard(&mut s, 0, name);
    }
    assert!(castable(&mut s, challenger));
    let pinned = crate::support::game::pin_top(&mut s, &["Forest", "Gray Ogre"]);
    crate::support::play::cast_card(&mut s, challenger);
    select_cost_cards(&mut s);
    crate::support::play::pay_rest(&mut s);
    while s.action_space().kind == managym::agent::action::ActionSpaceKind::Priority
        && s.game().state.stack_objects.len() > 1
    {
        s.pass_priority();
    }
    assert_eq!(
        s.action_space().kind,
        managym::agent::action::ActionSpaceKind::LookAndSelect
    );
    resolve_cascade_hit_then_challenger(&mut s, pinned[1]);
}

/// Bloodbraid Challenger has haste and escape: it needs three other cards to
/// exile from the graveyard, and casting it that way exiles them.
#[test]
fn bloodbraid_challenger_escapes_by_exiling_three_other_cards() {
    use crate::support::{
        game::plant_in_graveyard,
        play::{cast_card, castable, pay_rest, select_cost_cards},
    };
    let mut s = five_color_setup(&[
        "Bloodbraid Challenger",
        "Gray Ogre",
        "Hill Giant",
        "Llanowar Elves",
    ]);
    let challenger = plant_in_graveyard(&mut s, 0, "Bloodbraid Challenger");
    let fodder = ["Gray Ogre", "Hill Giant"].map(|name| plant_in_graveyard(&mut s, 0, name));
    assert!(
        !castable(&mut s, challenger),
        "two other cards are not enough"
    );
    let third = plant_in_graveyard(&mut s, 0, "Llanowar Elves");
    assert!(castable(&mut s, challenger));
    cast_card(&mut s, challenger);
    select_cost_cards(&mut s);
    pay_rest(&mut s);
    for card in fodder.into_iter().chain([third]) {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }
}

const SATYA: &str = "Satya, Aetherflux Genius";

fn energy_of(s: &Scenario, player: usize) -> i32 {
    s.game().state.players[player]
        .counters
        .get(managym::state::permanent::CounterKind::Energy)
}

fn satya_attacks(copied: &str, energy: i32) -> (Scenario, PermanentId) {
    use crate::support::play::attack_with;
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[SATYA, copied]);
    s.game_mut().state.players[0]
        .counters
        .change(managym::state::permanent::CounterKind::Energy, energy);
    let satya = s.force_permanent_on_battlefield(0, SATYA);
    clear_summoning_sickness(&mut s, satya);
    let other = s.force_permanent_on_battlefield(0, copied);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, satya);
    assert!(s.choose_target(Target::Permanent(other)));
    settle(&mut s);
    let creatures = s.battlefield_permanents_named(0, copied);
    assert_eq!(creatures.len(), 2);
    let token = *creatures.iter().find(|&&id| id != other).unwrap();
    (s, token)
}

/// CR 118.5, 608.2h. Even a zero-energy payment can be declined.
#[test]
fn satya_keeps_the_copy_only_when_its_mana_value_in_energy_is_paid() {
    for (name, starting_energy, pay, remaining) in [
        ("Gray Ogre", 1, true, 0),
        ("Gray Ogre", 1, false, 3),
        ("Dryad Arbor", 0, true, 2),
        ("Dryad Arbor", 0, false, 2),
    ] {
        let (mut s, token) = satya_attacks(name, starting_energy);
        assert_eq!(energy_of(&s, 0), starting_energy + 2);
        s.advance_to_active_step(0, StepKind::End);
        s.pass_priority();
        s.pass_priority();
        let context = s.game().decision_context(PlayerId(0)).unwrap();
        assert_eq!(context.life_cost, None, "an energy payment is not life");
        let labels = crate::support::inspect::offer_labels(&s);
        assert!(labels.len() >= 2, "pay or decline: {labels:?}");
        s.step_action(if pay { 0 } else { labels.len() - 1 });
        settle(&mut s);
        let creatures = s.battlefield_permanents_named(0, name);
        assert_eq!(creatures.contains(&token), pay, "{name} labels={labels:?}");
        assert_eq!(creatures.len(), if pay { 2 } else { 1 });
        assert_eq!(energy_of(&s, 0), remaining);
    }
}

#[test]
fn satya_without_a_target_still_gets_energy() {
    use crate::support::play::attack_with;
    let mut s = five_color_setup(&[SATYA]);
    let satya = s.force_permanent_on_battlefield(0, SATYA);
    clear_summoning_sickness(&mut s, satya);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, satya);
    settle(&mut s);
    assert_eq!(energy_of(&s, 0), 2);
    assert_eq!(s.battlefield_permanents_named(0, SATYA).len(), 1);
    s.advance_to_active_step(0, StepKind::End);
    s.pass_priority();
    s.pass_priority();
    assert_eq!(energy_of(&s, 0), 2);
    assert_eq!(s.battlefield_permanents_named(0, SATYA).len(), 1);
}

/// The token copies only what was printed: its enters-the-battlefield ability triggers, and
/// the original's counters are not copied (CR 707.2).
#[test]
fn satya_token_triggers_enters_abilities_and_copies_no_counters() {
    use crate::support::{game::set_counters, play::attack_with};
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};
    let mut s = five_color_setup(&[SATYA, "Wall of Omens"]);
    let satya = s.force_permanent_on_battlefield(0, SATYA);
    clear_summoning_sickness(&mut s, satya);
    let wall = s.force_permanent_on_battlefield(0, "Wall of Omens");
    set_counters(&mut s, wall, CounterKind::PlusOnePlusOne, 3);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    let hand = s.zone_size(0, ZoneType::Hand);
    attack_with(&mut s, satya);
    assert!(s.choose_target(Target::Permanent(wall)));
    settle(&mut s);
    assert_eq!(
        s.zone_size(0, ZoneType::Hand),
        hand + 1,
        "the token's ETB drew a card"
    );
    let walls = s.battlefield_permanents_named(0, "Wall of Omens");
    assert_eq!(walls.len(), 2);
    let token = *walls.iter().find(|&&w| w != wall).unwrap();
    assert_eq!(s.game().characteristics(token).pt(), (0, 4));
    assert_eq!(s.game().characteristics(wall).pt(), (3, 7));
}

/// The controller chooses what the token attacks as it is created; it need not be what
/// Satya attacks.
#[test]
fn satya_token_may_attack_a_planeswalker_while_satya_attacks_the_player() {
    use crate::support::{game::set_counters, inspect::counters_of, play::attack_with};
    use managym::state::{game_object::Target, permanent::CounterKind};
    let mut s = five_color_setup(&[SATYA, "Gray Ogre", "Nissa, Who Shakes the World"]);
    let satya = s.force_permanent_on_battlefield(0, SATYA);
    clear_summoning_sickness(&mut s, satya);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let walker = s.force_permanent_on_battlefield(1, "Nissa, Who Shakes the World");
    set_counters(&mut s, walker, CounterKind::Loyalty, 5);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, satya);
    assert!(s.choose_target(Target::Permanent(ogre)));
    crate::support::play::resolve_top(&mut s);
    assert!(crate::support::inspect::offer_labels(&s)
        .iter()
        .any(|label| label.starts_with("Attack Seat 2")));
    s.step_action(1);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(
        counters_of(&s, walker, CounterKind::Loyalty),
        3,
        "the token hit the planeswalker"
    );
    assert!(s.life(1) < 20, "Satya hit the player");
}

/// Chatterfang ruling: the added Squirrel is affected by what applies to the original token,
/// so Satya's delayed sacrifice takes it too when the energy payment is declined.
#[test]
fn satya_with_chatterfang_sacrifices_the_added_squirrel_with_the_copy() {
    use crate::support::play::attack_with;
    use managym::state::game_object::Target;
    const CHATTERFANG: &str = "Chatterfang, Squirrel General";
    let mut s = five_color_setup(&[SATYA, CHATTERFANG, "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, CHATTERFANG);
    let satya = s.force_permanent_on_battlefield(0, SATYA);
    clear_summoning_sickness(&mut s, satya);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, satya);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 2);
    assert_eq!(s.battlefield_permanents_named(0, "Squirrel Token").len(), 1);
    s.advance_to_active_step(0, StepKind::End);
    s.pass_priority();
    s.pass_priority();
    let labels = crate::support::inspect::offer_labels(&s);
    s.step_action(labels.len() - 1);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert!(s
        .battlefield_permanents_named(0, "Squirrel Token")
        .is_empty());
}

/// CR 608.2h: if the copy left the battlefield before the end step, the delayed
/// trigger still reads its last-known mana value and offers the energy payment
/// when affordable; either choice leaves nothing to sacrifice.
#[test]
fn satya_departed_copy_still_offers_last_known_energy_payment_at_end_step() {
    use crate::support::play::{move_and_settle, resolve_everything};
    use managym::state::zone::ZoneType;
    // With 3 energy available (1 starting + 2 from attack) against Gray Ogre's
    // last-known mana value of 3, both paying and declining are offered.
    for (pay, remaining) in [(true, 0), (false, 3)] {
        let (mut s, token) = satya_attacks("Gray Ogre", 1);
        let object = card_of(&s, token);
        move_and_settle(&mut s, object, ZoneType::Graveyard);
        s.advance_to_active_step(0, StepKind::End);
        s.pass_priority();
        s.pass_priority();
        let labels = crate::support::inspect::offer_labels(&s);
        assert!(labels.len() >= 2, "pay or decline: {labels:?}");
        s.step_action(if pay { 0 } else { labels.len() - 1 });
        settle(&mut s);
        assert_eq!(energy_of(&s, 0), remaining, "pay={pay} labels={labels:?}");
        assert_eq!(s.battlefield_permanents_named(0, SATYA).len(), 1);
    }

    // With only 2 energy against last-known mana value 3, payment cannot be
    // made and the trigger resolves without spending energy.
    let (mut s, token) = satya_attacks("Gray Ogre", 0);
    let object = card_of(&s, token);
    move_and_settle(&mut s, object, ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::End);
    s.pass_priority();
    s.pass_priority();
    resolve_everything(&mut s);
    assert_eq!(energy_of(&s, 0), 2);
    assert_eq!(s.battlefield_permanents_named(0, SATYA).len(), 1);
}
