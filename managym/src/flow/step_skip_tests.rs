//! The step a priority pass leads to reads the same skip rule the turn
//! follows (CR 614.10, CR 500.11, CR 508.8).

use std::collections::BTreeMap;

use crate::{
    agent::{action::Action, observation::Observation},
    flow::{
        combat::AttackTarget,
        game::Game,
        turn::{AdditionalCombat, StepKind},
    },
    state::{
        ability::{Actor, AdditionalStep, TurnStep},
        card::{ReplacementEffect, Skipped},
        effect::{Affected, EffectDuration, Modification},
        game_object::PlayerId,
        player::PlayerConfig,
    },
};

fn game_with(card: &str) -> Game {
    let deck = BTreeMap::from([(card.to_string(), 4), ("Swamp".to_string(), 36)]);
    let mut game = Game::new(
        vec![
            PlayerConfig::new("p0", deck.clone()),
            PlayerConfig::new("p1", deck),
        ],
        716,
        false,
    );
    game.keep_opening_hands();
    game
}

fn necrodominance_game() -> Game {
    let mut game = game_with("Necrodominance");
    game.scenario_force_battlefield(PlayerId(0), "Necrodominance", true)
        .unwrap();
    game
}

/// Pass (or take the first offer) until `done` holds at a priority
/// decision on an empty stack.
fn pass_until(game: &mut Game, done: impl Fn(&Game) -> bool) {
    loop {
        let actions = &game.action_space().unwrap().actions;
        let pass = actions
            .iter()
            .position(|action| matches!(action, Action::PassPriority { .. }));
        if pass.is_some() && game.state.stack_objects.is_empty() && done(game) {
            return;
        }
        game.step(pass.unwrap_or(0)).unwrap();
    }
}

fn at(game: &Game, player: usize, step: StepKind) -> bool {
    game.active_player() == PlayerId(player) && game.state.turn.current_step_kind() == step
}

fn assert_passes_to(game: &mut Game, expected: StepKind) {
    let player = game.active_player();
    let current = game.visible_step();
    assert_eq!(game.step_after_passes(), expected);
    pass_until(game, |game| game.visible_step() != current);
    assert_eq!(game.active_player(), player);
    assert_eq!(game.visible_step(), expected);
}

#[test]
fn passing_in_upkeep_leads_past_a_skipped_draw_step() {
    let mut game = necrodominance_game();
    pass_until(&mut game, |game| at(game, 1, StepKind::Upkeep));
    assert_eq!(
        game.step_after_passes(),
        StepKind::Draw,
        "the opponent draws"
    );

    pass_until(&mut game, |game| at(game, 0, StepKind::Upkeep));
    assert_passes_to(&mut game, StepKind::Main);
}

#[test]
fn passing_predicts_upkeep_only_phases_including_skips() {
    use StepKind::*;
    let mut game = game_with("Mountain");
    pass_until(&mut game, |game| at(game, 0, EndOfCombat));
    game.state
        .turn
        .add_steps(AdditionalStep::UpkeepAfterPhase, 2);
    let mut skipped = game.clone();
    assert_passes_to(&mut game, Upkeep);
    assert_eq!(game.step_after_passes(), Upkeep);
    pass_until(&mut game, |game| {
        game.state.turn.total_additional_upkeep_steps() == 0
    });
    assert!(at(&game, 0, Upkeep));
    assert_passes_to(&mut game, PostcombatMain);

    skipped.apply_continuous(
        None,
        PlayerId(0),
        [Affected::Player(PlayerId(0))],
        Modification::replacement(ReplacementEffect::Skip {
            optional: false,
            then: Vec::new(),
            who: Actor::You,
            what: Skipped::Step(TurnStep::Upkeep),
        }),
        EffectDuration::Indefinite,
    );
    assert_passes_to(&mut skipped, PostcombatMain);
}

#[test]
fn passing_in_the_main_phase_leads_past_skipped_combat() {
    let mut game = necrodominance_game();
    pass_until(&mut game, |game| at(game, 0, StepKind::Main));
    assert_eq!(game.step_after_passes(), StepKind::BeginningOfCombat);

    game.apply_continuous(
        None,
        PlayerId(0),
        [Affected::Player(PlayerId(0))],
        Modification::replacement(ReplacementEffect::Skip {
            optional: false,
            then: Vec::new(),
            who: Actor::You,
            what: Skipped::CombatPhases,
        }),
        EffectDuration::Indefinite,
    );
    assert_passes_to(&mut game, StepKind::PostcombatMain);
}

#[test]
fn passing_after_declaration_predicts_the_next_combat_step() {
    let mut empty = necrodominance_game();
    pass_until(&mut empty, |game| at(game, 0, StepKind::DeclareAttackers));

    let mut joined = empty.clone();
    let attacker = joined
        .create_token_attacking(
            "token.goblin_1_1_r",
            PlayerId(0),
            AttackTarget::Player(PlayerId(1)),
        )
        .unwrap();
    let mut removed = joined.clone();
    removed
        .state
        .combat
        .as_mut()
        .unwrap()
        .remove_from_combat(attacker);

    for (mut game, expected) in [
        (empty, StepKind::EndOfCombat),
        (joined, StepKind::DeclareBlockers),
        (removed, StepKind::DeclareBlockers),
    ] {
        assert_passes_to(&mut game, expected);
    }
}

