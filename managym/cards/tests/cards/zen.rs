//! Tests for cards filed in `src/zen.rs`, in card order.

use crate::support::game::move_card;
use crate::support::{
    game::five_color_setup,
    inspect::{card_of, counters, library_card, permanent_named},
    play::{activate_first, choose, play_and_settle, settle, spend_colorless},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    state::{
        game_object::{ObjectId, PlayerId},
        zone::ZoneType,
    },
};

#[test]
fn lotus_cobra_landfall_gives_opponent_priority_before_producing_mana() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{choose_mode, play_land},
    };
    use managym::state::{
        mana::{Color, Mana},
        stack_object::StackObject,
    };

    let mut s = five_color_unfunded_setup(&["Lotus Cobra"]);
    s.force_permanent_on_battlefield(0, "Lotus Cobra");
    play_land(&mut s, "Forest");
    assert!(matches!(
        s.game().state.stack_objects.as_slice(),
        [StackObject::TriggeredAbility(_)]
    ));
    s.pass_priority();
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    s.pass_priority();
    choose_mode(&mut s, Color::Blue as usize);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("U"));
    assert!(s.game().state.stack_objects.is_empty());
}

#[test]
fn landfall_creates_resources_and_counters() {
    let mut s = five_color_setup(&[
        "Sazh's Chocobo",
        "Tireless Tracker",
        "Lotus Cobra",
        "Tireless Provisioner",
    ]);
    for name in [
        "Sazh's Chocobo",
        "Tireless Tracker",
        "Lotus Cobra",
        "Tireless Provisioner",
    ] {
        play_and_settle(&mut s, name);
    }
    // The Cobra's color and Provisioner's token are separate resolution choices.
    let land = library_card(&s, 0, "Forest");
    move_card(&mut s, land, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    for _ in 0..20 {
        if s.action_space().kind == ActionSpaceKind::Modal {
            choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
        } else if s.action_space().kind == ActionSpaceKind::OrderTriggers {
            s.step_action(0);
        } else if s.game().state.stack_objects.is_empty()
            && s.action_space().kind == ActionSpaceKind::Priority
        {
            break;
        } else {
            s.pass_priority();
        }
    }
    assert_eq!(counters(&s, permanent_named(&s, "Sazh's Chocobo")), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
    let clue = permanent_named(&s, "Clue Token");
    activate_first(&mut s, clue);
    settle(&mut s);
    assert_eq!(counters(&s, permanent_named(&s, "Tireless Tracker")), 1);
}

#[test]
fn beastmaster_ascension_collects_quest_counters_and_pumps_at_seven() {
    use crate::support::{
        game::{clear_summoning_sickness, set_counters},
        inspect::counters_of,
        play::{attack_with, choose, pass_until, resolve_everything},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::permanent::CounterKind,
    };
    let mut s = five_color_setup(&["Beastmaster Ascension", "Gray Ogre"]);
    let ascension = s.force_permanent_on_battlefield(0, "Beastmaster Ascension");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, ogre);
    for _ in 0..8 {
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::ChooseMode { mode: 0, .. }))
        {
            break;
        }
        s.pass_priority();
    }
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, ascension, CounterKind::Quest), 1);
    assert_eq!(s.game().characteristics(ogre).power, 2);
    set_counters(&mut s, ascension, CounterKind::Quest, 7);
    let view = s.game().characteristics(ogre);
    assert_eq!((view.power, view.toughness), (7, 7));
}

#[test]
fn beastmaster_ascension_triggers_once_for_each_attacker() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::counters_of,
        play::{choose, pass_until, resolve_everything},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::permanent::CounterKind,
    };
    let mut s = five_color_setup(&["Beastmaster Ascension", "Gray Ogre"]);
    let ascension = s.force_permanent_on_battlefield(0, "Beastmaster Ascension");
    let ogres = [
        s.force_permanent_on_battlefield(0, "Gray Ogre"),
        s.force_permanent_on_battlefield(0, "Gray Ogre"),
    ];
    for ogre in ogres {
        clear_summoning_sickness(&mut s, ogre);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    s.declare_attack();
    s.declare_attack();
    let mut paid = 0;
    for _ in 0..16 {
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::ChooseMode { mode: 0, .. }))
        {
            choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
            paid += 1;
        } else if s.game().state.stack_objects.is_empty() && paid > 0 {
            break;
        } else if s.action_space().kind == ActionSpaceKind::OrderTriggers {
            // Two attackers put two of its triggers on the stack at once.
            s.step_action(0);
        } else {
            s.pass_priority();
        }
    }
    resolve_everything(&mut s);
    assert_eq!(paid, 2);
    assert_eq!(counters_of(&s, ascension, CounterKind::Quest), 2);
}

