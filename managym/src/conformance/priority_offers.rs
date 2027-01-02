//! Try published casts and activations without consuming the case's choice stream.
use rand::{seq::SliceRandom, Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

use super::encode_actions;
use crate::{
    agent::action::{Action, ActionSpace, ActionSpaceKind},
    flow::{game::Game, search::mix_seed},
};

const MAX_FORKS: usize = 4;
const MAX_FOLLOW_UP_CHOICES: usize = 16;

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct PriorityOfferCounts {
    forks: usize,
    follow_up_choices: usize,
    payment_entries: usize,
    payment_decisions: usize,
}

fn nonempty_actions(space: &ActionSpace) -> Result<&[Action], String> {
    if space.actions.is_empty() {
        return Err(format!("empty non-terminal action space: {:?}", space.kind));
    }
    Ok(&space.actions)
}

/// Only a priority decision completes a sample, even when it offers no casts or activations.
pub(super) fn check_priority_offers(
    game: &Game,
    seed: u64,
    commands: usize,
) -> Result<Option<PriorityOfferCounts>, String> {
    let Some(space) = game
        .action_space()
        .filter(|space| space.kind == ActionSpaceKind::Priority)
    else {
        return Ok(None);
    };
    let actions = nonempty_actions(space).map_err(|error| {
        format!("priority offer after {commands} commands (seed={seed}): {error}")
    })?;
    let mut offers: Vec<_> = actions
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
    if offers.len() > MAX_FORKS {
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        offers = offers
            .choose_multiple(&mut rng, MAX_FORKS)
            .copied()
            .collect();
        offers.sort_unstable();
    }

    let mut counts = PriorityOfferCounts::default();
    let mut choices = Vec::new();
    for index in offers {
        choices.clear();
        let payments = match walk(game, seed, index, &mut choices) {
            Ok(payments) => payments,
            Err(error) => {
                let action = encode_actions(&actions[index])?;
                let prefix = encode_actions(&choices)?;
                return Err(format!(
                    "priority offer after {commands} commands (seed={seed}, offer_index={index}, action={action}, choice_prefix={prefix}): {error}"
                ));
            }
        };
        counts.forks += 1;
        counts.follow_up_choices += choices.len();
        counts.payment_entries += usize::from(payments > 0);
        counts.payment_decisions += payments;
    }
    Ok(Some(counts))
}

fn walk(
    game: &Game,
    seed: u64,
    mut index: usize,
    choices: &mut Vec<Action>,
) -> Result<usize, String> {
    let mut fork = game.fork_unobserved();
    let mut rng = ChaCha8Rng::seed_from_u64(mix_seed(seed, index as u64));
    let mut payments = 0;
    while !fork.step(index).map_err(|error| error.0)? {
        let next = fork
            .action_space()
            .ok_or("missing non-terminal action space")?;
        let actions = nonempty_actions(next)?;
        if next.kind == ActionSpaceKind::Priority || choices.len() == MAX_FOLLOW_UP_CHOICES {
            break;
        }
        // Payment queries measure coverage only. Suspensions can hide a cost.
        if fork.paying().is_some() || fork.pending_receipt().is_some() {
            payments += 1;
        }
        index = rng.gen_range(0..actions.len());
        choices.push(actions[index].clone());
    }
    Ok(payments)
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

    fn probe(game: &Game) -> Result<PriorityOfferCounts, String> {
        let before = checkpoint(game).unwrap();
        let result = check_priority_offers(game, 24301, 16);
        assert_eq!(checkpoint(game).unwrap(), before);
        result.map(|counts| counts.expect("expected a priority decision"))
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
            let space = game.action_space().unwrap();
            let index = space.actions.len() - 1;
            let action = encode_actions(&space.actions[index]).unwrap();
            let start = format!("priority offer after 16 commands (seed=24301, offer_index={index}, action={action}, choice_prefix=");
            let prefix = failure
                .strip_prefix(&start)
                .unwrap()
                .strip_suffix("): empty non-terminal action space: PayOrNot")
                .unwrap();
            let choices: Vec<serde_json::Value> = serde_json::from_str(prefix).unwrap();
            assert_eq!(choices.len(), usize::from(targeted));
            if targeted {
                assert!(choices[0].get("ChooseTarget").is_some());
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
        assert!(failure.ends_with("invalid ability index"));
        assert!(failure.contains("ActivateAbility"));
        game.action_space_mut().unwrap().actions.clear();
        assert!(probe(&game)
            .unwrap_err()
            .ends_with("empty non-terminal action space: Priority"));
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
        let counts = probe(&game).unwrap();
        assert_eq!(counts.forks, MAX_FORKS);
        assert_eq!(counts.payment_entries, counts.forks);
        assert_eq!(counts, probe(&game).unwrap());
    }
}
