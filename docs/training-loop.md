# Training loops

An update learns from one collected batch, a loop keeps playing and updating
until it is done, and a recipe is our loops with our settings. Write your own
recipe or use one of ours, and use Etude to launch, track and evaluate it
([remote training](training.md#remote-training)), or bring your own.

This guide covers the updates we maintain, the pieces they are made of, and a
complete loop to copy. [How a manabot learns](learning.md) explains the
method; [training](training.md) explains running a recipe.

- Train a manabot: the damped policy update, which every current recipe uses
  ([the updates we maintain](#the-updates-we-maintain)).
- Compare a new method: PPO is the control
  ([the updates we maintain](#the-updates-we-maintain)).
- Change one step: [the player's pieces](#the-players-pieces) and
  [standard methods](#standard-methods-kept-local).
- Mix fresh games with stored decision continuations:
  [snapshot-aware self-play](#snapshot-aware-self-play).
- Distill batched closed-deck search targets online:
  [Search Expert Iteration (ExIt)](#search-expert-iteration-exit).
- Write your own loop: [a complete self-play loop](#a-complete-self-play-loop).

## The updates we maintain

A recipe's loop ([training](training.md#write-a-recipe)) runs one update
each iteration; Etude's run adds saving, resuming, tracking and checkpoints
around it. Its learning record selects the update; both live in
`manabot/training/updates/`:

- **Damped policy** (`DampedPolicyLearning`, `update_damped_iteration` in
  `manabot.training.updates.damped_policy`): the update every current
  recipe selects. A clipped surrogate with reverse KL penalties toward the
  behavior policy and a reference magnet, over native-stream-wide minibatches
  in batch order, with scalar or categorical value targets and no advantage
  normalization ([the loss](learning.md#4-update)). Use it to train a manabot.
- **PPO self-play** (`Learning`, `update_iteration` in
  `manabot.training.updates.ppo`): the control. Shuffled minibatches, advantage
  normalization and filtering, scalar value targets and optional reference
  and collection KL penalties. PPO prepares one host minibatch ahead
  (`AdmittedRows.prefetch_minibatches`) while the current minibatch trains,
  with device work on the calling thread; the epoch joins its preparation
  worker even if an update fails. Use PPO as the baseline a new method must
  beat.
- **Search-target distillation** (`SearchTargetLearning` in
  `manabot.training.updates.search_target`) fits a policy and scalar critic
  to searched decisions. [Search Expert Iteration](#search-expert-iteration-exit)

The two on-policy updates run directly on PyTorch. Pass a `Learner`
(`manabot.backends.torch.learner.Learner`), which holds the model, its Adam
optimizer, the precision and a profiler, a `RolloutBatch`, and a learning
record (`manabot.training.learning`). Call them directly to reproduce a
recipe's update exactly:

```python
import numpy as np

from manabot.backends.torch.learner import Learner
from manabot.recipes.builders import move_learning
from manabot.training.learning import Learning
from manabot.training.updates.damped_policy import update_damped_iteration
from manabot.training.updates.ppo import update_iteration

learner = Learner(agent, "cpu", minibatch_rows=64)
update_damped_iteration(learner, batch, move_learning(), iteration=1)
update_iteration(learner, batch, Learning(), progress=0.0, rng=np.random.default_rng(0))
```

`move_learning()` (`manabot.recipes.builders`) is the current recipe's
`DampedPolicyLearning(gradient="damped_policy")`. Each returns the update's
diagnostics (`UpdateDiagnostics`, a typed dictionary); EMA and checkpoints
stay with the caller.

Inside an update, tensor math uses `manabot.backends.torch.{rl,learner,arrays}`
and observations come from `manabot.backends.torch.rollout.AdmittedRollout`;
NumPy keeps the host-side bookkeeping and diagnostics (which rows train,
minibatch indexes, action-type counts, selection groups). See
[framework backends](../manabot/backends/README.md#the-torch-backend) for the
Torch primitives and how MLX Metal evaluation shares the checkpoint container.

### Execution budgets and micro-batching

`Learner` separates the optimizer's logical minibatch (`minibatch_rows`) from
what one forward pass may hold. `execution_rows` limits rows and defaults to
`None` (no limit); `execution_nodes` (`32_768`) and `execution_edges`
(`131_072`) limit the size of each input graph. None of them changes `learner_digest` or
checkpoint compatibility.

`update_damped_iteration` splits each logical minibatch greedily into contiguous
chunks within all three limits. A row over a graph limit runs alone rather than
being dropped. Each chunk backpropagates its row-weighted share of the actor and
critic objectives, and Adam clips and steps once per logical minibatch. Epochs
reuse the same chunks. A nonfinite loss or gradient in any chunk clears the
accumulated gradients and raises `NumericalError` without stepping Adam.
`update_iteration` (PPO) chunks by `execution_rows` only.

Peak CUDA allocation under the default graph caps, replaying 256-row minibatches
of about 266k nodes and 800k edges with SwiGLU and BF16 (RTX PRO 6000,
2026-12-10):

| model | default caps | run whole |
| --- | --- | --- |
| `w256l12` | 8.5 GiB | 67 GiB |
| `w384l8` | 10.0 GiB | 78 GiB |
| `w384l12` | 14.4 GiB | out of memory at 95 GiB |

The caps bound each learner separately, so learners packed on one GPU can each
reach these peaks.

## The player's pieces

These read the player's policy inputs, legal actions and policy and value heads.
Shapes use `T` for time, `E` for trajectories (columns), `B` for a flat batch
of rows and `A` for padded legal offers.

### Play

| Piece | What it does |
| --- | --- |
| `open_collector` (`manabot.training.rollout.collection`) | Opens native game streams as a `Collector`; the required `numerics` session (`manabot.backends.torch.collection.CollectionSession(device=..., seed=..., precision=...)`) owns the device, precision and private sampling RNG. `collect(collector, agent, decisions)` plays with `agent` and returns a `RolloutBatch`; `collect_pair(collector, agent, decisions)` returns one batch per model when `opponent_mode="learning"` and `opponent_agent` is a second learner. `close_collector(collector)` stops the streams. |
| `RolloutBatch` | Call `as_trajectories()` for one packed `[rows, 1]` column across collection modes. Each `TrajectorySpan` names contiguous rows, their seat and an optional frozen bootstrap in `next_obs`. `observation_selection` retains packed policy inputs in `actions.ravel()` order. `actions`, `logprobs`, `rewards`, `values`, `dones`, optional `clock_readings`, outcome probabilities and snapshot provenance follow that order. `dones` marks real terminals. `observations(indexes)` returns `ActionRows` pairing the selected `PolicyRows` with behavior log probabilities. |
| `AdmittedRollout(agent, batch)` (`manabot.backends.torch.rollout`) | Checks a batch's policy input against `agent` once, so the model's forward does no validation. `admit_rows(indexes, chunk_rows)` admits the rows an update will train; `rows(indexes, device)` prepares learner rows on the host, independently of autograd mode, and returns the `Prepared` batch on `device` with an `ActionRows` whose `log_probabilities` `[B,A]` (NumPy) are the behavior log likelihoods a KL or ratio term reads, and raises `ValueError` for a row not admitted. `legal(prepared)` is those rows' legal-action input `[B,A]`. `minibatches(order, size, device)` returns the same learner preparation with one host batch prefetched via shared `AdmittedRows.prefetch_minibatches`. `next_observation(device)` returns inference-prepared bootstrap rows — one per column for rectangular batches, or the indexed frozen viewer observations when `trajectories` is set (`None` when there are no bootstrap observations) — independently of autograd mode. The batch must not change afterwards. |

When present, `batch.clock_readings` is an int64 array of shape
`[T, E, len(ENGINE_CLOCKS)]`. Its last axis follows `ENGINE_CLOCKS` in
`manabot.policy.credit_clock` and may grow as engine clocks are added.

Learner minibatches gather selected rows in training order, including repeats.
Each row keeps its original legal slots and a reference to immutable native
tables. Inspect the offers with
`batch.observations(indexes).observation.action_metadata`.

At a snapshot horizon the collector freezes each contributing seat's view
before assigning the stream another root. At a two-seat `exact-quota` cut it
freezes each open seat's view and leaves the game running for the next batch.
A nonacting viewer has no offers and contributes only a value estimate.
In one-seat rectangular batches, `next_done` masks terminal columns.
Those columns hold the last learner decision until `as_trajectories()`
drops them from `next_obs`.

When collection runs in separate worker processes, send each collected
`RolloutBatch` directly over `pickle` (such as a `spawn` `multiprocessing.Queue`)
and merge the worker results with `RolloutBatch.concatenate` before admission
or learning:

```python
from manabot.training.rollout.collection import RolloutBatch

# Each spawn worker sends its batch over a queue:
#   queue.put(collect(collector, agent, decisions).as_trajectories())

batches = [queue.get() for _ in range(num_workers)]
batch = RolloutBatch.concatenate(batches)
print(batch.actions.shape, bool(batch.dones[-1, 0]))
# (1920, 1) True
```

Pickle stores each shared native batch once. On restore, the native reader
checks the packed table boundaries and NumPy views are rebuilt on demand.
Use pickle only between trusted processes.

`RolloutBatch.concatenate(batches)` merges one or more packed `[rows, 1]`
batches, shifting span row ranges and bootstrap indexes and joining the frozen
viewer observations from each worker. Complete-game batches with
`trajectories=None` can be concatenated with explicit trajectories. It also
offsets nonnegative `branch_group_id` values so sibling groups from different
workers keep distinct RLOO baselines. Each worker batch contains only its
surviving learner rows. Empty inputs, multi-column `[T, E]` batches (call
`as_trajectories()` first), differing action capacities, and mismatched optional fields raise `ValueError`.

The opponent is `opponent_mode`: `"self"` (one model, both seats learn by
default), `"learning"` (two models), `"frozen"` (with `opponent_agent`, only
the learner's seat learns) or `"random"`. `batch_closure="complete-games"` is
the default; `"exact-quota"` stops at exactly `num_envs * decisions`
surviving learner rows (every stream at `decisions` when no game fails),
carries unfinished games into the next batch, and
bootstraps open seats from `next_obs`
([batch boundaries](learning.md#can-a-batch-contain-unfinished-games)). With
`learning_seats="one"` it returns a rectangular `[decisions, num_envs]` batch;
with `learning_seats="both"` (and `opponent_mode="self"`) it returns a packed
`[num_envs * decisions, 1]` batch with explicit `trajectories` spans:

```python
collector = open_collector(
    space,
    match,
    reward,
    num_envs=4,
    seed=0,
    opponent_mode="self",
    learning_seats="both",
    batch_closure="exact-quota",
    numerics=CollectionSession(device="cpu", seed=0),
)
batch = collect(collector, agent, 32)
print(batch.actions.shape, len(batch.trajectories or ()))
# (128, 1) 8  (for example: 4 streams × 2 seats paused mid-game)
```

`batch_closure="exact-quota"` rejects `games_per_stream`, snapshot or adaptive
collection, `opponent_mode="learning"` (`collect_pair`), and `game_errors`
without `recover_capacity=True`.

Collection never changes weights. A native game failure raises unless the
collector is given a `GameErrorPolicy`
([game failures](training.md#game-failures)).

### The policy and its terms

The policy prepares `PolicyRows` on the host. `AdmittedRollout.rows`
transfers the resulting `Prepared` batch to the learner device.
For other calls, use `on_device(agent.prepare(rows), device)` from
`manabot.backends.torch.arrays`. `agent.forward_distribution(prepared)`
returns logits and a scalar critic output of shape `[B, 1]`.
For NumPy inputs and outputs without gradients, use
`agent.evaluate(agent.prepare(rows, inference=True))`.

| Piece | Module | What it does |
| --- | --- | --- |
| `legal_mask(admitted.legal(prepared))` | `manabot.backends.torch.rl` | The legal offers `[B,A]`, refusing a corrupt mask. |
| `policy_logs(logits, valid)` | `manabot.backends.torch.rl` | Log likelihoods `[B,A]`, `-inf` off the legal mask; every policy term reads these. |
| `action_logs(logs, actions)` | `manabot.backends.torch.rl` | Each row's entry at its sampled action `[B]`. |
| `reference_distribution(obs, kind)` | `manabot.policy.prepare` | The magnet a reverse KL pulls toward, in NumPy `[B,A]` float32. Native batches supply legal counts and packed action types for `"uniform"` over legal offers or `"action_type_uniform"`. `reference_logs(reference, valid)` (`manabot.backends.torch.rl`) is its log, zero off the legal mask. |
| `damped_policy_loss(logits, actions, advantages, behavior_logs, reference, valid, *, clip, collection_kl, tau, reference_forward_kl=0.0, logit_z_loss=0.0, teacher_logs=None, teacher_policy_weight=0.0, logs=None, log_partition=None, check_numerics=True)` | `manabot.training.updates.objective` | The damped policy objective per row: the clipped surrogate plus both reverse KL penalties, plus the forward-KL floor when `reference_forward_kl` is nonzero ([why](learning.md#why-the-floor-is-a-forward-kl)), the policy-logit z-loss when `logit_z_loss` is nonzero ([z-loss](learning.md#bounding-the-policy-logit-scale-z-loss)), and decaying teacher forward KL when `teacher_policy_weight` is nonzero ([kickstarting](learning.md#kickstarting-with-a-decaying-teacher-loss)). |
| `forward_kl(logs, target_logs, valid)` | `manabot.backends.torch.rl` | KL(target ‖ π) per row `[B]`, summed over legal offers and zero on padding; the floor reads it against the magnet. |
| `policy_logs_and_partition(logits, valid)` | `manabot.backends.torch.rl` | Normalized legal policy logs `[B,A]` and `logsumexp` over each row's legal logits `[B]`, with one validation of the input logits and legal mask. |

Reduced precision is a context around the forward only:
`with forward_precision(precision, device):` (`manabot.backends.torch.learner`,
or `learner.forward_precision()`) runs `bf16` autocast, and you cast the
outputs with `.float()` before any loss.
`bf16` runs on bf16-capable CUDA and MPS and `tf32` on CUDA only; losses and
their float64 terms stay in full precision on every device.

### Health and metrics

None of these change the update; call them when you want the numbers.

| Piece | Module | Records |
| --- | --- | --- |
| `batch_health(action_data, advantages, selected, *, actor_only)` | `manabot.training.updates.health` | A `NumericalHealth` record for the batch: legal-logit range, underflow, forced rows, zero advantages, rows each head trains on. Pass `batch.action_data`. |
| `behavior_log_ratio(logs, behavior_logs, actions)` | `manabot.training.updates.health` | A `BehaviorLogRatio` record comparing pre-step learner and stored behavior log-probabilities on the host (`abs_max`, `abs_p99`, `abs_mean` over legal actions and `selected_abs_max` over sampled actions, in nats), masking padding before subtracting. Both damped-policy and PPO updates record it on the first trained logical minibatch before `learner.step` when collection used `learner.agent`. |
| `OptimizerHealth(health, iteration, profiler=None)` | `manabot.training.updates.health` | The player's `StepRecorder`. Pass as `learner.step(loss, max_grad_norm, recorder=observer)` (or to `gradient_step`) to count completed and rejected steps. `Learner` supplies global and per-module pre-clip gradient norms and pre-step parameter norms (board layers under `blocks_0`, `blocks_1`, … and program layers under `transformer_0`, `transformer_1`, …), critic-readout gradient norms over `value.` and `value_node.`, tensor counts and parameter displacement on the first step of iteration 1 and every 25th iteration. With a profiler, backward and the optimizer step are timed. |
| `clip_fraction(log_ratio, clip)` | `manabot.backends.torch.rl` | The fraction of rows whose likelihood ratio left `1 ± clip`, the record's `clip_fraction`. |
| `selection_diagnostics(advantages, residuals, selected, boundaries, action_types)` | `manabot.training.updates.selection` | Advantage and residual quantiles by action type and distance to the game's end ([reading a run](learning.md#reading-a-run)). `boundaries` is a `TrajectoryBoundaries` (`manabot.policy.returns`), typically `targets.boundaries` from `compute_batch_targets` or `trajectory_boundaries(batch)` (`manabot.training.rollout.collection`). The other arguments are `[T,E]` host rows (NumPy, or CPU tensors); `action_types` is `batch.selected_action_types(ACTION_TYPE_DIM)` (`manabot.policy.rows`). |
| `combat_probe(policy, batch, *, limit=256, execution_rows=None)` | `manabot.training.combat_probe` | Attack and block declare/decline log-odds (`gap`) and board-edit `shift` metrics on evenly spaced two-offer decisions from `batch`, through `policy.prepare` and `policy.evaluate` ([combat probe](experiment-metrics.md#combat-probe)). |

## Standard methods, kept local

The rest is standard reinforcement learning, kept as small local functions in
`manabot/backends/torch/{rl,learner}.py` rather than taken from an RL library.
They read only tensors, an `nn.Module`, an optimizer and small typed records,
and import nothing player-specific from manabot
(`tests/test_package_boundaries.py` enforces it), so another role reuses them
unchanged. Each returns one value per row `[B]` where it is a loss, so you
choose the reduction, mask and weight.

| Piece | Module | What it is |
| --- | --- | --- |
| `transition_gae(rewards, values, ends, next_value, gamma, lam)` | `manabot.backends.torch.rl` | GAE (Schulman et al. 2016) computes advantages and lambda returns `[T,E]`. Each column follows one seat, and an end cuts bootstrap and trace. `next_value` `[E]` is read only where a column's last row is not an end. |
| `standardized_advantages(advantages, over=None)` | `manabot.backends.torch.rl` | Every row shifted and scaled by the mean and population std of the rows `over` selects (all rows when omitted); the std is clamped at 1e-8. Our PPO update takes the statistics over the rows it trains on. |
| `categorical_lambda_returns(probabilities, rewards, ends, bootstrap, trace_lambda)` | `manabot.backends.torch.rl` | Undiscounted loss/draw/win lambda-return targets `[T,E,3]`. A terminal row is the one-hot outcome (`rewards` -1, 0 or 1, nonzero only at an end). An open column's final row receives its exact frozen distribution from `bootstrap` `[E,3]`. |
| `expected_outcome(probabilities)` | `manabot.backends.torch.rl` | The signed expected outcome, P(win) − P(loss), of loss/draw/win mixtures `[...,3]`. |
| `clipped_surrogate(log_ratio, advantages, clip)` | `manabot.backends.torch.rl` | Negative PPO clipped surrogate (Schulman et al. 2017), with float64 ratios. |
| `reverse_kl(logs, target_logs, valid)` | `manabot.backends.torch.rl` | KL(current ‖ frozen target) over valid entries. |
| `squared_value_loss(values, targets)`, `categorical_value_loss(value_logits, targets)` | `manabot.backends.torch.rl` | Scalar squared error; cross entropy of `[B,3]` loss/draw/win logits against target mixtures. |
| `entropy(logs, valid)` | `manabot.backends.torch.rl` | Entropy over valid entries. |
| `selection_mask(advantages, kind, fraction, minimum)`, `selected_mean(values, selected)` | `manabot.backends.torch.rl` | Keep a top count or inclusive quantile of advantage magnitude; average a per-row term over the mask (zero gradient when empty). |
| `gradient_step(loss, model, optimizer, max_grad_norm, *, recorder=None, separate_critic_clip=False)` | `manabot.backends.torch.learner` | Backward, `clip_grad_norm_` (or independent clipping of `critic_readout_parameter` vs. remaining parameters when `separate_critic_clip=True`), step; returns the global pre-clip norm. |
| `Learner.step(loss, max_grad_norm, *, recorder=None, separate_critic_clip=False)` | `manabot.backends.torch.learner` | The same guarded backward, clip, and optimizer step on a `Learner`'s policy and Adam optimizer. |
| `update_ema(averaged, model, rate)` | `manabot.backends.torch.learner` | Moves `averaged`'s parameters toward `model`'s by `1 - rate` and copies buffers. Start from `deepcopy(model)`. |

`gradient_step` raises `NumericalError` (`manabot.backends.torch.rl`) instead of
stepping on a detached or nonfinite loss, a loss with no gradients, or
nonfinite gradients, and after a step that leaves a nonfinite parameter. Its
`invariant` names the check and its `tensors` hold the offending values. Any
object implementing `StepRecorder` (`manabot.training.updates.health`) observes
the step; `OptimizerHealth` is the player's. `Learner` checks `sampling()` and
delivers its `StepSample` measurements through `record_sample(sample)`.
Gradient measurements arrive after clipping, so they remain available if Adam
produces a nonfinite parameter, and `record_step()` runs after the updated
parameters pass the finite check.
Set the learning rate with `learner.set_learning_rate(rate)`
(or on `optimizer.param_groups`) before stepping to schedule it.

The damped objective checks supplied policy logs by default. The built-in
learner admits sampled actions before the chunk loop and explicitly defers
the remaining checks with `check_numerics=False`.

On CUDA, the built-in PPO and damped-policy updates combine the policy
and objective checks and scalar metrics from all execution chunks in one
readback before Adam. A rejection repeats the strict checks on the first
failing chunk's outputs and reconstructs its prepared observation for the incident.
If the frozen teacher produces nonfinite legal logits, the incident records them.
The rejection leaves the parameters, Adam moments, step counts and learning
rate at their pre-step values. Gradient and post-step parameter checks still
run at their respective optimizer boundaries.

### What a deck builder reuses

The deck builder's design, as it stands: free-order picks until a stop, a
win/draw/loss outcome head at every prefix, entropy-to-go, and PPO clip 0.2
plus reverse KL to the generating policy. Against that design:

- **Reused unchanged:** `gradient_step` with a recorder of its own,
  `update_ema`, `clipped_surrogate` (clip 0.2), `reverse_kl` against the
  generating policy's logs, `categorical_value_loss` for the outcome head at
  each prefix, `categorical_lambda_returns` for its targets (one column per
  build, an end at the stop, `trace_lambda=1` for the plain final outcome),
  `transition_gae` for advantages over the same columns, `entropy` per pick,
  and `selection_mask`/`selected_mean` if it filters.
- **Not here:** entropy-to-go, the sum of the remaining picks' entropies,
  has no piece; it is a reverse cumulative sum per build over `entropy`.
  The masked distribution over the remaining pool plus a stop belongs to the
  deck builder, as `legal_mask` and `policy_logs` belong to the player; so do
  its collection (building decks and playing the games that score them) and
  its loop.

## Snapshot-aware self-play

A `SnapshotBank` stores decisions that self-play can revisit. Use both learning
seats, complete-game closure and a self-play behavior policy. Snapshot collection
and adaptive matchup sampling each own the episode schedule.

Save this recipe as `snapshot_recipe.py`. Plain, snapshot and adaptive collection support
`1 <= workers <= streams`. The collector uses one recorded native vector.
Rust workers step contiguous ranges in parallel and return observations in slot
order for a single policy batch. Stream seeds and recording selection are
independent of the worker count. Single-worker
snapshot collection also accepts a buffered `SnapshotVector` or a factory taking
`(observation_space, match, num_envs, seed)`.

```python
from typing import Literal

from etude.train.tracking import track
from pydantic import Field

from manabot.recipes.baseline import BaselineConfig, settings
from manabot.training.loops.self_play import CLOCKS, self_play
from manabot.training.rollout.snapshots import CapturePolicy, SnapshotConfig


class SnapshotRecipeConfig(BaselineConfig):
    updates: int = Field(default=8, ge=1)
    device: Literal["cpu", "mps", "cuda"] = "cpu"
    workers: int = Field(default=2, ge=1)
    replay_fraction: float = Field(default=0.5, ge=0, le=1)
    fresh_floor: float = Field(default=0.25, ge=0, le=1)
    group_size: int = Field(default=4, ge=1)
    horizon: int | None = Field(default=8, ge=1)
    plr_perp: bool = False


def train(config: SnapshotRecipeConfig) -> None:
    snapshot = SnapshotConfig(
        capacity=256,
        replay_fraction=config.replay_fraction,
        fresh_floor=config.fresh_floor,
        group_size=config.group_size,
        horizon=config.horizon,
        fresh_weight=0.0 if config.plr_perp else 1.0,
        capture=CapturePolicy(every_n_decisions=8, max_captures_per_batch=16),
    )
    inputs = settings(config).model_copy(
        update={"snapshot": snapshot, "workers": config.workers}
    )
    with track(clocks=CLOCKS, config=config) as run:
        self_play(inputs, run, updates=config.updates)
```

```bash
uv run etude train snapshot_recipe.py --experiment snap-demo --until updates=4
uv run etude train snapshot_recipe.py --experiment snap-demo --resume --until updates=8
uv run etude train snapshot_recipe.py --experiment snap-plr --config '{"plr_perp": true}'
```

### Capture, horizon cuts and `K`-branch scheduling

`CapturePolicy` captures a root before the chosen action. Set
`every_n_decisions`, `probability`, or both. By default only fresh decisions
with at least two legal actions qualify. Use `fresh_only`, `min_legal_actions`,
`max_captures_per_batch` and `board_filter` to change eligibility. An optional
`capture_predicate` on `self_play` or `open_collector` receives a
`CaptureDecision` with the slot, chooser, one-based decision number, native
legal action count, current branch, and — when `board_filter` is set — the
current `full_turn` and player `life` tuple (`None` otherwise).

The midgame restart arm uses this filter. Both players must have at least
6 life, and their totals may differ by at most 10.

```python
BoardFilter(min_full_turn=2, max_full_turn=7, min_lowest_life=6, max_life_diff=10)
```

A full turn is `(turn + 1) // 2`. Specify at least one bound. The collector
reads native board metadata for eligible slots while it has room for more
captures. A custom vector used with a board filter must implement
`slot_metadata(mask)`. [Midgame and late restart recipe](../experiments/state_reinjection.py)

The replay allowance is `min(replay_fraction, 1 - fresh_floor)` of episode
starts. An empty bank starts fresh games and accrues no credit. Once the
allowance funds a whole group, free streams draw its `group_size` siblings.
At the batch floor they finish outstanding siblings and retries. A retry spends
a replay start and can borrow against future fresh starts. Each group has up to
`max_group_retries` retries (default one). Failed episodes lose their rows and
captures. Exhausting a group's retries discards every sibling. [Game failures](training.md#game-failures)

`horizon=H` counts surfaced decisions across both seats of each continuation.
At a terminal, each seat that acted receives its own result. At a horizon cut,
each contributing seat receives a frozen viewer observation at the same game
revision. For example, choosers 0, 0, 1 yield two spans of lengths two and one.
Each span indexes its viewer in `next_obs`. Real terminals alone set `dones`.
Credit and the batch inspector follow these spans. For a rectangular batch,
call `batch.as_trajectories()` first; it reorders the batch into explicit spans.

For a direct start, use `SnapshotRecipe.from_replay_json(raw, chooser)` with a
`managym-snapshot-v1` export. It preserves semantic Commands and interventions.
A retained positional prefix also supports
`SnapshotRecipe.from_inputs(game, digest, chooser)`.

Open the collector with `snapshots=True` (a bank or custom vector implies it)
and call `collect(..., snapshot_starts=[SnapshotBranch(id, recipe, horizon=3)])`.
Slots consume starts in order. A `None` entry or an exhausted sequence starts
a fresh game. Siblings with the same cold snapshot ID share one replay per
allocation. A bank keeps that handle across allocations.

Branches restore exactly by default. Set `SnapshotConfig.shuffle_libraries=True`
to attach an independent `RestoreOptions.shuffle_libraries(seed)` drawn from
`BatchPlan.rng` to every scheduled branch (a retried branch keeps its seed, and
seeds remain deterministic across save and resume). On closed decklists,
`shuffle_libraries` shuffles libraries while keeping the opponent's hidden hand
fixed. To shuffle direct-start siblings with common random numbers instead, pass
the same `RestoreOptions.shuffle_libraries(seed=...)` to each branch's
`restore_options`. A direct start may force its first action. If that action
ends the game, the branch closes with zero sampled decisions. Grouped schedules
require the policy to choose the opening action.

### RLOO baselines, stratified filtering and `PLR⊥`

For `K >= 2` siblings of one snapshot and chooser, each root's actor advantage
is its own return minus the mean of the other siblings' returns. The root
critic target is the mean across all siblings. Scalar returns use the rule's
`gamma`, with a frozen value at a cut. Categorical returns use the terminal
outcome or the frozen WDL distribution, with win probability minus loss
probability for the actor. Descendants and singletons use the ordinary lambda
targets. `root_actor_weight` on either learning rule scales the actor's root
contribution (default 1). Each head scales its weights to mean one over the
rows it trains in the whole batch. A minibatch containing only fresh rows
therefore still reflects their weight relative to snapshot rows. The damped
policy update reports collection and reference KL as unweighted means over
the trained rows of its last minibatch.

The advantage filter selects eligible rows independently within each
`episode_source`. Diagnostics in `source_selection` report `eligible`,
`retained`, and `critic_rows` counts per source, plus the `threshold` and
`retention_rate` for nonempty sources. On `DampedPolicyLearning`, two optional
fields (serialized explicitly in `model_dump()`) decouple snapshot critic
supervision from fresh self-play:

- `snapshot_value_lambda` (default `None`, in `[0, 1]`): when set, snapshot
  trajectories (`episode_source == 1`) compute their scalar or categorical WDL
  value targets with this lambda before grouped-root replacement runs, while
  fresh trajectories keep `value_lambda`. For example, `snapshot_value_lambda=1.0`
  puts full terminal outcomes on restarted trajectories without changing fresh
  bootstrapping. A restart cut before terminal still uses its frozen bootstrap.
- `snapshot_critic_scope` (`"filtered"` default, or `"all"`): under
  `filter_scope="actor_critic"`, `"all"` sends every positive-weight snapshot
  row to critic loss regardless of advantage magnitude while leaving actor
  filtering untouched. That keeps quiet restarts and unanimous `K >= 2` groups
  (whose leave-one-out advantage is zero) in critic training instead of
  filtering them out. Under `filter_scope="actor"`, every positive-weight row
  already trains the critic.

`fresh_weight=0` enables discovery-only fresh games. Zero-weight rows
still yield scoring signals. Only positive-weight rows participate in filtering,
PPO standardization and optimizer denominators. An all-zero batch skips Adam
and EMA and can still commit discoveries.

### Scoring signals and custom scorers

`SnapshotConfig.signal` sets the priority. `signal_scope` selects root rows
or whole episodes (default).

| Signal | Measurement |
| --- | --- |
| `critic_residual` (default) | Absolute difference between target and collection value |
| `positive_value_loss` | Positive part of that difference |
| `wdl_entropy` | Entropy of the collection critic's categorical outcome distribution |
| `policy_entropy` | Entropy of the behavior policy over legal offers |
| `action_value_spread` | Maximum minus minimum caller-supplied legal action value |
| `staleness` | Generations since the last visit, evaluated at draw time |
| `uniform` | Content-blind uniform draw across bank entries; needs no signal column |

Stored scores halve every `score_half_life` generations. For scored signals and
`staleness`, draws visit new entries first, every fifth group advances a
coverage queue, and other draws choose the oldest visit with probability 0.25
and sample by score rank otherwise. With `signal="uniform"` (and no custom
`scorer`), every draw samples uniformly from the bank without score weighting
or the coverage queue. A full bank evicts the lowest-priority entry, breaking
ties by oldest visit and then snapshot ID; both `staleness` and `uniform` evict
by oldest visit and then snapshot ID so survival stays blind to residual size
and newly captured roots can enter the bank.

Pass a runtime `snapshot_scorer` to `self_play` (or `scorer` to `SnapshotBank`) for a custom priority.
It receives `EntrySignals(root_signals, episode_signals, age_since_visit)`
and returns a finite nonnegative number. Both slices contain read-only NumPy
arrays in packed row order.

```python
with bank.begin_batch() as plan:
    batch = collect(collector, behavior_agent, num_steps, snapshot_plan=plan)
    admitted = AdmittedRollout(learner.agent, batch)
    targets = compute_batch_targets(learner, admitted, learning, behavior_agent)
    assert plan.receipt is not None
    prepared = bank.prepare_commit(plan.receipt, targets.signals)
    update_damped_iteration(learner, batch, learning, iteration, targets=targets)
    bank.publish(prepared)
```

Import `compute_batch_targets` from `manabot.training.updates.targets`. PPO
also accepts `targets=`. `targets.boundaries` carries the resolved
`TrajectoryBoundaries` (`manabot.policy.returns`) for `selection_diagnostics`
and `bootstrapped_tail_fraction`; complete-game batches with no cuts skip the
bootstrap critic forward pass. For action-value spread, supply `action_values=` to
the target computation in `batch.action_data.slots` order. Ordinary self-play
collects no per-action values. Use a custom scorer there to override
`action_value_spread`. Built-in `wdl_entropy` requires a categorical WDL
critic. Self-play checks these settings at startup and scores the batch before
the optimizer or EMA advances. Exiting the plan releases uncommitted captures.
Native `GameSnapshot` handles are detached from their vector, so bank and
vector close order does not matter; custom `SnapshotVector` implementations
with vector-owned handles still require closing the bank before the vector.

### Requirements, accounting and recovery

Fresh games supply the outcome and game-setting tables, recorded games
(`record_games`), statistics and the rates `decisions_per_game`,
`skipped_share` and `games_per_hour`. A replay-only update writes empty
tables and omits those rates. Total throughput includes both sources. Under
`snapshot/`, `starts` and `choices` include retries, `rows` and `captures`
count retained work, and `terminals` and `horizon_cuts` count each branch
ending once. `groups_completed`, `groups_discarded` and
`failed_branches` report group and retry outcomes.

Each successful update commits its scores, allocation counters and RNG together.
A stale or reused receipt is rejected. Live captures store detached native
`GameSnapshot` handles in `SnapshotBank` and load them into multiple slots of
the native vector without replaying the prefix.

Etude saves the generation and cold recipes as `Counts.snapshot_bank` in
`out/state/save-*/state.json`, beside `learner.safetensors`. New captures store
`managym-snapshot-v1` (`replay_json`) as cold authority (preserving
interventions when `fresh_only=False`), while earlier exact recipes retain
their schema and `root_id`s. Resume restores the bank with an empty hot cache.
On a cold miss, `SnapshotBank` reconstructs each distinct root once,
verifies its digest and chooser, and promotes the `GameSnapshot` into the hot
cache for all siblings and later draws. Supply runtime predicates and scorers
again when resuming.

At a save boundary, the collector opens the fresh game that the next allocation
would install in each slot awaiting a fresh root. Portable resume reconstructs
those live streams and restores the host RNGs from `continuation.json`. Policy
sampling RNGs restore within the same sampling domain and reseed when it
changes.

Native vectors leave finished and failed slots parked until the collector
refills active streams via `load_slots_into_buffers`, avoiding unused
replacement games at batch boundaries. Adaptive collection assigns the next
batch's roots when the learner commits its target errors. The lethal-target
practice vector accepts fresh loads of its configured match. Each fresh slot
keeps its own seed sequence and recording. Replacing an untouched fresh root
with a branch rewinds its seed without writing an interrupted game record or
partial statistics. Saving a collector opens any fresh roots it needs for
replay. A later snapshot allocation can reuse or replace those openings.
When a branch fails, its `GameAttempt` and `RecordedVectorEnv` failure record
materialize branch `interventions` lazily so `manabot.training.state.game_errors`
and `managym.replay` reproduce the failure cold after hot handles are closed.
[Recovery](training.md#recovery)

## Search Expert Iteration (ExIt)

`search_exit(settings, run, updates=..., max_training_seconds=...)` learns from
closed-deck games played by the current policy. `SearchExit` wraps a base
`SelfPlay` recipe, a `SearchTeacher`, a root sampling rate
(`search_probability`), `SearchTargetLearning`, and an optional
`AuxDistillation` buffer that folds retained search targets into interleaved RL
steps:

```python
from manabot.training.loops.search_exit import (
    AuxDistillation,
    SearchExit,
    SearchTeacher,
    search_exit,
)
from manabot.training.updates.search_target import SearchTargetLearning

settings = SearchExit(
    self_play=base,  # closed-deck SelfPlay with manual mana payment
    teacher=SearchTeacher(
        worlds=16,              # worlds per retained offer (or set rollouts=... instead)
        depth=96,               # safety ply cap (default 96) so turn_horizon binds
        turn_horizon=2,         # cut each root's rollouts at root turn + 2 (default 2)
        gate="no_mana_payment", # SEARCH_GATES key; skip mana-payment decisions pre-determinization
        prior_floor=0.01,
        alpha=0.02,
        beta=0.05,
    ),
    search_probability=0.5,
    target_learning=SearchTargetLearning(
        target_beta=0.05,       # mirror-descent temperature (default 0.05)
        target_shaping="mirror",# "mirror" (default) or "argmax" (beta -> 0 limit)
        min_q_gain=0.02,        # reproducible-override gate threshold (None disables)
        value_coef=0.5,         # critic weight in both pure and hybrid ExIt (default 0.5)
        freeze_trunk=False,     # True freezes shared trunk during ExIt distillation
    ),
    search_streams=64,
    batch_roots=2048,
    hybrid_rl_steps=16,         # 0 for pure ExIt; k > 0 runs k RL updates per search generation
    aux_distillation=AuxDistillation(
        weight=0.05,            # scales grad L_ExIt inside each RL Adam step
        capacity=4096,          # bounded FIFO of retained roots (default 4096)
        max_age_updates=32,     # evict buffered roots older than this many updates
    ),
)
final_checkpoint = search_exit(settings, run, updates=10_000, max_training_seconds=9000.0)
```

`search_exit` returns the path to the published final checkpoint, saves
recovery state after each update, and logs `exit/*`, `labels/*`,
`throughput/*`, and `time/*` metrics on search generations (plus `aux_buffer/*`
on each update when `aux_distillation` is enabled). Without `aux_distillation`,
each search generation updates the shared Adam and EMA state directly; with
`aux_distillation`, search generations refill the target buffer without stepping
Adam, and the following `hybrid_rl_steps` RL updates consume buffered targets in
their own Adam steps.

Pure, hybrid, and auxiliary ExIt support both `card_frames` layouts and the
`transformer`, `gru`, and `separate-gru` encoders. Collection caches printed
card-rule embeddings while weights are fixed and closes that cache before the
optimizer steps. Each target retains the chooser's policy row. The learner
prepares these rows with gradients enabled and splits minibatches across its
row, node, and edge budgets, accumulating gradients for a single optimizer step
per minibatch. The [experiment fixture](../experiments/search_exit.py) runs the
search probe on two small decks. Reproduce earlier studies from their writing
revisions.

### Closed-deck target generation

A decision qualifies when at least two actions survive `teacher.prior_floor` and
the largest prior is below 0.98. The loop selects it with
`search_probability`, then applies `teacher.gate` before sampling search worlds.
For example, `"no_mana_payment"` skips payment decisions. The loop reads one
decision observation per selected root when it needs a gate classification or
a turn cutoff. `throughput/search_skip_rate` measures sampling skips among
contested roots and `throughput/gate_skip_rate` measures gate skips among
sampled roots.

Set either `worlds` (per retained offer) or `rollouts` (a total divided across
retained offers, rounded up). ExIt draws at least two worlds for split-half
cross-fitting. Live games use closed decklists with `mana_payment=("manual", "manual")`;
rollouts default to `rollout_mana_payment="auto"` (override to `"manual"` or
`None` to keep manual payment in rollouts).

The teacher samples hidden worlds from the chooser's evidence.

- On a training deck roster (`deck_source` set), native determinization uses
  the viewer's own roster entry and `known_decklist`. It excludes decks with
  incompatible main-deck or sideboard sizes. The opponent prior follows the
  vector environment's `RootRoster` pairing rules (`distinct` pairs, groups,
  `group_weights`, `same_group_prob`). The posterior treats revealed cards as
  random draws without replacement, applying the log likelihood
  `Σ log C(d_c, k_c) − log C(N, K)` separately to each section.
- Each world draws an opponent deck from that posterior and deals the hidden
  opponent hand and library via `hypothesize_decklist`, grouping duplicate deck
  draws, dropping infeasible hypotheses, and retrying exhausted deals up to
  four times. Detached hypotheses replace the opponent name because training
  rosters can use the submitted deck hash as the name.
- On a fixed match without a roster (`deck_source=None`), the matchup is public,
  so the posterior is a point mass on the configured opponent deck while hands
  and library order remain hidden.

All selected roots in a wave are scored in one batched `rollout_values` call up
to `teacher.depth` plies (default `96` as a safety cap). `teacher.turn_horizon`
defaults to `2` so each root carries its own absolute cutoff
`bucket.turn_number + teacher.turn_horizon`, letting rollouts see the
opponent's reply and stopping mixed-turn roots in the same wave at their own
turn boundary. Leaf critic estimates are sign-flipped whenever the frontier
actor differs from the root viewer, and terminal leaves score directly in
`{-1, 0, +1}`. `exit/depth_capped_fraction` reports the share of rollouts
stopped by `teacher.depth` rather than the turn limit or a terminal state.

The live game plays an action sampled from the regularized search policy at
`teacher.alpha` and `teacher.beta`. Unselected, gate-skipped, and
failed-determinization decisions (including roots where no roster deck matches
the observed reveals or all sampled deals are infeasible) play their raw-policy
sample. Each successful search stores the observation, prior, retained offer
indices, and per-world scores. Once retained and pending roots reach
`batch_roots`, the collector stops starting games and finishes live games
through their final decision. Before the quota, a stream starts another game
only when its completed game contributed labels. With `batch_roots=None`, the
collector runs just the initial cohort. `exit/search_fallbacks` counts
unsuccessful determinizations, prefix-overflow counters track truncated root and
rollout action offers, and the base recipe's `GameErrorPolicy` handles game
failures.

### Disagreement gating, loss, critic supervision, and anchors

Before distillation or buffering, searched roots pass through a disagreement
gate controlled by `SearchTargetLearning.min_q_gain` (default `0.02`; set `None`
to disable):

- A root is **retained** only when it is a reproducible override whose
  cross-fitted top-action gain exceeds `min_q_gain`: both split world halves
  pick the same non-prior top action, and the symmetrized cross-fitted gain
  over the prior's top action exceeds `min_q_gain`. The gate and
  `labels/held_out_top_q_gain` share this exact per-target calculation.
- Agreed roots (where search picks the prior's top action) and non-reproducible
  or low-gain overrides are **gated**. In synchronous ExIt, gated roots become
  self-KL `AnchorTarget` rows (`policy_target = prior`, zero `tau` pull)
  alongside subsampled unsearched anchors.
- `exit/disagreement_retained`, `exit/disagreement_gated`, and
  `exit/disagreement_rate` report counts and the fraction retained across
  completed search roots. If none pass, synchronous `search_exit_step` logs
  label quality and timings and skips optimizer and EMA steps.

For retained roots, `target_shaping` controls how per-world scores map to a
policy target while preserving unsearched legal actions' prior probabilities:

- `"mirror"` (default) redistributes the searched actions' prior mass via
  mirror descent at `target_beta` (default `0.05`) and `target_alpha` (default
  `0.0`, pure mirror descent without the acting policy's uniform magnet).
- `"argmax"` places the searched actions' prior mass on the top-Q action.
  Tied winners split the mass in proportion to their priors.

The policy loss combines masked cross-entropy, a log-partition penalty
(`logit_z_loss`), and an optional reverse KL toward the action-type-uniform
distribution (`tau`) on retained searched rows. Uncontested
(`prior.max() >= 0.98` or fewer than two retained offers) and gate-skipped
multi-action live decisions are subsampled from completed games into synchronous
ExIt batches via `unsearched_anchor_ratio` (default `1.0`) as `AnchorTarget`
rows with `policy_target = prior` and zero `tau` pull. The ratio multiplies all
completed search roots before disagreement gating. `exit/anchors` counts these
sampled unsearched rows separately from `exit/disagreement_gated`.

For the critic, `value_coef` defaults to `0.5` in both pure and hybrid ExIt.
`outcome_blend` defaults to `1.0` (terminal completed-game outcomes on both
searched and anchor rows) so shallow search estimates do not self-bootstrap
critic drift; setting `outcome_blend < 1.0` blends in the split-half
cross-fitted search value on retained rows. The outcome reflects the
search-mixed acting policy. Set `freeze_trunk=True` to freeze the shared trunk
during ExIt distillation; pairing `freeze_trunk=True` with `value_coef=0.0`
updates only the actor head, leaving trunk weights, critic head weights, and
`V(s)` bitwise unchanged while lowering policy cross-entropy.

Label quality is evaluated by `held_out_q_gain` over disjoint `fit` and `judge`
world blocks (`(search_policy(fit) - p_raw) @ judge.mean(0)`). Both policies
are conditioned on the scored offers. The fitted policy uses the configured
target shaping, including `target_beta` for mirror descent. During training,
`search_target_quality` reports symmetrized split-half `labels/held_out_q_gain`
and `labels/held_out_top_q_gain`, paired top-two gap standard error (median and
mean), split-half agreement, reproducible overrides, and discarded prior mass
(`1 - prior[actions].sum()`).

### Hybrid interleaving and auxiliary distillation

`hybrid_rl_steps` is the single cadence clock for mixing search and RL:

- `hybrid_rl_steps=0` runs pure synchronous ExIt.
- `hybrid_rl_steps=k > 0` runs one search generation every `k + 1` updates
  (`(update - 1) % (1 + k) == 0`), alternating with `k` canonical self-play RL
  updates on the same Adam optimizer.

In **synchronous hybrid mode** (`aux_distillation=None`), the search generation
takes its own Adam steps (supervising policy and, when `value_coef > 0`, the
critic) and updates EMA. If ExIt takes the first optimizer step, it ramps the
learning rate over `ceil(warmup_transitions / minibatch_rows)` minibatches,
bounded by the generation's minibatches; subsequent RL steps share the warmed
optimizer.

In **auxiliary distillation mode**, set `aux_distillation=AuxDistillation()`
and `hybrid_rl_steps > 0`. Search still runs synchronously once per cycle. It
fills a FIFO `SearchTargetBuffer` with retained roots only, skipping anchor
collection, Adam and EMA. The buffer holds up to `capacity` roots (default
`4096`). Roots expire when their age exceeds `max_age_updates` (default `32`),
counting both search and RL updates. Only RL collection advances
`learner_transitions` and the associated learning-rate warmup.

Each logical RL minibatch draws one root per trained row, up to the buffer
size, uniformly without replacement. The learner accumulates the RL and
auxiliary gradients, clips once, and takes one Adam step on
`∇L_RL + aux_distillation.weight * ∇L_ExIt`. The default weight is `0.05`.
The RL epoch count controls sampling. `target_learning.epochs` applies only
to synchronous distillation.

- Replay shapes the **current detached policy** on scored offers using the
  buffered Q values. With the default mirror update this gives
  `π_now · exp(Q / target_beta)`, normalized to preserve the scored mass.
  Unscored offers keep their current probabilities. The same `target_alpha`
  and `"argmax"` options apply as in synchronous distillation.
- `target_learning.freeze_trunk` applies only to auxiliary chunks. RL chunks
  still train the full network. Non-finite losses or gradients raise
  `NumericalError` and clear accumulated gradients before Adam steps.
- `aux_buffer/size` reports live roots and `aux_buffer/exposures` counts
  replayed rows separately from RL optimizer exposures. An empty buffer
  runs pure damped-policy RL. Updates using replay also log `aux_buffer/weight`.
- Choose `k = hybrid_rl_steps` using measured times. Search takes a fraction
  `gen_seconds / (gen_seconds + k * rl_update_seconds)` of active time.

**Resume in auxiliary mode** starts with an empty buffer. Resuming preserves
the update counter and the
`(update - 1) % (1 + hybrid_rl_steps) == 0` search schedule, running pure RL
with an empty buffer until the next scheduled search generation refills it.
The resumed weights can therefore diverge from an uninterrupted run.
`search_exit_sha256` hashes `SearchTeacher`, `SearchTargetLearning`,
and `AuxDistillation` settings and rejects mismatched configs on resume.

### Active-time stopping, fallbacks and accounting

Both loops stop on the first completed update that reaches the update or
active-time limit. `training_seconds` includes collection, search, completion
play, and learning. Compare it with `coordinates/wall_seconds` to see checkpoint
and setup overhead. ExIt and time-bounded runs save recovery state after each
update and publish policies on the configured cadence and at the end.
The `forward` timing includes observation preparation (`prepare`), model
dispatch and the finite check (`model_and_check`), and result transfer
(`readback`). `cuda_model` measures the CUDA stream interval for the model
itself. It overlaps `model_and_check`, whose wall time can also include
waiting for queued input copies.
See the [experiment fixtures and two-stage probe](../experiments/README.md#search-expert-iteration-exit-experiment) for runnable examples.

## Write your own loop

A new method is the pieces in a different arrangement. Write it as a loop of
your own to try it quickly; the loop below already saves, resumes and
publishes checkpoints through Etude. When it should run in our recipes, add a
learning record for it in `manabot.training.learning` and an
update in `manabot/training/updates/` beside the two above; our recipes then
run it as they run those. Write that update directly over PyTorch tensors,
`Learner`, and `manabot.backends.torch.{rl,learner,arrays,rollout}`.

### A complete self-play loop

`manabot/training/loops/minimal.py` trains one model against itself with PPO
on complete games, on CPU. It writes its update inline, inside the loop, so
the whole method reads on one page, and it survives losing its machine: seven
of its lines are Etude's (`track`, `run.seed`, `run.resume`, `run.steps`,
`run.log`, `run.save`, `run.checkpoint`). It builds the policy and Adam optimizer directly
and uses the Torch backend for the PPO loss.

```python
"""A resumable self-play PPO loop written from the pieces alone."""

from copy import deepcopy

from etude.train.tracking import track
import numpy as np
from pydantic import BaseModel, Field
import torch

from manabot.backends.torch import learner, rl
from manabot.backends.torch.collection import CollectionSession
from manabot.backends.torch.policy import Policy
from manabot.backends.torch.rollout import AdmittedRollout
from manabot.env.match import Match, Reward
from manabot.infra.config import RewardConfig
from manabot.policy.config import PolicyConfig
from manabot.training.corpus import log_corpus_outcomes, log_corpus_setup
from manabot.training.rollout.collection import (
    close_collector,
    collect,
    open_collector,
)


class Progress(BaseModel):
    updates: int = 0


class MinimalConfig(BaseModel):
    updates: int = Field(default=3, ge=1)
    streams: int = Field(default=4, ge=2)
    decisions: int = Field(default=64, ge=1)
    policy: PolicyConfig = PolicyConfig(64, 4, 2)


def train(config: MinimalConfig) -> None:
    """Train `config.updates` collect/update rounds and publish the EMA policy."""
    with track(clocks=["updates"], config=config) as run:
        torch.manual_seed(run.seed)
        agent = Policy.from_config(config.policy)
        averaged = deepcopy(agent)
        optimizer = torch.optim.Adam(agent.parameters(), lr=2.5e-4, eps=1e-5)
        # Loads the last save into all three; a fresh run starts at update 0.
        progress = run.resume(
            agent=agent, averaged=averaged, optimizer=optimizer, extra=Progress()
        )
        start = progress.updates
        # Only the registered objects carry on: an attempt plays fresh games.
        torch.manual_seed(run.seed + start)
        rng = np.random.default_rng(run.seed + start)
        collector = open_collector(
            agent.observation_space,
            Match(),
            Reward(RewardConfig()),
            num_envs=config.streams,
            seed=run.seed + start,
            opponent_mode="self",  # one model plays and learns from both seats
            # Torch numerics on the CPU; this session samples both seats' actions.
            numerics=CollectionSession(device="cpu", seed=run.seed + start),
        )
        try:
            if start == 0:
                log_corpus_setup(
                    run,
                    collector,
                    behavior="current-self",
                    curriculum="fixed",
                    updates=0,
                )
            for update in run.steps("updates", to=config.updates):
                # Whole games, at least `decisions` learner rows per stream.
                batch = collect(collector, agent, config.decisions)
                ends = torch.as_tensor(batch.dones)
                values = torch.as_tensor(batch.values)
                # Complete games end every trajectory, so the tail value is never read.
                tail = torch.zeros(ends.shape[1])
                advantages, returns = rl.transition_gae(
                    torch.as_tensor(batch.rewards),
                    values,
                    ends,
                    tail,
                    gamma=1.0,
                    lam=0.95,
                )
                # Time-major [T,E] rows, the order `batch.observations` indexes.
                advantages, returns = advantages.flatten(), returns.flatten()
                advantages = rl.standardized_advantages(advantages)
                actions = torch.as_tensor(batch.actions).flatten()
                behavior = torch.as_tensor(batch.logprobs).flatten()

                # Admission checks each row's policy input once, before any epoch.
                admitted = AdmittedRollout(agent, batch)
                admitted.admit_rows(np.arange(len(actions)), 256)
                agent.train()
                for _epoch in range(2):
                    order = torch.as_tensor(rng.permutation(len(actions)))
                    for rows in order.split(256):
                        obs, _ = admitted.rows(rows.numpy(), torch.device("cpu"))
                        valid = admitted.legal(obs)
                        logits, value = agent.forward_distribution(obs)
                        value = value.squeeze(-1)
                        logs = rl.policy_logs(logits, valid)
                        chosen = rl.action_logs(logs, actions[rows])
                        loss = (
                            rl.clipped_surrogate(
                                chosen - behavior[rows], advantages[rows], 0.2
                            ).mean()
                            + 0.5 * rl.squared_value_loss(value, returns[rows]).mean()
                            - 0.01 * rl.entropy(logs, valid).mean()
                        )
                        learner.gradient_step(loss, agent, optimizer, max_grad_norm=0.5)
                learner.update_ema(averaged, agent, rate=0.99)
                run.log({"loss": float(loss.detach())})  # the last minibatch's
                log_corpus_outcomes(run, collector, updates=update)
                progress.updates = update
                run.save()
        finally:
            close_collector(collector)
        # Reached only at the target: a stopped loop raises `Stopped` instead.
        run.checkpoint(policy=averaged)
```

```bash
uv run etude train manabot/training/loops/minimal.py
uv run etude train manabot/training/loops/minimal.py --experiment minimal-long --config '{"updates": 200}' --seconds 60
uv run etude train manabot/training/loops/minimal.py --experiment minimal-long --resume
```

The first command trains three updates in a few seconds on a laptop CPU and
prints the run's id; they teach the policy almost nothing. The second trains until its target or deadline; at the deadline it saves
and exits 75; the third carries that run on to update
200. The first run's folder holds everything in ordinary formats:

```text
~/.etude/track/minimal/out/
  state/current.json                     {"save": "save-00000001"}: the save to load
  state/save-00000001/state.json         {"at": {"updates": 3}, "seed": 0, "files": {"agent": "agent.pt", ...}}
  state/save-00000001/agent.pt  averaged.pt  optimizer.pt
  checkpoints/updates-00000003/checkpoint.json
  checkpoints/updates-00000003/policy.pt   torch.save(averaged.state_dict())
```

To watch the games, give the collector a `games_path` and open one of its
games in Academy ([watch a game from your training loop](academy.md#watch-a-game-from-your-training-loop)).

`run.checkpoint(policy=averaged)` publishes plain weights. For a portable
[policy checkpoint](../manabot/backends/README.md#policy-checkpoints)
bound to the decks in this loop, replace that call inside `track` with

```python
from manabot.backends.torch.checkpoint import save_policy

path = run.out / "policy.safetensors"
save_policy(averaged, averaged.observation_space, path, player_configs=Match().to_rust())
run.checkpoint(path)
```

`load_policy(path)` from the same module returns the policy and its
`PolicySpace`. Use v0.3.4 for legacy `.pt` policies.

The entropy bonus is there to show that a term is one line. manabot's own
updates use none; they regularize with KL penalties instead
([the loss](learning.md#4-update)).
