//! Posterior opponent decks for detached search worlds. The live game supplies
//! only viewer evidence and the index of the viewer's roster draw.
use super::RootRoster;
use crate::{
    agent::env::{ClosedDeckWorlds, Env},
    flow::search::{mix_seed, DeterminizeError},
    known_decklist::{HypothesisError, KnownDecklist},
    state::{deck::Deck, player::GameSetup},
};
use rand::{
    distributions::{Distribution, WeightedIndex},
    SeedableRng,
};
use rand_chacha::ChaCha8Rng;
use std::{collections::BTreeMap, sync::Arc};

const DEAL_RETRIES: u64 = 4;

fn log_choose(n: usize, k: usize) -> Option<f64> {
    let remaining = n.checked_sub(k)?;
    Some(
        (1..=k.min(remaining))
            .map(|i| (((n + 1 - i) as f64) / i as f64).ln())
            .sum(),
    )
}

// Treat revealed copies as draws without replacement, separately for
// the main deck and sideboard. Missing copies rule out the hypothesis.
fn log_likelihood(
    counts: &BTreeMap<String, usize>,
    seen: &BTreeMap<String, usize>,
    size: usize,
) -> Option<f64> {
    let mut score = -log_choose(size, seen.values().sum())?;
    for (name, &k) in seen {
        score += log_choose(*counts.get(name)?, k)?;
    }
    Some(score)
}

fn deck_draw(decks: &[(&Deck, f64)]) -> Option<WeightedIndex<f64>> {
    let peak = decks
        .iter()
        .map(|&(_, w)| w)
        .fold(f64::NEG_INFINITY, f64::max);
    WeightedIndex::new(decks.iter().map(|&(_, w)| (w - peak).exp())).ok()
}

impl RootRoster {
    fn posterior<'a>(
        &'a self,
        setup: Option<&'a GameSetup>,
        seed: u64,
        known: &KnownDecklist,
    ) -> Option<Vec<(&'a Deck, f64)>> {
        if self.is_empty() {
            // A fixed matchup is public, even when hands are hidden.
            return Some(vec![(&setup?.get(known.opponent.0)?.deck, 0.0)]);
        }
        let own = match known.viewer.0 {
            0 => self.pair(seed).0,
            _ => self.pair(seed).1,
        };
        let prior = self.opponent_prior(own);
        let decks = self
            .players
            .iter()
            .zip(prior)
            .filter_map(|(player, mass)| {
                let deck = &player.deck;
                if mass == 0.0
                    || deck.main.values().sum::<usize>() != known.main_size
                    || deck.sideboard.values().sum::<usize>() != known.sideboard_size
                {
                    return None;
                }
                let score = mass.ln()
                    + log_likelihood(&deck.main, &known.known_main, known.main_size)?
                    + log_likelihood(
                        &deck.sideboard,
                        &known.known_sideboard,
                        known.sideboard_size,
                    )?;
                Some((deck, score))
            })
            .collect();
        Some(decks)
    }

    pub(super) fn sample_worlds(
        &self,
        env: &Env,
        setup: Option<&GameSetup>,
        hypothesis_seed: u64,
        world_seeds: &[u64],
    ) -> Option<ClosedDeckWorlds> {
        let game = env.game.as_ref()?;
        if game.is_game_over() {
            return None;
        }
        // Project without issuing object candidate addresses on the live game.
        let live = game.decision_projection(game.action_space()?).ok()?;
        let viewer = usize::from(live.actor);
        let known = env.known_decklist(viewer).ok()?;
        let mut decks = self.posterior(setup, env.seed(), &known)?;
        let mut draw = deck_draw(&decks)?;
        let mut hypotheses = BTreeMap::new();
        let mut snapshots = Vec::with_capacity(world_seeds.len());
        for &seed in world_seeds {
            let mut rng = ChaCha8Rng::seed_from_u64(mix_seed(seed, hypothesis_seed));
            let hidden = loop {
                let deck = decks[draw.sample(&mut rng)].0;
                if let Some(hidden) = hypotheses.get(deck) {
                    break hidden;
                }
                match deal(env, &known, deck, hypothesis_seed) {
                    Ok(hidden) => break hypotheses.entry(deck).or_insert(hidden),
                    Err(
                        HypothesisError::InfeasibleHypothesis | HypothesisError::InvalidDeck(_),
                    ) => {
                        // A public constraint beyond copy counts rules out this
                        // deck, including any repeats in the training population.
                        decks.retain(|&(candidate, _)| candidate != deck);
                        draw = deck_draw(&decks)?;
                    }
                    Err(_) => return None,
                }
            };
            let mut world = hidden.fork().ok()?;
            for attempt in 0..=DEAL_RETRIES {
                let world_seed = if attempt == 0 {
                    seed
                } else {
                    mix_seed(seed, attempt)
                };
                match world.determinize_checked(viewer, world_seed) {
                    Ok(()) => break,
                    Err(DeterminizeError::Exhausted(_)) if attempt < DEAL_RETRIES => continue,
                    Err(_) => return None,
                }
            }
            let frame = world.semantic_decision_frame().ok()?;
            if frame.actor != live.actor
                || frame.offers != live.offers
                || world.semantic_viewer_state_hash(viewer).ok()?
                    != known.source_observation.viewer_state_hash
            {
                return None;
            }
            snapshots.push(Arc::new(world.snapshot().ok()?));
        }
        Some(ClosedDeckWorlds {
            viewer,
            offer_count: live.offers.len(),
            snapshots,
        })
    }
}

