//! Tests for cards filed in `src/m11.rs`.
use crate::support::game::Scenario;
use crate::support::inspect::card_of;
use crate::support::play::stack_departures;
use managym::state::game_object::{PlayerId, Target};

use crate::support::{
    game::{five_color_setup, move_card, move_to_hand},
    inspect::{can_activate, can_activate_card, permanent_of, tapped},
    play::{activate_card, cast, settle},
};
use managym::{flow::turn::StepKind, state::zone::ZoneType};

#[test]
fn diminish_changes_base_stats_without_erasing_pump() {
    use crate::support::game::{set_counters, until_end_of_turn};
    use managym::state::{effect::Modification, permanent::CounterKind};

    let mut s = five_color_setup(&["Diminish", "Giant Growth", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    until_end_of_turn(
        &mut s,
        giant,
        Modification::SetBasePt {
            power: Some(5),
            toughness: Some(5),
        },
    );
    set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 1);
    assert_eq!(s.game().characteristics(giant).pt(), (6, 6));

    for (spells, intermediate) in [
        (["Giant Growth", "Diminish"], (9, 9)),
        (["Diminish", "Giant Growth"], (2, 2)),
    ] {
        let mut s = s.clone();
        let [first, second] = spells;
        cast(&mut s, first);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(giant).pt(), intermediate);
        cast(&mut s, second);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(giant).pt(), (5, 5));
        until_end_of_turn(
            &mut s,
            giant,
            Modification::SetBasePt {
                power: Some(2),
                toughness: Some(3),
            },
        );
        assert_eq!(s.game().characteristics(giant).pt(), (6, 7));
        s.advance_to_active_step(1, StepKind::Main);
        assert_eq!(s.game().characteristics(giant).pt(), (4, 4));
    }
}

#[test]
fn cr_115_5_retarget_can_point_at_the_resolving_redirect_or_fork() {
    use crate::support::{
        inspect::{offered_targets, top_spell, zone_of},
        play::{cast, pay_rest, resolve_top, target_opponent},
    };

    for retargeter in ["Redirect", "Fork"] {
        let mut s = five_color_setup(&["Lightning Bolt", "Cancel", retargeter]);
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        let bolt = top_spell(&s).object;
        let cancel_card = cast(&mut s, "Cancel");
        assert!(s.choose_target(Target::StackSpell(bolt)));
        pay_rest(&mut s);
        let cancel = Target::StackSpell(top_spell(&s).object);
        let retargeter_card = cast(&mut s, retargeter);
        assert!(s.choose_target(cancel));
        let resolving = Target::StackSpell(top_spell(&s).object);
        resolve_top(&mut s);
        assert_eq!(offered_targets(&s).contains(&cancel), retargeter == "Fork");
        assert!(s.choose_target(resolving));
        assert_eq!(zone_of(&s, retargeter_card), Some(ZoneType::Graveyard));
        assert_eq!(top_spell(&s).answers.chosen, [resolving]);
        resolve_top(&mut s);
        if retargeter == "Fork" {
            assert_eq!(zone_of(&s, cancel_card), Some(ZoneType::Stack));
            resolve_top(&mut s);
            assert_eq!(s.life(1), 20, "the original Cancel still counters Bolt");
        } else {
            assert_eq!(zone_of(&s, cancel_card), Some(ZoneType::Graveyard));
            resolve_top(&mut s);
            assert_eq!(s.life(1), 17, "the redirected Cancel lost its target");
        }
    }
}

#[test]
fn redirect_changes_an_aura_target_but_ignores_targetless_spells() {
    use crate::support::{
        inspect::{permanent_of, top_spell},
        play::{cast, pay_rest, resolve_top},
    };
    use managym::agent::action::ActionSpaceKind;

    for name in ["Pacifism", "Bear Cub", "Divination"] {
        let mut s = five_color_setup(&[name, "Redirect", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let subject = cast(&mut s, name);
        if name == "Pacifism" {
            assert!(s.choose_target(Target::Permanent(ogre)));
        }
        pay_rest(&mut s);
        let original = top_spell(&s).object;
        cast(&mut s, "Redirect");
        assert!(s.choose_target(Target::StackSpell(original)));
        resolve_top(&mut s);
        if name == "Pacifism" {
            assert!(s.choose_target(Target::Permanent(giant)));
        }
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert_eq!(top_spell(&s).object, original);
        resolve_top(&mut s);
        if name == "Pacifism" {
            let aura = permanent_of(&s, subject).unwrap();
            assert_eq!(
                s.game().state.permanents[aura]
                    .as_ref()
                    .unwrap()
                    .attached_to,
                Some(managym::state::game_object::AttachmentTarget::Permanent(
                    card_of(&s, giant)
                ))
            );
        } else if name == "Bear Cub" {
            assert!(permanent_of(&s, subject).is_some());
        } else {
            s.assert_zone_size(0, ZoneType::Hand, 2);
        }
    }
}

#[test]
fn redirect_keeps_the_announced_mode_and_an_unreplaceable_target() {
    use crate::support::{
        inspect::{keywords, top_spell, zone_of},
        play::{cast, choose_mode, resolve_top},
    };
    use managym::state::card::Keyword;

    let mut s = five_color_setup(&["Emerald Charm", "Redirect", "Serra Angel", "Shivan Dragon"]);
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    let dragon = s.force_permanent_on_battlefield(1, "Shivan Dragon");
    let charm = cast(&mut s, "Emerald Charm");
    choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(angel)));
    let original = Target::StackSpell(top_spell(&s).object);
    cast(&mut s, "Redirect");
    assert!(s.choose_target(original));
    let mut missing = s.clone();
    for target in [angel, dragon] {
        let card = card_of(&missing, target);
        move_card(&mut missing, card, ZoneType::Graveyard);
    }
    resolve_top(&mut missing);
    assert_eq!(
        top_spell(&missing).answers.chosen,
        [Target::Permanent(angel)]
    );
    resolve_top(&mut missing);
    assert_eq!(zone_of(&missing, charm), Some(ZoneType::Graveyard));

    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(dragon)));
    assert_eq!(top_spell(&s).bound.chosen_modes().as_slice(), [2]);
    resolve_top(&mut s);
    assert!(keywords(&s, angel).has(Keyword::Flying));
    assert!(!keywords(&s, dragon).has(Keyword::Flying));
}

