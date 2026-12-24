//! Tests for cards filed in `src/cn2.rs`, in card order.

use crate::support::{
    game::five_color_setup,
    inspect::{hand, library},
    play::{cast, cast_owned, choose_mode, settle, spend_colorless},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    state::{
        ability::Effect,
        game_object::{PlayerId, Target},
    },
};

fn tremors(x: usize) -> crate::support::game::Scenario {
    let mut s = five_color_setup(&[
        "Subterranean Tremors",
        "Gray Ogre",
        "Giant Spider",
        "Wind Drake",
        "Sol Ring",
    ]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Wind Drake");
    s.force_permanent_on_battlefield(1, "Sol Ring");
    s.set_player_mana_pool(0, "RRRRRRRRR");
    cast_owned(&mut s, "Subterranean Tremors");
    choose_mode(&mut s, x);
    spend_colorless(&mut s);
    settle(&mut s);
    s
}

#[test]
fn subterranean_tremors_spares_fliers_and_only_four_or_more_destroys_artifacts() {
    let small = tremors(3);
    assert!(small
        .battlefield_permanents_named(1, "Gray Ogre")
        .is_empty());
    assert_eq!(small.battlefield_permanents_named(1, "Wind Drake").len(), 1);
    assert_eq!(small.battlefield_permanents_named(1, "Sol Ring").len(), 1);
    let four = tremors(4);
    assert!(four.battlefield_permanents_named(1, "Sol Ring").is_empty());
    assert!(four
        .battlefield_permanents_named(0, "Lizard Token")
        .is_empty());
}

#[test]
fn subterranean_tremors_with_eight_makes_a_lizard() {
    let s = tremors(8);
    assert_eq!(s.battlefield_permanents_named(0, "Lizard Token").len(), 1);
}

const LEOVOLD: &str = "Leovold, Emissary of Trest";

fn leovold_setup() -> crate::support::game::Scenario {
    five_color_setup(&[LEOVOLD, "Ancestral Recall", "Lightning Bolt", "Gray Ogre"])
}

/// Player 0 casts Ancestral Recall at `target` and resolves it, returning how
/// many cards the player 0 hand gained net of the spell leaving it.
fn recall(s: &mut crate::support::game::Scenario, target: usize) -> usize {
    cast(s, "Ancestral Recall");
    assert!(s.choose_target(Target::Player(PlayerId(target))));
    let before = hand(s, target).len();
    settle(s);
    hand(s, target).len() - before
}

/// Resolve everything, taking each "you may" with the first offered action
/// that is not a decline.
fn settle_accepting(s: &mut crate::support::game::Scenario) {
    for _ in 0..100 {
        if s.action_space().kind == ActionSpaceKind::Priority {
            if s.game().state.stack_objects.is_empty()
                && s.game().state.suspended_decision.is_none()
            {
                return;
            }
            s.pass_priority();
            continue;
        }
        let index = s
            .action_space()
            .actions
            .iter()
            .position(|a| !matches!(a, Action::Decline { .. } | Action::PassPriority { .. }))
            .unwrap_or(0);
        s.step_action(index);
    }
    panic!("resolution did not settle")
}

/// CR 121.2b, 121.3: a mandatory three-card draw by an opponent stops at one
/// card; without Leovold the same spell draws all three.
#[test]
fn leovold_limits_each_opponent_to_one_draw() {
    let mut capped = leovold_setup();
    capped.force_permanent_on_battlefield(1, LEOVOLD);
    capped.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(recall(&mut capped, 0), 1);

    let mut without = leovold_setup();
    assert_eq!(recall(&mut without, 0), 3);
}

/// Leovold counts the cards drawn before it entered and leaves them be.
#[test]
fn leovold_sees_cards_already_drawn_this_turn() {
    let mut s = leovold_setup();
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    assert_eq!(recall(&mut s, 0), 3);
    let held = hand(&s, 0).len();
    s.force_permanent_on_battlefield(1, LEOVOLD);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(recall(&mut s, 0), 0);
    assert_eq!(hand(&s, 0).len(), held, "the three drawn cards stay");
}

/// The cap draws what the rule allows and does not touch the empty library.
#[test]
fn leovold_blocked_draws_do_not_lose_the_game_from_an_empty_library() {
    let mut s = leovold_setup();
    s.force_permanent_on_battlefield(1, LEOVOLD);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut s, "Ancestral Recall");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    for card in library(&s, 0).into_iter().skip(1) {
        crate::support::game::move_card(&mut s, card, managym::state::zone::ZoneType::Graveyard);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(library(&s, 0).len(), 1);
    let before = hand(&s, 0).len();
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1);
    assert!(library(&s, 0).is_empty());
    assert!(
        !s.game().is_game_over(),
        "the blocked draws never reach an empty library"
    );
}

