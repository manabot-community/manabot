//! Tests for cards filed in `src/soi.rs`, in card order.

use crate::support::inspect::permanent_of;
use crate::support::{
    game::five_color_setup,
    inspect::{assert_choice_contract, library_card, permanent_named},
    play::{activate_first, pass_until, play_and_settle, select_card, settle},
};
use managym::agent::action::ActionSpaceKind;

#[test]
fn cr_707_9e_second_entry_copy_supersedes_altered_egos_counters() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{counters, now},
        play::{cast, choose_mode, resolve_top, spend_colorless},
    };
    use managym::{agent::action::ActionType, state::game_object::Target};

    let mut s =
        five_color_unfunded_setup(&["Altered Ego", "Clone", "Hill Giant", "Anthem of Champions"]);
    s.force_permanent_on_battlefield(0, "Anthem of Champions");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "3U");
    let clone = cast(&mut s, "Clone");
    resolve_top(&mut s);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    let clone = permanent_of(&s, clone).unwrap();

    s.set_player_mana_pool(0, "4GU");
    let ego = cast(&mut s, "Altered Ego");
    choose_mode(&mut s, 2);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    let mut direct = s.clone();
    assert!(direct.choose_target(Target::Permanent(giant)));
    assert_eq!(counters(&direct, permanent_of(&direct, ego).unwrap()), 2);

    assert!(s.choose_target(Target::Permanent(clone)));
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert_eq!(s.game().state[now(&s, ego)].name, "Clone");
    assert_choice_contract(&s);
    let mut declined = s.clone();
    assert!(declined.take_action_by_type(ActionType::DeclineChoice));
    let kept = permanent_of(&declined, ego).unwrap();
    assert_eq!(declined.game().characteristics(kept).name, "Clone");
    assert_eq!(counters(&declined, kept), 2);

    assert!(s.choose_target(Target::Permanent(giant)));
    let copied = permanent_of(&s, ego).unwrap();
    assert_eq!(s.game().characteristics(copied).name, "Hill Giant");
    assert_eq!(counters(&s, copied), 0);
}

/// Altered Ego's counters are part of its copy exception, so declining to
/// copy leaves a 0/0 that dies.
#[test]
fn altered_ego_without_a_copy_enters_without_counters_and_dies() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::zone_of,
        play::{cast, choose_mode, settle, spend_colorless},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_unfunded_setup(&["Altered Ego"]);
    s.set_player_mana_pool(0, "5GU");
    let ego = cast(&mut s, "Altered Ego");
    choose_mode(&mut s, 3);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, ego), Some(ZoneType::Graveyard));
}

#[test]
fn fetch_land_counts_the_found_land_and_triggers_tracker_twice() {
    let mut s = five_color_setup(&["Fabled Passage", "Tireless Tracker"]);
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Forest");
    }
    play_and_settle(&mut s, "Tireless Tracker");
    play_and_settle(&mut s, "Fabled Passage");
    s.pass_priority();
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    let fetch = permanent_named(&s, "Fabled Passage");
    activate_first(&mut s, fetch);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    assert_choice_contract(&s);
    let found = library_card(&s, 0, "Forest");
    select_card(&mut s, found);
    settle(&mut s);
    let id = permanent_of(&s, found).unwrap();
    assert!(!s.game().state.permanents[id].as_ref().unwrap().tapped);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 2);
}

#[test]
fn tireless_tracker_counts_both_clues_and_their_sacrifice_only_once_each() {
    use crate::support::{
        inspect::{card_of, counters, zone_of},
        play::{cast, offers_ability, play_land, resolve_top},
    };
    use managym::state::{
        card::CardType,
        game_object::{ObjectKind, Target},
        player::ManaPayment,
        subtype::{subtype_category, SubtypeCategory},
        zone::ZoneType,
    };

    let mut s = five_color_setup(&["Tireless Tracker", "Copy Artifact", "Deadly Dispute"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let tracker = s.force_permanent_on_battlefield(0, "Tireless Tracker");
    play_land(&mut s, "Forest");
    settle(&mut s);
    let clue = permanent_named(&s, "Clue Token");
    assert_eq!(subtype_category("Clue"), Some(SubtypeCategory::Artifact));
    assert!(s
        .game()
        .characteristics(clue)
        .types
        .types
        .contains(&CardType::Artifact));

    let copied = cast(&mut s, "Copy Artifact");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(clue)));
    settle(&mut s);
    let copy = permanent_of(&s, copied).unwrap();
    assert_ne!(s.game().state[card_of(&s, copy)].kind(), ObjectKind::Token);
    assert!(s.game().characteristics(copy).has_subtype("Clue"));

    assert!(offers_ability(&mut s, copy, 0));
    let copied_clue = card_of(&s, copy);
    cast(&mut s, "Deadly Dispute");
    select_card(&mut s, copied_clue);
    settle(&mut s);
    assert_eq!(zone_of(&s, copied), Some(ZoneType::Graveyard));
    assert!(!offers_ability(&mut s, copy, 0));
    assert_eq!(
        counters(&s, tracker),
        1,
        "a Clue sacrificed for a different cost"
    );

    activate_first(&mut s, clue);
    settle(&mut s);
    assert!(!offers_ability(&mut s, clue, 0));
    assert_eq!(counters(&s, tracker), 2);
}