#[test]
fn cr_113_6m_reassembling_skeleton_activates_only_from_graveyard() {
    let mut s = five_color_setup(&["Reassembling Skeleton"]);
    let card = move_to_hand(&mut s, "Reassembling Skeleton");
    assert!(!can_activate_card(&s, card));

    let exiled = move_card(&mut s, card, ZoneType::Exile);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate_card(&s, exiled));

    let graveyard = move_card(&mut s, exiled, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate_card(&s, graveyard));
    activate_card(&mut s, graveyard, 0);
    settle(&mut s);
    let entered = permanent_of(&s, graveyard).expect("Skeleton returned");
    assert!(tapped(&s, entered));
    // Untap it so the absence of an offer cannot be attributed to tap status.
    s.game_mut().state.permanents[entered]
        .as_mut()
        .unwrap()
        .tapped = false;
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate(&s, entered));
}

#[test]
fn cr_115_7e_redirect_can_swap_arc_trails_distinct_targets() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{card_of, has_action, top_spell, zone_of},
        play::{cast_card, resolve_top, spend_colorless},
    };
    use managym::{
        agent::action::Action,
        experience::{RetargetSubjectView, StackRenderId},
        state::game_object::PlayerId,
    };

    let mut s = five_color_setup(&["Arc Trail", "Redirect", "Runeclaw Bear", "Llanowar Elves"]);
    let bear = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let arc = move_to_hand(&mut s, "Arc Trail");
    cast_card(&mut s, arc);
    assert!(s.choose_target(Target::Permanent(bear)));
    assert!(!s.choose_target(Target::Permanent(bear)));
    assert!(s.choose_target(Target::Permanent(elves)));
    spend_colorless(&mut s);
    let spell = top_spell(&s).object;
    let redirect = force_new_card_in_hand(&mut s, 0, "Redirect");
    cast_card(&mut s, redirect);
    assert!(s.choose_target(Target::StackSpell(spell)));
    resolve_top(&mut s);
    assert!(has_action(&s, |action| matches!(
        action,
        Action::Decline { .. }
    )));
    let mut unchanged = s.clone();
    while has_action(&unchanged, |action| {
        matches!(action, Action::Decline { .. })
    }) {
        crate::support::play::choose(&mut unchanged, |a| matches!(a, Action::Decline { .. }));
    }
    assert_eq!(
        top_spell(&unchanged).answers.chosen,
        [Target::Permanent(bear), Target::Permanent(elves)]
    );
    let mut one_changed = s.clone();
    let player = Target::Player(PlayerId(1));
    assert!(one_changed.choose_target(player));
    crate::support::play::choose(&mut one_changed, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(
        top_spell(&one_changed).answers.chosen,
        [player, Target::Permanent(elves)]
    );
    assert!(s.choose_target(Target::Permanent(elves)));
    let snapshot = s.snapshot();
    s.restore(&snapshot);
    let arc_trail = s
        .game()
        .state
        .stack_objects
        .iter()
        .find(|entry| entry.as_target() == Target::StackSpell(spell))
        .unwrap();
    assert_eq!(
        arc_trail.targets(),
        [Target::Permanent(bear), Target::Permanent(elves)]
    );
    let retarget = s
        .game()
        .decision_context(PlayerId(0))
        .unwrap()
        .retarget
        .unwrap();
    assert!(matches!(
        retarget.subject,
        RetargetSubjectView::Stack { id: StackRenderId(id), label }
            if id == u64::from(arc_trail.id().0) && label == "Arc Trail"
    ));
    assert!(s
        .game()
        .decision_context(PlayerId(1))
        .unwrap()
        .retarget
        .is_none());
    let [Some(chosen)] = retarget.chosen.as_slice() else {
        panic!("expected the first slot to hold Llanowar Elves");
    };
    assert_eq!(
        chosen.display_id,
        s.game().state.permanents[elves].as_ref().unwrap().id.0
    );
    assert!(retarget.keep.is_none());
    assert!(s.choose_target(Target::Permanent(bear)));
    assert_eq!(
        top_spell(&s).answers.chosen,
        [Target::Permanent(elves), Target::Permanent(bear)]
    );
    settle(&mut s);
    assert_eq!(
        zone_of(&s, card_of(&unchanged, elves)),
        Some(ZoneType::Graveyard)
    );
    assert_eq!(s.game().state.permanents[bear].as_ref().unwrap().damage, 1);
}