/// Make Ancestral Recall's draw "you may draw `count` cards" for its target.
fn optional_recall(
    s: &mut crate::support::game::Scenario,
    count: i32,
) -> managym::state::game_object::ObjectId {
    let recall = crate::support::game::force_new_card_in_hand(s, 0, "Ancestral Recall");
    for effect in s.game_mut().state[recall]
        .spell_effects
        .effects_mut()
        .unwrap()
    {
        if let Effect::DrawCards { who, .. } = effect {
            *effect = Effect::May {
                effects: vec![Effect::DrawCards {
                    who: who.clone(),
                    count: count.into(),
                }],
            };
        }
    }
    recall
}

/// CR 121.2b, 608.2d: with one draw left, an opponent may choose a one-card
/// draw but not a two-card draw, even though one card could be drawn.
#[test]
fn leovold_forbids_choosing_a_draw_larger_than_the_allowance() {
    for (count, drawn) in [(1, 1), (2, 0)] {
        let mut s = leovold_setup();
        s.force_permanent_on_battlefield(1, LEOVOLD);
        s.game_mut().scenario_refresh_priority().unwrap();
        let recall = optional_recall(&mut s, count);
        crate::support::play::cast_card(&mut s, recall);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        let before = hand(&s, 0).len();
        settle_accepting(&mut s);
        assert_eq!(hand(&s, 0).len() - before, drawn, "may draw {count}");
    }
}

/// Targeting Leovold's controller or their permanent lets them draw; their
/// own spell does not.
#[test]
fn leovold_draws_when_an_opponent_targets_its_controller_or_their_permanent() {
    let mut s = leovold_setup();
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, LEOVOLD);
    s.game_mut().scenario_refresh_priority().unwrap();
    for target in [Target::Player(PlayerId(1)), Target::Permanent(ogre)] {
        let before = hand(&s, 1).len();
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(target));
        settle_accepting(&mut s);
        assert_eq!(hand(&s, 1).len(), before + 1, "{target:?}");
    }
    let before = hand(&s, 0).len();
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle_accepting(&mut s);
    assert_eq!(hand(&s, 0).len(), before, "no trigger for its own Bolt");
}

