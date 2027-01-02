//! Try published casts and activations without consuming the case's choice stream.
use std::fmt;

use rand::{seq::index, Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde_json::Value;

use super::encode_action;
use crate::{
    agent::action::{Action, ActionSpace, ActionSpaceKind},
    flow::{game::Game, search::mix_seed},
};

const MAX_PRIORITY_OFFER_FORKS_PER_SAMPLE: usize = 4;
const MAX_FOLLOW_UP_CHOICES: usize = 16;

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct PriorityOfferCounts {
    offers_seen: usize,
    forks: usize,
    follow_up_choices: usize,
    payment_entries: usize,
    payment_decisions: usize,
}

#[derive(Debug)]
pub(super) struct PriorityOfferFailure {
    seed: u64,
    step: usize,
    offer_index: Option<usize>,
    action: Value,
    choice_prefix: Vec<Value>,
    error: String,
}

impl fmt::Display for PriorityOfferFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "priority offer after {} commands (seed={}",
            self.step, self.seed
        )?;
        if let Some(index) = self.offer_index {
            let prefix = serde_json::to_string(&self.choice_prefix).map_err(|_| fmt::Error)?;
            write!(
                f,
                ", offer_index={index}, action={}, choice_prefix={prefix}",
                self.action
            )?;
        }
        write!(f, "): {}", self.error)
    }
}

fn active_space(game: &Game) -> Result<Option<&ActionSpace>, String> {
    if game.is_game_over() {
        return Ok(None);
    }
    let space = game
        .action_space()
        .ok_or("missing non-terminal action space")?;
    if space.actions.is_empty() {
        return Err(format!("empty non-terminal action space: {:?}", space.kind));
    }
    Ok(Some(space))
}