#[test]
fn departure_each_hoarding_dragon_recovers_only_its_exiled_artifact() {
    use crate::support::{
        game::enter_battlefield,
        inspect::{library_card, zone_of},
        play::{command, pass_until},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    let mut s = five_color_setup(&["Hoarding Dragon", "Hedron Archive", "Leyline Axe"]);
    let dragons = ["Hedron Archive", "Leyline Axe"].map(|name| {
        let artifact = library_card(&s, 0, name);
        let dragon = enter_battlefield(&mut s, "Hoarding Dragon");
        pass_until(&mut s, ActionSpaceKind::Modal);
        command(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
        command(
            &mut s,
            |a| matches!(a, Action::SelectCard {object,..} if *object == artifact),
        );
        settle(&mut s);
        assert_eq!(zone_of(&s, artifact), Some(ZoneType::Exile));
        let observer = managym::agent::observation::Observation::for_player(s.game(), PlayerId(1));
        assert!(
            observer.opponent_cards.iter().any(|row| {
                row.id
                    == s.game().state[crate::support::inspect::now(&s, artifact)]
                        .id
                        .0 as i32
                    && !row.face_down
                    && row.zone == ZoneType::Exile
            }),
            "the exiled artifact is visible to the opponent"
        );
        (card_of(&s, dragon), artifact)
    });
    let root = s.snapshot();
    for index in 0..2 {
        s.restore(&root);
        let (source, artifact) = dragons[index];
        move_card(&mut s, source, ZoneType::Graveyard);
        stack_departures(&mut s);
        pass_until(&mut s, ActionSpaceKind::Modal);
        command(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, artifact), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, dragons[1 - index].1), Some(ZoneType::Exile));
    }

    // A bounced and replayed Dragon is a new object: its death cannot reach
    // the card the earlier appearance exiled.
    s.restore(&root);
    let (source, artifact) = dragons[0];
    let in_hand = move_card(&mut s, source, ZoneType::Hand);
    settle(&mut s);
    move_card(&mut s, in_hand, ZoneType::Battlefield);
    stack_departures(&mut s);
    if s.action_space().kind == ActionSpaceKind::Modal {
        command(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
    }
    settle(&mut s);
    move_card(&mut s, source, ZoneType::Graveyard);
    stack_departures(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, artifact), Some(ZoneType::Exile));
}

#[test]
fn hoarding_dragon_dying_before_its_search_leaves_the_hoard_exiled() {
    use crate::support::{
        game::five_color_setup,
        inspect::{library_card, permanent_of, zone_of},
        play::{cast, choose_mode, resolve_top, select_card, spend_colorless},
    };
    let mut s = five_color_setup(&["Hoarding Dragon", "Sol Ring", "Hero's Downfall"]);
    let ring = library_card(&s, 0, "Sol Ring");
    let dragon = cast(&mut s, "Hoarding Dragon");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    let body = permanent_of(&s, dragon).unwrap();
    cast(&mut s, "Hero's Downfall");
    assert!(s.choose_target(Target::Permanent(body)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, dragon), Some(ZoneType::Graveyard));
    resolve_top(&mut s);
    if s.action_space().kind == managym::agent::action::ActionSpaceKind::Modal {
        choose_mode(&mut s, 0);
    }
    assert_eq!(zone_of(&s, ring), Some(ZoneType::Library));
    resolve_top(&mut s);
    choose_mode(&mut s, 0);
    select_card(&mut s, ring);
    settle(&mut s);
    assert_eq!(zone_of(&s, ring), Some(ZoneType::Exile));
}

#[test]
fn reassembling_skeleton_returns_only_its_activated_appearance_tapped() {
    use crate::support::{game::move_from_library, play::activate_card};
    let mut s = five_color_setup(&["Reassembling Skeleton"]);
    s.set_player_mana_pool(0, "1B");
    let skeleton = move_from_library(&mut s, 0, "Reassembling Skeleton", ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, skeleton, 0);
    let mut blink = s.clone();
    assert_eq!(blink.game().state.stack_objects.len(), 1);
    let exiled = move_card(&mut blink, skeleton, ZoneType::Exile);
    let mut exiled_only = blink.clone();
    settle(&mut exiled_only);
    assert_eq!(
        exiled_only.game().state.zones.zone_of(exiled),
        Some(ZoneType::Exile)
    );
    move_card(&mut blink, exiled, ZoneType::Graveyard);
    settle(&mut blink);
    assert!(permanent_of(&blink, skeleton).is_none());
    settle(&mut s);
    let permanent = permanent_of(&s, skeleton).unwrap();
    assert!(
        s.game().state.permanents[permanent]
            .as_ref()
            .unwrap()
            .tapped
    );
}

/// Academy names an ability's source in a public zone only while it is the
/// exact appearance that activated it (CR 400.7): a graveyard card that left
/// and returned is a new object, though it keeps its public card id.
#[test]
fn reassembling_skeleton_ability_names_its_graveyard_source_until_it_moves() {
    use crate::support::{game::move_from_library, play::activate_card};
    use managym::agent::observation::Observation;
    use managym::experience::SubjectRef;
    let mut s = five_color_setup(&["Reassembling Skeleton"]);
    s.set_player_mana_pool(0, "1B");
    let skeleton = move_from_library(&mut s, 0, "Reassembling Skeleton", ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, skeleton, 0);
    let key = format!("stack_source:{}", s.game().state.stack_objects[0].id().0);
    let graveyard_id = |s: &Scenario| -> u32 {
        let observation = Observation::for_player(s.game(), PlayerId(0));
        let [card] = observation
            .agent_cards
            .iter()
            .filter(|card| card.zone == ZoneType::Graveyard)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one graveyard card");
        };
        card.id as u32
    };
    let Some(SubjectRef::Object { id }) = s.game().presentation_subjects().get(&key).cloned()
    else {
        panic!("the graveyard source is named");
    };
    assert_eq!(id.entity, graveyard_id(&s));

    let exiled = move_card(&mut s, skeleton, ZoneType::Exile);
    assert!(!s.game().presentation_subjects().contains_key(&key));
    move_card(&mut s, exiled, ZoneType::Graveyard);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert!(!s.game().presentation_subjects().contains_key(&key));
}