#[test]
fn panther_pounce_does_not_investigate_if_all_its_targets_are_illegal() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::zone_of,
        play::{cast, cast_card},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        player::ManaPayment,
        zone::ZoneType,
    };

    let mut s = five_color_setup(&[
        "Panther Pounce",
        "Gray Ogre",
        "Teferi's Protection",
        "Bear Cub",
    ]);
    for player in [0, 1] {
        crate::support::cards::watch_investigations(&mut s, player);
    }
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let protection = force_new_card_in_hand(&mut s, 1, "Teferi's Protection");
    let pounce = cast(&mut s, "Panther Pounce");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Permanent(ogre)));
    let mut legal = s.clone();
    settle(&mut legal);
    assert_eq!(legal.battlefield_permanents_named(1, "Clue Token").len(), 1);
    assert_eq!(crate::support::cards::investigators(&legal), [1]);
    legal.assert_life(0, 20);
    legal.assert_life(1, 21);

    s.set_player_mana_pool(1, "2W");
    s.pass_priority();
    cast_card(&mut s, protection);
    settle(&mut s);
    assert_eq!(zone_of(&s, pounce), Some(ZoneType::Graveyard));
    assert!(crate::support::cards::investigators(&s).is_empty());
    s.assert_life(0, 20);
    s.assert_life(1, 20);
    for player in [0, 1] {
        assert!(s
            .battlefield_permanents_named(player, "Clue Token")
            .is_empty());
    }
}

#[test]
fn fevered_visions_draws_each_end_step_and_burns_an_opponent_with_four_cards() {
    use crate::support::play::resolve_everything;
    use managym::{
        flow::turn::StepKind,
        state::{game_object::PlayerId, zone::ZoneType},
    };
    for (held, life) in [(3, 18), (2, 20)] {
        let mut s = five_color_setup(&["Fevered Visions"]);
        s.force_permanent_on_battlefield(0, "Fevered Visions");
        s.advance_to_active_step(0, StepKind::End);
        let hand = s.zone_size(0, ZoneType::Hand);
        resolve_everything(&mut s);
        // Your own end step: you draw and take no damage, whatever your hand.
        s.assert_zone_size(0, ZoneType::Hand, hand + 1);
        s.assert_life(0, 20);
        s.advance_to_active_step(1, StepKind::End);
        s.game_mut().scenario_clear_hand(PlayerId(1));
        for _ in 0..held {
            crate::support::game::move_from_library(&mut s, 1, "Island", ZoneType::Hand);
        }
        resolve_everything(&mut s);
        s.assert_zone_size(1, ZoneType::Hand, held + 1);
        s.assert_life(1, life);
    }
}

/// "When this creature enters or dies, mill two cards": two separate
/// triggers, each milling its controller's library.
#[test]
fn foundations_5f_crow_of_dark_tidings() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{enter_and_settle, move_and_settle};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Crow of Dark Tidings"]);
    let library = s.zone_size(0, ZoneType::Library);
    let crow = enter_and_settle(&mut s, "Crow of Dark Tidings");
    s.assert_zone_size(0, ZoneType::Library, library - 3);
    s.assert_zone_size(0, ZoneType::Graveyard, 2);
    s.assert_zone_size(1, ZoneType::Graveyard, 0);
    move_and_settle(&mut s, crow, ZoneType::Graveyard);
    s.assert_zone_size(0, ZoneType::Library, library - 5);
    s.assert_zone_size(0, ZoneType::Graveyard, 5);
}