fn deal(env: &Env, known: &KnownDecklist, deck: &Deck, seed: u64) -> Result<Env, HypothesisError> {
    let mut result = env.hypothesize_decklist(known, deck, seed);
    for retry in 1..=DEAL_RETRIES {
        if !matches!(result, Err(HypothesisError::SamplingExhausted)) {
            break;
        }
        result = env.hypothesize_decklist(known, deck, mix_seed(seed, retry));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        agent::{player_policy::PlayerPolicy, vector_env::VectorEnv},
        state::player::PlayerConfig,
    };

    #[test]
    fn sample_closed_deck_worlds_prior_matches_both_seats() {
        let players: Vec<_> = ["Forest", "Island", "Mountain", "Plains"]
            .into_iter()
            .map(|name| {
                PlayerConfig::new("deck", BTreeMap::from([(name.into(), 40)])).submit_to_world()
            })
            .collect();
        let mut vector = VectorEnv::new(1, 0, true, [PlayerPolicy::Agent; 2]);
        for (distinct, groups, weights, same) in [
            (false, &[][..], &[][..], 0.0),
            (true, &[], &[], 0.0),
            (false, &[1, 3], &[], 0.0),
            (false, &[1, 2, 1], &[3.0, 2.0, 0.0], 0.6),
            (false, &[1, 3], &[], 1.0),
        ] {
            vector
                .set_training_decks_with_groups(players.clone(), distinct, groups, weights, same)
                .unwrap();
            let roster = &vector.uniform_roster;
            let mut pairs = [[[0usize; 4]; 4]; 2];
            for seed in 0..16384 {
                let (a, b) = roster.pair(seed);
                pairs[0][a][b] += 1;
                pairs[1][b][a] += 1;
            }
            for seat in pairs {
                for (own, counts) in seat.into_iter().enumerate() {
                    let total = counts.iter().sum::<usize>() as f64;
                    if total == 0.0 {
                        continue;
                    }
                    let prior = roster.opponent_prior(own);
                    if distinct {
                        assert_eq!(prior[own], 0.0);
                    }
                    for (count, p) in counts.into_iter().zip(prior) {
                        assert!(
                            (count as f64 / total - p).abs() < 0.04,
                            "{own} {counts:?} {p}"
                        );
                        if p == 0.0 {
                            assert_eq!(count, 0);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn sample_closed_deck_worlds_conditions_roster_mass_on_reveals() {
        let players: Vec<_> = [10, 30, 0]
            .into_iter()
            .map(|n| {
                let mut counts = BTreeMap::from([("Mountain".into(), 40 - n)]);
                if n > 0 {
                    counts.insert("Forest".into(), n);
                }
                PlayerConfig::new("deck", counts).submit_to_world()
            })
            .collect();
        let mut vector = VectorEnv::new(1, 0, true, [PlayerPolicy::Agent; 2]);
        vector.set_training_decks(players.clone(), false).unwrap();
        let mut setup = GameSetup::from(players[..2].to_vec());
        setup.decklists = crate::state::player::DecklistMode::Closed;
        vector.reset_all(setup).unwrap();
        let roster = &vector.uniform_roster;
        let mut known = vector.envs[0].known_decklist(0).unwrap();
        assert_eq!(roster.posterior(None, 0, &known).unwrap().len(), 3);
        known.known_main.insert("Forest".into(), 1);
        let decks = roster.posterior(None, 0, &known).unwrap();
        assert_eq!(decks.len(), 2);
        assert!(((decks[1].1 - decks[0].1).exp() - 3.0).abs() < 1e-12);
        known.known_main.insert("Island".into(), 1);
        assert!(roster.posterior(None, 0, &known).unwrap().is_empty());
    }

    #[test]
    fn sample_closed_deck_worlds_likelihood_accounts_for_deck_size_and_copies() {
        let seen = BTreeMap::from([("Mountain".into(), 2)]);
        for n in [40, 60] {
            let mut counts = BTreeMap::from([("Mountain".into(), n / 2), ("Forest".into(), n / 2)]);
            let probability = log_likelihood(&counts, &seen, n).unwrap().exp();
            let expected = 0.5 * (n / 2 - 1) as f64 / (n - 1) as f64;
            assert!((probability - expected).abs() < 1e-12);
            counts.insert("Mountain".into(), 1);
            assert_eq!(log_likelihood(&counts, &seen, n), None);
        }
    }
}
