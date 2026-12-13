//! Tests for cards filed in `src/inv.rs`, in card order.

use crate::support::{
    game::five_color_setup,
    inspect::{library_card, offered_cards, tapped, zone_of},
    play::{activate, select_card, settle},
};
use managym::state::zone::ZoneType;

#[test]
fn captain_sisay_finds_only_a_legendary_card() {
    let mut s = five_color_setup(&["Captain Sisay", "Gray Ogre"]);
    let sisay = s.force_permanent_on_battlefield(0, "Captain Sisay");
    crate::support::game::clear_summoning_sickness(&mut s, sisay);
    s.game_mut().scenario_refresh_priority().unwrap();
    let ogre = library_card(&s, 0, "Gray Ogre");
    let legend = library_card(&s, 0, "Captain Sisay");
    activate(&mut s, sisay, 0);
    for _ in 0..4 {
        if offered_cards(&s).contains(&legend) {
            break;
        }
        s.pass_priority();
    }
    assert!(!offered_cards(&s).contains(&ogre));
    select_card(&mut s, legend);
    settle(&mut s);
    assert_eq!(zone_of(&s, legend), Some(ZoneType::Hand));
    assert!(tapped(&s, sisay));
}

#[test]
fn foundations_5e_opt() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{hand, library};
    use crate::support::play::{cast, choose, pass_until};
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::game_object::PlayerId;
    let mut s = five_color_setup(&["Opt"]);
    cast(&mut s, "Opt");
    pass_until(&mut s, ActionSpaceKind::Scry);
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    let order = library(&s, 0);
    let (top, second) = (order[order.len() - 1], order[order.len() - 2]);
    for bottom in [false, true] {
        let mut fork = s.clone();
        choose(
            &mut fork,
            |a| matches!(a, Action::ScryCard { to_bottom, .. } if *to_bottom == bottom),
        );
        // The draw follows the scry within the same resolution.
        assert!(fork.game().state.stack_objects.is_empty());
        let drawn = if bottom { second } else { top };
        assert!(hand(&fork, 0).contains(&crate::support::inspect::now(&fork, drawn)));
        if bottom {
            assert_eq!(library(&fork, 0)[0], top);
        }
    }
}

#[test]
fn cr_700_3c_fact_or_fiction_piles_remain_in_the_library() {
    use crate::support::{
        inspect::{hand, library, now},
        play::{cast, choose_mode, resolve_top},
    };
    use managym::{
        agent::{observation::Observation, observation_rows::InputRows},
        flow::{decision::Decision, decision_group::DecisionSpec},
        state::game_object::PlayerId,
    };

    let caster = PlayerId(0);
    let splitter = PlayerId(1);
    let mut s = five_color_setup(&["Fact or Fiction"]);
    s.set_player_mana_pool(0, "3U");
    cast(&mut s, "Fact or Fiction");
    let original_library = library(&s, 0);
    let top: Vec<_> = original_library.iter().rev().take(5).copied().collect();
    let assert_revealed_in_library = |s: &crate::support::game::Scenario| {
        assert_eq!(library(s, 0), original_library);
        assert!(hand(s, 0).is_empty());
        for viewer in [caster, splitter] {
            let obs = Observation::for_player(s.game(), viewer);
            let owner_cards = if viewer == caster {
                &obs.agent_cards
            } else {
                &obs.opponent_cards
            };
            for &object in &top {
                let public_id = s.game().state[object].id.0 as i32;
                assert!(owner_cards.iter().any(|card| card.id == public_id));
                assert_eq!(zone_of(s, object), Some(ZoneType::Library));
            }
            InputRows::read(&obs, &Default::default()).unwrap();
        }
    };
    resolve_top(&mut s);

    let group = s.game().decision(Some(splitter)).unwrap();
    assert!(matches!(
        group.spec,
        DecisionSpec::PartitionPiles { public: true, .. }
    ));
    assert_eq!(s.action_space().player, Some(splitter));
    for mode in [0, 1, 0, 1, 1] {
        assert_revealed_in_library(&s);
        choose_mode(&mut s, mode);
    }
    assert_revealed_in_library(&s);
    assert!(matches!(
        &s.game().state.suspended_decision.as_ref().unwrap().decision,
        Decision::ChoosePile { player, owner, public: true, .. } if *player == caster && *owner == caster
    ));
    assert_eq!(s.action_space().player, Some(caster));
    let obs = Observation::for_player(s.game(), caster);
    assert!(obs.action_space.actions[1]
        .description
        .as_ref()
        .unwrap()
        .starts_with("Choose second pile ("));

    for mode in [0, 1] {
        let mut branch = s.clone();
        choose_mode(&mut branch, mode);
        assert_eq!(
            library(&branch, 0),
            original_library[..original_library.len() - 5]
        );
        for (index, &object) in top.iter().enumerate() {
            let first = index == 0 || index == 2;
            let to = if first == (mode == 0) {
                ZoneType::Hand
            } else {
                ZoneType::Graveyard
            };
            assert_eq!(zone_of(&branch, now(&branch, object)), Some(to));
        }
        let seen = Observation::for_player(branch.game(), splitter);
        assert_eq!(
            seen.opponent.known_hand.values().sum::<u32>(),
            if mode == 0 { 2 } else { 3 }
        );
    }
}