#[test]
fn tireless_tracker_ignores_lands_entering_under_an_opponents_control() {
    use crate::support::play::move_and_settle;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Tireless Tracker"]);
    s.force_permanent_on_battlefield(0, "Tireless Tracker");
    let theirs = library_card(&s, 1, "Forest");
    move_and_settle(&mut s, theirs, ZoneType::Battlefield);
    assert!(s.battlefield_permanents_named(0, "Clue Token").is_empty());
    assert!(s.battlefield_permanents_named(1, "Clue Token").is_empty());
    let ours = library_card(&s, 0, "Forest");
    move_and_settle(&mut s, ours, ZoneType::Battlefield);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
}

/// Altered Ego copying an X creature: the copied "enters with X counters"
/// reads the X chosen for Ego's spell (CR 107.3m) on top of Ego's own X
/// counters. The permanent's mana value still treats X as zero.
#[test]
fn altered_ego_copying_an_x_creature_reads_its_own_spells_x_twice() {
    use crate::support::{
        game::{five_color_unfunded_setup, set_counters},
        inspect::{counters, current_object},
        play::{cast, choose_mode, resolve_top, settle, spend_colorless},
    };
    use managym::state::{game_object::Target, permanent::CounterKind};

    let mut s = five_color_unfunded_setup(&["Altered Ego", "Wildwood Scourge"]);
    let scourge = s.force_permanent_on_battlefield(1, "Wildwood Scourge");
    set_counters(&mut s, scourge, CounterKind::PlusOnePlusOne, 2);
    s.set_player_mana_pool(0, "5GU");
    let ego = cast(&mut s, "Altered Ego");
    choose_mode(&mut s, 3);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(scourge)));
    settle(&mut s);
    let copy = permanent_of(&s, ego).unwrap();
    assert_eq!(s.game().characteristics(copy).name, "Wildwood Scourge");
    assert_eq!(counters(&s, copy), 6);
    assert_eq!(current_object(&s, ego).mana_value_with_x(0), 1);
    assert_eq!(s.game().characteristics(copy).pt(), (6, 6));
    assert_eq!(s.game().characteristics(scourge).pt(), (2, 2));
}

#[test]
fn altered_ego_only_copies_the_showing_face_and_cannot_return_transformed() {
    use crate::support::{
        game::{set_counters, until_end_of_turn},
        inspect::{current_object, zone_of},
        play::{cast, choose_mode, resolve_top, spend_colorless},
    };
    use managym::{
        flow::{turn::StepKind, zones::TransformCause},
        state::{
            effect::Modification, game_object::Target, permanent::CounterKind, zone::ZoneType,
        },
    };

    let mut s = five_color_setup(&["Altered Ego", "Instigator Gang", "The Legend of Kuruk"]);
    let gang = s.force_permanent_on_battlefield(0, "Instigator Gang");
    s.game_mut()
        .transform_permanent(gang, TransformCause::Instruction);
    assert_eq!(s.game().characteristics(gang).name, "Wildblood Pack");
    let cast_as = |s: &mut crate::support::game::Scenario, donor| {
        let ego = cast(s, "Altered Ego");
        choose_mode(s, 0);
        spend_colorless(s);
        resolve_top(s);
        assert!(s.choose_target(Target::Permanent(donor)));
        settle(s);
        ego
    };
    let back_copy = cast_as(&mut s, gang);
    let back_copy = permanent_of(&s, back_copy).unwrap();
    assert_eq!(s.game().characteristics(back_copy).name, "Wildblood Pack");
    s.game_mut()
        .transform_permanent(back_copy, TransformCause::Instruction);
    assert_eq!(s.game().characteristics(back_copy).name, "Wildblood Pack");

    let kuruk = s.force_permanent_on_battlefield(0, "The Legend of Kuruk");
    until_end_of_turn(&mut s, kuruk, Modification::BecomeCreature);
    until_end_of_turn(
        &mut s,
        kuruk,
        Modification::SetBasePt {
            power: Some(2),
            toughness: Some(2),
        },
    );
    let saga_copy = cast_as(&mut s, kuruk);
    let saga = permanent_of(&s, saga_copy).unwrap();
    assert_eq!(s.game().characteristics(saga).name, "The Legend of Kuruk");
    set_counters(&mut s, saga, CounterKind::Lore, 2);
    s.advance_to_active_step(0, StepKind::Main);
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    settle(&mut s);
    assert_eq!(zone_of(&s, saga_copy), Some(ZoneType::Exile));
    assert_eq!(current_object(&s, saga_copy).name, "Altered Ego");
}