#[test]
fn valakut_deals_three_when_a_sixth_mountain_enters() {
    use crate::support::play::choose;
    use managym::{
        agent::action::Action,
        state::game_object::{PlayerId, Target},
    };
    for others in [4, 5] {
        let mut s = five_color_setup(&["Valakut, the Molten Pinnacle"]);
        s.force_permanent_on_battlefield(0, "Valakut, the Molten Pinnacle");
        for _ in 0..others {
            s.force_permanent_on_battlefield(0, "Mountain");
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        let id = crate::support::inspect::library_card(&s, 0, "Mountain");
        move_card(&mut s, id, managym::state::zone::ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        for _ in 0..8 {
            let space = s.action_space();
            if space
                .actions
                .iter()
                .any(|a| matches!(a, Action::ChooseTarget { .. }))
            {
                assert!(s.choose_target(Target::Player(PlayerId(1))));
            } else if space
                .actions
                .iter()
                .any(|a| matches!(a, Action::ChooseMode { mode: 0, .. }))
            {
                choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
            } else if s.game().state.stack_objects.is_empty()
                && s.game().state.pending_triggers.is_empty()
            {
                break;
            } else {
                s.pass_priority();
            }
        }
        s.assert_life(1, if others == 5 { 17 } else { 20 });
    }
    let (mut s, _, others) = valakut_trigger_waiting();
    move_card(&mut s, others[0], ZoneType::Hand);
    settle_valakut(&mut s);
    s.assert_life(1, 20);
}

#[test]
fn valakut_chooses_its_target_before_asking_to_deal_damage() {
    use crate::support::play::{choose, pass_until};
    use managym::agent::action::{Action, ActionSpaceKind};

    let (mut s, _, _) = valakut_trigger_waiting();
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose(&mut s, |action| {
        matches!(action, Action::ChooseMode { mode: 1, .. })
    });
    settle_valakut(&mut s);
    s.assert_life(1, 20);
}

/// Resolve Valakut triggers aimed at player 1, accepting each "you may".
fn settle_valakut(s: &mut crate::support::game::Scenario) {
    use crate::support::play::choose;
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::game_object::Target,
    };
    for _ in 0..80 {
        let space = s.action_space();
        if space
            .actions
            .iter()
            .any(|a| matches!(a, Action::ChooseTarget { .. }))
        {
            assert!(s.choose_target(Target::Player(PlayerId(1))));
        } else if space
            .actions
            .iter()
            .any(|a| matches!(a, Action::ChooseMode { mode: 0, .. }))
        {
            choose(s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
        } else if space.kind == ActionSpaceKind::OrderTriggers {
            s.step_action(0);
        } else if s.game().state.stack_objects.is_empty()
            && s.game().state.pending_triggers.is_empty()
        {
            return;
        } else {
            s.pass_priority();
        }
    }
    panic!("Valakut triggers did not settle");
}

/// Valakut, five other Mountains and a sixth entering, with its trigger on the
/// stack aimed at player 1. Returns the entering Mountain and the others.
fn valakut_trigger_waiting() -> (crate::support::game::Scenario, ObjectId, Vec<ObjectId>) {
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Valakut, the Molten Pinnacle"]);
    s.force_permanent_on_battlefield(0, "Valakut, the Molten Pinnacle");
    let others = (0..5)
        .map(|_| {
            let mountain = s.force_permanent_on_battlefield(0, "Mountain");
            card_of(&s, mountain)
        })
        .collect();
    let entering = library_card(&s, 0, "Mountain");
    let entering = move_card(&mut s, entering, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    for _ in 0..4 {
        if s.choose_target(Target::Player(PlayerId(1))) {
            break;
        }
        s.pass_priority();
    }
    assert_eq!(s.game().state.stack_objects.len(), 1);
    (s, entering, others)
}

/// The intervening "if" counts Mountains other than the one that entered, so
/// it still holds on resolution after that Mountain has left the battlefield.
#[test]
fn valakut_resolves_after_the_entering_mountain_leaves() {
    let (mut s, entering, _) = valakut_trigger_waiting();
    let entering = move_card(&mut s, entering, ZoneType::Hand);
    settle_valakut(&mut s);
    assert_eq!(
        crate::support::inspect::zone_of(&s, entering),
        Some(ZoneType::Hand)
    );
    s.assert_life(1, 17);
}

/// The intervening "if" is checked again on resolution: when one of the five
/// other Mountains leaves, four others remain and the trigger does nothing.
#[test]
fn valakut_does_nothing_after_another_mountain_leaves() {
    let (mut s, _, others) = valakut_trigger_waiting();
    move_card(&mut s, others[0], ZoneType::Hand);
    settle_valakut(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Mountain").len(), 5);
    s.assert_life(1, 20);
}

/// Six Mountains enter together and one returns to hand before the triggers
/// resolve. Only the departed Mountain's trigger still sees five others; each
/// remaining trigger excludes its own Mountain and sees four.
#[test]
fn valakut_counts_five_others_for_only_the_departed_mountain() {
    use crate::support::{game::plant_in_graveyard, play::cast};
    use managym::state::game_object::Target;
    let valakut = "Valakut, the Molten Pinnacle";
    let mut s = five_color_setup(&[valakut, "Splendid Reclamation"]);
    for _ in 0..6 {
        plant_in_graveyard(&mut s, 0, "Mountain");
    }
    s.force_permanent_on_battlefield(0, valakut);
    cast(&mut s, "Splendid Reclamation");
    spend_colorless(&mut s);
    for _ in 0..80 {
        let space = s.action_space();
        if space
            .actions
            .iter()
            .any(|a| matches!(a, Action::ChooseTarget { .. }))
        {
            assert!(s.choose_target(Target::Player(PlayerId(1))));
        } else if space.kind == ActionSpaceKind::OrderTriggers {
            s.step_action(0);
        } else if s.game().state.stack_objects.len() == 6
            && s.game().state.pending_triggers.is_empty()
        {
            break;
        } else {
            s.pass_priority();
        }
    }
    assert_eq!(s.game().state.stack_objects.len(), 6);
    let departed = s.battlefield_permanents_named(0, "Mountain")[0];
    let departed = card_of(&s, departed);
    move_card(&mut s, departed, ZoneType::Hand);
    settle_valakut(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Mountain").len(), 5);
    s.assert_life(1, 17);
}

/// Energybending makes Valakut a Mountain, so with four Mountains beside it a
/// fifth entering sees five others.
#[test]
fn valakut_counts_itself_when_it_is_a_mountain() {
    use crate::support::{game::five_color_unfunded_setup, play::cast};
    let valakut = "Valakut, the Molten Pinnacle";
    let mut s = five_color_unfunded_setup(&[valakut, "Energybending"]);
    s.force_permanent_on_battlefield(0, valakut);
    for _ in 0..4 {
        s.force_permanent_on_battlefield(0, "Mountain");
    }
    s.set_player_mana_pool(0, "2");
    cast(&mut s, "Energybending");
    settle(&mut s);
    let mountain = library_card(&s, 0, "Mountain");
    move_card(&mut s, mountain, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    settle_valakut(&mut s);
    s.assert_life(1, 17);
}

/// Six Mountains entering at once each see the other five, so each of the
/// six Valakut triggers deals 3. A Valakut entering with them sees them
/// enter, and nonbasic Mountains count like basic ones.
#[test]
fn valakut_triggers_for_each_of_six_mountains_entering_together() {
    use crate::support::{game::plant_in_graveyard, play::cast};
    let valakut = "Valakut, the Molten Pinnacle";
    let lonely = "The Lonely Mountain";
    let arms: [(&[&str], bool); 3] = [
        (&["Mountain"; 6], false),
        (&["Mountain"; 6], true),
        (
            &["Mountain", "Mountain", "Mountain", lonely, lonely, lonely],
            true,
        ),
    ];
    for (lands, valakut_returns) in arms {
        let mut s = five_color_setup(&[valakut, lonely, "Splendid Reclamation"]);
        for land in lands {
            plant_in_graveyard(&mut s, 0, land);
        }
        if valakut_returns {
            plant_in_graveyard(&mut s, 0, valakut);
        } else {
            s.force_permanent_on_battlefield(0, valakut);
        }
        cast(&mut s, "Splendid Reclamation");
        spend_colorless(&mut s);
        settle_valakut(&mut s);
        let mountains = lands.iter().filter(|land| **land == "Mountain").count();
        assert_eq!(
            s.battlefield_permanents_named(0, "Mountain").len(),
            mountains
        );
        assert_eq!(s.battlefield_permanents_named(0, valakut).len(), 1);
        s.assert_life(1, 2);
    }
}

/// Drive the stack to rest, answering each optional trigger with `accept`.
fn settle_choosing(s: &mut crate::support::game::Scenario, accept: bool) {
    use managym::agent::action::ActionSpaceKind;
    for _ in 0..40 {
        let space = s.action_space();
        if space.kind == ActionSpaceKind::Priority
            && s.game().state.stack_objects.is_empty()
            && s.game().state.pending_triggers.is_empty()
        {
            return;
        }
        match space.kind {
            ActionSpaceKind::Modal => crate::support::play::choose_mode(s, usize::from(!accept)),
            ActionSpaceKind::OrderTriggers => s.step_action(0),
            _ => s.pass_priority(),
        }
    }
    panic!("stack did not settle");
}

#[test]
fn bloodchief_ascension_counts_life_lost_this_turn_at_each_end_step() {
    use crate::support::{inspect::counters_of, play::cast};
    use managym::{
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
        },
    };
    for (strike, expected) in [(false, 0), (true, 1)] {
        let mut s = five_color_setup(&["Bloodchief Ascension", "Lightning Strike"]);
        if strike {
            cast(&mut s, "Lightning Strike");
            assert!(s.choose_target(Target::Player(PlayerId(1))));
            spend_colorless(&mut s);
            settle_choosing(&mut s, true);
            assert_eq!(s.game().state.turn.history[1].life_lost, 3);
        }
        let ascension = s.force_permanent_on_battlefield(0, "Bloodchief Ascension");
        s.advance_to_active_step(0, StepKind::End);
        if strike {
            assert_eq!(s.game().state.stack_objects.len(), 1);
        } else {
            assert!(s.game().state.stack_objects.is_empty());
        }
        settle_choosing(&mut s, true);
        assert_eq!(
            counters_of(&s, ascension, CounterKind::Quest),
            expected,
            "opponent struck: {strike}"
        );
    }
}

#[test]
fn bloodchief_ascension_drains_for_each_card_put_into_an_opponents_graveyard() {
    use crate::support::{
        game::{move_from_library, set_counters},
        inspect::counters_of,
    };
    use managym::state::permanent::CounterKind;
    for (quests, accept, drained) in [(3, true, true), (3, false, false), (2, true, false)] {
        let mut s = five_color_setup(&["Bloodchief Ascension", "Gray Ogre"]);
        let ascension = s.force_permanent_on_battlefield(0, "Bloodchief Ascension");
        set_counters(&mut s, ascension, CounterKind::Quest, quests);
        s.game_mut().scenario_refresh_priority().unwrap();
        let (mine, theirs) = (s.life(0), s.life(1));
        // A card of the Ascension's controller triggers nothing.
        move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        move_from_library(&mut s, 1, "Gray Ogre", ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        settle_choosing(&mut s, accept);
        let delta = if drained { 2 } else { 0 };
        assert_eq!((s.life(0), s.life(1)), (mine + delta, theirs - delta));
        assert_eq!(counters_of(&s, ascension, CounterKind::Quest), quests);
    }
}

/// Burst Lightning deals 2, or 4 when its {4} kicker was paid; the receipt
/// holds the kicker mana.
// Release notes: fdn/kicker #1–2, #6 (CR 702.33a, 702.33d, 601.2f)
#[test]
fn burst_lightning_deals_four_only_when_kicked() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_lands, force_new_card_in_hand},
        inspect::top_spell,
        play::{cast_card, choose, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{
            game_object::{PlayerId, Target},
            player::ManaPayment,
        },
    };
    for kicked in [false, true] {
        let mut s = five_color_unfunded_setup(&[
            "Burst Lightning",
            "Thalia, Guardian of Thraben",
            "Archmage of Runes",
        ]);
        force_lands(&mut s, 0, "Mountain", 9);
        s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
        for _ in 0..2 {
            s.force_permanent_on_battlefield(0, "Archmage of Runes");
        }
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let burst = force_new_card_in_hand(&mut s, 0, "Burst Lightning");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, burst);
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        choose(&mut s, |a| {
            if kicked {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        let spell = top_spell(&s);
        assert_eq!(spell.announced_costs.was_kicked(), kicked);
        assert_eq!(spell.spent.total(), if kicked { 4 } else { 1 });
        assert_eq!(s.game().state[spell.object].mana_value_with_x(spell.x), 1);
        settle(&mut s);
        s.assert_life(1, if kicked { 16 } else { 18 });
    }
}

/// Into the Roil returns a nonland permanent to its owner's hand and draws a
/// card only when kicked; a land is no target.
#[test]
fn into_the_roil_bounces_a_nonland_permanent_and_draws_only_when_kicked() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_lands, force_new_card_in_hand},
        inspect::{card_of, has_action, zone_of},
        play::{cast_card, choose, settle},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, player::ManaPayment, zone::ZoneType},
    };
    for kicked in [false, true] {
        let mut s = five_color_unfunded_setup(&["Into the Roil", "Gray Ogre"]);
        force_lands(&mut s, 0, "Island", 4);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        let plains = s.force_permanent_on_battlefield(1, "Plains");
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let roil = force_new_card_in_hand(&mut s, 0, "Into the Roil");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, roil);
        choose(&mut s, |a| {
            if kicked {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        assert!(!has_action(&s, |a| {
            matches!(a, Action::ChooseTarget { target: Target::Permanent(land), .. } if *land == plains)
        }));
        assert!(s.choose_target(Target::Permanent(ogre)));
        let hand = s.zone_size(0, ZoneType::Hand);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Hand));
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            hand + usize::from(kicked),
            "kicked {kicked}"
        );
    }
}

/// Expedition Map pays {2}, its tap and itself for any land card, nonbasic
/// included, put into its controller's hand.
#[test]
fn expedition_map_sacrifices_itself_for_any_land_into_hand() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_lands},
        inspect::{card_of, has_action, library_card, zone_of},
        play::{activate, pass_until, select_card, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{player::ManaPayment, zone::ZoneType},
    };
    let mut s = five_color_unfunded_setup(&["Expedition Map", "Rumble Arena", "Gray Ogre"]);
    let map = s.force_permanent_on_battlefield(0, "Expedition Map");
    let map_card = card_of(&s, map);
    force_lands(&mut s, 0, "Mountain", 2);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    activate(&mut s, map, 0);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    assert_eq!(zone_of(&s, map_card), Some(ZoneType::Graveyard));
    let arena = library_card(&s, 0, "Rumble Arena");
    let ogre = library_card(&s, 0, "Gray Ogre");
    assert!(!has_action(
        &s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == ogre)
    ));
    select_card(&mut s, arena);
    settle(&mut s);
    assert_eq!(zone_of(&s, arena), Some(ZoneType::Hand));
}