#[test]
fn an_attackerless_declaration_keeps_derived_caches() {
    let mut game = necrodominance_game();
    pass_until(&mut game, |game| at(game, 0, StepKind::BeginningOfCombat));
    let board = game.layer_board();
    let index = game.trigger_index();

    pass_until(&mut game, |game| at(game, 0, StepKind::DeclareAttackers));
    assert!(game
        .state
        .combat
        .as_ref()
        .unwrap()
        .attack_targets
        .is_empty());
    assert!(std::sync::Arc::ptr_eq(&board, &game.layer_board()));
    assert!(std::sync::Arc::ptr_eq(&index, &game.trigger_index()));
}

/// CR 103.8a names whoever plays first, not a seat.
#[test]
fn the_starting_player_skips_the_first_draw_step_from_either_seat() {
    let deck = BTreeMap::from([("Swamp".to_string(), 40)]);
    let mut game = Game::new(
        vec![
            PlayerConfig::new("p0", deck.clone()),
            PlayerConfig::new("p1", deck),
        ],
        716,
        false,
    );
    game.keep_opening_hands();
    assert_eq!(game.step_after_passes(), StepKind::Main);

    let draw = Skipped::Step(TurnStep::Draw);
    for starting in [PlayerId(0), PlayerId(1)] {
        game.state.turn.active_player = starting;
        assert!(game.skips(starting, draw));
        assert!(!game.skips(PlayerId(1 - starting.0), draw));
    }
}

#[test]
fn sourceless_skips_cover_the_extra_and_ordinary_turn_with_a_tapped_vault() {
    let player = PlayerId(1);
    let mut game = game_with("Time Vault");
    let vault = game
        .scenario_force_battlefield(player, "Time Vault", true)
        .unwrap();
    game.state.permanents[vault].as_mut().unwrap().tapped = true;
    for what in [Skipped::Turn, Skipped::ExtraTurn] {
        game.apply_continuous(
            None,
            player,
            [Affected::Player(player)],
            Modification::replacement(ReplacementEffect::Skip {
                who: Actor::You,
                what,
                optional: false,
                then: Vec::new(),
            }),
            EffectDuration::Indefinite,
        );
    }
    game.state
        .turn
        .extra_turns
        .push(crate::flow::turn::ExtraTurn::plain(player));
    for _ in 0..32 {
        if game.state.turn.turn_number > 1 {
            break;
        }
        let pass = game
            .action_space()
            .unwrap()
            .actions
            .iter()
            .position(|action| matches!(action, Action::PassPriority { .. }))
            .unwrap();
        game.step(pass).unwrap();
    }
    assert_eq!(game.state.turn.turn_number, 2);
    assert_eq!(game.active_player(), PlayerId(0));
    assert!(game.state.turn.extra_turns.is_empty());
    assert_eq!(game.turn_skip_records(player), 0);
    assert!(!game.record_skips(player, Skipped::ExtraTurn));
    assert!(game.state.permanents[vault].as_ref().unwrap().tapped);
}

/// CR 505.1a, 500.11: only the first postcombat main phase that begins is
/// "your second main phase"; later ones are additional main phases, and a
/// skipped one never begins.
#[test]
fn the_postcombat_main_count_separates_second_from_additional_main_phases() {
    let mut game = game_with("Acrobatic Cheerleader");
    pass_until(&mut game, |game| at(game, 0, StepKind::Main));
    assert_eq!(game.state.turn.history[0].postcombat_mains, 0);
    for _ in 0..2 {
        game.state.turn.push_additional_combat(AdditionalCombat {
            followed_by_main: true,
            ..Default::default()
        });
    }
    for count in 1..=3 {
        pass_until(&mut game, |game| at(game, 0, StepKind::PostcombatMain));
        assert_eq!(game.state.turn.history[0].postcombat_mains, count);
        let obs = Observation::for_player(&game, PlayerId(0));
        assert_eq!(obs.agent.turn_history.postcombat_mains, count);

        // Compare the same priority decision with only the phase count changed.
        let mut previous = game.fork_observed();
        previous.state.turn.history[0].postcombat_mains -= 1;
        for card_frames in [false, true] {
            let input = |game: &Game| {
                crate::policy_input::project_with_offer_limit(game, 64, card_frames)
                    .unwrap()
                    .admit()
                    .unwrap()
            };
            assert!(input(&game) != input(&previous));
        }
        pass_until(&mut game, |game| !at(game, 0, StepKind::PostcombatMain));
    }
    assert!(at(&game, 0, StepKind::End));
}

#[test]
fn a_skipped_postcombat_main_does_not_count() {
    let mut game = game_with("Mountain");
    pass_until(&mut game, |game| at(game, 0, StepKind::Main));
    game.apply_continuous(
        None,
        PlayerId(0),
        [Affected::Player(PlayerId(0))],
        Modification::replacement(ReplacementEffect::Skip {
            optional: false,
            then: Vec::new(),
            who: Actor::You,
            what: Skipped::Step(TurnStep::SecondMain),
        }),
        EffectDuration::Indefinite,
    );
    pass_until(&mut game, |game| at(game, 0, StepKind::End));
    assert_eq!(game.state.turn.history[0].postcombat_mains, 0);
}
