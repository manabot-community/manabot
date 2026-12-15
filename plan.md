# Plan: Fix the Four `search_exit` Distillation Flaws

## Outcome & demo

Land all four algorithmic and engineering repairs diagnosed in `experiments/reports/post_plateau_exit.md` into the standing `search_exit` machinery — with no GPU rentals — so that closed-deck Expert Iteration:

1. **Supervises the critic by default** across both pure and hybrid ExIt (`value_coef=0.5`, removing the silent `hybrid_rl_steps -> value_coef=0.0` override) and supports `freeze_trunk=True` for zero-critic-drift policy-only distillation.
2. **Never peeks at the opponent's true hidden decklist or hand** when `decklists="closed"`, instead determinizing each search world from a viewer-safe Bayes posterior over the public deck pool conditioned solely on `known_decklist(viewer)`, and defaults `SearchTeacher.turn_horizon=2` (own turn + opponent reply) to eliminate the 1-turn Main 2 tap-out bias.
3. **Eliminates contested-entropy smearing** via cross-fitted disagreement gating (`min_q_gain`, default `0.02`, downgrading agreed/noisy searched roots to self-KL anchors while keeping unsearched anchors intact) and sharper target shaping (`target_beta=0.05`, `target_shaping="mirror"|"argmax"`, `target_power >= 1.0`).
4. **Decouples search from the synchronous RL clock** via a bounded thread-safe `SearchTargetBuffer` (`AuxDistillation` on `SearchExit`) consumed as a weighted auxiliary gradient (`∇L_RL + aux.weight * ∇L_ExIt` inside one Adam step per logical RL minibatch) alongside full-throughput pure-RL updates, fed either periodically (`refresh_every`) or via an optional context-managed background CPU worker (`async_collection=True`).

### Demo (headless `$0` acceptance check)

After building the native extension under the host lock:

```bash
/usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=2 uv run --no-sync python scripts/build_managym_extension.py
/usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=2 cargo nextest run --profile ci --ignore-default-filter -j 2 -E 'test(sample_closed_deck_worlds)'
uv run --no-sync python -m pytest tests/training/test_search_exit.py tests/sim/test_closed_deck_search.py tests/test_package_boundaries.py -q
uv run --no-sync etude check experiments/post_plateau_exit.py
```

The end-to-end `$0` smoke test in `tests/training/test_search_exit.py` proves all four invariants on real native closed-deck games and `Policy`:
- Identical viewer observations with different hidden opponent hands and different true hidden opponent decklists produce **bitwise-identical** determinized world digests (`state_digest`) and identical search Q-values (zero leakage).
- Default distillation (`value_coef=0.5`, including `hybrid_rl_steps > 0`) keeps critic MSE non-degrading on held-out roots, and `freeze_trunk=True, value_coef=0.0` leaves trunk weights, critic weights, and `V(s)` bitwise unchanged while reducing policy CE.
- Disagreement gating filters out agreed/noisy roots into self-KL anchors while distilling only roots with cross-fitted `Q(a_search) - Q(a_prior) > min_q_gain`, keeping unsearched anchors intact and lowering contested target entropy under sharper shaping.
- Decoupled `AuxDistillation` runs full-throughput RL updates (`self_play` + `damped_policy`) consuming `aux.weight * L_ExIt` in the same Adam step from a bounded `SearchTargetBuffer` (both periodic refresh and clean-shutdown async background collection), with exact resume recovery.

## Source of truth & affected surfaces