/// Ruling: one spell targeting Leovold's controller and a permanent they
/// control triggers Leovold's ability once for each of them (CR 603.2c).
#[test]
fn leovold_triggers_once_for_each_of_its_controllers_targets_of_one_spell() {
    let mut s = five_color_setup(&[LEOVOLD, "Twin Bolt", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, LEOVOLD);
    s.game_mut().scenario_refresh_priority().unwrap();
    let before = hand(&s, 1).len();
    cast(&mut s, "Twin Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle_accepting(&mut s);
    assert_eq!(hand(&s, 1).len(), before + 2);
}

/// Ruling 2018-12-07: a replacement draw (Laboratory Maniac's win) cannot
/// replace a draw Leovold disallows, CR 121.2b. The first draw is allowed and
/// replaced; the second is not drawn at all, so nothing wins or loses.
#[test]
fn leovold_disallowed_draw_cannot_be_replaced_by_laboratory_maniac() {
    use crate::support::game::shorten_library;
    for (leovold, winner) in [(false, true), (true, false)] {
        let mut s = five_color_setup(&[LEOVOLD, "Laboratory Maniac"]);
        s.force_permanent_on_battlefield(0, "Laboratory Maniac");
        if leovold {
            s.force_permanent_on_battlefield(1, LEOVOLD);
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        shorten_library(&mut s, 0, 2);
        s.game_mut().draw_cards(PlayerId(0), 1);
        settle(&mut s);
        assert_eq!(library(&s, 0).len(), 1);
        shorten_library(&mut s, 0, 0);
        s.game_mut().draw_cards(PlayerId(0), 1);
        settle(&mut s);
        assert_eq!(s.game().is_game_over(), winner, "leovold = {leovold}");
        if winner {
            s.assert_winner(0);
        } else {
            assert_eq!(s.game().winner_index(), None);
        }
    }
}

#[test]
fn palace_jailer_waits_for_a_new_monarch_in_either_trigger_order() {
    use crate::support::{
        game::{enters_battlefield_with_triggers, move_card, set_counters},
        inspect::{card_of, counters, observed, permanent, permanent_of, zone_of},
        play::{attack_with, resolve_top, stack_departures},
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::AttachmentTarget, permanent::CounterKind, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Palace Jailer", "Gray Ogre", "Pacifism", "Umezawa's Jitte"]);
    assert_eq!(s.game().state.monarch, None);
    let attacker = enters_battlefield_with_triggers(&mut s, 1, "Palace Jailer");
    stack_departures(&mut s);
    settle(&mut s);
    assert_eq!(s.game().state.monarch, Some(PlayerId(1)));
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, ogre);
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
    let aura = s.force_permanent_on_battlefield(1, "Pacifism");
    let aura_card = card_of(&s, aura);
    let equipment = s.force_permanent_on_battlefield(1, "Umezawa's Jitte");
    for id in [aura, equipment] {
        s.game_mut().state.permanents[id]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(card));
    }
    cast(&mut s, "Palace Jailer");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
    let jailer = s.battlefield_permanents_named(0, "Palace Jailer")[0];
    let source = card_of(&s, jailer);
    let mut first_exiles = Vec::new();
    for order in [0, 1] {
        let mut line = s.clone();
        line.step_action(order);
        assert!(line.choose_target(Target::Permanent(ogre)));
        assert_eq!(line.game().state.stack_objects.len(), 2);
        if order == 0 {
            move_card(&mut line, source, ZoneType::Graveyard);
        }
        line.assert_exact_restore(resolve_top);
        let exiled = zone_of(&line, card) == Some(ZoneType::Exile);
        first_exiles.push(exiled);
        assert_eq!(
            line.game().state.monarch,
            Some(PlayerId(usize::from(exiled)))
        );
        settle(&mut line);
        assert_eq!(line.game().state.monarch, Some(PlayerId(0)));
        assert_eq!(zone_of(&line, aura_card), Some(ZoneType::Graveyard));
        assert_eq!(permanent(&line, equipment).attached_to, None);
        if order == 1 {
            assert!(!observed(&line, jailer).has_exile_link);
            move_card(&mut line, source, ZoneType::Graveyard);
        }
        assert_eq!(zone_of(&line, card), Some(ZoneType::Exile));
        line.advance_to_active_step(1, StepKind::DeclareAttackers);
        attack_with(&mut line, attacker);
        line.advance_to_step(StepKind::CombatDamage);
        assert_eq!(zone_of(&line, card), Some(ZoneType::Exile));
        line.assert_exact_restore(resolve_top);
        assert_eq!(line.game().state.monarch, Some(PlayerId(1)));
        let returned = permanent_of(&line, card).unwrap();
        assert_eq!(
            line.battlefield_permanents_named(1, "Gray Ogre"),
            [returned]
        );
        assert_eq!(counters(&line, returned), 0);
    }
    assert_ne!(first_exiles[0], first_exiles[1]);
}

mod recruiter_of_the_guard {
    use crate::support::{
        game::{enter_battlefield, five_color_setup},
        inspect::{library_card, offered_cards},
        play::{choose_mode, pass_until},
    };
    use managym::{agent::action::ActionSpaceKind, state::game_object::PlayerId};

    /// The search offers toughness 2 or less. A `*` toughness applies in the
    /// library (ruling 2024-06-07): Scourge of the Skyclaves is 20 minus the
    /// highest life total, so it is eligible at 20 and ineligible at 15.
    #[test]
    fn reads_toughness_of_cards_in_the_library() {
        for (life, scourge_eligible) in [(20, true), (30, true), (15, false)] {
            let mut s = five_color_setup(&[
                "Recruiter of the Guard",
                "Scourge of the Skyclaves",
                "Gray Ogre",
                "Hill Giant",
            ]);
            s.game_mut().scenario_set_life(PlayerId(0), life);
            s.game_mut().scenario_set_life(PlayerId(1), life);
            enter_battlefield(&mut s, "Recruiter of the Guard");
            pass_until(&mut s, ActionSpaceKind::Modal);
            choose_mode(&mut s, 0);
            let offered = offered_cards(&s);
            let scourge = library_card(&s, 0, "Scourge of the Skyclaves");
            assert_eq!(offered.contains(&scourge), scourge_eligible, "life {life}");
            assert!(offered.contains(&library_card(&s, 0, "Gray Ogre")));
            assert!(!offered.contains(&library_card(&s, 0, "Hill Giant")));
        }
    }
}

mod selvala_heart_of_the_wilds {
    use super::settle_accepting;
    use crate::support::{game::five_color_setup, inspect::hand, play::cast};

    /// A creature with strictly greater power than every other creature draws
    /// its controller a card; a tie does not (ruling 2018-04-27).
    #[test]
    fn draws_only_for_a_strictly_greater_power() {
        let mut s = five_color_setup(&["Selvala, Heart of the Wilds", "Gray Ogre", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Selvala, Heart of the Wilds");
        s.set_player_mana_pool(0, "RRRRRRRRRR");
        cast(&mut s, "Gray Ogre");
        let before = hand(&s, 0).len();
        settle_accepting(&mut s);
        // Ogre (2) ties Selvala (2): no draw.
        assert_eq!(hand(&s, 0).len(), before);
        cast(&mut s, "Hill Giant");
        let before = hand(&s, 0).len();
        settle_accepting(&mut s);
        // Giant (3) beats both: draws one.
        assert_eq!(hand(&s, 0).len(), before + 1);
    }

    /// If the creature left before the trigger resolves, its power as it left
    /// decides whether its controller draws (ruling 2016-08-23).
    #[test]
    fn uses_the_departed_creatures_last_known_power() {
        use crate::support::{game::move_card, inspect::card_of};
        use managym::state::zone::ZoneType;
        let mut s = five_color_setup(&["Selvala, Heart of the Wilds", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Selvala, Heart of the Wilds");
        s.set_player_mana_pool(0, "RRRRRRRRRR");
        cast(&mut s, "Hill Giant");
        s.pass_priority();
        s.pass_priority();
        let giant = s.battlefield_permanents_named(0, "Hill Giant")[0];
        let before = hand(&s, 0).len();
        let giant_card = card_of(&s, giant);
        move_card(&mut s, giant_card, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        settle_accepting(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 1, "3 power beats Selvala's 2");
    }

    /// The last ability is a mana ability: it adds X mana at once without
    /// using the stack, X being the greatest power among your creatures.
    #[test]
    fn mana_ability_adds_the_greatest_power_without_the_stack() {
        let mut s = five_color_setup(&["Selvala, Heart of the Wilds", "Hill Giant"]);
        let selvala = s.force_permanent_on_battlefield(0, "Selvala, Heart of the Wilds");
        crate::support::game::clear_summoning_sickness(&mut s, selvala);
        s.force_permanent_on_battlefield(0, "Hill Giant");
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "G");
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::tap_for_mana(&mut s, selvala);
        while s.action_space().kind != managym::agent::action::ActionSpaceKind::Priority {
            s.step_action(0);
        }
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!(s.game().state.players[0].mana_pool.total(), 3);
    }
}

#[test]
fn blinked_palace_jailer_releases_both_prisoners_when_the_other_jailer_takes_the_crown() {
    use crate::support::{
        game::enters_battlefield_with_triggers,
        inspect::{card_of, zone_of},
        play::{resolve_top, stack_departures},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Palace Jailer", "Gray Ogre", "Hill Giant", "Ephemerate"]);
    let ours = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = ["Gray Ogre", "Hill Giant"].map(|name| s.force_permanent_on_battlefield(1, name));
    let cards = theirs.map(|id| card_of(&s, id));
    let jailer = enters_battlefield_with_triggers(&mut s, 0, "Palace Jailer");
    stack_departures(&mut s);
    for (i, target) in theirs.into_iter().enumerate() {
        if i == 1 {
            s.set_player_mana_pool(0, "W");
            cast(&mut s, "Ephemerate");
            assert!(s.choose_target(Target::Permanent(jailer)));
            resolve_top(&mut s);
        }
        assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
        s.step_action(0);
        assert!(s.choose_target(Target::Permanent(target)));
        settle(&mut s);
    }
    assert_eq!(s.game().state.monarch, Some(PlayerId(0)));
    for card in cards {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }
    let prisoner = card_of(&s, ours);
    enters_battlefield_with_triggers(&mut s, 1, "Palace Jailer");
    stack_departures(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
    s.step_action(0);
    assert!(s.choose_target(Target::Permanent(ours)));
    settle(&mut s);
    assert_eq!(s.game().state.monarch, Some(PlayerId(1)));
    assert_eq!(zone_of(&s, prisoner), Some(ZoneType::Exile));
    for card in cards {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
    }
}