/// Ajani's Pridemate grows by one counter per life-gain event, whatever the
/// amount gained.
#[test]
fn ajanis_pridemate_gets_one_counter_per_life_gain_event() {
    use crate::support::{
        game::five_color_setup,
        inspect::counters_of,
        play::{cast, enter_and_settle, settle},
    };
    use managym::state::{game_object::Target, permanent::CounterKind};
    let mut s = five_color_setup(&[
        "Ajani's Pridemate",
        "Dazzling Angel",
        "Gray Ogre",
        "Sorin's Thirst",
        "Hill Giant",
    ]);
    let mate = enter_and_settle(&mut s, "Ajani's Pridemate");
    let mate = crate::support::inspect::permanent_of(&s, mate).unwrap();
    enter_and_settle(&mut s, "Dazzling Angel");
    assert_eq!(counters_of(&s, mate, CounterKind::PlusOnePlusOne), 0);
    enter_and_settle(&mut s, "Gray Ogre");
    assert_eq!(s.life(0), 21);
    assert_eq!(counters_of(&s, mate, CounterKind::PlusOnePlusOne), 1);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast(&mut s, "Sorin's Thirst");
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(s.life(0), 23);
    assert_eq!(counters_of(&s, mate, CounterKind::PlusOnePlusOne), 2);
}

#[test]
fn ajanis_pridemate_dies_before_its_simultaneous_lifegain_trigger_resolves() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{card_of, zone_of},
        play::{attack_with_group, choose, pass_until},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::zone::ZoneType,
    };

    let mut s = five_color_setup(&["Ajani's Pridemate", "Healer's Hawk", "Runeclaw Bear"]);
    let mate = s.force_permanent_on_battlefield(0, "Ajani's Pridemate");
    let hawk = s.force_permanent_on_battlefield(0, "Healer's Hawk");
    let bear = s.force_permanent_on_battlefield(1, "Runeclaw Bear");
    let card = card_of(&s, mate);
    for attacker in [mate, hawk] {
        clear_summoning_sickness(&mut s, attacker);
    }
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[mate, hawk]);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    choose(&mut s, |a| {
        matches!(a, Action::DeclareBlocker { blocker, attacker: Some(attacker), .. }
        if *blocker == bear && *attacker == mate)
    });
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(0, 21);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// Pass priority until the trigger's two-way "you may search" choice.
fn reach_search_choice(s: &mut Scenario) {
    use managym::agent::action::Action;
    for _ in 0..30 {
        let space = s.action_space();
        if space
            .actions
            .iter()
            .filter(|a| matches!(a, Action::ChooseMode { .. }))
            .count()
            == 2
        {
            return;
        }
        let index = space
            .actions
            .iter()
            .position(|a| matches!(a, Action::PassPriority { .. }))
            .unwrap_or(0);
        s.step_action(index);
    }
    panic!("no search choice offered");
}

/// Primeval Titan's entry search takes up to two lands (nonbasics included),
/// which enter tapped.
#[test]
fn primeval_titan_fetches_two_lands_tapped_on_entry() {
    use crate::support::play::choose_mode;
    use crate::support::{inspect::offered_cards_with_aliases, play::select_card};
    use managym::agent::action::Action;
    let mut s = five_color_setup(&["Primeval Titan", "Forest", "Plains"]);
    cast(&mut s, "Primeval Titan");
    reach_search_choice(&mut s);
    choose_mode(&mut s, 0);
    let before = s.battlefield_permanents_named(0, "Forest").len()
        + s.battlefield_permanents_named(0, "Plains").len();
    for finish in ["Find nothing", "Finish searching"] {
        for _ in 0..30 {
            if s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. }))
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
        let frame = s.game().semantic_decision_frame().unwrap();
        assert!(
            frame.offers.iter().any(|offer| offer.label == finish),
            "{finish}"
        );
        let offered = offered_cards_with_aliases(&s)[0];
        select_card(&mut s, offered);
    }
    settle(&mut s);
    let lands: Vec<_> = ["Forest", "Plains"]
        .iter()
        .flat_map(|n| s.battlefield_permanents_named(0, n))
        .collect();
    assert_eq!(lands.len(), before + 2);
    assert!(lands.iter().rev().take(2).all(|l| tapped(&s, *l)));
}

/// "You may search": declining leaves the battlefield and library order
/// alone, with no shuffle.
#[test]
fn primeval_titan_may_decline_its_search_without_shuffling() {
    use crate::support::play::choose_mode;
    let mut s = five_color_setup(&["Primeval Titan", "Forest", "Plains"]);
    cast(&mut s, "Primeval Titan");
    let lands_before = s.battlefield_permanents_named(0, "Forest").len()
        + s.battlefield_permanents_named(0, "Plains").len();
    reach_search_choice(&mut s);
    let library = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Library, PlayerId(0))
        .to_vec();
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Forest").len()
            + s.battlefield_permanents_named(0, "Plains").len(),
        lands_before
    );
    assert_eq!(
        s.game()
            .state
            .zones
            .zone_objects(ZoneType::Library, PlayerId(0))
            .to_vec(),
        library
    );
}

/// "Land cards", not basic land cards: a nonbasic land is offered too.
#[test]
fn primeval_titan_offers_nonbasic_lands() {
    use crate::support::{
        inspect::{library_card, offered_cards_with_aliases},
        play::choose_mode,
    };
    use managym::agent::action::Action;
    let mut s = five_color_setup(&["Primeval Titan", "Dryad Arbor"]);
    cast(&mut s, "Primeval Titan");
    reach_search_choice(&mut s);
    choose_mode(&mut s, 0);
    for _ in 0..30 {
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::SelectCard { .. }))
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
    let arbor = library_card(&s, 0, "Dryad Arbor");
    assert!(offered_cards_with_aliases(&s).contains(&arbor));
}

/// "Whenever Primeval Titan enters or attacks": attacking offers the same
/// optional search, and the fetched land enters tapped.
#[test]
fn primeval_titan_attack_trigger_fetches_a_tapped_land() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::offered_cards_with_aliases,
        play::{attack_with_group, choose_mode, select_card},
    };
    let mut s = five_color_setup(&["Primeval Titan", "Forest"]);
    let titan = s.force_permanent_on_battlefield(0, "Primeval Titan");
    clear_summoning_sickness(&mut s, titan);
    let before = s.battlefield_permanents_named(0, "Forest").len();
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[titan]);
    reach_search_choice(&mut s);
    choose_mode(&mut s, 0);
    let offered = offered_cards_with_aliases(&s)[0];
    select_card(&mut s, offered);
    settle(&mut s);
    let forests = s.battlefield_permanents_named(0, "Forest");
    assert_eq!(forests.len(), before + 1);
    assert!(tapped(&s, *forests.last().unwrap()));
}

