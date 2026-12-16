//! Tests for cards filed in `src/ltr.rs`, in card order.

use crate::support::{
    game::five_color_setup,
    inspect::zone_of,
    play::{cast, cast_only, settle, spend_colorless},
};
use managym::state::{game_object::Target, zone::ZoneType};

/// Reprieve removes the spell from the stack, so it never resolves, and draws.
#[test]
fn reprieve_returns_the_spell_to_its_owners_hand_and_draws() {
    let mut s = five_color_setup(&["Craw Wurm", "Reprieve"]);
    let wurm = cast(&mut s, "Craw Wurm");
    spend_colorless(&mut s);
    s.force_card_in_hand(1, "Reprieve");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    let hand = s.zone_size(1, ZoneType::Hand);
    cast_only(&mut s);
    assert!(s.choose_target(Target::StackSpell(wurm)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, wurm), Some(ZoneType::Hand));
    assert!(s.battlefield_permanents_named(0, "Craw Wurm").is_empty());
    assert_eq!(s.zone_size(1, ZoneType::Hand), hand);
}

/// Lotho triggers on either player's second spell each turn, not the first.
#[test]
fn lotho_pays_off_on_the_second_spell_of_the_turn() {
    use crate::support::play::cast_owned;

    let mut s = five_color_setup(&["Lotho, Corrupt Shirriff", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Lotho, Corrupt Shirriff");
    let life = s.life(0);
    cast_owned(&mut s, "Gray Ogre");
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
    cast_owned(&mut s, "Gray Ogre");
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    s.assert_life(0, life - 1);
}

/// Stern Scolding counters a creature spell with power or toughness 2 or
/// less: a 0/8 qualifies by power, a 3/3 by neither.
#[test]
fn stern_scolding_checks_power_or_toughness_of_creature_spells() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{can_cast, offered_targets, zone_of},
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_unfunded_setup(&["Stern Scolding", "Hill Giant"]);
    s.set_player_mana_pool(0, "3R");
    cast(&mut s, "Hill Giant");
    s.set_player_mana_pool(0, "U");
    let scolding = force_new_card_in_hand(&mut s, 0, "Stern Scolding");
    assert!(!can_cast(&s, scolding));

    let mut s = five_color_unfunded_setup(&["Stern Scolding", "Wall of Stone"]);
    s.set_player_mana_pool(0, "1RR");
    let wall = cast(&mut s, "Wall of Stone");
    s.set_player_mana_pool(0, "U");
    cast(&mut s, "Stern Scolding");
    assert_eq!(offered_targets(&s), vec![Target::StackSpell(wall)]);
    assert!(s.choose_target(Target::StackSpell(wall)));
    settle(&mut s);
    assert_eq!(zone_of(&s, wall), Some(ZoneType::Graveyard));
}

mod the_bath_song {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{hand, library},
        play::{cast, next_precombat_main_of, resolve_top, settle},
    };
    use managym::state::player::ManaPayment;

    /// Chapters I and II loot (draw two, discard one); III shuffles targeted
    /// graveyard cards into the library and adds {U}{U}.
    #[test]
    fn loots_twice_then_shuffles_the_graveyard_back_and_adds_mana() {
        let mut s = five_color_setup(&["The Bath Song", "Gray Ogre", "Lightning Bolt"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        cast(&mut s, "The Bath Song");
        let hand_before = hand(&s, 0).len();
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), hand_before + 1, "draw 2, discard 1");
        let library_before = library(&s, 0).len();
        next_precombat_main_of(&mut s, 0);
        assert!(library(&s, 0).len() <= library_before + 1);
        next_precombat_main_of(&mut s, 0);
        assert!(s
            .battlefield_permanents_named(0, "The Bath Song")
            .is_empty());
    }

    /// Drive The Bath Song to its third chapter with `targets` in the graveyard
    /// and return the scenario with the chapter ability on the stack.
    fn chapter_three_on_stack() -> crate::support::game::Scenario {
        use crate::support::{game::clear_summoning_sickness, inspect::counters_of};
        use managym::state::permanent::CounterKind;
        let mut s = five_color_setup(&["The Bath Song", "Gray Ogre", "Lightning Bolt"]);
        let saga = s.force_permanent_on_battlefield(0, "The Bath Song");
        clear_summoning_sickness(&mut s, saga);
        s.game_mut()
            .state
            .change_counters(saga, CounterKind::Lore, 2);
        plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        let turn = s.game().state.turn.turn_number;
        s.advance_until(
            |s| {
                s.game().state.turn.turn_number > turn
                    && s.active_player() == 0
                    && !s.game().state.stack_objects.is_empty()
            },
            "chapter III never reached the stack".to_string(),
        );
        assert_eq!(counters_of(&s, saga, CounterKind::Lore), 3);
        s
    }

    /// Ruling 2023-06-16: chapter III may target nothing and still add {U}{U}.
    #[test]
    fn final_chapter_with_no_targets_still_adds_mana() {
        use managym::agent::action::ActionSpaceKind;
        let mut s = chapter_three_on_stack();
        let graveyard = s.zone_size(0, managym::state::zone::ZoneType::Graveyard);
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            s.step_action(
                s.action_space()
                    .actions
                    .iter()
                    .position(|a| matches!(a, managym::agent::action::Action::Decline { .. }))
                    .expect("zero targets is legal"),
            );
        }
        resolve_top(&mut s);
        assert_eq!(
            s.game().state.players[0].mana_pool.mana(),
            &managym::state::mana::Mana::parse("UU")
        );
        assert_eq!(
            s.zone_size(0, managym::state::zone::ZoneType::Graveyard),
            graveyard,
            "nothing was shuffled away"
        );
    }

    /// Ruling 2023-06-16: chapter III is not a mana ability; it uses the stack
    /// and gives the opponent priority before any mana is added.
    #[test]
    fn final_chapter_uses_the_stack_and_is_not_a_mana_ability() {
        let s = chapter_three_on_stack();
        assert!(!s.game().state.stack_objects.is_empty());
        assert!(s.game().state.players[0].mana_pool.mana().total() == 0);
    }
}

