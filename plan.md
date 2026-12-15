# Plan: Fix the Four `search_exit` Distillation Flaws

## Outcome & demo

Land all four algorithmic and engineering repairs diagnosed in `experiments/reports/post_plateau_exit.md` into the standing `search_exit` machinery — with no GPU rentals — so that closed-deck Expert Iteration:

1. **Supervises the critic by default** across both pure and hybrid ExIt (`value_coef=0.5`, removing the silent `hybrid_rl_steps -> value_coef=0.0` override) and supports `freeze_trunk=True` for zero-critic-drift policy-only distillation.
2. **Never peeks at the opponent's true hidden decklist** when `decklists="closed"` (the hand is already redealt by `hypothesize_decklist`; the decklist is the leak). Each search world's deck is drawn from the Bayes posterior over the vector env's own `RootRoster`, conditioned on the viewer's own roster entry and `known_decklist(viewer)`. Defaults `SearchTeacher.turn_horizon=2` with `depth=96` as the safety cap, so the turn limit is what ends a rollout.
3. **Eliminates contested-entropy smearing** via disagreement gating on reproducible overrides (both world halves pick the same non-prior action and the cross-fitted top gain exceeds `min_q_gain`, default `0.02`; other searched roots become self-KL anchors, unsearched anchors stay intact) and sharper target shaping (`target_beta=0.05`, `target_shaping="mirror"|"argmax"`).
4. **Decouples search from the synchronous RL clock** by making the existing cadence (`hybrid_rl_steps` = RL updates per search generation) the one clock and adding `SearchExit.aux_distillation` as a consumer: a generation takes no Adam steps of its own and pushes its retained roots into a bounded `SearchTargetBuffer`, which each following RL minibatch consumes as `∇L_RL + aux.weight * ∇L_ExIt` in one Adam step. Search share of wall time is then `gen_seconds / (gen_seconds + K * rl_update_seconds)`.

### Demo (headless `$0` acceptance check)

After building the native extension under the host lock:

```bash
/usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=2 uv run --no-sync python scripts/build_managym_extension.py
/usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=2 cargo nextest run --profile ci --ignore-default-filter -j 2 -E 'test(sample_closed_deck_worlds)'
uv run --no-sync python -m pytest tests/training/test_search_exit.py tests/sim/test_closed_deck_search.py tests/test_package_boundaries.py -q
uv run --no-sync etude check experiments/post_plateau_exit.py
```

The end-to-end `$0` smoke test in `tests/training/test_search_exit.py` proves all four invariants on real native closed-deck games and `Policy`:
- Identical viewer observations (same own roster entry, same `known_decklist`) with different hidden opponent hands and different true opponent decklists produce **bitwise-identical** determinized world digests (`state_digest`) and identical search Q-values (zero leakage).
- Default distillation (`value_coef=0.5`, including `hybrid_rl_steps > 0`) keeps critic MSE non-degrading on held-out roots, and `freeze_trunk=True, value_coef=0.0` leaves trunk weights, critic weights, and `V(s)` bitwise unchanged while reducing policy CE.
- Disagreement gating keeps only reproducible overrides with cross-fitted top gain `> min_q_gain`; agreed roots are always gated, and the pass rate on null roots drawn with per-world noise is asserted (not hand-picked). Unsearched anchors stay intact and contested target entropy falls under sharper shaping.
- `aux_distillation` runs RL updates consuming `aux.weight * L_ExIt` in the same Adam step from a bounded `SearchTargetBuffer` refilled on the `hybrid_rl_steps` cadence. Resume is approximate by design: the buffer is not saved, RL runs without the aux term until the next scheduled generation, and the generation schedule does not shift.

## Source of truth & affected surfaces