/// A scenario with Archangel Avacyn and `bears` Runeclaw Bears on player 0's
/// side, a Runeclaw Bear on player 1's, and Lightning Bolts to kill ours.
fn avacyn_with_bears(
    bears: usize,
) -> (
    crate::support::game::Scenario,
    managym::state::game_object::PermanentId,
    Vec<managym::state::game_object::PermanentId>,
) {
    let mut s = five_color_setup(&[
        "Archangel Avacyn",
        "Runeclaw Bear",
        "Lightning Bolt",
        "Serra Angel",
    ]);
    let avacyn = s.force_permanent_on_battlefield(0, "Archangel Avacyn");
    let ours = (0..bears)
        .map(|_| s.force_permanent_on_battlefield(0, "Runeclaw Bear"))
        .collect();
    (s, avacyn, ours)
}

fn bolt_permanent(
    s: &mut crate::support::game::Scenario,
    target: managym::state::game_object::PermanentId,
) {
    use crate::support::{game::force_new_card_in_hand, play::cast_card};
    let bolt = force_new_card_in_hand(s, 0, "Lightning Bolt");
    s.set_player_mana_pool(0, "R");
    cast_card(s, bolt);
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(target)));
    settle(s);
}

/// XMage `ArchangelAvacynTest.basicTransformTest`: a non-Angel creature dying
/// transforms Avacyn at the beginning of the next upkeep, and the back face
/// deals 3 damage to each other creature and each opponent, not itself.
#[test]
fn archangel_avacyn_transforms_next_upkeep_and_spares_itself() {
    use crate::support::inspect::card_of;
    use managym::flow::turn::StepKind;
    let (mut s, avacyn, bears) = avacyn_with_bears(1);
    let theirs = s.force_permanent_on_battlefield(1, "Runeclaw Bear");
    let avacyn_card = card_of(&s, avacyn);
    bolt_permanent(&mut s, bears[0]);
    assert_eq!(s.game().state[avacyn_card].name, "Archangel Avacyn");
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(s.game().state[avacyn_card].name, "Avacyn, the Purifier");
    assert!(
        s.game().state.permanents[avacyn].is_some(),
        "no damage to itself"
    );
    assert!(s.game().state.permanents[theirs].is_none());
    s.assert_life(0, 20);
    s.assert_life(1, 17);
}

/// XMage `ArchangelAvacynTest.TransformOnlyOnceTest` / Avacyn ruling: three
/// non-Angel deaths in one turn put three delayed triggers on the stack at the
/// next upkeep, but Avacyn transforms and deals damage once.
#[test]
fn archangel_avacyn_transforms_once_for_several_deaths() {
    use crate::support::inspect::card_of;
    use managym::flow::turn::StepKind;
    let (mut s, avacyn, bears) = avacyn_with_bears(3);
    let avacyn_card = card_of(&s, avacyn);
    for bear in bears {
        bolt_permanent(&mut s, bear);
    }
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(s.game().state[avacyn_card].name, "Avacyn, the Purifier");
    assert_eq!(
        s.game().state.permanents[avacyn]
            .as_ref()
            .unwrap()
            .transforms,
        1
    );
    s.assert_life(1, 17);
}

/// CR 701.28f: a delayed trigger created before Avacyn turned over by another
/// means does not turn her back at the upkeep.
#[test]
fn cr_701_28f_archangel_avacyn_delayed_trigger_ignores_a_later_transform() {
    use crate::support::inspect::card_of;
    use managym::flow::{turn::StepKind, zones::TransformCause};
    let (mut s, avacyn, bears) = avacyn_with_bears(1);
    let avacyn_card = card_of(&s, avacyn);
    bolt_permanent(&mut s, bears[0]);
    s.game_mut()
        .transform_permanent(avacyn, TransformCause::Instruction);
    assert_eq!(s.game().state[avacyn_card].name, "Avacyn, the Purifier");
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(s.game().state[avacyn_card].name, "Avacyn, the Purifier");
    assert_eq!(
        s.game().state.permanents[avacyn]
            .as_ref()
            .unwrap()
            .transforms,
        1
    );
}