pub(super) fn check_priority_offers(
    game: &Game,
    seed: u64,
    step: usize,
) -> Result<PriorityOfferCounts, PriorityOfferFailure> {
    let failure = |error| PriorityOfferFailure {
        seed,
        step,
        offer_index: None,
        action: Value::Null,
        choice_prefix: Vec::new(),
        error,
    };
    let mut counts = PriorityOfferCounts::default();
    let Some(space) = active_space(game).map_err(failure)? else {
        return Ok(counts);
    };
    if space.kind != ActionSpaceKind::Priority {
        return Ok(counts);
    }
    let mut offers: Vec<_> = space
        .actions
        .iter()
        .enumerate()
        .filter_map(|(i, action)| {
            matches!(
                action,
                Action::CastSpell { .. }
                    | Action::ActivateAbility { .. }
                    | Action::ActivateCardAbility { .. }
            )
            .then_some(i)
        })
        .collect();
    counts.offers_seen = offers.len();
    if offers.len() > MAX_PRIORITY_OFFER_FORKS_PER_SAMPLE {
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        offers = index::sample(&mut rng, offers.len(), MAX_PRIORITY_OFFER_FORKS_PER_SAMPLE)
            .iter()
            .map(|i| offers[i])
            .collect();
        offers.sort_unstable();
    }

    for index in offers {
        let action = encode_action(&space.actions[index]).map_err(failure)?;
        let mut choice_prefix = Vec::new();
        let mut rng = ChaCha8Rng::seed_from_u64(mix_seed(seed, index as u64));
        let mut fork = game.fork_unobserved();
        counts.forks += 1;
        let mut entered_payment = false;
        let mut walk = || -> Result<(), String> {
            fork.step(index).map_err(|error| error.to_string())?;
            while let Some(next) = active_space(&fork)? {
                if next.kind == ActionSpaceKind::Priority
                    || choice_prefix.len() == MAX_FOLLOW_UP_CHOICES
                {
                    break;
                }
                // Payment queries measure coverage only. Suspensions can hide a cost.
                if fork.paying().is_some() || fork.pending_receipt().is_some() {
                    counts.payment_entries += usize::from(!entered_payment);
                    entered_payment = true;
                    counts.payment_decisions += 1;
                }
                let choice = rng.gen_range(0..next.actions.len());
                choice_prefix.push(encode_action(&next.actions[choice])?);
                counts.follow_up_choices += 1;
                fork.step(choice).map_err(|error| error.to_string())?;
            }
            Ok(())
        };
        walk().map_err(|error| PriorityOfferFailure {
            seed,
            step,
            offer_index: Some(index),
            action,
            choice_prefix,
            error,
        })?;
    }
    Ok(counts)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::{
        conformance::checkpoint,
        flow::{
            cast_permission::PlayRoute,
            mana::tests::manual_payment::coupled_boards::{
                activate_for, audience_flashback, cast_offer, put_in_graveyard, rubble_flashback,
            },
        },
        state::{
            card::SpellProfile,
            game_object::{ObjectId, PlayerId},
            player::ManaFloats,
        },
    };

    fn probe(game: &Game) -> Result<PriorityOfferCounts, PriorityOfferFailure> {
        let before = checkpoint(game).unwrap();
        let result = check_priority_offers(game, 24301, 16);
        assert_eq!(checkpoint(game).unwrap(), before);
        result
    }

    fn check_unpayable(game: &mut Game, spell: ObjectId) {
        for mode in [ManaFloats::Off, ManaFloats::All] {
            game.mana_floats[0] = mode;
            game.scenario_refresh_priority().unwrap();
            assert!(cast_offer(game, spell).is_none());
            probe(game).unwrap();
        }
    }

    fn check_payment(game: &Game, spell: ObjectId) -> PriorityOfferCounts {
        assert!(cast_offer(game, spell).is_some());
        let counts = probe(game).unwrap();
        assert_eq!(counts.forks, 1);
        assert_eq!(counts.payment_entries, 1);
        assert!(counts.payment_decisions > 0);
        counts
    }

    #[test]
    fn dragonfly_swarm_prices_flashback_after_the_move_or_after_floating() {
        let (mut game, spell, _, audience) = audience_flashback(6);
        check_unpayable(&mut game, spell);
        activate_for(&mut game, audience, 0, "GG");
        check_payment(&game, spell);

        // With exactly seven Forests every source is forced. The cast completes
        // inside step without publishing a manual payment decision.
        let (game, spell, _, _) = audience_flashback(7);
        assert!(cast_offer(&game, spell).is_some());
        let counts = probe(&game).unwrap();
        assert_eq!(counts.forks, 1);
        assert_eq!(counts.payment_decisions, 0);
    }

    #[test]
    fn rubble_rouser_needs_a_spare_card_after_targeting() {
        let (mut game, spell, _) = rubble_flashback();
        check_unpayable(&mut game, spell);
        game.mana_floats[0] = ManaFloats::Off;
        put_in_graveyard(&mut game, "Mountain");
        game.scenario_refresh_priority().unwrap();
        let counts = check_payment(&game, spell);
        assert!(counts.follow_up_choices > counts.payment_decisions);
    }

    fn forge_flashback(game: &mut Game, object: ObjectId) {
        game.action_space_mut()
            .unwrap()
            .actions
            .push(Action::CastSpell {
                profile: SpellProfile::Front,
                player: PlayerId(0),
                object,
                route: Some(PlayRoute::SelfCard(0)),
                flash_cleanup_sacrifice: false,
            });
    }

    pub(in crate::conformance) fn forged_audience() -> Game {
        let (mut game, spell, _, _) = audience_flashback(6);
        forge_flashback(&mut game, spell);
        game
    }

    #[test]
    fn unpayable_offers_report_the_exact_choice_prefix() {
        let (mut rubble, spell, _) = rubble_flashback();
        forge_flashback(&mut rubble, spell);
        for (game, targeted) in [(forged_audience(), false), (rubble, true)] {
            let failure = probe(&game).unwrap_err();
            assert_eq!((failure.seed, failure.step), (24301, 16));
            let space = game.action_space().unwrap();
            let index = space.actions.len() - 1;
            assert_eq!(failure.offer_index, Some(index));
            assert_eq!(
                failure.action,
                encode_action(&space.actions[index]).unwrap()
            );
            assert_eq!(
                failure.error, "empty non-terminal action space: PayOrNot",
                "{failure}"
            );
            assert_eq!(failure.choice_prefix.len(), usize::from(targeted));
            if targeted {
                assert!(failure.choice_prefix[0].get("ChooseTarget").is_some());
            }
        }
    }

    #[test]
    fn invalid_activation_and_empty_priority_fail_without_mutating_the_game() {
        let (mut game, _, swarm, _) = audience_flashback(6);
        game.action_space_mut().unwrap().actions = vec![Action::ActivateAbility {
            player: PlayerId(0),
            permanent: swarm,
            ability_index: 99,
        }];
        let failure = probe(&game).unwrap_err();
        assert_eq!(failure.error, "invalid ability index");
        assert!(failure.action.get("ActivateAbility").is_some());
        game.action_space_mut().unwrap().actions.clear();
        assert_eq!(
            probe(&game).unwrap_err().error,
            "empty non-terminal action space: Priority"
        );
    }

    #[test]
    fn flashback_walk_continues_from_sacrifice_to_mana() {
        use crate::state::{
            ability::PaymentCost,
            card::{AdditionalCost, SacrificeCost},
            predicate::CardPredicate,
        };

        let (mut game, spell, _, _) = audience_flashback(8);
        game.state[spell]
            .additional_costs
            .push(AdditionalCost::Pay(PaymentCost::Sacrifice(SacrificeCost {
                predicate: CardPredicate::creature(),
                another: false,
                count: 1,
                attached_to_source: false,
                distinct_names: false,
            })));
        game.scenario_refresh_priority().unwrap();
        let counts = check_payment(&game, spell);
        assert!(counts.payment_decisions >= 2, "{counts:?}");
    }

    #[test]
    fn wide_priority_spaces_keep_a_bounded_sample() {
        let (mut game, spell, _, audience) = audience_flashback(6);
        game.mana_floats[0] = ManaFloats::All;
        game.scenario_refresh_priority().unwrap();
        activate_for(&mut game, audience, 0, "GG");
        let index = cast_offer(&game, spell).unwrap();
        let cast = game.action_space().unwrap().actions[index].clone();
        game.action_space_mut().unwrap().actions = vec![cast; 10];
        let counts = check_priority_offers(&game, 24301, 512).unwrap();
        assert_eq!(counts.offers_seen, 10);
        assert_eq!(counts.forks, MAX_PRIORITY_OFFER_FORKS_PER_SAMPLE);
        assert_eq!(counts.payment_entries, counts.forks);
        assert_eq!(counts, check_priority_offers(&game, 24301, 512).unwrap());
    }
}