| Surface | Role & Changes |
| --- | --- |
| `managym/src/agent/vector_env.rs` (`RootRoster`), `managym/src/agent/env.rs`, `managym/src/agent/vector_env/slots.rs`, `managym/src/python/vector_env_bindings.rs`, `managym/__init__.pyi` | `RootRoster` stays the single owner of how opponent decks are drawn. Add `RootRoster::opponent_prior(own, seat) -> Vec<f64>` beside `pair`: the law of the other seat's roster index given this seat's (handles `distinct`, groups, `group_weights`, `same_group_prob`). `sample_closed_deck_worlds` takes `requests: &[(usize, u64, Vec<u64>)]` with **no deck or pool argument**. Per root it reads only the viewer's own roster index (the viewer's component of `roster.pair(env.seed())`, as `vector_env.rs:639` already recomputes; the other component is never read) and `known_decklist(viewer)`, scores each roster deck with positive prior by `log prior + Σ log C(d_c, k_c) − log C(N, K)` (the last term matters when deck sizes differ), draws per-world decks from `world_seeds`, groups duplicate draws (`hypothesize_decklist` once per distinct deck + `fork`/`determinize_checked`), drops `InfeasibleHypothesis` decks and retries `SamplingExhausted` up to 4 times. Returns `None` for a root with no feasible deal (counted in `exit/search_fallbacks`). With an empty roster (fixed match) the matchup is public, so the posterior is a point mass on the configured opponent deck. |
| `manabot/training/updates/search_target.py` | Source of truth for `SearchTargetLearning`, target shaping, gating, trunk freezing, the buffer and the shared loss. Adds `target_beta=0.05`, `target_shaping: Literal["mirror", "argmax"] = "mirror"`, `min_q_gain: float | None = Field(default=0.02, ge=0)`, `freeze_trunk: bool = False`. Extracts one per-target function (reproducible override + cross-fitted top gain) used by both `search_target_quality` and `partition_search_targets`, so `labels/held_out_top_q_gain` and the gate measure the same thing. One helper derives distillation rows and chunk losses for both the synchronous iteration and `accumulate_search_aux_loss`. Adds `frozen_trunk`, `SearchTargetBuffer`, `SearchAuxBatch`. |
| `manabot/training/loops/search_exit.py` | Source of truth for `SearchTeacher`, `AuxDistillation`, `SearchExit`, `determinize_search_roots`, `collect_search_targets`, `search_exit_step`. Defaults `turn_horizon=2`, `depth=96`. Removes the `value_coef=0.0` override. `determinize_search_roots` keeps its signature and sends `(slot, seed, world_seeds)`; no `closed_deck_pool`, no `candidate_decks`, no read of `traces[slot].setup`. Logs `exit/disagreement_retained`, `exit/disagreement_gated`, `exit/disagreement_rate`, `exit/depth_capped_fraction`. `aux_distillation` requires `hybrid_rl_steps > 0`. |
| `manabot/training/updates/damped_policy.py` | Accepts an optional `search_aux` sampler + `search_aux_learning` + `search_aux_weight`. When a logical minibatch receives a `SearchAuxBatch`, accumulates RL chunks then the aux chunks before the single `learner.step(..., accumulated=True)`. Zero overhead when absent or empty. |
| `manabot/training/loops/self_play.py` | With `aux_distillation` set, a search update (same `(update - 1) % (1 + hybrid_rl_steps) == 0` schedule) collects and pushes into the buffer without stepping Adam; RL updates sample from it. Adam warmup stays on the first optimizer step. Logs `aux_buffer/*`. `HostContinuation` untouched. |
| `docs/training-loop.md` | Updates the Search Expert Iteration section to reflect default critic supervision in hybrid mode, `freeze_trunk`, roster-posterior closed-deck determinization + `turn_horizon=2`/`depth=96`, `min_q_gain` + target shaping, and `aux_distillation` on the `hybrid_rl_steps` cadence (including its approximate resume). |
| `tests/training/test_search_exit.py`, `tests/sim/test_closed_deck_search.py`, `managym/src/agent/vector_env.rs` (Rust unit tests) | Unit and integration tests covering all four fixes, edge cases, and package boundaries. Frozen historical experiments (`experiments/search_exit.py`, `experiments/post_plateau_exit.py`, `experiments/small_exit*.py`) stay untouched and **import-compatible only**: `determinize_search_roots` keeps its signature, but unpinned defaults move (e.g. `PROBE_INCUMBENT = SearchTeacher(rollouts=64, depth=12)` in `experiments/search_exit.py` gains a turn limit; smoke `SearchTeacher(worlds=2, depth=2)` likewise). Old recipes reproduce from their commit. |

### Absent / error state semantics

- **No roster deck compatible with the evidence, or all sampled deals infeasible/exhausted:** Rust `sample_closed_deck_worlds` returns `None` for that slot; `collect_search_targets` increments `fallbacks` and plays the raw policy action (never crashes the generation).
- **All searched roots fail `min_q_gain`:** `partition_search_targets` returns empty `retained`; `search_exit_step` skips optimizer/EMA steps cleanly (logging `exit/disagreement_retained=0`, `exit/disagreement_gated=N`), matching existing zero-label behavior.
- **Empty `SearchTargetBuffer` during RL step (before the first generation lands, after a resume, or all entries evicted as stale):** `buffer.sample(...)` returns `None`; `update_damped_iteration` executes pure RL with zero overhead and logs `aux_buffer/size=0`.
- **Non-finite aux loss or gradients:** Checked via `check_objective` before `learner.accumulate` and via `gradient_step`'s `NumericalError` path, which zeros gradients without stepping Adam.

