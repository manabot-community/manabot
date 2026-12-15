# Reversible Assumptions & Passed-Over Options

1. **Closed-deck teacher sampling mechanism (Pass 1):**
   - **Chosen:** Replace internal `VectorEnv::_sample_closed_deck_worlds` with viewer-only pool sampling (`known_decklist(viewer)` + exact log-hypergeometric Bayes posterior over the public deck pool from `self_play.deck_source` or `self_play.match`, parallelized in Rust without the GIL).
   - **Passed over:** Python-side `DeckBelief` + `ViewerHistory` per root (requires `decision_events=True`, serial GIL-bound `snapshot_slots` + `restore`, and an external format/mixture artifact not present on `SearchExit`). Can still be layered as an optional runtime `deck_belief` hook later if out-of-roster format-level deck priors are needed.

2. **Disagreement gating metric & default threshold (Pass 2):**
   - **Chosen:** Symmetrized split-half cross-fitted `top_q_gain` (`0.5 * ((q_judge[argmax(q_fit)] - q_judge[prior_col]) + (q_fit[argmax(q_judge)] - q_fit[prior_col]))`), defaulting `min_q_gain=0.02` (`None` disables gating), and downgrading gated-out searched roots to self-KL `AnchorTarget`s (`policy_target=prior`, `tau_mask=False`, `value_target=outcome`).
   - **Passed over:** Pooled same-sample `max(q) - q[prior]` (suffers positive winner's-curse bias under noisy shallow `Q`s, admitting noise as disagreements) and hard-dropping gated-out roots (loses terminal-outcome critic supervision and contested-agreement anchoring).

3. **Auxiliary distillation gradient integration (Pass 3):**
   - **Chosen:** Joint gradient accumulation `∇L_RL + aux.weight * ∇L_ExIt` into the same `learner.step()` per logical RL minibatch inside `update_damped_iteration`, with periodic `refresh_every` default and opt-in CPU `BackgroundSearchProducer` (`async_collection=True`).
   - **Passed over:** Separate scaled `update_search_target_iteration` Adam step after each RL step (Adam's per-coordinate RMS normalization cancels out small loss weights like `0.05` and distorts Adam step counts), and serializing `SearchTargetBuffer` into `HostContinuation` (would bloat `continuation.json` and bump `schema_version=2`; refilling an empty buffer on resume keeps saves patch-clean).
