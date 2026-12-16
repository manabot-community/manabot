# Reversible Assumptions & Passed-Over Options

Revised by the plan-stage concept review (2026-12-15); see `.lf/scratch/concept-review.html`.

1. **Closed-deck teacher sampling mechanism (Pass 1):**
   - **Chosen:** the vector env's `RootRoster` owns the opponent-deck prior (`opponent_prior(own, seat)`); the native sampler takes no deck or pool and conditions on `known_decklist(viewer)` with the full hypergeometric likelihood. Fixed match = point mass on the configured opponent deck (the matchup is public).
   - **Passed over:** a Python-built `(Deck, weight)` pool (cannot express distinct pairs or `same_group_prob`, second owner of the sampling law); a pool from live traces (always contains the truth, varies with which games are live); Python `DeckBelief` + `ViewerHistory` per root (GIL-bound, needs `decision_events=True`).

2. **Disagreement gate (Pass 2):**
   - **Chosen:** reproducible override (both world halves pick the same non-prior action) AND cross-fitted top gain `> min_q_gain` (default `0.02`), from the one per-target function `search_target_quality` also uses. Gated searched roots become self-KL anchors in the synchronous path.
   - **Passed over:** cross-fitted gain alone (unbiased in the mean, but about half of pure-noise overrides exceed a small threshold); pooled same-sample gain (winner's curse); hard-dropping gated roots in the synchronous path; `target_power` (no evidence, also sharpens the prior).

3. **Aux distillation (Pass 3):**
   - **Chosen:** `hybrid_rl_steps` is the one cadence clock and `aux_distillation` is a consumer; joint `∇L_RL + w·∇L_ExIt` in one Adam step; buffer stores retained roots only and the mirror target uses the current detached policy; no background thread.
   - **Passed over:** a second clock `refresh_every` exclusive with `hybrid_rl_steps`; replaying stale-prior anchors (a pull toward old policies); a CPU `BackgroundSearchProducer` (near-zero yield on a ~2-vCPU slot, GIL contention; deferred to its own Task); a separate scaled Adam step.

4. **`depth=96` default beside `turn_horizon=2`:** twice the report's one-turn cap of 48. A guess; `exit/depth_capped_fraction` shows if it binds.

## For a person

- **Aux-mode resume is not bitwise** (buffer not saved). Making it exact means serializing the buffer into `HostContinuation`, a schema change. Assumed acceptable; say so if not.
- **`turn_horizon=2` and `min_q_gain=0.02` ship unmeasured**, at the Task's direction.

## Pass 1 implementation

- KnownDecklist includes both public section sizes. Filter mismatches before sampling (KnownDecklist::admit rejects them), and test the normalized likelihood independently on different sizes.
- All pair laws are exchangeable. Select the viewer's component of pair(seed) once and give opponent_prior only that index. Use the configured vector slot setup for fixed matches, including when a detached snapshot replaces a live game.
- Use the extension build script's wheel installation with Maturin's debug profile for this step because the implement skill excludes release builds.

## Pass 2 implementation

- Keep the unsearched anchor quota proportional to all completed search roots. Gated rows already count toward those roots. Report unsearched anchors separately as before, and count only retained roots for retained throughput.
- Split argmax ties in proportion to the scored prior, the pure mirror limit. Equal Qs then preserve the prior. Apply the selected shaping to both halves and the pooled label.
- Pass SearchTargetLearning to partition_search_targets so the gain threshold and shaping settings always travel together.

## Pass 3 implementation

- Use auxiliary weight 0.05, capacity 4096 and maximum age 32 updates. Sample up to the trained RL row count without replacement per logical minibatch. These are starting values, not measured optima.
- Auxiliary search collects teacher data only. Leave the damped learner transition clock and warmup to RL, count replay exposures separately and retain the existing update cadence. Resume cold with the saved RNG.
- A PolicyRow references the whole wave. Copy only its native table segments into replay, so sparse overrides do not pin unrelated games.

## Compress

- Public main and sideboard sizes are admission filters, so all surviving decks share the hypergeometric denominator. Compare relative weights and test the posterior odds at two revealed copies.
- Reuse the generation's split-half assessment for training and metrics. Cache only the scored actions, mean Q, critic target and standalone observation for replay. The detached policy still comes from the current RL minibatch.