## Boundaries & security

- **Host & memory limits:** `SearchTargetBuffer` is strictly bounded (`deque(maxlen=capacity)`, default `4096` retained roots, one row type, single-threaded, ≈ `16 MiB` host RAM). All verification runs locally on CPU at `$0` (`CARGO_BUILD_JOBS=2`, `--test-threads 2`, no GPU rentals).
- **Package & public API boundaries:** None of `_sample_closed_deck_worlds`, `SearchExit`, `SearchTeacher`, or `SearchTargetLearning` are in `tests/public_api.json`. All helpers imported across `manabot.*` modules use public (non-underscore) names to satisfy `tests/test_package_boundaries.py`. `manabot` never imports `academy`; `managym` stays Torch-free.
- **Resume & continuation compatibility:** `HostContinuation` (`schema_version=2`) is unchanged. `search_exit_sha256` automatically includes new `SearchTeacher` / `SearchTargetLearning` / `AuxDistillation` fields and rejects mismatched settings on resume.
- **Security review:** Not required (`lf security-review` N/A — local RL training/search math and Rust engine sampling only; no auth, secrets, network I/O, or untrusted external inputs).

## What goes

- **Deleted behavior / oracle path:**
  - The silent `if settings.hybrid_rl_steps: target_learning = target_learning.model_copy(update={"value_coef": 0.0})` override in `manabot/training/loops/search_exit.py`.
  - The open-deck-peeking `traces[slot].setup[1 - viewer].deck` lookup in `determinize_search_roots` and the single-deck oracle signature of internal `VectorEnv::_sample_closed_deck_worlds` (replaced in place by roster-posterior sampling; no compatibility shim kept for the private `#[doc(hidden)]` method).
  - Stale prose in `manabot/training/loops/search_exit.py` docstring ("Only the teacher receives the opponent's submitted deck") and `docs/training-loop.md` ("Only the RL updates train the critic head").
- **Exclusions (do not modify):**
  - Frozen historical experiments (`experiments/search_exit.py`, `experiments/post_plateau_exit.py`, `experiments/small_exit.py`, `experiments/small_exit_v2.py`) and frozen reports.
  - Inference-time benchmark constants (`END_OF_TURN_SEARCH` in `manabot/eval/search_benchmark.py`).
  - No GPU training runs or Etude Server launches.

## Passes

### Pass 1 — Roster-posterior closed-deck determinization & a turn limit that binds
*Highest-risk pass first: touches Rust + PyO3 bindings + native rebuild + zero-leakage invariant.*

1. `managym/src/agent/vector_env.rs`: add `RootRoster::opponent_prior(own, seat)` beside `pair`, with a unit test that it matches the empirical frequencies of `pair` over many seeds for each roster shape (uniform-independent, uniform-distinct, groups, weighted groups with `same_group_prob`).
2. `env.rs` / `slots.rs` / bindings / `.pyi`: `sample_closed_deck_worlds(requests: &[(usize, u64, Vec<u64>)])` as described in the surfaces table. Rust unit tests: zero hidden-hand and zero hidden-deck leakage across identical-viewer games; posterior narrows after reveals; unequal deck sizes are not favored by size; infeasible fallback; fixed-match point mass.
3. `search_exit.py`: `turn_horizon` default `2`, `depth` default `96`; `determinize_search_roots` sends `(slot, seed, world_seeds)` and never reads `traces[slot].setup`; count rollouts stopped by `depth` rather than the turn limit into `exit/depth_capped_fraction`.
4. Rebuild the extension under the host lock; update the existing sampling tests and add zero-leakage + two-turn cutoff tests in `tests/training/test_search_exit.py` and `tests/sim/test_closed_deck_search.py`.