/// 2010-08-15 rulings: the creature returns tapped at the next end step even
/// if the Maze is gone, and it is still attacking in the end of combat step.
#[test]
fn mystifying_maze_returns_an_attacker_tapped() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, move_card},
        inspect::{card_of, now, zone_of},
        play::{attack_with, choose, settle, spend_colorless},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{game_object::Target, zone::ZoneType},
    };

    for end_of_combat in [false, true] {
        let mut s = five_color_setup(&["Mystifying Maze", "Gray Ogre"]);
        let maze = s.force_permanent_on_battlefield(1, "Mystifying Maze");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let card = card_of(&s, ogre);
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        if end_of_combat {
            s.advance_to_active_step(0, StepKind::EndOfCombat);
        }
        s.set_player_mana_pool(1, "4");
        s.pass_priority();
        choose(
            &mut s,
            |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == maze),
        );
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        let maze_card = card_of(&s, maze);
        move_card(&mut s, maze_card, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Exile));
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        let back = s.battlefield_permanents_named(0, "Gray Ogre");
        assert!(s.game().state.permanents[back[0]].as_ref().unwrap().tapped);
    }
}

/// 2010-08-15 ruling: the creature may be attacking a planeswalker.
#[test]
fn mystifying_maze_exiles_a_planeswalkers_attacker() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, set_counters},
        play::{choose, settle, spend_colorless},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{
            game_object::{AttackTarget, Target},
            permanent::CounterKind,
        },
    };

    let mut s = five_color_setup(&["Mystifying Maze", "Gray Ogre", "Ajani, Caller of the Pride"]);
    let maze = s.force_permanent_on_battlefield(1, "Mystifying Maze");
    let walker = s.force_permanent_on_battlefield(1, "Ajani, Caller of the Pride");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    set_counters(&mut s, walker, CounterKind::Loyalty, 4);
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    choose(&mut s, |a| {
        matches!(
            a,
            Action::DeclareAttacker {
                attack: Some(AttackTarget::Permanent(_)),
                ..
            }
        )
    });
    s.set_player_mana_pool(1, "4");
    s.pass_priority();
    choose(
        &mut s,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == maze),
    );
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
}

#[test]
fn preordain_scries_two_then_draws_one() {
    use managym::agent::action::{Action, ActionSpaceKind};
    let mut s = five_color_setup(&["Preordain"]);
    cast(&mut s, "Preordain");
    crate::support::play::spend_colorless(&mut s);
    crate::support::play::pass_until(&mut s, ActionSpaceKind::Scry);
    let before = s.zone_size(0, ZoneType::Hand);
    let mut scried = 0;
    while s.action_space().kind == ActionSpaceKind::Scry {
        crate::support::play::choose(&mut s, |a| {
            matches!(
                a,
                Action::ScryCard {
                    to_bottom: false,
                    ..
                }
            )
        });
        scried += 1;
    }
    assert_eq!(scried, 2);
    assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
}

#[test]
fn pyretic_ritual_adds_three_red_as_it_resolves() {
    let mut s = five_color_unfunded_setup_for_ritual();
    cast(&mut s, "Pyretic Ritual");
    crate::support::play::pay_rest(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 3);
}

fn five_color_unfunded_setup_for_ritual() -> Scenario {
    let mut s = crate::support::game::five_color_unfunded_setup(&["Pyretic Ritual"]);
    s.set_player_mana_pool(0, "1R");
    s
}

#[test]
fn leyline_of_anticipation_allows_spells_on_the_opponents_turn() {
    use crate::support::{inspect::can_cast, play::cast_card};
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&["Leyline of Anticipation", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Leyline of Anticipation");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(0, "2R");
    s.pass_priority();
    assert!(can_cast(&s, ogre));
    cast_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}

/// Cranial Insertion, Quiz on Ice #8. Suspend borrows cast timing, while
/// land plays and equip activations follow their own timing rules.
#[test]
fn leyline_of_anticipation_changes_suspend_but_not_land_or_equip_timing() {
    use crate::support::game::force_new_card_in_hand;
    use crate::support::inspect::can_play_land;
    use managym::agent::action::Action;

    for with_leyline in [false, true] {
        let mut s = five_color_setup(&[
            "Leyline of Anticipation",
            "Gray Ogre",
            "Fireshrieker",
            "Dryad Arbor",
            "Living End",
        ]);
        if with_leyline {
            s.force_permanent_on_battlefield(0, "Leyline of Anticipation");
        }
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let equipment = s.force_permanent_on_battlefield(0, "Fireshrieker");
        s.advance_to_active_step(1, StepKind::Main);
        let arbor = force_new_card_in_hand(&mut s, 0, "Dryad Arbor");
        let suspend = force_new_card_in_hand(&mut s, 0, "Living End");
        s.set_player_mana_pool(0, "2BB");
        s.pass_priority();
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        assert!(!can_play_land(&s, arbor));
        assert!(!can_activate(&s, equipment));
        assert_eq!(
            s.action_space().actions.iter().any(
                |action| matches!(action, Action::Suspend { object, .. } if *object == suspend)
            ),
            with_leyline
        );
    }
}

#[test]
fn autumns_veil_stops_blue_spells_from_countering_but_not_red_ones() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand};
    use crate::support::play::{cast, cast_card, settle, spend_colorless};

    let mut s = five_color_setup(&["Autumn's Veil", "Lightning Bolt", "Counterspell"]);
    cast(&mut s, "Autumn's Veil");
    spend_colorless(&mut s);
    settle(&mut s);
    cast(&mut s, "Lightning Bolt");
    s.choose_target(Target::Player(PlayerId(1)));
    spend_colorless(&mut s);
    let bolt = match s.game().state.stack_objects.last().unwrap() {
        managym::state::stack_object::StackObject::Spell(spell) => spell.object,
        _ => panic!("a spell"),
    };
    s.pass_priority();
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    cast_card(&mut s, counter);
    s.choose_target(Target::StackSpell(bolt));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.game().state.players[1].life, 17);
}

