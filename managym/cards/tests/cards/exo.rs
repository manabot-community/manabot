//! Tests for cards filed in `src/exo.rs`, in card order.

use crate::support::{
    game::{five_color_setup, pin_library_top, response_priority_setup, Scenario},
    inspect::{library_top, offered_targets, zone_of},
    play::{cast, cast_owned, choose_mode, resolve_top, settle},
};
use managym::{
    agent::action::ActionSpaceKind,
    flow::turn::StepKind,
    state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    },
};

/// The sacrifice is an additional cost, so the creature is gone before the mana is added.
#[test]
fn culling_the_weak_sacrifices_a_creature_for_four_black_mana() {
    let mut s = five_color_setup(&["Culling the Weak", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "B");
    cast_owned(&mut s, "Culling the Weak");
    crate::support::play::spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert_eq!(s.game().state.players[0].mana_pool.total(), 4);
}

/// CR 305.1: the trigger watches land plays by this player, never itself.
#[test]
fn city_of_traitors_survives_its_own_play() {
    use crate::support::play::play_land;
    let mut s = five_color_setup(&["City of Traitors"]);
    play_land(&mut s, "City of Traitors");
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "City of Traitors").len(),
        1
    );
}

/// 2008-style ruling: playing another land sacrifices it; the land stays played.
#[test]
fn city_of_traitors_is_sacrificed_when_you_play_another_land() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["City of Traitors", "Forest"]);
    enter_and_settle(&mut s, "City of Traitors");
    crate::support::play::play_land(&mut s, "Forest");
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "City of Traitors")
        .is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), 1);
}

/// Ruling: lands put onto the battlefield without being played do not trigger
/// City of Traitors.
#[test]
fn city_of_traitors_ignores_a_land_put_onto_the_battlefield_without_playing_it() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["City of Traitors", "Forest"]);
    enter_and_settle(&mut s, "City of Traitors");
    enter_and_settle(&mut s, "Forest");
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "City of Traitors").len(),
        1
    );
    assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), 1);
}

const OATH: &str = "Oath of Druids";

fn before_upkeep(active: usize, skip: bool) -> Scenario {
    let cards = &[
        OATH,
        "Gray Ogre",
        "Hill Giant",
        "Crystal Barricade",
        "Teferi's Protection",
    ];
    let mut s = if skip {
        response_priority_setup(cards)
    } else {
        five_color_setup(cards)
    };
    if active == 0 {
        s.advance_to_active_step(1, StepKind::Main);
    }
    s
}

/// The upkeep player chooses only their opponent, even when that opponent
/// controls Oath. The library, graveyard and creature follow the upkeep player.
#[test]
fn oath_of_druids_upkeep_player_chooses_opponent_and_may_reveal() {
    for active in [0, 1] {
        for skip in [false, true] {
            let mut s = before_upkeep(active, skip);
            s.force_permanent_on_battlefield(0, OATH);
            s.force_permanent_on_battlefield(1 - active, "Gray Ogre");
            let top = pin_library_top(&mut s, active, &["Forest", "Hill Giant", "Plains"]);
            s.advance_to_active_step(active, StepKind::Upkeep);
            if !skip {
                let target = Target::Player(PlayerId(1 - active));
                assert_eq!(s.action_space().player, Some(PlayerId(active)));
                assert_eq!(offered_targets(&s), [target]);
                assert!(s.choose_target(target));
            }
            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
            assert_eq!(s.game().state.stack_objects[0].controller(), PlayerId(0));
            resolve_top(&mut s);
            assert_eq!(s.action_space().player, Some(PlayerId(active)));
            choose_mode(&mut s, usize::from(skip));
            if skip {
                assert_eq!(library_top(&s, active), top[0]);
            } else {
                assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Graveyard));
                assert_eq!(s.zone_size(active, ZoneType::Graveyard), 1);
                assert_eq!(
                    s.battlefield_permanents_named(active, "Hill Giant").len(),
                    1
                );
                assert_eq!(library_top(&s, active), top[2]);
            }
        }
    }
}