### Pass 2 — Critic supervision, optional trunk freeze, gating & sharper targets
1. `search_target.py`: new `SearchTargetLearning` fields (no `target_power`); `distillation_policy` gains `shaping`; extract the per-target reproducible-override + cross-fitted top-gain function from `search_target_quality` and reuse it in `partition_search_targets(targets, min_q_gain) -> (retained, gated_anchors)`; `frozen_trunk(agent, *, enabled)`; one row-derivation + chunk-loss helper. Gating runs once, at the entry of each consumer (`search_exit_step`, buffer push) — `update_search_target_iteration` receives partitioned rows and does not re-gate. Update the `AnchorTarget` docstring (searched-but-gated rows join it).
2. `search_exit.py`: delete the `hybrid_rl_steps -> value_coef=0.0` override; log the three `exit/disagreement_*` metrics.
3. Tests: hybrid step supervises the critic; critic MSE does not degrade at `value_coef=0.5` on a pre-fitted critic while `freeze_trunk=True, value_coef=0.0` leaves trunk, critic and `V(s)` bitwise identical and lowers policy CE; gating always rejects agreed roots, retains planted true-gain roots, and its measured pass rate on null roots with per-world Gaussian noise stays under a stated bound; contested entropy falls at `target_beta=0.05` and under `argmax`.

### Pass 3 — Aux distillation on the existing cadence, docs & `$0` verification
1. `search_target.py`: `SearchTargetBuffer` (bounded FIFO of retained `SearchTarget`s, `max_age_updates` eviction, uniform sampling; no lock, no anchors) and `accumulate_search_aux_loss`, which builds the mirror target from the **current detached policy** (`π_now · exp(Q/β)` on the scored actions, or the argmax), applies `frozen_trunk`, checks finiteness, scales by `aux_weight * chunk_share`, and calls `learner.accumulate(..., first=False)`.
2. `search_exit.py`: `AuxDistillation(weight, capacity, max_age_updates)`; `SearchExit.aux_distillation` requires `hybrid_rl_steps > 0`.
3. `damped_policy.py` + `self_play.py`: wire as in the surfaces table.
4. Docs + tests (buffer capacity/FIFO/staleness; joint gradient equals `∇(L_RL + w·L_ExIt)`; aux rows whose scored actions tie produce zero policy gradient; periodic training end to end; resume neither crashes nor shifts the generation schedule) and the full local checklist, running `etude check` on all four frozen experiment files.

## Review targets

Added by the plan-stage concept review; each is a checkable behavior for the built review.

1. No Python code constructs an opponent-deck prior: `_sample_closed_deck_worlds` takes no deck or pool, and `closed_deck_pool` / `candidate_decks` do not exist.
2. `RootRoster::opponent_prior` is tested against `pair` frequencies for every roster shape, including `uniform-distinct-v1` (zero mass on the viewer's own entry) and `same_group_prob`.
3. The deck likelihood includes the `− log C(N, K)` term; a test with unequal deck sizes proves it.
4. With default `SearchTeacher()`, a real-game test shows rollouts ending at the turn limit, and `exit/depth_capped_fraction` is logged.
5. The gate and `labels/held_out_top_q_gain` call one per-target function; the null-root pass rate is asserted from sampled noise.
6. `refresh_every`, `async_collection`, `BackgroundSearchProducer`, `target_power` and any `threading` import are absent; `aux_distillation` rides `hybrid_rl_steps`.
7. The buffer stores retained roots only, and the aux target is built from the current policy.
8. Target rows and chunk losses are derived in one helper shared by the synchronous and aux paths.

## Deferred findings

- Background/async search producer: separate Task once a host with spare cores or a second GPU stream exists to measure on.
- `turn_horizon=2` and `min_q_gain=0.02` are unmeasured defaults; a local `$0` MLX pre-gate of the two-turn teacher (32 deals) would measure the first.
- The roster posterior treats revealed cards as random draws (same approximation as `MixtureDeckBelief`).
- Exposing the roster posterior as a `manabot.belief` `DeckBelief` for evaluation-time closed search.
- Gating discards most searched roots' labels (override rate ≈ 7%); cost per retained label rises about tenfold.

## Docs written

- `docs/training-loop.md` (`## Search Expert Iteration (ExIt)` updated in place ahead of implementation).

### Open questions surfaced while writing docs

1. **Synchronous `unsearched_anchor_ratio` denominator under disagreement gating:** When gating retains ~7% of searched roots and turns the remaining ~93% into gated `AnchorTarget` rows, should `unsearched_anchor_ratio` multiply `len(retained)` or `len(collection.targets)`? Multiplying `len(collection.targets)` roughly doubles the anchor count relative to retained roots compared to `len(retained)`.
2. **`AuxDistillation` defaults and per-minibatch sample size:** `AuxDistillation(weight, capacity, max_age_updates)` fixes `capacity=4096` and has no separate batch-size field. Confirm default values for `weight` and `max_age_updates`, and whether each RL minibatch draws `min(minibatch_rows, len(buffer))` roots uniformly without replacement (or another draw rule).