/// An Angel dying does not trigger it, and entering gives indestructible.
#[test]
fn archangel_avacyn_ignores_angel_deaths() {
    use crate::support::inspect::card_of;
    use managym::flow::turn::StepKind;
    let (mut s, avacyn, _) = avacyn_with_bears(0);
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    let avacyn_card = card_of(&s, avacyn);
    bolt_permanent(&mut s, angel);
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(s.game().state[avacyn_card].name, "Archangel Avacyn");
}

/// Duskwatch Recruiter ruling: it transforms at an upkeep when no spells were
/// cast last turn, and back when one player cast two or more; the Howler
/// makes creature spells cost {1} less.
#[test]
fn duskwatch_recruiter_transforms_by_last_turns_spells() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::card_of,
        play::{cast_card, castable_with_pool},
    };
    use managym::{
        flow::turn::StepKind,
        state::game_object::{PlayerId, Target},
    };
    let mut s = five_color_setup(&["Duskwatch Recruiter", "Lightning Bolt", "Runeclaw Bear"]);
    let recruiter = s.force_permanent_on_battlefield(0, "Duskwatch Recruiter");
    let card = card_of(&s, recruiter);
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(s.game().state[card].name, "Krallenhorde Howler");
    let bear = force_new_card_in_hand(&mut s, 1, "Runeclaw Bear");
    s.advance_to_active_step(1, StepKind::Main);
    assert!(
        !castable_with_pool_for(&mut s, 1, "G", bear),
        "only its controller's spells"
    );
    // One spell by one player is not enough to turn it back.
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(1, "R");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(s.game().state[card].name, "Krallenhorde Howler");
    s.advance_to_active_step(0, StepKind::Main);
    let their_bear = force_new_card_in_hand(&mut s, 0, "Runeclaw Bear");
    assert!(
        castable_with_pool(&mut s, "G", their_bear),
        "{{1}}{{G}} costs {{1}} less"
    );
    for _ in 0..2 {
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        s.set_player_mana_pool(0, "R");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
    }
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(s.game().state[card].name, "Duskwatch Recruiter");
}

/// One spell from each player in the same turn is two spells in total but not
/// two from a single player, so the back face stays (ruling 2016-04-08).
#[test]
fn krallenhorde_howler_stays_when_each_player_cast_one_spell_the_same_turn() {
    use crate::support::{game::force_new_card_in_hand, inspect::card_of, play::cast_card};
    use managym::{
        flow::turn::StepKind,
        state::game_object::{PlayerId, Target},
    };
    let mut s = five_color_setup(&["Duskwatch Recruiter", "Lightning Bolt"]);
    let recruiter = s.force_permanent_on_battlefield(0, "Duskwatch Recruiter");
    let card = card_of(&s, recruiter);
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(s.game().state[card].name, "Krallenhorde Howler");
    s.advance_to_active_step(0, StepKind::Main);
    let mine = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.set_player_mana_pool(0, "R");
    cast_card(&mut s, mine);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    s.pass_priority();
    let theirs = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(1, "R");
    cast_card(&mut s, theirs);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(s.game().state[card].name, "Krallenhorde Howler");
}

/// Only a single player casting two or more spells in one turn flips the back
/// face; the same player's single spell on each of two turns does not.
#[test]
fn krallenhorde_howler_stays_when_each_turn_had_only_one_spell() {
    use crate::support::{game::force_new_card_in_hand, inspect::card_of, play::cast_card};
    use managym::{
        flow::turn::StepKind,
        state::game_object::{PlayerId, Target},
    };
    let mut s = five_color_setup(&["Duskwatch Recruiter", "Lightning Bolt"]);
    let recruiter = s.force_permanent_on_battlefield(0, "Duskwatch Recruiter");
    let card = card_of(&s, recruiter);
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(s.game().state[card].name, "Krallenhorde Howler");
    s.advance_to_active_step(0, StepKind::Main);
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.set_player_mana_pool(0, "R");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(s.game().state[card].name, "Krallenhorde Howler");
}