#[test]
fn oath_of_druids_requires_strictly_more_creatures_at_placement() {
    for seats in [&[][..], &[0, 1], &[1]] {
        let mut s = before_upkeep(1, false);
        s.force_permanent_on_battlefield(0, OATH);
        for &seat in seats {
            s.force_permanent_on_battlefield(seat, "Gray Ogre");
        }
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert!(s.game().state.stack_objects.is_empty());
    }
}

#[test]
fn oath_of_druids_rechecks_creature_counts_before_offering_reveal() {
    let mut s = before_upkeep(1, false);
    s.force_permanent_on_battlefield(0, OATH);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let top = library_top(&s, 1);
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(library_top(&s, 1), top);
}

#[test]
fn oath_of_druids_checks_player_protection_against_ability_controller() {
    for (active, protected) in [(0, false), (1, false), (1, true)] {
        let mut s = before_upkeep(active, false);
        if protected {
            // Put Oath and the creature down after phasing out.
            cast(&mut s, "Teferi's Protection");
            settle(&mut s);
        }
        s.force_permanent_on_battlefield(0, OATH);
        s.force_permanent_on_battlefield(1 - active, "Crystal Barricade");
        s.advance_to_active_step(active, StepKind::Upkeep);
        if active == 1 && !protected {
            assert_eq!(offered_targets(&s), [Target::Player(PlayerId(0))]);
        } else {
            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
            assert!(s.game().state.stack_objects.is_empty());
        }
    }
}

#[test]
fn oath_of_druids_without_a_creature_reveals_the_whole_library() {
    let mut s = five_color_setup(&[OATH, "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, OATH);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    for object in crate::support::inspect::library(&s, 1) {
        if s.game().state[object].name == "Gray Ogre" {
            crate::support::game::move_card(&mut s, object, ZoneType::Exile);
        }
    }
    crate::support::game::shorten_library(&mut s, 1, 2);
    let count = s.zone_size(1, ZoneType::Library);
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    resolve_top(&mut s);
    choose_mode(&mut s, 0);
    assert_eq!(s.zone_size(1, ZoneType::Library), 0);
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), count);
}

#[test]
fn recurring_nightmare_sacrifices_a_creature_and_returns_itself_to_reanimate_at_sorcery_speed() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{card_of, now, zone_of},
        play::{activate_named, resolve_top, select_card, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Recurring Nightmare", "Llanowar Elves", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Recurring Nightmare");
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let elves = card_of(&s, elves);
    let wurm = plant_in_graveyard(&mut s, 0, "Craw Wurm");
    activate_named(&mut s, "Recurring Nightmare", 0);
    assert!(s.choose_target(managym::state::game_object::Target::GraveyardCard(wurm)));
    select_card(&mut s, elves);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Craw Wurm").len(), 1);
    assert_eq!(zone_of(&s, now(&s, elves)), Some(ZoneType::Graveyard));
    assert_eq!(
        s.battlefield_permanents_named(0, "Recurring Nightmare")
            .len(),
        0
    );
    assert!(crate::support::inspect::hand(&s, 0)
        .iter()
        .any(|c| s.game().state[*c].name == "Recurring Nightmare"));
}