#[test]
fn kicked_into_the_roil_does_not_draw_if_the_target_is_gone() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, hand, zone_of},
        play::{cast, choose, settle, spend_colorless},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Into the Roil", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let spell = cast(&mut s, "Into the Roil");
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    assert!(crate::support::inspect::top_spell(&s)
        .announced_costs
        .was_kicked());
    let opening = hand(&s, 0).len();
    let object = card_of(&s, ogre);
    move_card(&mut s, object, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Graveyard));
    assert_eq!(hand(&s, 0).len(), opening);
}

#[test]
fn token_producer_rampaging_baloths() {
    use crate::support::{game::five_color_setup, play::enter_and_settle};
    let mut s = five_color_setup(&["Rampaging Baloths"]);
    enter_and_settle(&mut s, "Rampaging Baloths");
    enter_and_settle(&mut s, "Forest");
    crate::assert_creature_tokens(
        &s,
        "Beast",
        1,
        (4, 4),
        &[managym::state::mana::Color::Green],
        &[],
    );
}

#[test]
fn printed_creature_vampire_nighthawk() {
    use managym::state::card::Keyword;
    crate::printed_creature_combat(
        "Vampire Nighthawk",
        2,
        3,
        &[Keyword::Deathtouch, Keyword::Flying, Keyword::Lifelink],
    );
}

#[test]
fn foundations_spell_day_of_judgment() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{card_of, counters_of, zone_of};
    use crate::support::play::{cast, settle};
    use managym::state::permanent::CounterKind;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&[
        "Day of Judgment",
        "Gray Ogre",
        "Hill Giant",
        "Beifong's Bounty Hunters",
    ]);
    let hunters = s.force_permanent_on_battlefield(0, "Beifong's Bounty Hunters");
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
    let victims = [card_of(&s, hunters), card_of(&s, mine), card_of(&s, theirs)];
    cast(&mut s, "Day of Judgment");
    settle(&mut s);
    // The dying Hunters see both their own four power and the Ogre's two.
    assert_eq!(counters_of(&s, forest, CounterKind::PlusOnePlusOne), 6);
    for victim in victims {
        assert_eq!(zone_of(&s, victim), Some(ZoneType::Graveyard));
    }
}