/// Duskwatch Recruiter rulings: the Howler's cost reduction affects only the
/// generic part of a creature spell's cost, and reduces alternative costs such
/// as Dash.
#[test]
fn krallenhorde_howler_reduces_only_generic_mana_including_alternative_costs() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::card_of,
        play::{cast_card, castable_with_pool},
    };
    use managym::{agent::action::Action, flow::turn::StepKind};
    let mut s = five_color_setup(&[
        "Duskwatch Recruiter",
        "Llanowar Elves",
        "Ragavan, Nimble Pilferer",
    ]);
    let recruiter = s.force_permanent_on_battlefield(0, "Duskwatch Recruiter");
    let card = card_of(&s, recruiter);
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(s.game().state[card].name, "Krallenhorde Howler");
    s.advance_to_active_step(0, StepKind::Main);
    let elves = force_new_card_in_hand(&mut s, 0, "Llanowar Elves");
    assert!(
        !castable_with_pool(&mut s, "", elves),
        "{{G}} has no generic mana to reduce"
    );
    let ragavan = force_new_card_in_hand(&mut s, 0, "Ragavan, Nimble Pilferer");
    s.set_player_mana_pool(0, "R");
    cast_card(&mut s, ragavan);
    assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    assert!(
        s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. })),
        "Dash {{1}}{{R}} is payable with {{R}}"
    );
}

/// Duskwatch Recruiter ruling: its {2}{G} ability can be activated in response
/// to its own upkeep transform trigger.
#[test]
fn duskwatch_recruiter_activates_in_response_to_its_transform_trigger() {
    use crate::support::{inspect::card_of, play::activate};
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Duskwatch Recruiter", "Forest", "Forest", "Forest"]);
    let recruiter = s.force_permanent_on_battlefield(0, "Duskwatch Recruiter");
    let card = card_of(&s, recruiter);
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(
        s.game().state[card].name,
        "Duskwatch Recruiter",
        "trigger still on the stack"
    );
    s.pass_priority();
    s.set_player_mana_pool(0, "2G");
    activate(&mut s, recruiter, 0);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    settle(&mut s);
    assert_eq!(s.game().state[card].name, "Krallenhorde Howler");
}

fn castable_with_pool_for(
    s: &mut crate::support::game::Scenario,
    player: usize,
    pool: &str,
    id: managym::state::game_object::ObjectId,
) -> bool {
    s.set_player_mana_pool(player, pool);
    crate::support::play::castable(s, id)
}

/// The Recruiter's activated ability looks at the top three, may reveal a
/// creature card from among them into hand, and bottoms the rest.
#[test]
fn duskwatch_recruiter_takes_a_creature_from_the_top_three() {
    use crate::support::{
        game::pin_library_top,
        inspect::{offered_cards, zone_of},
        play::{activate, select_card},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};
    let mut s = five_color_setup(&["Duskwatch Recruiter", "Runeclaw Bear", "Lightning Bolt"]);
    let recruiter = s.force_permanent_on_battlefield(0, "Duskwatch Recruiter");
    let top = pin_library_top(&mut s, 0, &["Lightning Bolt", "Runeclaw Bear", "Forest"]);
    s.set_player_mana_pool(0, "2G");
    activate(&mut s, recruiter, 0);
    crate::support::play::pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let offered = offered_cards(&s);
    assert_eq!(offered, [top[1]], "only the creature card is selectable");
    select_card(&mut s, top[1]);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Hand));
    assert_ne!(zone_of(&s, top[0]), Some(ZoneType::Hand));
}

/// Thraben Inspector: investigates when it enters.
mod thraben_inspector {
    use crate::support::{game::five_color_setup, play::enter_and_settle};

    #[test]
    fn entering_creates_a_clue() {
        let mut s = five_color_setup(&["Thraben Inspector"]);
        enter_and_settle(&mut s, "Thraben Inspector");
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }
}

mod the_gitrog_monster {
    use crate::support::{
        game::five_color_setup,
        inspect::{now, zone_of},
        play::{enter_and_settle, move_and_settle, select_cost_cards, settle},
    };
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;