#[test]
fn fact_or_fiction_can_make_and_choose_an_empty_pile() {
    use crate::support::{
        inspect::{hand, library, zone_of},
        play::{cast, choose_mode, resolve_top},
    };
    let mut s = five_color_setup(&["Fact or Fiction"]);
    s.set_player_mana_pool(0, "3U");
    cast(&mut s, "Fact or Fiction");
    let top: Vec<_> = library(&s, 0).into_iter().rev().take(5).collect();
    resolve_top(&mut s);
    for _ in 0..5 {
        choose_mode(&mut s, 0);
    }
    choose_mode(&mut s, 1);
    assert!(hand(&s, 0).is_empty());
    assert!(top
        .iter()
        .all(|&card| zone_of(&s, card) == Some(ZoneType::Graveyard)));
}

/// Empress Galina: control of a legendary permanent changes indefinitely.
#[test]
fn empress_galina_steals_legendary_permanent() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::{offered_targets, permanent},
        play::{activate, settle},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_setup(&["Empress Galina", "Torbran, Thane of Red Fell", "Gray Ogre"]);
    let galina = s.force_permanent_on_battlefield(0, "Empress Galina");
    clear_summoning_sickness(&mut s, galina);
    let torbran = s.force_permanent_on_battlefield(1, "Torbran, Thane of Red Fell");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "UU");
    activate(&mut s, galina, 0);
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::Permanent(torbran)));
    assert!(!offered.contains(&Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(torbran)));
    settle(&mut s);
    assert_eq!(permanent(&s, torbran).controller, PlayerId(0));
}

#[test]
fn tangle_prevents_combat_damage_and_freezes_only_the_current_attackers() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, move_to_hand},
        play::{attack_with, bolt, cast_card, pay_rest},
    };
    use managym::{
        flow::{combat::AttackTarget, turn::StepKind},
        state::game_object::PlayerId,
    };

    let mut s = combat_priority_setup(&["Tangle", "Gray Ogre", "Hill Giant", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let fog = move_to_hand(&mut s, "Tangle");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    let spawn_attacker = |s: &mut crate::support::game::Scenario| {
        s.game_mut()
            .create_token_attacking(
                "token.goblin_1_1_r",
                PlayerId(0),
                AttackTarget::Player(PlayerId(1)),
            )
            .unwrap()
    };
    let early = spawn_attacker(&mut s);
    s.game_mut().scenario_refresh_priority().unwrap();
    s.set_player_mana_pool(0, "1GR");
    cast_card(&mut s, fog);
    pay_rest(&mut s);
    settle(&mut s);
    let late = spawn_attacker(&mut s);
    s.game_mut().scenario_refresh_priority().unwrap();
    s.set_player_mana_pool(0, "R");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    bolt(&mut s, victim);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    s.advance_to_active_step(0, StepKind::End);
    assert_eq!(s.life(1), 20);
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(tapped(&s, ogre));
    assert!(tapped(&s, early), "already attacking as Tangle resolved");
    assert!(!tapped(&s, late), "entered attacking after Tangle resolved");
    assert!(!tapped(&s, giant));
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(!tapped(&s, ogre));
}