#[test]
fn foundations_5d_adventuring_gear() {
    use crate::support::game::{five_color_setup, move_card};
    use crate::support::inspect::card_of;
    use crate::support::play::{activate, play_land, settle};
    use managym::flow::turn::StepKind;
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Adventuring Gear", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let gear = s.force_permanent_on_battlefield(0, "Adventuring Gear");
    s.set_player_mana_pool(0, "1");
    activate(&mut s, gear, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    play_land(&mut s, "Forest");
    assert_eq!(s.game().state.stack_objects.len(), 1);
    let mut moved = s.clone();
    let new_wearer = card_of(&moved, giant);
    moved.game_mut().state.permanents[gear]
        .as_mut()
        .unwrap()
        .attached_to = Some(managym::state::game_object::AttachmentTarget::Permanent(
        new_wearer,
    ));
    let mut gone = moved.clone();
    let source = card_of(&gone, gear);
    move_card(&mut gone, source, ZoneType::Graveyard);
    let mut unattached = s.clone();
    unattached.game_mut().state.permanents[gear]
        .as_mut()
        .unwrap()
        .attached_to = None;
    move_card(&mut unattached, source, ZoneType::Graveyard);
    let after_resolution = s.clone();
    for (branch, old, new) in [
        (&mut s, 4, 3),
        (&mut moved, 2, 5),
        (&mut gone, 2, 5),
        (&mut unattached, 2, 3),
    ] {
        settle(branch);
        assert_eq!(branch.game().characteristics(ogre).power, old);
        assert_eq!(branch.game().characteristics(giant).power, new);
        branch.advance_to_active_step(1, StepKind::Main);
        assert_eq!(branch.game().characteristics(giant).power, 3);
    }
    let mut s = after_resolution;
    settle(&mut s);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, gear, 0);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));
    assert_eq!(s.game().characteristics(giant).pt(), (3, 3));
    let source = card_of(&s, gear);
    move_card(&mut s, source, ZoneType::Graveyard);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));
}

#[test]
fn gatekeeper_of_malakir_triggers_only_when_kicked() {
    use crate::support::game::{five_color_setup, move_to_hand};
    use crate::support::play::{cast_card, choose, pass_until, settle, target_opponent};
    use managym::agent::action::{Action, ActionSpaceKind};

    for kicked in [false, true] {
        let mut s = five_color_setup(&["Gatekeeper of Malakir", "Gray Ogre"]);
        let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = move_to_hand(&mut s, "Gatekeeper of Malakir");
        cast_card(&mut s, card);
        if kicked {
            choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
            pass_until(&mut s, ActionSpaceKind::ChooseTarget);
            target_opponent(&mut s);
            settle(&mut s);
            assert!(s.game().state.permanents[foe].is_none());
        } else {
            choose(&mut s, |action| matches!(action, Action::Decline { .. }));
            settle(&mut s);
            assert!(s.game().state.permanents[foe].is_some());
        }
    }
}

#[test]
fn goblin_bushwhacker_only_pumps_creatures_present_when_the_kicked_trigger_resolves() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{keywords, permanent_of, top_spell},
        play::{attack_with_group, cast, cast_card, resolve_top},
    };
    use managym::{
        agent::action::ActionType,
        flow::turn::StepKind,
        state::{card::Keyword, game_object::Target},
    };

    let mut s = five_color_unfunded_setup(&[
        "Goblin Bushwhacker",
        "Gray Ogre",
        "Lightning Bolt",
        "Embercleave",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let opponent = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "RR");
    let card = cast(&mut s, "Goblin Bushwhacker");
    assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);

    let mut unkicked = s.clone();
    assert!(unkicked.take_action_by_type(ActionType::DeclineChoice));
    resolve_top(&mut unkicked);
    assert!(unkicked.game().state.stack_objects.is_empty());
    let plain = permanent_of(&unkicked, card).unwrap();
    assert_eq!(unkicked.game().characteristics(plain).pt(), (1, 1));
    assert!(!keywords(&unkicked, plain).has(Keyword::Haste));

    assert!(s.take_action_by_type(ActionType::PayCost));
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    resolve_top(&mut s);
    let goblin = permanent_of(&s, card).unwrap();
    assert_eq!(s.game().characteristics(goblin).pt(), (1, 1));

    let mut removal = s.clone();
    let bolt = force_new_card_in_hand(&mut removal, 1, "Lightning Bolt");
    removal.set_player_mana_pool(1, "R");
    removal.pass_priority();
    cast_card(&mut removal, bolt);
    assert!(removal.choose_target(Target::Permanent(goblin)));
    settle(&mut removal);
    assert!(permanent_of(&removal, card).is_none());
    assert_eq!(removal.game().characteristics(ogre).pt(), (3, 2));
    assert!(keywords(&removal, ogre).has(Keyword::Haste));

    settle(&mut s);
    let late = s.force_permanent_on_battlefield(0, "Gray Ogre");
    for (id, pt, haste) in [
        (goblin, (2, 1), true),
        (ogre, (3, 2), true),
        (late, (2, 2), false),
        (opponent, (2, 2), false),
    ] {
        assert_eq!(s.game().characteristics(id).pt(), pt);
        assert_eq!(keywords(&s, id).has(Keyword::Haste), haste);
    }
    s.advance_to_step(StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[goblin, ogre]);
    let mut combat = s.clone();
    combat.set_player_mana_pool(0, "2RR");
    cast(&mut combat, "Embercleave");
    assert_eq!(top_spell(&combat).spent.total(), 4);

    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(s.game().characteristics(goblin).pt(), (1, 1));
    assert_eq!(s.game().characteristics(ogre).pt(), (2, 2));
    assert!(!keywords(&s, goblin).has(Keyword::Haste));
    assert!(!keywords(&s, ogre).has(Keyword::Haste));
}

#[test]
fn cr_603_4_felidar_sovereign_checks_life_at_upkeep_and_resolution() {
    use crate::support::{game::five_color_setup, play::resolve_top};
    use managym::{flow::turn::StepKind, state::game_object::PlayerId};

    let setup = |life| {
        let mut s = five_color_setup(&["Felidar Sovereign"]);
        s.force_permanent_on_battlefield(0, "Felidar Sovereign");
        s.game_mut().scenario_set_life(PlayerId(0), life);
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert!(s.game().state.stack_objects.is_empty(), "only your upkeep");
        s.advance_to_active_step(0, StepKind::Upkeep);
        s
    };

    let low = setup(39);
    assert!(low.game().state.stack_objects.is_empty());

    let mut high = setup(40);
    assert_eq!(high.game().state.stack_objects.len(), 1);
    let mut lowered = high.clone();
    lowered.game_mut().scenario_set_life(PlayerId(0), 39);
    resolve_top(&mut lowered);
    assert!(lowered.game().state.stack_objects.is_empty());
    lowered.assert_life(0, 39);
    assert!(!lowered.game().is_game_over());

    resolve_top(&mut high);
    high.assert_winner(0);
}

#[test]
fn cr_111_4_rite_of_replication_copies_a_token_name() {
    use crate::support::{inspect::card_of, play::cast};
    use managym::state::game_object::{ObjectKind, Target};

    // A Cadet is a Wizard Soldier named Cadet: a copy that re-derived its name
    // from those subtypes would be "Wizard Soldier Token".
    let mut s = five_color_setup(&["Rite of Replication"]);
    let cadet = s
        .game_mut()
        .create_token("token.cadet", PlayerId(0))
        .unwrap();
    cast(&mut s, "Rite of Replication");
    choose(&mut s, |action| matches!(action, Action::Decline { .. }));
    assert!(s.choose_target(Target::Permanent(cadet)));
    settle(&mut s);
    // CR 707.2: the copy takes the copied token's name, not one of its own.
    let cadets = s.battlefield_permanents_named(0, "Cadet");
    assert_eq!(cadets.len(), 2);
    for id in cadets {
        assert_eq!(s.game().state[card_of(&s, id)].kind(), ObjectKind::Token);
        assert_eq!(s.game().characteristics(id).name, "Cadet");
    }
}