    #[test]
    fn a_land_card_going_to_the_graveyard_draws_a_card() {
        let mut s = five_color_setup(&["The Gitrog Monster", "Forest", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "The Gitrog Monster");
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        let before = s.zone_size(0, ZoneType::Hand);
        let card = crate::support::inspect::card_of(&s, forest);
        move_and_settle(&mut s, card, ZoneType::Graveyard);
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let card = crate::support::inspect::card_of(&s, ogre);
        move_and_settle(&mut s, card, ZoneType::Graveyard);
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    }

    /// Several land cards put into the graveyard at once trigger it once.
    #[test]
    fn lands_put_into_the_graveyard_together_draw_one_card() {
        use crate::support::{game::force_new_card_in_hand, play::cast_card};
        let mut s = five_color_setup(&["The Gitrog Monster", "Forest", "Armageddon"]);
        s.force_permanent_on_battlefield(0, "The Gitrog Monster");
        s.force_permanent_on_battlefield(0, "Forest");
        let second = s.force_permanent_on_battlefield(1, "Forest");
        let _ = second;
        let armageddon = force_new_card_in_hand(&mut s, 0, "Armageddon");
        s.set_player_mana_pool(0, "3W");
        cast_card(&mut s, armageddon);
        let before = s.zone_size(0, ZoneType::Hand);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    }

    fn at_gitrog_upkeep(
        land: bool,
    ) -> (
        crate::support::game::Scenario,
        managym::state::game_object::ObjectId,
    ) {
        use managym::agent::action::{Action, ActionSpaceKind};
        let mut s = five_color_setup(&["The Gitrog Monster", "Forest"]);
        let gitrog = enter_and_settle(&mut s, "The Gitrog Monster");
        if land {
            s.force_permanent_on_battlefield(0, "Forest");
        }
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Upkeep);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.pass_priority();
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        assert_eq!(
            land,
            s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. }))
        );
        (s, gitrog)
    }

    #[test]
    fn upkeep_sacrifices_itself_with_no_land_to_sacrifice() {
        let (mut s, gitrog) = at_gitrog_upkeep(false);
        s.step_action(0);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, gitrog)), Some(ZoneType::Graveyard));
    }

    #[test]
    fn sacrificing_a_land_keeps_it_and_draws() {
        let (mut s, gitrog) = at_gitrog_upkeep(true);
        let before = s.zone_size(0, ZoneType::Hand);
        select_cost_cards(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, gitrog)), Some(ZoneType::Battlefield));
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    }
}

/// Traverse the Ulvenwald fetches a basic land, or a creature or any land
/// with delirium (four card types in your graveyard).
#[test]
fn traverse_the_ulvenwald_upgrades_its_search_with_delirium() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::offered_cards,
        play::{cast, pass_until, spend_colorless},
    };
    use managym::agent::action::ActionSpaceKind;
    let names = |s: &crate::support::game::Scenario| -> Vec<String> {
        offered_cards(s)
            .iter()
            .map(|id| s.game().state[*id].name.to_string())
            .collect()
    };
    let deck = [
        "Traverse the Ulvenwald",
        "Gray Ogre",
        "Stomping Ground",
        "Forest",
    ];
    let mut plain = five_color_setup(&deck);
    cast(&mut plain, "Traverse the Ulvenwald");
    spend_colorless(&mut plain);
    pass_until(&mut plain, ActionSpaceKind::LookAndSelect);
    let basic = names(&plain);
    assert!(basic
        .iter()
        .all(|n| n != "Gray Ogre" && n != "Stomping Ground"));

    let mut delirious = five_color_setup(&[
        "Traverse the Ulvenwald",
        "Gray Ogre",
        "Stomping Ground",
        "Lightning Bolt",
        "Sol Ring",
        "Plains",
        "Hill Giant",
    ]);
    for card in ["Lightning Bolt", "Sol Ring", "Plains", "Hill Giant"] {
        plant_in_graveyard(&mut delirious, 0, card);
    }
    cast(&mut delirious, "Traverse the Ulvenwald");
    spend_colorless(&mut delirious);
    pass_until(&mut delirious, ActionSpaceKind::LookAndSelect);
    let upgraded = names(&delirious);
    assert!(upgraded.iter().any(|n| n == "Gray Ogre"), "{upgraded:?}");
    assert!(
        upgraded.iter().any(|n| n == "Stomping Ground"),
        "{upgraded:?}"
    );
}