/// CR 608.2b — check the original target again after Veil resolves.
#[test]
fn autumns_veil_in_response_fizzles_blue_and_black_spells_on_resolution() {
    use crate::support::game::force_new_card_in_hand;
    use crate::support::play::{cast_card, cast_profile, spend_colorless};
    use managym::state::card::SpellProfile;

    for (spell, profile, survives) in [
        ("Unsummon", SpellProfile::Front, true),
        ("Fatal Push", SpellProfile::Front, true),
        // The green Hunter is cast as Puny Snack, a black Adventure.
        ("Gingerbread Hunter", SpellProfile::Adventure, true),
        ("Lightning Bolt", SpellProfile::Front, false),
    ] {
        let mut s = five_color_setup(&["Autumn's Veil", spell, "Savannah Lions"]);
        let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
        let card = card_of(&s, lions);
        let veil = force_new_card_in_hand(&mut s, 1, "Autumn's Veil");
        let source = move_to_hand(&mut s, spell);
        cast_profile(&mut s, source, profile);
        assert!(s.choose_target(Target::Permanent(lions)));
        spend_colorless(&mut s);
        s.pass_priority();
        cast_card(&mut s, veil);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(permanent_of(&s, card).is_some(), survives, "{spell}");
    }
}

#[test]
fn autumns_veil_blocks_redirect_to_a_protected_creature() {
    use crate::support::{inspect::top_spell, play::resolve_top};

    let mut s = five_color_setup(&["Autumn's Veil", "Fatal Push", "Redirect", "Savannah Lions"]);
    let protected = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let original = s.force_permanent_on_battlefield(1, "Savannah Lions");
    let other = s.force_permanent_on_battlefield(1, "Savannah Lions");
    cast(&mut s, "Autumn's Veil");
    settle(&mut s);
    cast(&mut s, "Fatal Push");
    assert!(!s.choose_target(Target::Permanent(protected)));
    assert!(s.choose_target(Target::Permanent(original)));
    let push = Target::StackSpell(top_spell(&s).object);
    cast(&mut s, "Redirect");
    assert!(s.choose_target(push));
    resolve_top(&mut s);
    assert!(!s.choose_target(Target::Permanent(protected)));
    assert!(s.choose_target(Target::Permanent(other)));
    assert_eq!(top_spell(&s).answers.chosen, [Target::Permanent(other)]);
}

#[test]
fn autumns_veil_covers_a_land_animated_later_until_cleanup() {
    use crate::support::play::animate_land;

    let mut s = five_color_setup(&["Autumn's Veil", "Unsummon", "Mishra's Factory", "Gray Ogre"]);
    let factory = s.force_permanent_on_battlefield(0, "Mishra's Factory");
    let other = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Autumn's Veil");
    settle(&mut s);
    let animate_and_cast = |s: &mut Scenario| {
        animate_land(s, factory, 0, "1");
        s.set_player_mana_pool(0, "U");
        cast(s, "Unsummon");
    };
    animate_and_cast(&mut s);
    assert!(!s.choose_target(Target::Permanent(factory)));
    assert!(s.choose_target(Target::Permanent(other)));
    settle(&mut s);

    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    animate_and_cast(&mut s);
    assert!(s.choose_target(Target::Permanent(factory)));
}

#[test]
fn autumns_veil_stops_blue_and_black_spells_from_targeting_your_creatures_only_this_turn() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand};
    use crate::support::play::{cast, cast_card, settle, spend_colorless};

    let mut s = five_color_setup(&["Autumn's Veil", "Fatal Push", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Autumn's Veil");
    spend_colorless(&mut s);
    settle(&mut s);
    let push = force_new_card_in_hand(&mut s, 1, "Fatal Push");
    s.pass_priority();
    cast_card(&mut s, push);
    assert!(!s.choose_target(Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(theirs)));
}

/// Ruling 2010-08-15: Autumn's Veil has no effect on abilities, so a blue
/// permanent's activated ability can still target the protected creature.
#[test]
fn autumns_veil_does_not_stop_a_blue_sources_activated_ability_from_targeting() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::offered_targets;
    use crate::support::play::{activate, cast, settle, spend_colorless};

    let mut s = five_color_setup(&["Autumn's Veil", "Hapatra, the Desert Frost", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let hapatra = s.force_permanent_on_battlefield(1, "Hapatra, the Desert Frost");
    s.game_mut().state.permanents[ogre].as_mut().unwrap().tap();
    cast(&mut s, "Autumn's Veil");
    spend_colorless(&mut s);
    settle(&mut s);
    s.pass_priority();
    activate(&mut s, hapatra, 0);
    assert!(offered_targets(&s).contains(&Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(!tapped(&s, ogre));
}

/// Autumn's Veil is itself a spell and can be countered by a blue spell; it
/// protects only after it resolves.
#[test]
fn autumns_veil_itself_can_be_countered() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand};
    use crate::support::inspect::{now, zone_of};
    use crate::support::play::{cast, cast_card, settle, spend_colorless};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Autumn's Veil", "Counterspell"]);
    let veil = cast(&mut s, "Autumn's Veil");
    spend_colorless(&mut s);
    let spell = match s.game().state.stack_objects.last().unwrap() {
        managym::state::stack_object::StackObject::Spell(spell) => spell.object,
        _ => panic!("a spell"),
    };
    s.pass_priority();
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(spell)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, veil)), Some(ZoneType::Graveyard));
}