/// With Doubling Season and Quina, Rite of Replication's copy waits on the
/// controller's replacement order. Its pending line names the copy, and
/// either order makes two new Cadets (CR 616.1, 707.2).
#[test]
fn rite_of_replication_pending_copy_names_cadet_in_either_order() {
    use crate::support::{inspect::card_of, play::cast};
    use managym::state::game_object::{ObjectKind, Target};
    use std::collections::BTreeSet;

    for order in [0, 1] {
        let mut s = five_color_setup(&[
            "Rite of Replication",
            "Doubling Season",
            "Quina, Qu Gourmet",
        ]);
        // Placed before the replacements, whose order the direct creation can't ask.
        let cadet = s
            .game_mut()
            .create_token("token.cadet", PlayerId(0))
            .unwrap();
        s.force_permanent_on_battlefield(0, "Doubling Season");
        s.force_permanent_on_battlefield(0, "Quina, Qu Gourmet");
        cast(&mut s, "Rite of Replication");
        choose(&mut s, |action| matches!(action, Action::Decline { .. }));
        assert!(s.choose_target(Target::Permanent(cadet)));
        let mut pending = Vec::new();
        for _ in 0..20 {
            let context = s.game().decision_context(PlayerId(0));
            let ordering = context
                .as_ref()
                .is_some_and(|context| context.stage == "order_replacement");
            if ordering {
                pending.extend(context.unwrap().pending);
                s.step_action(order);
                continue;
            }
            if s.action_space().kind == ActionSpaceKind::Priority
                && s.game().state.stack_objects.is_empty()
            {
                break;
            }
            let index = s
                .action_space()
                .actions
                .iter()
                .position(|a| matches!(a, Action::PassPriority { .. }))
                .unwrap_or(0);
            s.step_action(index);
        }
        assert!(
            pending.contains(&"Pending: create 1 token copy of Cadet.".to_owned()),
            "order {order}: {pending:?}"
        );
        let cadets = s.battlefield_permanents_named(0, "Cadet");
        let distinct: BTreeSet<_> = cadets.iter().copied().collect();
        assert_eq!((cadets.len(), distinct.len()), (3, 3), "order {order}");
        for id in cadets {
            assert_eq!(s.game().state[card_of(&s, id)].kind(), ObjectKind::Token);
            assert_eq!(s.game().characteristics(id).name, "Cadet");
        }
    }
}

#[test]
fn rite_of_replication_copies_values_and_replays_entry() {
    crate::support::cards::check_creature_token_copy("Rite of Replication", false);
}

#[test]
fn bloodchief_ascension_sees_life_lost_even_when_the_opponent_gained_more() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::counters_of,
        play::{cast, cast_card},
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
            player::ManaPayment,
        },
    };

    let mut s = five_color_setup(&[
        "Bloodchief Ascension",
        "Lightning Bolt",
        "Moment of Triumph",
        "Gray Ogre",
    ]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let ascension = s.force_permanent_on_battlefield(0, "Bloodchief Ascension");
    s.advance_to_active_step(1, StepKind::Main);
    let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(1, "WW");
    for _ in 0..2 {
        let spell = force_new_card_in_hand(&mut s, 1, "Moment of Triumph");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(target)));
        settle_choosing(&mut s, true);
    }
    s.set_player_mana_pool(0, "R");
    s.pass_priority();
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle_choosing(&mut s, true);
    s.assert_life(1, 21);
    s.advance_to_active_step(1, StepKind::End);
    settle_choosing(&mut s, true);
    assert_eq!(counters_of(&s, ascension, CounterKind::Quest), 1);
}

#[test]
fn bloodchief_ascension_does_not_look_back_when_it_dies_with_an_opposing_card() {
    use crate::support::{
        game::{move_to_hand, set_counters},
        inspect::{card_of, zone_of},
        play::{cast_card, spend_colorless},
    };
    use managym::state::{
        ability::{Effect, ObjectClause, ObjectSelector},
        permanent::CounterKind,
        predicate::CardPredicate,
        zone::ZoneType,
    };
    for destroy_ascension in [false, true] {
        let mut s = five_color_setup(&["Bloodchief Ascension", "Gray Ogre", "Day of Judgment"]);
        let ascension = s.force_permanent_on_battlefield(0, "Bloodchief Ascension");
        set_counters(&mut s, ascension, CounterKind::Quest, 3);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre = card_of(&s, ogre);
        let wrath = move_to_hand(&mut s, "Day of Judgment");
        if destroy_ascension {
            s.game_mut().state[wrath].spell_effects = vec![Effect::destroy(ObjectSelector::each(
                ObjectClause::permanent(CardPredicate::nonland()),
            ))]
            .into();
        }
        cast_card(&mut s, wrath);
        spend_colorless(&mut s);
        settle_choosing(&mut s, true);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
        s.assert_life(0, if destroy_ascension { 20 } else { 22 });
        s.assert_life(1, if destroy_ascension { 20 } else { 18 });
    }
}

/// Spell Pierce counters a noncreature spell unless its controller pays {2}
/// (CR 701.5 / 118.12a); paying lets the spell resolve.
mod spell_pierce {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{stack_spell_card, zone_of},
        play::{cast, settle, spend_colorless, target_opponent},
    };
    use managym::{
        agent::action::{ActionSpaceKind, ActionType},
        state::{game_object::Target, zone::ZoneType},
    };

    fn pierce_bolt(
        spare: usize,
    ) -> (
        crate::support::game::Scenario,
        managym::state::game_object::ObjectId,
    ) {
        let mut s = five_color_unfunded_setup(&["Spell Pierce", "Lightning Bolt"]);
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        let bolt = stack_spell_card(&s, "Lightning Bolt");
        s.set_player_mana_pool(0, "U");
        cast(&mut s, "Spell Pierce");
        assert!(s.choose_target(Target::StackSpell(bolt)));
        s.set_player_mana_pool(0, &spare.to_string());
        s.pass_priority();
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        (s, bolt)
    }

    #[test]
    fn declining_counters_and_paying_resolves() {
        let (mut s, bolt) = pierce_bolt(2);
        assert!(s.take_action_by_type(ActionType::DeclineChoice));
        settle(&mut s);
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
        assert_eq!(s.life(1), 20);

        let (mut s, _) = pierce_bolt(2);
        assert!(s.take_action_by_type(ActionType::PayCost));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.life(1), 17);
    }

    /// Spell Pierce targets only noncreature spells: a creature spell on the stack is not offered.
    #[test]
    fn creature_spell_is_not_a_legal_target() {
        let mut s = five_color_unfunded_setup(&["Spell Pierce", "Gray Ogre", "Lightning Bolt"]);
        s.set_player_mana_pool(0, "2R");
        cast(&mut s, "Gray Ogre");
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        s.set_player_mana_pool(0, "U");
        cast(&mut s, "Spell Pierce");
        assert_eq!(crate::support::inspect::offered_targets(&s).len(), 1);
    }
}