/// Delirium counts card types only: a double-faced card contributes its front
/// face, and an artifact creature contributes both types.
#[test]
fn traverse_the_ulvenwald_counts_card_types_not_cards() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::offered_cards,
        play::{cast, pass_until, spend_colorless},
    };
    use managym::agent::action::ActionSpaceKind;
    let offers_creature = |graveyard: &[&str]| -> bool {
        let mut deck = vec!["Traverse the Ulvenwald", "Gray Ogre", "Forest"];
        deck.extend_from_slice(graveyard);
        let mut s = five_color_setup(&deck);
        for card in graveyard {
            plant_in_graveyard(&mut s, 0, card);
        }
        cast(&mut s, "Traverse the Ulvenwald");
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        offered_cards(&s)
            .iter()
            .any(|id| s.game().state[*id].name == "Gray Ogre")
    };
    // Treasure Map's land back face does not count: artifact, creature,
    // instant is three types, with a repeated type and a subtype ignored.
    assert!(!offers_creature(&[
        "Treasure Map",
        "Gray Ogre",
        "Hill Giant",
        "Lightning Bolt"
    ]));
    // Artifact creature + instant + land is four types from three cards.
    assert!(offers_creature(&[
        "Myr Retriever",
        "Lightning Bolt",
        "Plains"
    ]));
}

#[test]
fn rabid_bite_is_one_way_damage_equal_to_power() {
    use crate::support::{inspect::permanent, play::cast};
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Rabid Bite", "Gray Ogre", "Serra Angel"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Serra Angel");
    cast(&mut s, "Rabid Bite");
    assert!(s.choose_target(Target::Permanent(mine)));
    assert!(s.choose_target(Target::Permanent(theirs)));
    settle(&mut s);
    assert_eq!(permanent(&s, theirs).damage, 2);
    assert_eq!(permanent(&s, mine).damage, 0);
}

/// Ruling 16c6d734aadc: an illegal target on either side stops the damage.
#[test]
fn rabid_bite_with_an_illegal_target_deals_no_damage() {
    use crate::support::{
        game::move_card,
        inspect::{card_of, permanent},
        play::{cast, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    for victim_gone in [true, false] {
        let mut s = five_color_setup(&["Rabid Bite", "Gray Ogre", "Serra Angel"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Serra Angel");
        cast(&mut s, "Rabid Bite");
        assert!(s.choose_target(Target::Permanent(mine)));
        assert!(s.choose_target(Target::Permanent(theirs)));
        spend_colorless(&mut s);
        let gone = if victim_gone { theirs } else { mine };
        let object = card_of(&s, gone);
        move_card(&mut s, object, ZoneType::Exile);
        settle(&mut s);
        if !victim_gone {
            assert_eq!(permanent(&s, theirs).damage, 0);
        }
    }
}

#[test]
fn magnifying_glass_adds_colorless_and_investigates() {
    use crate::support::{
        game::five_color_setup,
        inspect::permanent_named,
        play::{activate, settle},
    };
    let mut s = five_color_setup(&["Magnifying Glass"]);
    let glass = s.force_permanent_on_battlefield(0, "Magnifying Glass");
    activate(&mut s, glass, 1);
    settle(&mut s);
    let _ = permanent_named(&s, "Clue Token");
}

#[test]
fn magnifying_glass_taps_for_one_colorless_mana() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{permanent_named, tapped},
        play::{cast_card, settle},
    };
    // No lands: the Glass is the only source of the {1} Thinking Cap costs.
    let mut s = five_color_unfunded_setup(&["Magnifying Glass", "Thinking Cap"]);
    let glass = s.force_permanent_on_battlefield(0, "Magnifying Glass");
    s.game_mut().state.permanents[glass]
        .as_mut()
        .unwrap()
        .tapped = false;
    let cap = force_new_card_in_hand(&mut s, 0, "Thinking Cap");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, cap);
    settle(&mut s);
    let _ = permanent_named(&s, "Thinking Cap");
    assert!(tapped(&s, glass));
}

mod mtgo_pioneer_3 {
    #[allow(unused_imports)]
    use crate::support::{game::*, inspect::*, play::*};
    #[allow(unused_imports)]
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    #[test]
    fn thalias_lieutenant_counters_other_humans_then_grows() {
        let mut s = five_color_setup(&["Thalia's Lieutenant", "Coppercoat Vanguard"]);
        let vanguard = s.force_permanent_on_battlefield(0, "Coppercoat Vanguard");
        let lieutenant = enter_and_settle(&mut s, "Thalia's Lieutenant");
        let lieutenant = permanent_of(&s, lieutenant).unwrap();
        assert_eq!(counters(&s, vanguard), 1);
        assert_eq!(counters(&s, lieutenant), 0);
        let second = enter_and_settle(&mut s, "Coppercoat Vanguard");
        assert_eq!(counters(&s, lieutenant), 1);
        assert_eq!(counters(&s, permanent_of(&s, second).unwrap()), 0);
    }
}