| Surface | Role & Changes |
| --- | --- |
| `managym/src/agent/env.rs`, `managym/src/agent/vector_env/slots.rs`, `managym/src/python/vector_env_bindings.rs`, `managym/__init__.pyi` | Replace single-deck oracle `sample_closed_deck_worlds` with viewer-only pool sampling (`pool: Vec<(Deck, f64)>`, `requests: Vec<(usize, Vec<u64>)>`). Reads only `known_decklist(viewer)`, scores compatible pool decks by exact log-hypergeometric likelihood `sum log C(d_c, k_c)` + `log(prior_weight)`, draws per-world decks from `world_seeds`, groups duplicate draws (`hypothesize_decklist` once per distinct drawn deck + `fork`/`determinize_checked` for extra seeds), drops `InfeasibleHypothesis` decks from the compatible pool and retries `SamplingExhausted` up to 4 times. Returns `None` for that root if no compatible deck yields a feasible deal (counted in `exit/search_fallbacks`). |
| `manabot/training/updates/search_target.py` | Source of truth for `SearchTargetLearning`, target shaping, disagreement gating, trunk freezing, `SearchTargetBuffer`, and auxiliary loss accumulation. Adds `target_beta=0.05`, `target_shaping: Literal["mirror", "argmax"] = "mirror"`, `target_power: float = Field(default=1.0, ge=1.0)`, `min_q_gain: float | None = Field(default=0.02, ge=0)`, `freeze_trunk: bool = False`. Adds public `top_q_gain`, `partition_search_targets`, `frozen_trunk`, `SearchTargetBuffer`, `SearchAuxBatch`, and `accumulate_search_aux_loss`. |
| `manabot/training/loops/search_exit.py` | Source of truth for `SearchTeacher`, `AuxDistillation`, `SearchExit`, `closed_deck_pool`, `determinize_search_roots`, `collect_search_targets`, `search_exit_step`, and `BackgroundSearchProducer`. Defaults `SearchTeacher.turn_horizon=2`. Removes the `if settings.hybrid_rl_steps: value_coef=0.0` override. Passes `closed_deck_pool(base)` (never `traces[slot].setup[1 - viewer].deck`) to `determinize_search_roots`. Logs `exit/disagreement_retained`, `exit/disagreement_gated`, `exit/disagreement_rate`. Rejects `aux_distillation` + `hybrid_rl_steps > 0` in `SearchExit.admit_teacher`. |
| `manabot/training/updates/damped_policy.py` | Accepts optional `search_aux: Callable[[int, np.random.Generator], SearchAuxBatch | None]` (or `SearchAuxSource` protocol) + `search_aux_learning: SearchTargetLearning | None`, `search_aux_weight: float = 0.0`, `rng: np.random.Generator | None`. When a logical minibatch receives a non-empty `SearchAuxBatch`, accumulates RL chunks then calls `accumulate_search_aux_loss` before the single `learner.step(..., accumulated=True)`. Zero overhead when `search_aux is None` or returns `None`. |
| `manabot/training/loops/self_play.py` | Integrates `search_exit.aux_distillation` into `run_training` and `step`: sets `has_rl = True` and preserves Adam warmup on update 1 when `aux_distillation` is active; manages `SearchTargetBuffer`, periodic `refresh_every` collection (also refilling if empty after resume), or context-managed `BackgroundSearchProducer` (`async_collection=True`); logs `aux_buffer/*` and collection `exit/*` metrics. Keeps `HostContinuation` (`schema_version=2`) untouched. |
| `docs/training-loop.md` | Updates the Search Expert Iteration section to reflect default critic supervision in hybrid mode, `freeze_trunk`, viewer-only closed-deck pool determinization + `turn_horizon=2`, `min_q_gain` + target shaping, and decoupled `aux_distillation`. |
| `tests/training/test_search_exit.py`, `tests/sim/test_closed_deck_search.py`, `managym/src/agent/vector_env.rs` (Rust unit tests) | Unit and integration tests covering all four fixes, edge cases, and package boundaries. Frozen historical experiments (`experiments/search_exit.py`, `experiments/post_plateau_exit.py`, `experiments/small_exit*.py`) remain untouched and compatible (legacy `determinize_search_roots(vector, traces, ...)` derives a deduplicated public pool across `traces` when `candidate_decks` is omitted, never peeking at `traces[slot].setup[1 - viewer]`). |

### Absent / error state semantics

- **No compatible deck in pool or all sampled deals infeasible/exhausted:** Rust `sample_closed_deck_worlds` returns `None` for that slot; `collect_search_targets` increments `fallbacks` and plays the raw policy action (never crashes the generation).
- **All searched roots fail `min_q_gain`:** `partition_search_targets` returns empty `retained`; `search_exit_step` skips optimizer/EMA steps cleanly (logging `exit/disagreement_retained=0`, `exit/disagreement_gated=N`), matching existing zero-label behavior.
- **Empty `SearchTargetBuffer` during RL step (e.g. async worker warming up, or all entries evicted as stale):** `buffer.sample(...)` returns `None`; `update_damped_iteration` executes pure RL with zero overhead and logs `aux_buffer/size=0`.
- **Non-finite aux loss or gradients:** Checked via `check_objective` before `learner.accumulate` and via `gradient_step`'s `NumericalError` path, which zeros gradients without stepping Adam.
- **Stop signal or exception with `async_collection=True`:** `BackgroundSearchProducer.__exit__` sets a `threading.Event` checked inside `collect_search_targets`'s `check` callback and calls `thread.join()` before `run_training` exits.

## Boundaries & security