const BLOODGHAST: &str = "Bloodghast";

/// Play a Forest and answer Bloodghast's offer to return.
fn landfall(accept: bool) -> (crate::support::game::Scenario, ObjectId) {
    use crate::support::{game::plant_in_graveyard, play::play_land};
    let mut s = five_color_setup(&[BLOODGHAST, "Forest"]);
    let ghast = plant_in_graveyard(&mut s, 0, BLOODGHAST);
    play_land(&mut s, "Forest");
    settle_choosing(&mut s, accept);
    (s, ghast)
}

/// WotC: the card must already be in the graveyard when the land enters.
#[test]
fn bloodghast_returns_from_the_graveyard_only_if_you_choose_to() {
    for accept in [false, true] {
        let (s, ghast) = landfall(accept);
        let zone = s.game().state.zones.zone_of(ghast);
        assert_eq!(zone == Some(ZoneType::Graveyard), !accept);
        assert_eq!(
            s.battlefield_permanents_named(0, BLOODGHAST).len(),
            usize::from(accept)
        );
    }
    // A land that entered before the card arrived offers nothing.
    let mut s = five_color_setup(&[BLOODGHAST, "Forest"]);
    crate::support::play::play_land(&mut s, "Forest");
    let ghast = crate::support::game::plant_in_graveyard(&mut s, 0, BLOODGHAST);
    s.pass_priority();
    assert_eq!(
        s.game().state.zones.zone_of(ghast),
        Some(ZoneType::Graveyard)
    );
    assert!(s.game().state.stack_objects.is_empty());
}

/// WotC: a land put onto the battlefield by an effect triggers landfall; a
/// permanent that becomes a land does not.
#[test]
fn bloodghast_sees_lands_enter_not_permanents_becoming_lands() {
    use crate::support::game::{plant_in_graveyard, put_onto_battlefield, until_end_of_turn};
    use managym::state::{card::CardType, effect::Modification};
    let mut s = five_color_setup(&[BLOODGHAST, "Gray Ogre", "Forest"]);
    let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
    let ghast = plant_in_graveyard(&mut s, 0, BLOODGHAST);
    until_end_of_turn(&mut s, ogre, Modification::AddTypes(vec![CardType::Land]));
    s.pass_priority();
    assert!(s.game().state.stack_objects.is_empty());
    put_onto_battlefield(&mut s, 0, "Forest");
    s.pass_priority();
    settle_choosing(&mut s, true);
    assert_ne!(
        s.game().state.zones.zone_of(ghast),
        Some(ZoneType::Graveyard)
    );
}

/// WotC: each landfall ability triggers, and its controller orders them.
#[test]
fn bloodghast_landfall_orders_with_another_landfall() {
    use crate::support::{
        game::{plant_in_graveyard, put_onto_battlefield},
        play::play_land,
    };
    let mut s = five_color_setup(&[BLOODGHAST, "Lotus Cobra", "Forest"]);
    put_onto_battlefield(&mut s, 0, "Lotus Cobra");
    plant_in_graveyard(&mut s, 0, BLOODGHAST);
    play_land(&mut s, "Forest");
    assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
    assert_eq!(s.action_space().actions.len(), 2);
}

#[test]
fn bloodghast_has_haste_at_ten_life_and_never_blocks() {
    use crate::support::game::put_onto_battlefield;
    use managym::{flow::turn::StepKind, state::card::Keyword};
    let mut s = five_color_setup(&[BLOODGHAST, "Gray Ogre"]);
    let ghast = put_onto_battlefield(&mut s, 0, BLOODGHAST);
    for (life, haste) in [(11, false), (10, true)] {
        s.game_mut().scenario_set_life(PlayerId(1), life);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(
            crate::support::inspect::keywords(&s, ghast).has(Keyword::Haste),
            haste
        );
    }
    let ogre = put_onto_battlefield(&mut s, 1, "Gray Ogre");
    crate::support::game::clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    crate::support::play::attack_with(&mut s, ogre);
    s.advance_to_step(StepKind::CombatDamage);
    assert_eq!(s.life(0), 18);
}

#[test]
fn zendikar_fetchlands_pay_life_for_a_nonbasic_dual() {
    for (fetch, dual) in [
        ("Arid Mesa", "Sacred Foundry"),
        ("Marsh Flats", "Godless Shrine"),
        ("Misty Rainforest", "Breeding Pool"),
        ("Scalding Tarn", "Steam Vents"),
        ("Verdant Catacombs", "Overgrown Tomb"),
    ] {
        let mut s = five_color_setup(&[fetch, dual]);
        let land = s.force_permanent_on_battlefield(0, fetch);
        let card = card_of(&s, land);
        let found = library_card(&s, 0, dual);
        activate_first(&mut s, land);
        assert_eq!(s.life(0), 19, "{fetch}");
        crate::support::play::resolve_top(&mut s);
        crate::support::play::select_card(&mut s, found);
        settle(&mut s);
        let permanent = permanent_named(&s, dual);
        assert_eq!(
            s.game().state.permanents[permanent]
                .as_ref()
                .map(|p| p.controller),
            Some(PlayerId(0)),
            "{fetch}"
        );
        assert_eq!(
            s.game()
                .state
                .zones
                .zone_of(crate::support::inspect::now(&s, card)),
            Some(ZoneType::Graveyard),
            "{fetch}"
        );
    }
}

#[test]
fn mindbreak_trap_counts_casts_and_exiles_the_original_and_storm_copies() {
    use crate::support::{
        game::{five_color_setup, move_from_library},
        inspect::offered_targets,
        play::{cast_card, castable, choose, resolve_top},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };
    let mut s = five_color_setup(&["Mindbreak Trap", "Shock", "Empty the Warrens"]);
    let trap = move_from_library(&mut s, 0, "Mindbreak Trap", ZoneType::Hand);
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(0, "");
    s.set_player_mana_pool(1, "3RRR");
    for _ in 0..2 {
        let shock = move_from_library(&mut s, 1, "Shock", ZoneType::Hand);
        cast_card(&mut s, shock);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        s.pass_priority();
        assert!(!castable(&mut s, trap));
        s.pass_priority();
    }
    let warrens = move_from_library(&mut s, 1, "Empty the Warrens", ZoneType::Hand);
    cast_card(&mut s, warrens);
    s.pass_priority();
    assert!(
        castable(&mut s, trap),
        "the third spell counts before it resolves"
    );
    assert!(s.game().state.stack_objects.len() == 2);
    s.pass_priority();
    assert_eq!(s.game().state.stack_objects.len(), 3);
    s.pass_priority();
    cast_card(&mut s, trap);
    let targets = offered_targets(&s);
    assert_eq!(targets.len(), 3);
    for target in targets {
        assert!(matches!(target, Target::StackSpell(_)));
        assert!(s.choose_target(target));
    }
    if s.action_space()
        .actions
        .iter()
        .any(|action| matches!(action, Action::Decline { .. }))
    {
        choose(&mut s, |action| matches!(action, Action::Decline { .. }));
    }
    resolve_top(&mut s);
    assert!(s.game().state.stack_objects.is_empty());
    s.assert_zone_size(1, ZoneType::Exile, 1);
    s.assert_life(0, 16);
}