/// CR 611.2c: "creatures you control can't be the targets" changes the rules,
/// not a characteristic, so it follows the creatures controlled now: ones
/// that enter after Veil resolves are covered.
#[test]
fn autumns_veil_protects_a_creature_that_enters_afterwards() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand};
    use crate::support::play::{cast, cast_card, settle, spend_colorless};

    let mut s = five_color_setup(&["Autumn's Veil", "Fatal Push", "Gray Ogre"]);
    cast(&mut s, "Autumn's Veil");
    spend_colorless(&mut s);
    settle(&mut s);
    let late = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let their_late = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let push = force_new_card_in_hand(&mut s, 1, "Fatal Push");
    s.pass_priority();
    cast_card(&mut s, push);
    assert!(!s.choose_target(Target::Permanent(late)));
    assert!(s.choose_target(Target::Permanent(their_late)));
}

/// CR 611.2c: the shield is the caster's, applied to whatever they control
/// when the spell is cast: a creature taken from them is exposed and one they
/// take is covered.
#[test]
fn autumns_veil_follows_control_of_the_creature() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand};
    use crate::support::play::{cast, cast_card, settle, spend_colorless};
    use managym::state::effect::{Affected, EffectDuration, Modification};
    use managym::state::game_object::PlayerId;

    let mut s = five_color_setup(&["Autumn's Veil", "Fatal Push", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Autumn's Veil");
    spend_colorless(&mut s);
    settle(&mut s);
    for (object, controller) in [(mine, PlayerId(1)), (theirs, PlayerId(0))] {
        let card = crate::support::inspect::card_of(&s, object);
        s.game_mut().apply_continuous(
            None,
            controller,
            [Affected::Object(card)],
            Modification::Control,
            EffectDuration::EndOfTurn,
        );
    }
    let push = force_new_card_in_hand(&mut s, 1, "Fatal Push");
    s.pass_priority();
    let mut other = s.clone();
    cast_card(&mut s, push);
    assert!(s.choose_target(Target::Permanent(mine)));
    cast_card(&mut other, push);
    assert!(!other.choose_target(Target::Permanent(theirs)));
}

fn cast_lich(s: &mut Scenario) -> managym::state::game_object::ObjectId {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, resolve_top},
    };
    let lich = force_new_card_in_hand(s, 0, "Phylactery Lich");
    s.set_player_mana_pool(0, "BBB");
    cast_card(s, lich);
    resolve_top(s);
    lich
}

/// CR 614.1c: the Lich puts a phylactery counter on an artifact already on
/// the battlefield; losing that artifact sacrifices the Lich (CR 603.8).
#[test]
fn phylactery_lich_marks_an_artifact_and_dies_when_it_leaves() {
    use crate::support::{game::five_color_unfunded_setup, inspect::counters_of};
    use managym::state::permanent::CounterKind;
    let mut s = five_color_unfunded_setup(&["Phylactery Lich", "Sol Ring", "Disenchant"]);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let lich = cast_lich(&mut s);
    settle(&mut s);
    assert_eq!(counters_of(&s, ring, CounterKind::Phylactery), 1);
    assert!(permanent_of(&s, lich).is_some());
    let disenchant = crate::support::game::force_new_card_in_hand(&mut s, 0, "Disenchant");
    s.set_player_mana_pool(0, "1W");
    crate::support::play::cast_card(&mut s, disenchant);
    assert!(s.choose_target(Target::Permanent(ring)));
    crate::support::play::resolve_top(&mut s);
    settle(&mut s);
    assert!(permanent_of(&s, lich).is_none());
}

/// Ruling 2018-07-13: with no artifact, the Lich enters and is sacrificed.
#[test]
fn phylactery_lich_without_an_artifact_is_sacrificed() {
    use crate::support::game::five_color_unfunded_setup;
    let mut s = five_color_unfunded_setup(&["Phylactery Lich"]);
    let lich = cast_lich(&mut s);
    settle(&mut s);
    assert!(permanent_of(&s, lich).is_none());
}

/// Ruling 2018-07-13: the sacrifice is a state trigger, so countering it while
/// no artifact is controlled re-triggers it and the Lich is still sacrificed.
#[test]
fn phylactery_lich_state_trigger_retriggers_when_countered() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::cast_card,
    };
    let mut s = five_color_unfunded_setup(&["Phylactery Lich", "Stifle"]);
    let lich = cast_lich(&mut s);
    let trigger = Target::StackAbility(s.game().state.stack_objects.last().unwrap().id());
    let stifle = force_new_card_in_hand(&mut s, 0, "Stifle");
    s.set_player_mana_pool(0, "U");
    cast_card(&mut s, stifle);
    assert!(s.choose_target(trigger));
    s.pass_priority();
    s.pass_priority();
    assert!(
        permanent_of(&s, lich).is_some(),
        "countered trigger spares the Lich for now"
    );
    settle(&mut s);
    assert!(permanent_of(&s, lich).is_none());
}