- **Host & memory limits:** `SearchTargetBuffer` is strictly bounded (`deque(maxlen=capacity)`, default `4096` targets + proportional anchors ≈ `16–32 MiB` host RAM). All verification runs locally on CPU at `$0` (`CARGO_BUILD_JOBS=2`, `--test-threads 2`, no GPU rentals).
- **Package & public API boundaries:** None of `_sample_closed_deck_worlds`, `SearchExit`, `SearchTeacher`, or `SearchTargetLearning` are in `tests/public_api.json`. All helpers imported across `manabot.*` modules use public (non-underscore) names to satisfy `tests/test_package_boundaries.py`. `manabot` never imports `academy`; `managym` stays Torch-free.
- **Resume & continuation compatibility:** `HostContinuation` (`schema_version=2`) is unchanged. `search_exit_sha256` automatically includes new `SearchTeacher` / `SearchTargetLearning` / `AuxDistillation` fields and rejects mismatched settings on resume.
- **Security review:** Not required (`lf security-review` N/A — local RL training/search math and Rust engine sampling only; no auth, secrets, network I/O, or untrusted external inputs).

## What goes

- **Deleted behavior / oracle path:**
  - The silent `if settings.hybrid_rl_steps: target_learning = target_learning.model_copy(update={"value_coef": 0.0})` override in `manabot/training/loops/search_exit.py`.
  - The open-deck-peeking `traces[slot].setup[1 - viewer].deck` lookup in `determinize_search_roots` and the single-deck oracle signature of internal `VectorEnv::_sample_closed_deck_worlds` (replaced in place by pool-based viewer-only sampling; no compatibility shim kept for the private `#[doc(hidden)]` method).
  - Stale prose in `manabot/training/loops/search_exit.py` docstring ("Only the teacher receives the opponent's submitted deck") and `docs/training-loop.md` ("Only the RL updates train the critic head").
- **Exclusions (do not modify):**
  - Frozen historical experiments (`experiments/search_exit.py`, `experiments/post_plateau_exit.py`, `experiments/small_exit.py`, `experiments/small_exit_v2.py`) and frozen reports.
  - Inference-time benchmark constants (`END_OF_TURN_SEARCH` in `manabot/eval/search_benchmark.py`).
  - No GPU training runs or Etude Server launches.

## Passes

### Pass 1 — Viewer-only closed-deck pool determinization & `turn_horizon=2` default
*Highest-risk pass first: touches Rust + PyO3 bindings + native rebuild + zero-leakage invariant.*

1. Implement pool-based viewer-only `sample_closed_deck_worlds` in `managym/src/agent/env.rs`, `managym/src/agent/vector_env/slots.rs`, `managym/src/python/vector_env_bindings.rs`, and `managym/__init__.pyi`:
   - Accept `pool: Vec<(Deck, f64)>` (validating nonempty pool with positive finite weights) and `requests: Vec<(usize, Vec<u64>)>`.
   - Compute exact log-hypergeometric likelihood over `known_decklist(viewer)` (`known_main` and `known_sideboard`), draw per-world decks from `world_seeds`, group duplicate deck draws (`hypothesize_decklist` once + `fork`/`determinize_checked` for extra seeds), drop `InfeasibleHypothesis` decks and retry `SamplingExhausted` up to 4 times.
   - Add Rust unit tests in `managym/src/agent/vector_env.rs` verifying zero hidden-hand/deck leakage across identical-viewer games with differing hidden hands and differing true opponent decks, hypergeometric posterior filtering after card reveals, and infeasible-pool fallback.
2. Update `manabot/training/loops/search_exit.py`:
   - Default `SearchTeacher.turn_horizon: int | None = Field(default=2, ge=1)`.
   - Add `closed_deck_pool(base: SelfPlay) -> list[tuple[managym.Deck, float]]` (exact deduplicated prior weights for `UniformDecks` including `group_sizes`, or `root_match(base)`).
   - Update `determinize_search_roots` to pass `candidate_decks` (falling back to deduplicated decks across `traces` when `candidate_decks is None`) to `vector._sample_closed_deck_worlds`, never reading `traces[slot].setup[1 - viewer].deck`.
3. Rebuild `managym/_managym*.so` under `/usr/bin/lockf -k /tmp/manabot-native-build.lock`, update existing sampling tests and add zero-leakage + `turn_horizon=2` cutoff tests in `tests/training/test_search_exit.py` and `tests/sim/test_closed_deck_search.py`.