#[test]
fn mindbreak_trap_can_exile_an_uncounterable_spell_or_choose_zero_targets() {
    use crate::support::{
        game::{five_color_setup, move_from_library},
        play::{cast_card, choose, settle},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Mindbreak Trap", "Rending Volley", "Savannah Lions"]);
    let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let trap = move_from_library(&mut s, 0, "Mindbreak Trap", ZoneType::Hand);
    let volley = move_from_library(&mut s, 1, "Rending Volley", ZoneType::Hand);
    s.set_player_mana_pool(0, "2UU");
    s.set_player_mana_pool(1, "R");
    s.pass_priority();
    cast_card(&mut s, volley);
    assert!(s.choose_target(Target::Permanent(lions)));
    s.pass_priority();
    cast_card(&mut s, trap);
    let mut zero = s.clone();
    choose(&mut zero, |a| matches!(a, Action::Decline { .. }));
    settle(&mut zero);
    zero.assert_zone_size(1, ZoneType::Exile, 0);
    zero.assert_zone_size(0, ZoneType::Graveyard, 2);
    assert!(s.choose_target(crate::support::inspect::offered_targets(&s)[0]));
    settle(&mut s);
    s.assert_zone_size(1, ZoneType::Exile, 1);
    assert_eq!(s.battlefield_permanents_named(0, "Savannah Lions"), [lions]);
}

#[test]
fn lorthos_targets_permanents_before_choosing_whether_to_pay() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        inspect::tapped,
        play::{attack_with, choose, pass_until, pay_rest, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{
            effect::{EffectDuration, Modification},
            game_object::{PlayerId, Target},
        },
    };

    let mut s = combat_priority_setup(&["Lorthos, the Tidemaker", "Gray Ogre"]);
    let octopus = s.force_permanent_on_battlefield(0, "Lorthos, the Tidemaker");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let plains = s.force_permanent_on_battlefield(0, "Plains");
    clear_summoning_sickness(&mut s, octopus);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    s.set_player_mana_pool(0, "8");
    attack_with(&mut s, octopus);
    assert!(s.choose_target(Target::Permanent(octopus)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(plains)));
    choose(&mut s, |action| matches!(action, Action::Decline { .. }));
    pass_until(&mut s, ActionSpaceKind::PayOrNot);
    let payment = s.snapshot();
    settle(&mut s);
    assert!(!tapped(&s, ogre));

    s.restore(&payment);
    choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
    pay_rest(&mut s);
    settle(&mut s);
    assert!(tapped(&s, ogre));
    assert!(tapped(&s, plains));
    s.game_mut().state.permanents[plains]
        .as_mut()
        .unwrap()
        .tapped = false;
    let affected = s.game().affected_permanent(ogre).unwrap();
    s.game_mut().apply_continuous(
        None,
        PlayerId(0),
        [affected],
        Modification::Control,
        EffectDuration::Indefinite,
    );
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(tapped(&s, ogre));
    assert!(tapped(&s, octopus));
    assert!(!tapped(&s, plains));
    s.game_mut().state.permanents[plains]
        .as_mut()
        .unwrap()
        .tapped = true;
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(!tapped(&s, ogre));
    assert!(!tapped(&s, octopus));
    assert!(
        !tapped(&s, plains),
        "the earlier untap step consumed its restriction"
    );
}

#[test]
fn vines_of_vastwood_stops_only_the_casters_opponents_from_targeting_the_creature() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand};
    use crate::support::play::{cast, cast_card, settle, spend_colorless};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Vines of Vastwood", "Gray Ogre", "Lightning Bolt"]);
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Vines of Vastwood");
    spend_colorless(&mut s);
    settle(&mut s);
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.pass_priority();
    cast_card(&mut s, bolt);
    // The creature's own controller is one of the caster's opponents.
    assert!(!s.choose_target(Target::Permanent(theirs)));
}