/// An opponent's artifact is not a choice: the Lich marks nothing and is
/// sacrificed.
#[test]
fn phylactery_lich_ignores_artifacts_it_does_not_control() {
    use crate::support::{game::five_color_unfunded_setup, inspect::counters_of};
    use managym::state::permanent::CounterKind;
    let mut s = five_color_unfunded_setup(&["Phylactery Lich", "Sol Ring"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let lich = cast_lich(&mut s);
    settle(&mut s);
    assert_eq!(counters_of(&s, ring, CounterKind::Phylactery), 0);
    assert!(permanent_of(&s, lich).is_none());
}

/// CR 614.12: an artifact entering with the Lich is not on the battlefield
/// yet, so it cannot be chosen and the Lich is sacrificed.
#[test]
fn phylactery_lich_ignores_an_artifact_entering_with_it() {
    use crate::support::{
        cards::resolve_genesis_wave_into,
        game::five_color_unfunded_setup,
        inspect::{counters_of, now},
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_unfunded_setup(&["Genesis Wave", "Phylactery Lich", "Sol Ring"]);
    s.set_player_mana_pool(0, "4GGG");
    let entering = resolve_genesis_wave_into(&mut s, &["Phylactery Lich", "Sol Ring"], 4);
    let ring = permanent_of(&s, now(&s, entering[1])).expect("Sol Ring entered");
    assert_eq!(counters_of(&s, ring, CounterKind::Phylactery), 0);
    assert!(permanent_of(&s, now(&s, entering[0])).is_none());
}

/// Grave Titan: deathtouch, and two 2/2 Zombies when it enters and again
/// each time it attacks.
#[test]
fn grave_titan_makes_two_zombies_on_enter_and_on_attack() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::keywords,
        play::{attack_with, cast, settle},
    };
    use managym::state::card::Keyword;

    let mut s = five_color_setup(&["Grave Titan"]);
    cast(&mut s, "Grave Titan");
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Zombie Token").len(), 2);
    let titan = s.battlefield_permanents_named(0, "Grave Titan")[0];
    assert!(keywords(&s, titan).has(Keyword::Deathtouch));
    clear_summoning_sickness(&mut s, titan);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, titan);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Zombie Token").len(), 4);
}

/// Steel Overseer counts only your artifact creatures, itself included.
#[test]
fn steel_overseer_pumps_each_artifact_creature_you_control_including_itself() {
    use crate::support::game::{clear_summoning_sickness, five_color_setup};
    use crate::support::inspect::counters_of;
    use crate::support::play::{activate, settle};
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&[
        "Steel Overseer",
        "Foreboding Statue",
        "Gray Ogre",
        "Sol Ring",
    ]);
    let overseer = s.force_permanent_on_battlefield(0, "Steel Overseer");
    let statue = s.force_permanent_on_battlefield(0, "Foreboding Statue");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let theirs = s.force_permanent_on_battlefield(1, "Foreboding Statue");
    clear_summoning_sickness(&mut s, overseer);
    activate(&mut s, overseer, 0);
    settle(&mut s);
    let plus =
        |s: &crate::support::game::Scenario, id| counters_of(s, id, CounterKind::PlusOnePlusOne);
    assert_eq!(plus(&s, overseer), 1);
    assert_eq!(plus(&s, statue), 1);
    assert_eq!(plus(&s, ogre), 0);
    assert_eq!(plus(&s, ring), 0);
    assert_eq!(plus(&s, theirs), 0);
}

#[test]
fn autumns_veil_protects_a_later_creature_from_counterspell_but_not_mana_tithe() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{top_spell, zone_of},
        play::{cast_card, pay_rest, resolve_top},
    };
    use managym::agent::action::ActionType;
    for (counter, expected) in [
        ("Counterspell", ZoneType::Battlefield),
        ("Mana Tithe", ZoneType::Graveyard),
    ] {
        let mut s = five_color_setup(&["Autumn's Veil", "Elvish Mystic", counter]);
        cast(&mut s, "Autumn's Veil");
        pay_rest(&mut s);
        settle(&mut s);
        let response = force_new_card_in_hand(&mut s, 1, counter);
        let elf = cast(&mut s, "Elvish Mystic");
        pay_rest(&mut s);
        let spell = top_spell(&s).object;
        s.pass_priority();
        cast_card(&mut s, response);
        assert!(s.choose_target(Target::StackSpell(spell)));
        pay_rest(&mut s);
        if counter == "Mana Tithe" {
            s.pass_priority();
            s.pass_priority();
            assert!(s.take_action_by_type(ActionType::DeclineChoice));
        } else {
            resolve_top(&mut s);
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, elf), Some(expected));
        assert_eq!(zone_of(&s, response), Some(ZoneType::Graveyard));
    }
}

#[test]
fn sun_titan_returns_a_cheap_permanent_card_and_skips_spells_and_big_cards() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::library_card,
        play::{enter_until_target, settle},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Sun Titan", "Gray Ogre", "Serra Angel", "Lightning Bolt"]);
    let ogre = library_card(&s, 0, "Gray Ogre");
    let angel = library_card(&s, 0, "Serra Angel");
    let bolt = library_card(&s, 0, "Lightning Bolt");
    let land = library_card(&s, 0, "Mountain");
    let [ogre, angel, bolt, land] =
        [ogre, angel, bolt, land].map(|card| move_card(&mut s, card, ZoneType::Graveyard));
    enter_until_target(&mut s, "Sun Titan");
    let offered = crate::support::inspect::offered_targets(&s);
    let card = Target::GraveyardCard;
    assert!(offered.contains(&card(ogre)) && offered.contains(&card(land)));
    assert!(!offered.contains(&card(angel)) && !offered.contains(&card(bolt)));
    assert!(s.choose_target(card(land)));
    settle(&mut s);
    assert!(crate::support::inspect::permanent_of(&s, land).is_some());
}

#[test]
fn sword_of_vengeance_equips_for_three_with_five_keywords() {
    use crate::support::{
        inspect::{keywords, permanent_named},
        play::spend_colorless,
    };
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Sword of Vengeance", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    s.set_player_mana_pool(0, "8");
    cast(&mut s, "Sword of Vengeance");
    settle(&mut s);
    let sword = permanent_named(&s, "Sword of Vengeance");
    crate::support::play::activate(&mut s, sword, 0);
    assert!(s.choose_target(Target::Permanent(giant)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(giant).pt(), (5, 3));
    let k = keywords(&s, giant);
    for keyword in [
        Keyword::FirstStrike,
        Keyword::Vigilance,
        Keyword::Trample,
        Keyword::Haste,
    ] {
        assert!(k.has(keyword), "{keyword:?}");
    }
}