#[test]
fn recurring_nightmare_cast_normally_gives_its_controller_priority_to_activate_at_once() {
    use crate::support::{
        game::{five_color_setup, move_to_hand, plant_in_graveyard},
        inspect::card_of,
        play::{activate_named, cast_card, resolve_top, select_card, spend_colorless},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_setup(&["Recurring Nightmare", "Llanowar Elves", "Craw Wurm"]);
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let elves = card_of(&s, elves);
    let wurm = plant_in_graveyard(&mut s, 0, "Craw Wurm");
    let nightmare = move_to_hand(&mut s, "Recurring Nightmare");
    cast_card(&mut s, nightmare);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    activate_named(&mut s, "Recurring Nightmare", 0);
    assert!(s.choose_target(Target::GraveyardCard(wurm)));
    select_card(&mut s, elves);
    resolve_top(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Craw Wurm").len(), 1);
}

/// Survival of the Fittest discards a creature card as a cost, then fetches a
/// creature card to hand; without a creature card in hand it cannot be paid.
#[test]
fn survival_of_the_fittest_trades_a_creature_card_for_another() {
    use crate::support::{
        game::{force_new_card_in_hand, put_onto_battlefield},
        inspect::zone_of,
        play::{activate, offers_ability, search_select, select_cost_cards},
    };
    use managym::state::zone::ZoneType;
    let mut s = crate::support::game::five_color_setup(&[
        "Survival of the Fittest",
        "Gray Ogre",
        "Sol Ring",
    ]);
    let survival = put_onto_battlefield(&mut s, 0, "Survival of the Fittest");
    s.game_mut().scenario_refresh_priority().unwrap();
    let ring = force_new_card_in_hand(&mut s, 0, "Sol Ring");
    assert!(
        !offers_ability(&mut s, survival, 0),
        "a noncreature card cannot pay"
    );
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    activate(&mut s, survival, 0);
    select_cost_cards(&mut s);
    let offered = search_select(&mut s, |_| true);
    assert!(offered.iter().all(|n| n == "Gray Ogre"), "{offered:?}");
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, ring), Some(ZoneType::Hand));
    let in_hand = s
        .game()
        .state
        .zones
        .size(ZoneType::Hand, managym::state::game_object::PlayerId(0));
    assert_eq!(in_hand, 2, "Sol Ring plus the fetched Gray Ogre");
}

/// A library search may end without finding a Gray Ogre that is present.
#[test]
fn survival_of_the_fittest_may_decline_a_creature_that_is_present() {
    use crate::support::{
        game::{force_new_card_in_hand, put_onto_battlefield},
        play::{activate, search_select, select_cost_cards},
    };
    let mut s = crate::support::game::five_color_setup(&["Survival of the Fittest", "Gray Ogre"]);
    let survival = put_onto_battlefield(&mut s, 0, "Survival of the Fittest");
    s.game_mut().scenario_refresh_priority().unwrap();
    force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    activate(&mut s, survival, 0);
    select_cost_cards(&mut s);
    let offered = search_select(&mut s, |_| false);
    assert!(!offered.is_empty(), "the library holds a creature to find");
    let in_hand = s.game().state.zones.size(
        managym::state::zone::ZoneType::Hand,
        managym::state::game_object::PlayerId(0),
    );
    assert_eq!(in_hand, 0, "nothing was fetched");
}

/// Survival of the Fittest needs {G}; the fetched creature is revealed to the
/// opponent while unfound library cards stay hidden, and the fetched creature
/// can pay for the next activation.
#[test]
fn survival_of_the_fittest_needs_green_reveals_its_find_and_chains() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, put_onto_battlefield},
        inspect::zone_of,
        play::{activate, offers_ability, search_select, select_cost_cards, settle},
    };
    use managym::{
        agent::observation::Observation,
        state::{game_object::PlayerId, zone::ZoneType},
    };
    let mut s = five_color_unfunded_setup(&["Survival of the Fittest", "Gray Ogre"]);
    let survival = put_onto_battlefield(&mut s, 0, "Survival of the Fittest");
    s.game_mut().scenario_refresh_priority().unwrap();
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    s.set_player_mana_pool(0, "UUU");
    assert!(!offers_ability(&mut s, survival, 0), "{{G}} is required");
    s.set_player_mana_pool(0, "G");
    let cursor = s.game().state.events.len();
    activate(&mut s, survival, 0);
    select_cost_cards(&mut s);
    search_select(&mut s, |_| true);
    settle(&mut s);
    assert!(s.game().state.events.iter().skip(cursor).any(|e| matches!(
        e,
        managym::flow::event::GameEvent::CardRevealed {
            owner: PlayerId(0),
            ..
        }
    )));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), 1);
    let view = Observation::for_player(s.game(), PlayerId(1));
    assert!(view.opponent.known_library.is_empty());
    assert!(view
        .opponent_cards
        .iter()
        .all(|c| c.zone != ZoneType::Library));
    s.set_player_mana_pool(0, "G");
    assert!(
        offers_ability(&mut s, survival, 0),
        "the find pays for the next"
    );
}