### Pass 2 — Critic supervision, optional trunk freeze, disagreement gating & sharper target shaping
1. Update `manabot/training/updates/search_target.py`:
   - Add fields to `SearchTargetLearning`: `target_beta=0.05`, `target_shaping: Literal["mirror", "argmax"] = "mirror"`, `target_power: float = Field(default=1.0, ge=1.0)`, `min_q_gain: float | None = Field(default=0.02, ge=0)`, `freeze_trunk: bool = False`.
   - Update `distillation_policy` to support `shaping` and `power` (preserving existing signature defaults for callers).
   - Add `top_q_gain(target: SearchScores) -> float` (symmetrized split-half cross-fitted `Q(a_search) - Q(a_prior)` with `a_search = actions[argmax(q_half)]`, falling back to pooled when `len(values) == 1`) and `partition_search_targets(targets, min_q_gain)` returning `(retained, gated_anchors)`.
   - Add `frozen_trunk(agent: Policy, *, enabled: bool)` context manager freezing non-head parameters (`not name.startswith(("score.", "value.", "value_node."))`), applied inside `update_search_target_iteration` (and `accumulate_search_aux_loss` in Pass 3).
   - Apply `partition_search_targets` cleanly in `search_exit_step` and `update_search_target_iteration` so gated-out roots become self-KL `AnchorTarget`s (`policy_target=prior`, `tau_mask=False`, `value_target=outcome`) while unsearched anchors stay intact.
2. Update `manabot/training/loops/search_exit.py`:
   - Remove the `if settings.hybrid_rl_steps: target_learning = target_learning.model_copy(update={"value_coef": 0.0})` override.
   - Log `exit/disagreement_retained`, `exit/disagreement_gated`, `exit/disagreement_rate`.
3. Add regression tests in `tests/training/test_search_exit.py`:
   - Hybrid `search_exit_step` supervises critic (`value_mse > 0`, critic weights update).
   - Critic MSE does not degrade under default distillation (`value_coef=0.5`) on a pre-fitted critic, whereas `freeze_trunk=True, value_coef=0.0` keeps trunk weights, critic weights, and `V(s)` bitwise identical while lowering policy CE.
   - Disagreement gating rejects agreed and noisy flat-Q roots (converting them to self-KL anchors with zero policy gradient at `logits == log(prior)`), retains genuine `Q(a_search) - Q(a_prior) > min_q_gain` roots, preserves unsearched anchors, and lowers contested entropy under `target_beta=0.05`, `target_power > 1`, and `target_shaping="argmax"`.

### Pass 3 — Decoupled bounded auxiliary buffer, RL integration, docs & `$0` verification
1. Add `SearchTargetBuffer`, `SearchAuxBatch`, and `accumulate_search_aux_loss` in `manabot/training/updates/search_target.py`:
   - Bounded FIFO `deque(maxlen=capacity)` with `threading.Lock`, staleness eviction (`max_age_updates`), disagreement gating on `push`, and uniform sampling of `(targets, anchors)` respecting `unsearched_anchor_ratio`.
   - `accumulate_search_aux_loss` computes `search_target_loss` over `_graph_spans` under `frozen_trunk`, checks finiteness, scales by `aux_weight * chunk_share`, calls `learner.accumulate(..., first=False)`, and returns detached metrics (`aux_loss`, `aux_policy_ce`, `aux_value_mse`, `aux_rows`).
2. Add `AuxDistillation` and `BackgroundSearchProducer` in `manabot/training/loops/search_exit.py`:
   - `SearchExit.aux_distillation: AuxDistillation | None = None` (mutually exclusive with `hybrid_rl_steps > 0`).
   - `BackgroundSearchProducer`: context-managed single CPU worker thread cloning weights via CPU `state_dict` (never touching the learner's CUDA/MPS device), running `collect_search_targets` on CPU, pushing into `SearchTargetBuffer`, and stopping/joining cleanly via `threading.Event` on `__exit__`.
3. Wire auxiliary distillation into `manabot/training/updates/damped_policy.py` and `manabot/training/loops/self_play.py`:
   - `update_damped_iteration` accepts optional `search_aux` sampler + `search_aux_learning` + `search_aux_weight` + `search_aux_rng`; when a logical minibatch receives a non-empty `SearchAuxBatch`, accumulates RL chunks then aux chunks into ONE `learner.step(..., accumulated=True)` and records `search_aux/*` diagnostics.
   - `run_training` keeps `has_rl=True` and preserves warmup on update 1 when `aux_distillation` is set; runs periodic `refresh_every` collection (also refreshing if empty after resume) or wraps the loop in `BackgroundSearchProducer` when `async_collection=True`.
4. Update `docs/training-loop.md`, add unit + end-to-end tests in `tests/training/test_search_exit.py` (buffer capacity/FIFO/staleness, joint RL+aux gradient equivalence to `L_RL + w * L_ExIt`, periodic decoupled training + resume, async producer clean shutdown with zero leaked threads), and run the full local `$0` verification checklist (`cargo nextest`, `pytest`, `tests/test_package_boundaries.py`, `etude check experiments/post_plateau_exit.py`, and `scripts/verify_plan.py`).