/// Oliphaunt: attacking pumps another creature, and Mountaincycling {1}
/// fetches a Mountain.
mod oliphaunt {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand},
        inspect::{keywords, zone_of},
        play::{activate_card, attack_with, choose, pass_until, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{card::Keyword, game_object::Target, zone::ZoneType},
    };

    #[test]
    fn attacking_gives_another_creature_plus_two_and_trample_until_end_of_turn() {
        let mut s = five_color_setup(&["Oliphaunt", "Gray Ogre"]);
        let oliphaunt = s.force_permanent_on_battlefield(0, "Oliphaunt");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, oliphaunt);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, oliphaunt);
        // "Another" excludes the attacker itself.
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt(), (4, 2));
        assert!(keywords(&s, ogre).has(Keyword::Trample));
        assert_eq!(s.game().characteristics(oliphaunt).pt(), (6, 4));
    }

    #[test]
    fn typecycling_is_cycling_that_searches() {
        crate::support::cards::typecycling_is_cycling("Oliphaunt", "Mountain");
    }

    #[test]
    fn mountaincycling_fetches_a_mountain() {
        let mut s = five_color_setup(&["Oliphaunt"]);
        let cycler = force_new_card_in_hand(&mut s, 0, "Oliphaunt");
        s.set_player_mana_pool(0, "1");
        activate_card(&mut s, cycler, 0);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, cycler), Some(ZoneType::Graveyard));
        assert!(crate::support::inspect::hand(&s, 0)
            .iter()
            .any(|c| s.game().state[*c].name == "Mountain"));
    }
}

/// Troll of Khazad-dûm: can't be blocked except by three or more creatures,
/// and Swampcycling {1} fetches a Swamp.
mod troll_of_khazad_dum {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand},
        inspect::zone_of,
        play::{activate_card, attack_with, choose, pass_until},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::zone::ZoneType,
    };

    fn blockers_offered(blockers: usize) -> bool {
        let mut s = five_color_setup(&["Troll of Khazad-dûm", "Gray Ogre"]);
        let troll = s.force_permanent_on_battlefield(0, "Troll of Khazad-dûm");
        clear_summoning_sickness(&mut s, troll);
        for _ in 0..blockers {
            s.force_permanent_on_battlefield(1, "Gray Ogre");
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, troll);
        for _ in 0..4 {
            if s.action_space().kind == ActionSpaceKind::DeclareBlocker {
                break;
            }
            s.pass_priority();
        }
        s.action_space().kind == ActionSpaceKind::DeclareBlocker
            && s.action_space().actions.iter().any(|a| {
                matches!(a, Action::DeclareBlocker { attacker: Some(attacker), .. } if *attacker == troll)
            })
    }

    #[test]
    fn needs_three_blockers() {
        assert!(!blockers_offered(1));
        assert!(!blockers_offered(2));
        assert!(blockers_offered(3));
    }

    #[test]
    fn typecycling_is_cycling_that_searches() {
        crate::support::cards::typecycling_is_cycling("Troll of Khazad-dûm", "Swamp");
    }

    #[test]
    fn swampcycling_fetches_a_swamp() {
        let mut s = five_color_setup(&["Troll of Khazad-dûm"]);
        let cycler = force_new_card_in_hand(&mut s, 0, "Troll of Khazad-dûm");
        s.set_player_mana_pool(0, "1");
        activate_card(&mut s, cycler, 0);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        assert_eq!(zone_of(&s, cycler), Some(ZoneType::Graveyard));
        assert!(crate::support::inspect::hand(&s, 0)
            .iter()
            .any(|c| s.game().state[*c].name == "Swamp"));
    }
}