/// CR 702.33a: a kicked Vines of Vastwood also gives the target +4/+4; unkicked it doesn't.
#[test]
fn vines_of_vastwood_gives_plus_four_only_when_kicked() {
    use crate::support::game::{five_color_unfunded_setup, force_new_card_in_hand};
    use crate::support::play::{cast_card, settle};
    use managym::state::game_object::Target;

    for kicked in [false, true] {
        let mut s = five_color_unfunded_setup(&["Vines of Vastwood", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let vines = force_new_card_in_hand(&mut s, 0, "Vines of Vastwood");
        s.set_player_mana_pool(0, "GG");
        cast_card(&mut s, vines);
        choose(&mut s, |a| {
            if kicked {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let (power, toughness) = s.game().characteristics(ogre).pt();
        assert_eq!((power, toughness), if kicked { (6, 6) } else { (2, 2) });
    }
}

mod vampire_hexmage {
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_setup, planeswalker_with_loyalty,
            plant_in_graveyard, set_counters,
        },
        inspect::{card_of, counters_of, offered_targets, permanent_of, zone_of},
        play::{activate, settle},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};

    /// Sacrifice, then remove every counter of every kind from the target.
    #[test]
    fn removes_counters_of_every_kind_at_once() {
        let mut s = five_color_setup(&["Vampire Hexmage", "Hill Giant"]);
        let hexmage = s.force_permanent_on_battlefield(0, "Vampire Hexmage");
        clear_summoning_sickness(&mut s, hexmage);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 3);
        set_counters(&mut s, giant, CounterKind::Shield, 1);
        let hex_card = card_of(&s, hexmage);
        activate(&mut s, hexmage, 0);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(counters_of(&s, giant, CounterKind::PlusOnePlusOne), 0);
        assert_eq!(counters_of(&s, giant, CounterKind::Shield), 0);
        assert_eq!(zone_of(&s, hex_card), Some(ZoneType::Graveyard));
    }

    /// 2010-06-15: removing all loyalty counters from a planeswalker
    /// sends it to the graveyard as a state-based action.
    #[test]
    fn removing_all_loyalty_kills_a_planeswalker() {
        let mut s = five_color_setup(&["Vampire Hexmage", "Dack Fayden"]);
        let hexmage = s.force_permanent_on_battlefield(0, "Vampire Hexmage");
        clear_summoning_sickness(&mut s, hexmage);
        let walker = planeswalker_with_loyalty(&mut s, "Dack Fayden", 3);
        let walker_card = card_of(&s, walker);
        activate(&mut s, hexmage, 0);
        assert!(s.choose_target(Target::Permanent(walker)));
        settle(&mut s);
        assert_eq!(zone_of(&s, walker_card), Some(ZoneType::Graveyard));
    }

    /// A permanent without counters is a legal target, and the ability
    /// still costs the sacrifice.
    #[test]
    fn a_permanent_without_counters_is_a_legal_target() {
        let mut s = five_color_setup(&["Vampire Hexmage", "Hill Giant"]);
        let hexmage = s.force_permanent_on_battlefield(0, "Vampire Hexmage");
        clear_summoning_sickness(&mut s, hexmage);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let hex_card = card_of(&s, hexmage);
        activate(&mut s, hexmage, 0);
        assert!(offered_targets(&s).contains(&Target::Permanent(giant)));
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(zone_of(&s, hex_card), Some(ZoneType::Graveyard));
        assert!(permanent_of(&s, card_of(&s, giant)).is_some());
    }

    /// Only permanents are targetable: a creature card in a graveyard is not.
    #[test]
    fn a_card_in_a_graveyard_is_not_a_target() {
        let mut s = five_color_setup(&["Vampire Hexmage", "Hill Giant"]);
        let hexmage = s.force_permanent_on_battlefield(0, "Vampire Hexmage");
        clear_summoning_sickness(&mut s, hexmage);
        let dead = plant_in_graveyard(&mut s, 1, "Hill Giant");
        activate(&mut s, hexmage, 0);
        let targets = offered_targets(&s);
        assert!(
            !targets.contains(&Target::GraveyardCard(dead)),
            "{targets:?}"
        );
    }
}

/// Journey to Nowhere: if it leaves before its entry trigger resolves, the
/// leaves-the-battlefield trigger finds nothing to return, so the creature
/// stays exiled forever (CR 607.2a, ruling bb40fed256cc).
#[test]
fn journey_to_nowhere_removed_in_response_exiles_the_creature_forever() {
    use crate::support::play::enter_until_target;
    use managym::state::target::Target;

    let mut s = five_color_setup(&["Journey to Nowhere", "Disenchant", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let _journey_card = enter_until_target(&mut s, "Journey to Nowhere");
    assert!(s.choose_target(Target::Permanent(ogre)));
    let journey = permanent_named(&s, "Journey to Nowhere");
    let disenchant = crate::support::inspect::library_card(&s, 1, "Disenchant");
    let disenchant = s.game_mut().move_object(disenchant, ZoneType::Hand);
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::cast_card(&mut s, disenchant);
    assert!(s.choose_target(Target::Permanent(journey)));
    settle(&mut s);
    assert!(s.game().state.permanents[journey].is_none());
    assert_eq!(
        crate::support::inspect::zone_of(&s, ogre_card),
        Some(ZoneType::Exile)
    );
}

/// Journey to Nowhere: its entry trigger exiles any creature (CR 610.3), and
/// the card returns under its owner's control when Journey leaves.
#[test]
fn journey_to_nowhere_exiles_a_creature_until_it_leaves_the_battlefield() {
    use crate::support::play::{cast, enter_until_target};
    use managym::state::target::Target;

    let mut s = five_color_setup(&["Journey to Nowhere", "Disenchant", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let _journey_card = enter_until_target(&mut s, "Journey to Nowhere");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(
        crate::support::inspect::zone_of(&s, ogre_card),
        Some(ZoneType::Exile)
    );

    let journey = permanent_named(&s, "Journey to Nowhere");
    cast(&mut s, "Disenchant");
    assert!(s.choose_target(Target::Permanent(journey)));
    settle(&mut s);
    assert_eq!(
        crate::support::inspect::zone_of(&s, ogre_card),
        Some(ZoneType::Battlefield)
    );
}

#[test]
fn recast_journey_returns_only_its_second_target() {
    use crate::support::{
        inspect::{now, zone_of},
        play::{cast, cast_card, enter_until_target, pass_until},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&[
        "Journey to Nowhere",
        "Into the Roil",
        "Disenchant",
        "Gray Ogre",
        "Bear Cub",
    ]);
    let first = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(1, "Bear Cub");
    let ogre = card_of(&s, first);
    let bear = card_of(&s, second);
    let journey = enter_until_target(&mut s, "Journey to Nowhere");
    assert!(s.choose_target(Target::Permanent(first)));
    let original = permanent_named(&s, "Journey to Nowhere");
    let roil = library_card(&s, 1, "Into the Roil");
    let roil = s.game_mut().move_object(roil, ZoneType::Hand);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, roil);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert!(s.choose_target(Target::Permanent(original)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));

    let returned = now(&s, journey);
    cast_card(&mut s, returned);
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(second)));
    settle(&mut s);
    assert_eq!(zone_of(&s, bear), Some(ZoneType::Exile));
    let new_journey = permanent_named(&s, "Journey to Nowhere");
    cast(&mut s, "Disenchant");
    assert!(s.choose_target(Target::Permanent(new_journey)));
    settle(&mut s);
    assert_eq!(zone_of(&s, bear), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
}

#[test]
fn disfigure_kills_a_two_toughness_creature() {
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Disfigure", "Gray Ogre"]);
    s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    crate::support::play::cast(&mut s, "Disfigure");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_none());
}

/// Goblin Guide's attack trigger reveals the defender's top card: a land goes
/// to their hand, a nonland stays on top.
#[test]
fn goblin_guide_gives_the_defender_a_revealed_land_only() {
    use crate::support::{
        game::{clear_summoning_sickness, pin_library_top},
        inspect::zone_of,
        play::attack_with,
    };
    let run = |top: &str| {
        let mut s = five_color_setup(&["Goblin Guide", "Forest", "Gray Ogre"]);
        let guide = s.force_permanent_on_battlefield(0, "Goblin Guide");
        clear_summoning_sickness(&mut s, guide);
        let card = pin_library_top(&mut s, 1, &[top])[0];
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(&mut s, guide);
        settle_attack(&mut s);
        zone_of(&s, crate::support::inspect::now(&s, card))
    };
    assert_eq!(run("Forest"), Some(ZoneType::Hand));
    assert_eq!(run("Gray Ogre"), Some(ZoneType::Library));
}

/// A nonland card Goblin Guide reveals stays on top, and the attacker keeps
/// knowing it: their observation lists it at library position 0.
#[test]
fn goblin_guide_reveal_of_a_nonland_stays_visible_to_the_attacker() {
    use crate::support::{
        game::{clear_summoning_sickness, pin_library_top},
        inspect::zone_of,
        play::attack_with,
    };
    use managym::{
        agent::observation::Observation,
        state::{game_object::PlayerId, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Goblin Guide", "Gray Ogre"]);
    let guide = s.force_permanent_on_battlefield(0, "Goblin Guide");
    clear_summoning_sickness(&mut s, guide);
    let card = pin_library_top(&mut s, 1, &["Gray Ogre"])[0];
    let ogre = s.game().state[card].definition_id.0;
    let before = Observation::for_player(s.game(), PlayerId(0));
    assert!(before.opponent.known_library.is_empty());
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, guide);
    settle_attack(&mut s);
    assert_eq!(
        zone_of(&s, crate::support::inspect::now(&s, card)),
        Some(ZoneType::Library)
    );
    let attacker = Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(attacker.opponent.known_library.get(&0), Some(&ogre));
}

fn settle_attack(s: &mut crate::support::game::Scenario) {
    crate::support::play::resolve_everything(s);
}

/// Goblin Guide attacking a planeswalker: that planeswalker's controller is
/// the defending player, so they get the revealed land.
#[test]
fn goblin_guide_attacking_a_planeswalker_reveals_its_controllers_library() {
    use crate::support::{
        game::{clear_summoning_sickness, pin_library_top, set_counters},
        inspect::{now, zone_of},
        play::choose,
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::combat::AttackTarget,
        state::permanent::CounterKind,
    };
    let mut s = five_color_setup(&["Goblin Guide", "Forest", "Ajani, Caller of the Pride"]);
    let guide = s.force_permanent_on_battlefield(0, "Goblin Guide");
    clear_summoning_sickness(&mut s, guide);
    let ajani = s.force_permanent_on_battlefield(1, "Ajani, Caller of the Pride");
    set_counters(&mut s, ajani, CounterKind::Loyalty, 4);
    let card = pin_library_top(&mut s, 1, &["Forest"])[0];
    let target = AttackTarget::Permanent(s.game().permanent_object(ajani).unwrap());
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
        choose(&mut s, |a| {
            matches!(a, Action::DeclareAttacker { permanent, attack, .. }
                if (*permanent == guide && *attack == Some(target)) || (*permanent != guide && attack.is_none()))
        });
    }
    settle_attack(&mut s);
    assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Hand));
}
