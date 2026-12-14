# manabot

The trainable agent of Manabot: environment wrappers, models, search,
training, and verification. You train *a* manabot; this package is how.

The central loop is self-play: play a batch, turn game results into per-decision
credit, filter, update, repeat. [How a manabot learns](../docs/learning.md)
explains it, [training.md](../docs/training.md) covers running it, and
[training loops](../docs/training-loop.md) lists the updates we maintain,
their pieces and a loop to copy. [Observations and the policy network](../docs/observation-and-model.md)
covers the graph policy input, card-program encoding, and checkpoint compatibility.

## Quickstart

Start in the [checkout environment](../docs/development.md#environment-and-commands).

```bash
uv run etude train manabot/recipes/local.py      # local production-path smoke
uv run etude train manabot/recipes/baseline.py   # ordinary self-play; evaluate separately
uv run etude train manabot/recipes/elemental.py   # current recipe; run elemental
uv run etude train manabot/recipes/elemental.py --resume   # carry that run on
uv run etude train experiments/batched_baseline.py  # batched GPU baseline
uv run etude train manabot/recipes/local.py --experiment local-one-seat --config '{"learning_seats": "one"}'  # explicit one-seat control
uv run manabot sim --preset sim --set sim.hero=random --set sim.villain=default
uv run etude train manabot/recipes/local.py --experiment demo --config '{"record_games": 0.25}'  # keep a quarter of the games, for Academy
uv run manabot belief-learn-demo  # held-out frozen-population belief proof
```

Training runs through [Etude](https://github.com/loopflowstudio/etude):
`etude train FILE` calls the file's `train(config)` as a new run, prints the
run's id and writes it under `~/.etude/track`. `--config JSON` sets fields of
the recipe's config, `--experiment` an independent experiment label,
`--until updates=N` its stop target and `--seconds` a deadline. Files with
only `train(config)` use seed 0; declare `training_jobs()` for other seeds, then select
with `--job` and `--seed`. `--resume` is another attempt of an existing run, to a later
target when `--until` is given ([run training](../docs/training.md#run-training)).
`manabot train` exits with migration guidance naming that command.

The `local` recipe runs two collection/update iterations
through the ordinary self-play loop: two streams, 16 decisions per stream as
a floor, both seats and complete games.
It uses the baseline model and horizon-scaled damped policy objective, records
actual counts through Etude and publishes admitted checkpoints. This is a
software smoke, not playing-strength evidence.

All shipped recipes (`local`, `baseline`, `elemental`, `tla_trophy`,
`belief_policy`, and `belief_sampler`) train on PyTorch: Local and Elemental
default to CPU, and Baseline defaults to CUDA.

Torch MPS self-play requires Torch 2.15 or newer. Training monitoring, local
scalar evaluation, and search use Torch CPU. Managed Etude evaluations select
CUDA, MLX (on Apple Silicon Metal), MPS, or CPU.
[Training devices](../docs/training.md#run-training) ·
[Etude evaluation](../docs/evaluation.md#etude-evaluation) ·
[MLX Metal evaluation](backends/mlx.md)

The loop logs completed updates and cumulative transitions, writes its full
resolved configuration and attempt records under
`out/runs/<etude-address>/_training/`, keeps the inputs they reference under
`out/inputs/`, publishes raw and configured
EMA policies, and saves the learner, Adam, EMA and counts under `out/state/`
for the next attempt. Remote fetch is eventually consistent. Verify referenced
inputs before use. Remote storage, rentals and scientific runs require explicit
allocation. [Run record](../docs/training.md#run-record) ·
[Training recovery](../docs/training.md#recovery)

Saved `TrainingRegime` files and their run records are not read or run
here; the guide names the revision that does both
([saved regimes](../docs/training.md#saved-regimes)).
Simulation retains its presets and `--set` overrides.

`manabot/recipes/baseline.py` trains a width-64 policy with four heads and
two board layers on Allies/Lessons self-play. It defaults to 128 updates and
scales the learning schedule with the requested horizon. The nightly check
calls `manabot.recipes.baseline.evaluate(config, directory, seed=seed)` after
training to score paired outcomes and
[inspect frozen decisions](../docs/evaluation.md#baseline-choice-inspection).
Each update collects at least 64 combined seat decisions per stream across four
streams and finishes current games before learning. The CPU test variant drives
the [nightly learning check](../.github/workflows/baseline.yml).
`--until updates=N` and `--seconds` stop a run without changing its schedule: a
run that reaches a deadline saves its state and exits 75, and `--resume`
carries it on. The baseline is a versioned starting point, not a strength certification.

For GPU training, start from `train` in `experiments/batched_baseline.py`. It is the
same 64×2 model trained on 64 streams for 524,288 learner transitions (128
iterations), with the learning-rate schedule mapped onto 2,048 four-stream
iterations. In the [longer size and batching comparison](../experiments/reports/longer-learning-017.md)
it met the competence thresholds on both seeds within 7 minutes on an RTX 5090, and the
full run takes about 13 minutes versus about 110 at four streams; larger models showed no advantage at this
horizon. The recipe is that study's exact tested settings; it requires CUDA.

Build named curated matches with `MatchConfig.authored(setup, hero_deck,
villain_deck)` (a preset or its `pack_key`) so both main decks and sideboards
come from managym's authored setup; like every match, it runs on the world's one
catalog. Custom `hero_sideboard` / `villain_sideboard` maps default to empty and
require positive integer counts. `MatchConfig.decklists` is `"open"` (default:
both players know each other's main deck and sideboard) or `"closed"`; search
players cannot play closed matches. `Match.swapped()` moves both lists together;
`Env.reset(options={"match": match})` also replaces the setup used by later resets.

### Closed decklists

Training keeps the `decklists` setting for every game of the run, whichever
way the run gets its decks:

```python
from manabot.training.decks import UniformDecks
from managym import Deck

decks = (Deck({"Island": 40}), Deck({"Mountain": 40}))
source = UniformDecks(decks=decks, decklists="closed")
source.match_config().decklists                     # 'closed'
```

A fixed match and an `elemental-uniform` match take it from
`MatchConfig.decklists`; a deck source takes it from `UniformDecks.decklists`
(`"open"` by default). In a closed run the policy's `decklists` rows for the
opponent are zero in every game, including reloaded games and games regathered
after a [game failure](../docs/training.md#game-failures), and
the retained record of each game says closed. What the opponent shows during
play still arrives: a revealed card appears in `known_hand` while it stays in
that hand.

The native `GameSetup(players, decklists="closed")` carries one value for the
whole game. It is a read-only seat sequence; slicing and re-wrapping with
`GameSetup(setup)` preserve disclosure unless explicitly overridden.
A plain list of seats uses the open default.
`MatchConfig.from_players(first, second, decklists="closed")`
records native seats and rejects differing worlds. Evaluation matchups take
`MatchConfig.decklists`, open or closed, never mixed; an
[`AuthoredMatchup`](#explicit-research-evaluation-matrices) sets it for all of
its legs.

A sampled source can also use `decklists="mixed"`: each game draws open or
closed with equal probability from its reset seed, separately from deck and
shuffle RNG. Explicit slot reloads and recovery reproduce that draw; retained
matchups, attempts and replays record the resolved setting. Both seats see the
public `decklists_closed` observation flag, stated in the text observation. Its
inverse
(1 open, 0 closed) accompanies the other game facts on the player tokens.
A checkpoint trained before that column does not read it.

An open source serializes without a `decklists` key, so earlier source
digests are unchanged; closed and mixed sources have their own digests, so a run
resumes only under the setting it started with.


Train on rented machines through Etude: see [remote training](../docs/training.md#remote-training).
Self-play writes checkpoints at exact absolute updates (`SelfPlay.checkpoint_every`,
50 in Elemental); freeze targets and shared intervals before launch.
Lease and spending limits remain in hours and dollars. See
[checkpoint cadence](../docs/training.md#checkpoint-cadence) and
[continuation](../docs/training.md#portable-learner-continuation).

New self-play training learns from both seats by default (`baseline-v3`).
Set `SelfPlay.learning_seats="one"` for an explicit one-seat control.
Batches close after complete games by default, whoever learns; `batch_closure`
declares it, and `"exact-quota"` is the fixed-row alternative for either one or
both learning seats (eliminating idle stream steps and bootstrapping unfinished
games at the boundary). See
[batch closure](../docs/training.md#batch-closure).
Use `games_per_stream` on both arms to match complete-game budgets. Distinct
learning models can use `PairedLearners` to update both independent optimizers
from their own seat trajectories. See [both-seat learning](../docs/training.md#learning-from-both-seats)
for collection boundaries, accounting and measurement limits.

Self-play can opt into bounded [game crash recovery](../docs/training.md#game-failures).
It retains private replay inputs, discards both seats' uncommitted experience from
failed games and regathers under the same policy. A persisted rolling error rate
strictly above the declared threshold stops training; evaluation remains strict.
Strict scalar/vector training and data-generation paths automatically retain
private native failure inputs before propagating errors. Selection and
simulation retain pending Commands before execution. The same bounded replay command
handles strict failures without enabling tolerance or process recovery; see the
linked capture audit for boundaries and supervision limits.

A stalled run has already left its phase, every thread's stack and the games
in progress under the private `out/game-journals/` directory: an operation
marker and a watchdog are on by default, and the run raises itself to durable
per-call journals when it stalls or slows, then stands back down once a
subsequent phase returns cleanly. The watchdog escalates again on a later
stall or slowdown. Ask for persistent detail from the start with
`--config '{"diagnostics": "detailed"}'`, or in a running job with
`touch <out>/diagnostics.request`. `record_games` (0, 1 or a fraction) keeps
finished games under `out/games/` for Academy and statistics. Recording,
statistics and diagnostics are owned by
[managym](../docs/engine-python.md#record-games); training supplies paths, run
coordinates and phase names. See
[diagnosing stalled training](../docs/training.md#diagnosing-stalled-training)
for levels, remote jobs, inspection, replay and retention limits.

The TLA frontier run uses `experiments/tla_corpus.py` for the fixed admitted
corpus and `experiments/tla_frontier.py` for Etude training and paired
evaluation ([report](../experiments/reports/tla-frontier-c5fba4-results.md)).
The earlier trophy pilots execute from their pinned source; see the
[pilot evidence](../experiments/reports/tla-trophy-pilot.md).

`UniformDecks.sampling` selects
independent per-seat draws (including mirrors) or the retained distinct-pair
contract. Stable population entry IDs distinguish events even when lists match.
A checkpoint can also play newly admitted decks.

Run its local evaluation from the training run's pinned source and native world.
Local Etude evaluation needs an explicit directory for its replay evidence
(rented jobs receive this directory from the launcher):

```sh
ETUDE_OUTPUT_DIR="$PWD/.runs/tla-frontier-evaluation" uv run --extra artifacts --extra evaluation etude eval experiments/tla_frontier.py --source r2://manabot/jobs
```

## Library API

Use `manabot` as a Python library to build a `Policy`, collect native self-play
rollouts, run your own Torch update loop, save and load portable `.safetensors`
checkpoints, and score live `managym.Env` decisions:

```python
from pathlib import Path

import numpy as np
import torch

import managym
from manabot.backends.torch.checkpoint import load_policy, save_policy
from manabot.backends.torch.collection import CollectionSession
from manabot.backends.torch.policy import Policy
from manabot.backends.torch.rollout import AdmittedRollout
from manabot.env.decision_settings import DecisionSettings
from manabot.env.match import Match, Reward
from manabot.infra.config import MatchConfig, RewardConfig
from manabot.policy.config import PolicyConfig
from manabot.policy.rows import PolicySpace
from manabot.training.rollout.collection import (
    close_collector,
    collect,
    open_collector,
)

space = PolicySpace(DecisionSettings())
config = PolicyConfig(width=16, heads=2, depth=2)
policy = Policy.from_config(config, space=space)
match = Match(MatchConfig())

collector = open_collector(
    space,
    match,
    Reward(RewardConfig()),
    num_envs=2,
    seed=0,
    opponent_mode="self",
    learning_seats="one",
    batch_closure="exact-quota",
    numerics=CollectionSession(device="cpu", seed=0),
)
try:
    batch = collect(collector, policy, 16).as_trajectories()
finally:
    close_collector(collector)

admitted = AdmittedRollout(policy, batch)
order = np.arange(batch.actions.size, dtype=np.int64)
admitted.admit_rows(order, chunk_rows=16)

optimizer = torch.optim.SGD(policy.parameters(), lr=1e-3)
with admitted.minibatches(order, size=16, device=torch.device("cpu")) as batches:
    for chunk, prepared, _rows in batches:
        logits, value = policy.forward_distribution(prepared)
        valid = admitted.legal(prepared).bool()
        log_probs = torch.log_softmax(logits.masked_fill(~valid, -torch.inf), dim=-1)
        actions = torch.as_tensor(batch.actions.reshape(-1)[chunk], dtype=torch.long)
        targets = torch.as_tensor(batch.rewards.reshape(-1)[chunk], dtype=torch.float32)
        loss = (
            -log_probs[torch.arange(len(chunk)), actions].mean()
            + ((value.squeeze(-1) - targets) ** 2).mean()
        )
        optimizer.zero_grad()
        loss.backward()
        optimizer.step()

checkpoint = Path("policy.safetensors")
save_policy(policy, space, checkpoint, player_configs=match.to_rust())
loaded, loaded_space = load_policy(checkpoint)

env = managym.Env(seed=0)
env.reset(match.to_rust())
logits, values = loaded.evaluate(
    loaded.prepare(loaded_space.encode(env), inference=True)
)
probs = torch.softmax(
    torch.from_numpy(logits[0, : env.action_count()]), dim=-1
).tolist()

print(len(probs), round(sum(probs), 6), round(float(values[0]), 4))
# e.g. 2 1.0 -0.0142
```

Package `__init__.py` files stay empty so inference and replay children do not
pull in Torch or training modules; import each symbol from its defining module.
Each published module declares `__all__`, and no internal `manabot` module
defines `__all__`, so `__all__` inside an
installed wheel names the same boundary as this table:

| Module | Published surface |
| --- | --- |
| `manabot.infra.config` | `MatchConfig`, `RewardConfig` |
| `manabot.env.decision_settings` | `DecisionSettings` |
| `manabot.env.match` | `Match`, `Reward` |
| `manabot.policy.config` | `PolicyConfig` |
| `manabot.policy.rows` | `PolicySpace` |
| `manabot.policy.prepare` | `Prepared`, `reference_distribution` |
| `manabot.training.decks` | `UniformDecks` |
| `manabot.backends.torch.policy` | `Policy` |
| `manabot.backends.torch.checkpoint` | `load_policy`, `save_policy` |
| `manabot.backends.torch.arrays` | `on_device` |
| `manabot.backends.torch.collection` | `CollectionSession` |
| `manabot.backends.torch.rollout` | `AdmittedRollout` |
| `manabot.training.rollout.collection` | `open_collector`, `collect`, `close_collector`, `Collector`, `RolloutBatch`, `TrajectorySpan` |
| `manabot.training.rollout.actions` | `PackedActions`, `ActionRows` |
| `manabot.training.state.game_errors` | `GameErrorPolicy`, `GameAttempt`, `GameErrorState`, `GameErrorLimit`, `GameOutcome`, `settle` |

`managym`'s top-level API is defined by [`managym/__init__.pyi`](../managym/__init__.pyi)
(for example `managym.Env`, `managym.VectorEnv`, `managym.Deck`,
`managym.Observation`, `managym.ObservationCapacity`, `managym.catalog_tokens()`).
Policy input v11 / flat-layout bindings (`ObservationLayout`, `ObservationBatch`,
`ObservationSpace`, `ActorCritic`, `load_checkpoint`, `save_checkpoint`, and
`manabot.managym`) were removed in `0.4.0`; see [`release/v0.4.0/NOTES.md`](../release/v0.4.0/NOTES.md)
for migration guidance (`v0.3.4` is the last release reading v11 checkpoints).

`RolloutBatch.as_trajectories()` aligns learner arrays with `trajectory_spans`
and the native `observation_selection` (`PolicyRows`).
Observations always follow `actions.ravel()`.
Send these batches between processes with pickle and join them with
`RolloutBatch.concatenate`. Use `batch.observations(indexes)` to select rows
with their behavior log probabilities.
[Training loops and transport](../docs/training-loop.md#play)

**Stability promise.** Within a `0.Y.x` patch line, published symbols, callable
signatures, dataclass/Pydantic fields, attributes, and `managym` enum values
stay backwards-compatible. Pydantic validator and serializer callbacks are
internal and may be renamed between patch releases. Two container types —
`Prepared` and `Collector` — are **opaque handles**: their class identity is
promised for type annotations and `isinstance`, while their internal fields may
change on `0.Y.x`. When a published API is replaced, the old spelling stays as
a `DeprecationWarning` alias targeting `0.(Y+1).0`. Everything outside these
fifteen modules and `managym/__init__.pyi` — including recipes, training loops,
other backends, search players, and CLI internals — is internal and may change
between patch releases.

The checked-in contract snapshot lives in [`tests/public_api.json`](../tests/public_api.json)
and is checked by [`scripts/public_api.py`](../scripts/public_api.py):

```bash
uv run python scripts/public_api.py check
# public API matches tests/public_api.json
```

See [patch-clean main](../docs/development.md#patch-clean-main) for how
additions, deprecations, and minor-version rollovers update the contract.

## Local-update search

Construct a search player around an admitted local checkpoint:

```python
from pathlib import Path

from manabot.infra.identity import file_sha256
from manabot.sim.search.flat_mc import make_player

checkpoint = Path(".runs/policy.safetensors")  # Your existing compatible checkpoint.
player, observation_space = make_player(
    {
        "kind": "local_update",
        "checkpoint": str(checkpoint),
        "checkpoint_sha256": file_sha256(checkpoint),
        "config": {"worlds": 16, "depth": 20, "decision_seconds": 30},
    },
    seed=42,
)
```

This constructs a `LocalUpdatePlayer` and its checkpoint's `PolicySpace`
(on Torch CPU);
it does not start a game. Use it through the simulation player lifecycle, which
starts viewer history and advances it after each transition. The checkpoint
must match the match's world and supply a scalar value declared as
`signed_outcome`.
Search requires open decklists.

[Academy Search](../docs/academy.md#search) and compact `LocalUpdateTeacher`
search (v4 receipts) use `managym.search.rollout_values` and
`managym.search.regularized_update`. Academy accepts up to 1024 explicit
worlds per offer or a total rollout target per decision. Its
`SearchPolicySession` supplies a `managym.search.DecisionFormat` (`PolicySpace`)
and evaluates the matching `PolicyRows` batch of acting-seat decisions on Torch
and Apple Silicon MLX. Qwen v1 supports raw play only.

Manabot uses CUDA or Apple Silicon MLX when available and falls back to CPU.
Set `MANABOT_EVAL_DEVICE` to choose a device. Interactive evaluation defaults
to float32 on CPU and CUDA. On MLX, policies use bf16 at width 160 and above
when supported, including the width-256 hosted default, and float32 otherwise.
The runner identity records the backend, device and precision.

Search evaluates the base policy once and rolls out each searched action
across the sampled worlds for up to `depth` policy choices including the root
action. Academy applies its prior floor and plays immediately when it leaves
one action. The teacher searches every action on the base support. Native
trivial-decision skipping remains enabled. All live
branches step in parallel inside `managym.VectorEnv` and share one batched
policy-and-value forward per ply (chunked to bound memory). Finished games
leave the batch. Each branch retains its own random stream and uses only its
acting player's observation. Terminal wins, losses and draws score +1, −1 and 0
for the root player; unfinished leaves use the critic value, sign-flipped when
the leaf's actor is the other player.

Batching is automatic. Set `worlds` to choose rollouts per searched offer or
`rollouts` to target a total per decision. The latter divides the target by
the number of searched offers and rounds up to whole worlds. Defaults on
`LocalSearchConfig` are one world, depth two and a one-second decision
budget. Teacher sampling defaults to `compatible_prior`. Pooled paired-deal
seats use `physical_deal`, Academy's open-deck sampler.
`full_probability=1` uses all requested worlds. Lowering `full_probability`
selects a random per-decision cheaper allocation of up to `cheap_worlds`
(`cheap_worlds=1` by default). The teacher allocates worlds randomly. Academy
completes a probe before refining. The local update (`managym.search.regularized_update`)
uses `alpha=0.02` and `beta=1.0` by default, retaining exact zero probability
outside the searched support (both exact base zeros and pruned actions) without
synthesizing rollout values. Batching does not by itself establish a
playing-strength gain or a fixed latency.

`managym.search.rollout_values` accepts pre-built worlds and weights from any
sampler (`determinize`, `materialize_sampled_hand`, `BeliefSpace.materialize`,
or closed-deck `hypothesized_worlds` with `DeckSample.weight`), and steps any
`managym.search.DecisionFormat` (such as a checkpoint's `PolicySpace`):

```python
import numpy as np
from managym.search import Root, regularized_update, restrict_prior, rollout_values

restricted_base, searched_actions = restrict_prior(base_probs, prior_floor)
root = Root(
    viewer=viewer, worlds=worlds, weights=weights, actions=searched_actions,
    rollout_seeds=branch_seeds,  # One seed per world and searched action.
)
[result] = rollout_values([root], evaluate_batch, space, depth=12, threads=8, check=check)
# result.values has shape [len(worlds), len(searched_actions)]; result.pooled == weights @ result.values
q_values = np.full(len(base_probs), np.nan)
q_values[searched_actions] = result.pooled
target = regularized_update(restricted_base, q_values, reference, alpha=0.02, beta=1.0)
# target sums to 1 over searched_actions and is exact 0.0 on pruned or zero-prior actions
```

Passing multiple `Root` values pools waiting decisions across games into one
batched forward per ply.

Search requires every legal action, including for checkpoints that allow action
truncation during training.

After a successful choice, `player.last_receipt` holds the target distribution,
root-action values and per-rollout seeds, signed values, terminal flags and
Command counts. Full evidence adds actor-observation hashes and branch audits.
These are private replay evidence. Per-ply hashes in full evidence remain
SHA-256 of the semantic observation's fixed-viewer JSON.
Replay requires the original root and viewer history, checkpoint, native
runtime and teacher source; keep their identities with the receipt. Batched float32
inference and padding removal can round slightly differently from
singleton inference over the full padded layout. Rollout seeds
remain independent, but a probability at a sampling threshold can turn that
rounding into a different trajectory; replay uses the retained allocation and
implementation identity.

### Rollout evidence

Search retains compact evidence by default. An audit run selects full evidence
in the search config to keep a per-Command witness and viewer hash for every
rollout step:

```python
player, observation_space = make_player(
    {
        "kind": "local_update",
        "checkpoint": str(checkpoint),
        "checkpoint_sha256": file_sha256(checkpoint),
        "config": {
            "worlds": 16,
            "depth": 20,
            "decision_seconds": 30,
            "rollout_evidence": "full",
        },
    },
    seed=42,
)
```

Omit `"rollout_evidence"` (or set it to `"compact"`) and
`player.last_receipt.schema` is `regularized-local-update/v4`. Every rollout
keeps its seed, signed value, terminal flag and successful vector step count.
Its `actor_observation_hashes` and `branch_audit_json` fields are empty.
Search checks the viewer and legal offers once per sampled world.
`verify_replay` re-executes the search and compares the retained evidence.

`rollout_evidence="full"` writes `regularized-local-update/v3` receipts, with
the same `config_json` bytes that receipts had before the field existed.
Full evidence steps the same policy indices through the audited native
Command interface and retains a witness and actor hash per rollout step.

The evidence mode is part of the implementation and receipt identity. Readers
accept historical v1–v4 receipts, and a v1–v3 receipt is always read as full
evidence. A registration whose config omits `rollout_evidence` predates the
field and also means full evidence, so frozen registrations keep their
meaning; a new registration states the mode, and one selecting compact evidence
declares `search_semantics.branch_audit: false`. Changing the default never
relabels an existing experiment's receipts or registrations.

### Policy and value rollouts

`make_player` accepts `policy_search`, `value_greedy`, and `value_search` with a
policy checkpoint. Each reads the checkpoint’s card frames and offer limits
for the acting player in every live simulation. `policy_search` samples a
batch of actions per ply and can finish with random play after `policy_plies`.
The value players clip the signed prediction to [-1, 1], reverse its sign
when the opponent acts, and map it to the same scale as finished simulations
(1 for a win, 0.5 for a draw, 0 for a loss).

### Native frontier encoding

Compact-evidence search (`rollout_evidence="compact"`, the default) loads
snapshots into a `managym.VectorEnv` and steps the active branches with
`step_into_buffers`. After each step, `PolicySpace.read` returns `PolicyRows`
in live slot order. Each row carries its own turn number and offer count.
Full-evidence search (`rollout_evidence="full"`, `v3` receipts) retains
`SelectedBranchRuntime(audit=True)` for per-Command native witnesses and actor
viewer hashes, encoding its live branches through `PolicySpace`. Both backends
bind the checkpoint's vocabulary and prepare `Prepared` batches through the
shared host preparation. The teacher reads each branch's legal support from
`batch.action_counts`. Search requires every legal action to fit the
checkpoint's decision settings (in Academy, `PolicySpace(complete_offers=True)`
reads complete legal offers at every ply).

A teacher owns its search state, so only one search may use it at a time; give
each concurrent search its own teacher. Recorded search specs that set
`"native_encoder": false` are refused naming `v0.2.7`.

### Inference threads

Search never changes Torch's thread settings. A process chooses its intra-op
thread count once, before constructing a teacher, with
`torch.set_num_threads(n)`. Evaluation game children always use one thread.
`scripts/bench_local_update.py --inference-threads N` (default 1) sets the
count before loading the model and records the requested and effective intra-op
counts, plus the inter-op count, which it leaves unchanged. A single-process
measurement with more threads does not predict throughput when several workers
share the machine.

### Budgets and failures

The decision budget includes viewer-history work. Exceeding it in
`LocalUpdateTeacher` raises `TimeoutError` with no target; increase
`decision_seconds` or reduce `worlds` or `depth` before retrying. (In Academy's
staged Search, a deadline after the probe stage completes returns the last
finished stage's decision; a deadline before the first stage finishes still
fails with no action committed.) The 30-second example is an explicit budget,
not a timing estimate. An incompatible checkpoint, incomplete legal-action
encoding or stale history is an error, not a partial search result. Use a
compatible checkpoint and observation space, and keep the player lifecycle
current. [Removed compound policies](../docs/training.md#compound-decisions-removed)
remain rejected; their historical receipts remain readable.

The [measurement record](../docs/benchmarks/local-update.md) separates the
equal-work batching comparison from the later canonical-writer optimization,
including the unresolved near-singleton latency target.

## Closed-decklist beliefs and search

In a closed-decklist game, a `DeckBelief` proposes complete legal opponent
decks from viewer-safe evidence, an optional `HandBelief` samples the
opponent's hidden hand conditioned on the viewer's observation and each
proposed deck, `hypothesized_worlds` deals each proposal onto an isolated
engine branch, and `closed_flat_mc_scores` pools fixed-world flat Monte Carlo
win rates per offered root action. The baseline beliefs, `LearnedDeckBelief`,
`LearnedHandBelief`, and search materialization are Torch-free (NumPy-only);
loading or fitting an `OpponentDeckHypothesizer` or `OpponentHandPredictor`
uses the Torch backend. None of these beliefs establishes a
playing-strength claim. Registered search players (`make_player`,
`LocalUpdatePlayer`) still require open decklists.

Score a closed TLA root with the format-uniform baseline:

```python
import managym
from managym.decision import Observation

from manabot.belief.deck_belief import UniformDeckBelief
from manabot.belief.state import ViewerHistory
from manabot.sim.search.deck_worlds import closed_flat_mc_scores

players = [
    managym.authored_deck_setup("ur-lessons-vs-gw-allies", key)
    for key in ("ur_lessons", "gw_allies")
]
game = managym.Env(seed=42)
game.reset(managym.GameSetup(players, decklists="closed"))

viewer = game.current_agent_index()
assert viewer is not None
history = ViewerHistory.from_observation(
    Observation.from_json(game.semantic_observation_json(viewer))
)
fmt = managym.format.Limited.of_boosters(["tla"])
belief = UniformDeckBelief(fmt)

result = closed_flat_mc_scores(game, belief, history, decks=8, rollouts=4, seed=7)
assert len(result.scores) == game.action_count()
assert all(0.0 <= score <= 1.0 for score in result.scores)
```

`ClosedFlatMCScores` returns one pooled win rate in `[0.0, 1.0]` per legal root
action (`scores`, weighted `Σ w·v / Σ w` across materialized worlds), the
effective sample size (`ess`), the sampled `DeckBatch` (`batch`), counts of
rejected or exhausted proposals (`infeasible`, `exhausted`), a count of worlds
that used the native deal (`native_worlds`), and rollout
accounting (`simulations`, `cap_hits`, `seconds`). Each materialized world is
scored as a fixed world via `Env.flat_mc_scores_fixed_world` rather than
re-dealt, so the hand placed on each branch governs its rollouts. The same
viewer evidence, beliefs, and seed produce the same worlds and scores
regardless of the opponent's actual hidden cards.

### Archetype mixture belief

`fit_archetype_mixture` fits a Dirichlet-smoothed multinomial mixture over
main-deck counts via EM, and `MixtureDeckBelief` conditions its exact posterior
on the viewer's observed cards:

```python
from pathlib import Path

from manabot.belief.deck_belief import deck_counts
from manabot.belief.deck_data import corpus_decks
from manabot.belief.deck_mixture import (
    MixtureDeckBelief,
    fit_archetype_mixture,
    load_archetype_mixture,
    save_archetype_mixture,
)
from manabot.pools import PoolCorpus

corpus = PoolCorpus.read(Path("experiments/data/mtg409/pools-v2/corpus.json"))
train = corpus_decks(corpus, "train")
counts, keys = deck_counts([example.main for example in train], fmt)

mixture = fit_archetype_mixture(counts, keys, components=64)
path = Path("tla-mixture.safetensors")
save_archetype_mixture(mixture, path)
belief = MixtureDeckBelief(load_archetype_mixture(path), fmt)
result = closed_flat_mc_scores(game, belief, history, decks=8, rollouts=4, seed=7)
```

Mixtures serialize to `.safetensors` keyed by card definition key, with a
per-component `unseen_probability` so reloading reindexes cleanly when a format
axis is reordered or adds cards the fit never saw. To compare the uniform
floor, `components=1`, and `components=64` on held-out TLA trophy decks and
inspect one closed root:

```bash
uv run --extra artifacts python -m manabot.data fetch experiments/data/mtg409/pools-v2/corpus.json
uv run python -m experiments.deck_belief baselines
```

The command prints held-out nats per draw at `K ∈ {0, 4, 8, 12, 16, 20, 28}`
known cards (on the TLA trophy split at `K = 12`: ~5.85 for the format floor,
~4.55 for `components=1`, ~3.73 for `components=64`), followed by one closed
root's known cards, three sampled decks per belief (land count and nonland
copies by printed color), and per-action scores with ESS and feasibility counts.

### Learned opponent deck hypothesizer

`LearnedDeckBelief` wraps any `DeckHypothesisModel` on a format's card axis,
applying the format's copy capacities, hidden-slot requirements and sideboard
fill while keeping `manabot.belief.deck_hypothesis` and
`manabot.belief.deck_gameplay` Torch-free. The Torch backend's
`OpponentDeckHypothesizer` generates complete opponent main decks sequentially
over arbitrary draw orders with zero parametric distributional assumptions,
trained with Rao-Blackwellized random-order cross-entropy. Per-card residuals
and online empirical `CardFrequency` counts bind strictly by definition key and
use whole-card dropout so unseen cards fall back cleanly to
`SemanticCardEncoder` and its semantic frequency prior. A self-contained
`GameplayContextEncoder` summarizes viewer-safe board state and public
commitment history with null-context dropout so the same weights operate in both
live gameplay and counts-only mode.

Inside `self_play`, setting `SelfPlay.deck_belief` (`DeckBeliefTraining`)
co-trains `OpponentDeckHypothesizer` from recorded closed-decklist games
(`games/*.jsonl`) in a decoupled step after each policy update, leaving policy
weights, EMA and RL RNG bit-identical and saving sibling checkpoints under
`beliefs/<update>.safetensors`.

Load an `opponent-deck-hypothesizer/v1` safetensors checkpoint in a composition
root, bind it to the format, and score a closed root:

```python
from pathlib import Path

from manabot.backends.torch.deck_hypothesis import load_deck_hypothesizer
from manabot.belief.deck_hypothesis import (
    LearnedDeckBelief,
    read_deck_hypothesizer_metadata,
)
from manabot.sim.search.deck_worlds import closed_flat_mc_scores

path = Path("experiments/data/deck_belief/live_run/opponent-deck-hypothesizer.safetensors")
meta = read_deck_hypothesizer_metadata(path)  # Torch-free header read

model = load_deck_hypothesizer(path, fmt)
belief = LearnedDeckBelief(model, fmt)
result = closed_flat_mc_scores(game, belief, history, decks=8, rollouts=4, seed=7)
```

`read_deck_hypothesizer_metadata` inspects a checkpoint's header without
importing Torch. `load_deck_hypothesizer(path, fmt)` binds keyed parameters,
empirical frequency buffers and program token tables by definition key so unseen
format cards encode from catalog programs cleanly.

To run the live closed-game benchmark or compare proposals with the
open-decklist ceiling at one decision, follow the
[experiment commands](../experiments/README.md#closed-decklist-belief-experiment).

### Learned opponent hand predictor

By default, closed-decklist search uses the native deal from each sampled
deck. Pass a `HandBelief` to predict the opponent's hand from that deck and
the viewer's observation. Rollouts then use the exact sampled hand.

```python
from pathlib import Path

from manabot.backends.torch.hand_prediction import load_hand_predictor
from manabot.belief.hand_checkpoint import read_hand_predictor_metadata
from manabot.belief.hand_prediction import LearnedHandBelief
from manabot.sim.search.deck_worlds import closed_flat_mc_scores

hand_path = Path("experiments/data/hand_belief/live_run/opponent-hand-predictor.safetensors")
hand_meta = read_hand_predictor_metadata(hand_path)  # framework-free header read

hand_model = load_hand_predictor(hand_path, device="cpu")
hands = LearnedHandBelief(hand_model)

result = closed_flat_mc_scores(
    game, belief, history, decks=8, rollouts=4, seed=7, hands=hands
)
assert len(result.scores) == game.action_count()
assert all(0.0 <= score <= 1.0 for score in result.scores)
assert result.hand_belief_identity == hands.identity
```

`OpponentHandPredictor` encodes the viewer's policy input once per root
with its own copy of the policy's board and card-program layers. The hand
head reads the opponent's player node and a mean over the board weighted by
node multiplicity. For each draw, it scores the remaining copies given that
context, the proposed deck and the counts already drawn. Public constraints
can include cards outside the deck belief's format. The final scoring
weights start at zero, so a fresh predictor samples the physical deal.
Each deck retains its pooling weight.

`read_hand_predictor_metadata` reads the policy config and decision settings
from the `opponent-hand-predictor/v1` header without loading a backend.
Hand checkpoints written with the flat v11 input require v0.3.4. To train a
new predictor, replay the original closed-game journals on v0.4.0.
`load_hand_predictor` checks the schema, column layout and catalog keys.
The predictor caches card programs as it encounters them during sampling.
Search records the checkpoint SHA-256 in `result.hand_belief_identity`.

Search keeps the native deal for a fully known hand, an unreadable or
over-capacity decision, foretold cards, face-down exile or a retained
selection. Training skips those roots.

Set `SelfPlay.hand_belief` to a `HandBeliefTraining` from
`manabot.belief.hand_prediction` to fit after each policy update. Both hand
and deck co-training require `run_settings.record_games > 0` and a closed
match or a deck source with `decklists="closed"` or `"mixed"`. The hand
trainer retains up to 512 closed games with eight roots per seat by default.
Fitting starts after 16 games contribute eligible roots. The random-prefix
loss averages over the possible next target cards and weights each prefix by
the root's hidden hand size.

The predictor's separate AdamW optimizer and private random streams preserve
the policy, EMA and RL sampling sequence. Metrics use `hand_belief/` and
`time/hand_belief`. Checkpoints go in `hands/<update>.safetensors`.
Continuation restores the optimizer, private RNG, journal cursor and replay
buffer.

To measure held-out exact nats per hidden hand card against the physical deal
and a shuffled-observation control, or to inspect sampled hands and action
scores at one closed TLA root, follow the
[hand belief experiment commands](../experiments/README.md#conditional-opponent-hand-belief-experiment).

### Evidence, protocols, and limits

To sample decks or open branches directly without flat Monte Carlo:

```python
from manabot.belief.deck_belief import deck_evidence
from manabot.sim.search.deck_worlds import hypothesized_worlds

evidence = deck_evidence(game, history, fmt)
batch = belief.sample(evidence, count=8, seed=7)
worlds = hypothesized_worlds(game, batch, fmt, seed=7, attempts=4, hands=hands)
```

When `hands` is omitted (`None`), each `DeckWorld` keeps the native deal from
`hypothesize_decklist` and `world.hand` is `None`. When `hands` is supplied,
`hypothesized_worlds` draws one hand per eligible branch in a batch, checks the
counts against the branch's constraints, re-deals with `materialize_sampled_hand`, and
records the materialized counts on `world.hand` as a `HandDraw` (counts only,
without an ordered-draw log-probability). `HandBelief.sample` takes the
chooser's single `PolicyRows` read and one `HandConditions` per proposed deck.
Search reads the live root with `hands.observation_space.encode(game)` before
calling the sampler. `LearnedHandBelief` calls the Torch-free
`HandPredictionModel` methods `encode_for_sampling` and `next_card`.

- **Format scope (`Format`).** Use a scoped Limited or Constructed format.
  All three beliefs keep the observed main and sideboard sizes, even for custom
  rosters. They retain every known copy, including off-format cards and copies
  over the limit. Every known in-format main-deck copy informs the mixture
  posterior and learned completer context. Additional picks obey the shared
  limit across both sections.
- **Hidden-slot requirements.** `deck_evidence` reads
  `Env.hidden_slot_classes(viewer)` directly from the engine, filters each
  class's candidates to the scoped format, and records each requirement as a
  `HiddenSlot(kind="foretold", candidates=..., count=...)`. The engine credits
  unlocated copies already remembered in `known_main` and ignores non-foretold
  face-down exile cards, so beliefs only draw the additional bearers the
  hypothesis actually needs. The mixture updates its posterior between draws.
  The learned belief adds each bearer to the context for the next draw.
- **Custom beliefs and sideboards.** Implement the `DeckBelief` protocol
  (`kind`, `identity`, `format`, `sample(evidence, *, count, seed, check=None)`).
  Exact-density baselines additionally implement `ExactDeckDensity`
  (`log_probability`, `log_probabilities`). Each `DeckSample` carries
  its proposed `deck` and positive pooling `weight`. `hypothesized_worlds`
  checks the bound `KnownDecklist` and validates every sample before opening
  branches. Missing sideboard slots are padded with the format's first
  unlimited basic by name. To supply a learned model, implement the Torch-free
  `DeckHypothesisModel` protocol and pass it to `LearnedDeckBelief`.
- **Offline scoring.** `score_deck_arm` in `manabot.belief.deck_eval` calls an
  `ExactDeckDensity`'s `log_probability(evidence, residual)` with
  `evidence.known = None`, converting multiset NLL to ordered-draw nats per
  unknown card by adding `log(R! / ∏ r_c!)`. Sequential learned models are
  scored on the exact same ordered-draw scale via `LearnedDeckBelief.order_bound_nll`
  (a provably conservative multi-permutation upper bound) alongside sample-based
  calibration (land-count spread, curve, color-pair coverage, and inclusion Brier).

| Condition | Result |
| --- | --- |
| `history` behind or mismatched with `game` | `ValueError` from `deck_evidence` |
| Open-decklist game (`known.complete`) | `ValueError` from `deck_evidence` |
| Evidence belongs to another format | `ValueError` from `sample` or `log_probability` |
| Deck hypothesizer checkpoint trained on another format | Bound by definition key; unseen format cards encode from catalog programs and insert by sort key |
| Nonempty residual with hidden slots passed to `log_probability` | `ValueError` |
| Format cannot fill the remaining main deck | `ValueError` |
| Tampered batch or illegal proposal | `ValueError` from `hypothesized_worlds` before opening branches |
| All main-deck cards already known (`K = N`) | Every sample matches `known_main`; `log_probability` is `0.0` |
| `game` is over or `current_agent_index() != history.viewer` | `ValueError` from `closed_flat_mc_scores` before sampling |
| `batch` materialized after `game` moved | `managym.AgentError` from `hypothesize_decklist` |
| Every sampled deck infeasible or exhausted | `EmptyDeckSupport` carrying `infeasible` and `exhausted` counts |
| Short known sideboard with no unlimited basic | `ValueError` requiring an unlimited basic |
| `hands` on a non-acting viewer | `ValueError` before sampling or opening branches |
| Root with `foretold > 0`, `face_down_exile > 0`, or `retained_selection` when `hands` is given | Keeps the branch's native deal (`world.hand` is `None`); skipped in training extraction and exact NLL |
| Sampled hand fails constraint validation or `materialize_sampled_hand` | Counts that world as `infeasible`; if all worlds fail, raises `EmptyDeckSupport` |

## World identity

Checkpoints bind `world_binding` from the explicit setups (`player_configs`) or
to the catalog `world_digest` when `player_configs=None` (allowing the policy to
play any admitted deck). Loading validates `"policy_input": "scene"`, node
column layouts, and learned word keys against the running catalog
([compatibility](../docs/observation-and-model.md#running-a-checkpoint-on-a-later-revision)).
A missing binding, v11 checkpoint (including legacy `.pt`), or incompatible
layout fails before weights load, naming `v0.3.4` for retired formats. Seat
reversal preserves each deck's sideboard.

Elemental combat,
[sacrifice/landfall](https://github.com/loopflowstudio/manabot/blob/cac6fa27d/docs/rules/elemental-sacrifice.md) and [Temur](https://github.com/loopflowstudio/manabot/blob/cac6fa27d/docs/rules/elemental-temur.md) compiled admission is implemented;
[ten-deck Elemental admission](https://github.com/loopflowstudio/manabot/blob/cac6fa27d/docs/rules/elemental/world.md) is implemented in
`elemental-world-v2`; release certification remains unfinished. The local
challenger workflow records the native world identity and current rules,
content, Lesson-pool and tensor identities with each run. Historical Learn
certification limits remain in the [Learn record](https://github.com/loopflowstudio/manabot/blob/cac6fa27d/docs/rules/learn-lesson.md).

`manabot sim` accepts `random`, `default`, a local `.safetensors` policy file,
or an Etude checkpoint-record `.json` path for each player. Checkpoint records
resolve exact digest-bound local/S3 artifacts before normal world and
architecture admission. Simulation workers share each loaded policy's encoded
card catalog. Simulation results are recorded locally through Etude.

## Architecture

manabot owns beliefs, planning, policy/value learning,
self-play, evaluation, and promotion evidence over the authoritative managym
world. The cross-package contracts are in the
[README](../README.md#contracts-the-code-enforces).

1. **`manabot.env`**: Gymnasium-compatible scalar wrapper around managym
   (`Env`, `DecisionSettings`, `Match`, `Reward`); `Env` returns native
   `managym.Observation` views directly without encoding tensors until a policy
   prepares a batch
2. **`manabot.policy`**: framework-free policy configuration (`PolicyConfig`),
   native policy-input reader (`PolicySpace`, `PolicyRows`), host preparation
   (`Prepared`), and `.safetensors` checkpoint admission
3. **`manabot.backends`**: Torch (`Policy`, `Inference`, `Learner`, training
   and checkpoint I/O) and forward-only Apple Silicon MLX (`MLXPolicy`)
4. **`manabot.sim`**: players and game runners.
   `sim/search` owns frozen-policy planning, world sampling and search evidence:
   `puct.py` implements tree search; `conditional.py` compares its action estimates
   under different hidden-information assumptions at the same decision;
   `deck_worlds.py` materializes closed-decklist branches and pools flat Monte
   Carlo scores.
5. **`manabot.semantic`**: semantic-program projection and text observations
6. **`manabot.verify`**: micro-format behavioral probes, LLM game runner, and
   the run-provenance store
7. **`manabot.tactics`**: verified tactical competency suite, admission
   pipeline, and checkpoint scoring (Torch-free except the score worker,
   which opens checkpoints with the chosen backend; internal, not published API)
8. **`manabot.infra`**: shared configuration, runtime setup, provenance and profiling
9. **`manabot.belief`**: canonical world distributions, viewer history,
   closed-decklist deck and hand beliefs, and `belief-learn-demo`

`belief-learn-demo` trains a belief scorer on one scripted population and holds
out whole episodes. Checkpoints requiring v11 embedded belief inputs are refused
on load as `UnsupportedPolicy`.

A recipe can [use a published raw/EMA policy](../docs/training.md#reuse-a-published-policy)
without retraining, by passing its checkpoint path to the step that reads it.
The [belief recipe](../docs/training.md#a-recipe-that-starts-from-another-run) freezes a
policy, collects private whole-game supervision and fits a constrained
autoregressive hand sampler without exact enumeration.
See [frozen-policy belief sampling](../README.md#beside-the-loop). This separately
admitted belief artifact does not change the policy's input contract or establish
foreign-opponent calibration or search strength.

[Frozen-policy local search](../README.md#beside-the-loop) plays through the
`local_update` player kind; exact-history search rejects unsupported Rules
likelihood events. Search receipts and simulation replay retain this distinction.

The `agent_puct` player accepts checkpoints on Torch CPU; see
[PUCT policy/value compatibility](../README.md#beside-the-loop) for critic
units and evaluation registration. This is a search compatibility path, not a
calibrated strength preset.

Declare training comparisons with [typed Python experiments](../docs/experiments.md#declaring-a-comparison).

Each current experiment is one module in [experiments/](../experiments/), holding
its recipes and anything only it needs to run and report; `manabot/` keeps
the reusable instruments. See the [experiment discipline](../experiments/README.md#discipline)
and the [experiment ledger](../experiments/ledger.tsv).

### Watch a game the loop played

```bash
uv run etude train manabot/recipes/local.py --experiment demo --config '{"record_games": 0.25}'
uv run --no-project managym academy replay ~/.etude/track/demo/out/games --game 0
```

All shipped self-play recipes accept `record_games`, `statistics`, `diagnostics`
and `stall_seconds` as flat config keys. `record_games` writes each selected game to `out/games/` when it ends:
seed, decks, chosen actions, state digests, and the policy's probabilities,
value and update at each decision. Academy plays it again through the engine
and steps through it with no policy, checkpoint or manabot. A loop of your own
passes `games_path=` to its collector. Games cut off when the run stopped open
as interrupted. A fresh game between current policies is an evaluation game,
not a training game; evaluation records those the same way. The
[Academy guide](../docs/academy.md#watch-a-game-from-your-training-loop) covers
selection, naming the seats and failures.

New runs write `out/games` records; sampled card and choice facts
are obtained by replaying those records with `walk(..., capture_cards=True)`
and reading `cards()`, or through the built-in reducers. Retained
`training/exposure` receipts remain readable. Native counters are independent:
set `statistics: true` to write every game’s native summary to private
`out/statistics/`. `managym.statistics.read_statistics` and
`CardPerformance.from_statistics` produce the card table without replay.

The retired behavioral-study and structural/opcode experiment tools are retained
in Git history. Their archived inputs and receipts are indexed in
[repository archive](../docs/development.md#retained-evidence-and-archived-corpora).

Select `--opponent heuristic` in `manabot.eval.head_to_head` (or
`Code(name="heuristic", config={"version": "native-v4", "max_actions": 64})` in
an Etude benchmark), or `VectorEnv(..., player_policies=("agent", "heuristic"))`
for a native batched opponent. The `NativeHeuristic` evaluation seat and
`VectorEnv` native opponent call the same engine implementation. `heuristic` is
a separately versioned anchor with rules of thumb for mana, timing, targets,
card choices and combat; see
[selection, rules and information limits](../docs/engine.md#built-in-heuristic).
Historical results keep the heuristic version they evaluated. One exploratory
check (MTG-152, GPU seed 12261 at 25k, 200 paired games per anchor) scored the
checkpoint 0.57 against `heuristic` and 0.795 against `scripted_greedy`, lower
in every cell; it is not yet a frozen anchor comparison.

The tactics suite scores 115 win-or-lose positions with closed decklists against
a refuting villain across eleven categories. Each position has a proof against
every legal reply. In ten categories, any unseen opponent cards are basic lands
whose identities the solver is never shown. On `playing_around`, one strategy
must force a win across the hidden hands derived from the position's deck and
`villain_hidden_cards` count. Admission probes each card in the format absent
from the deck and rejects a card that breaks the win while a trap can beat it.
Use `--subset tla` for the 91 TLA-legal positions, including all
ten `playing_around` puzzles. Use `--subset tla-launch` to reproduce the frozen
40-position calibration roster. [Tactics suite](../docs/evaluation.md#tactics-suite)
For capacity configuration, component counts, versioned architecture receipts and
bounded CPU calibration, see [capacity accounting](model/agent.md#capacity-identity-and-accounting)
and [the calibration command](../docs/experiments.md#freeze-step-targets).

## Policy action capacity

`DecisionSettings.max_actions` (default `512`) bounds the legal offers encoded
for one decision; `PolicySpace(complete_offers=True)` widens live serving to
the complete offer set.

Overflow raises `managym.ObservationCapacity` by default (`action_overflow="error"`).
The TLA recipes explicitly use
`DecisionSettings(max_actions=64, action_overflow="first-legal")` to keep the
first 64 legal actions in native order. Retained indices and Commands are
unchanged; the engine and Academy still expose the complete legal set. Learned
checkpoint evaluation uses the saved policy settings. The prospective TLA
benchmark gives its heuristic opponent the same prefix before scoring, including
its fallback; the chosen original index is never clamped or remapped.

Capture reports count consumed decisions, overflows and dropped actions by
decision kind across all participating policies, with bounded replay samples.
These aggregate counts are not learner-only or actor-specific rates.
Collector/game close and vector
reseeding flush exact totals, including zero-overflow runs.

## Mana taps at priority and during payment

A policy can be trained with fixed- and choice-output mana abilities offered
as actions at priority and during cast, activation and resolution payments
([what the seat is offered](../managym/README.md#mana-taps-at-priority-and-during-payment)). The
option belongs to `DecisionSettings`, beside its action capacity:

```python
from manabot.env.decision_settings import DecisionSettings

off = DecisionSettings(max_actions=64, action_overflow="first-legal")
all_floats = off.model_copy(update={"mana_floats": "all"})

off.model_dump()["mana_floats"]         # "off"
all_floats.model_dump()["mana_floats"]  # "all"
```

Set `mana_floats="usable"` to limit priority floats to windows with a mana spend
or to activations with side effects, such as sacrificing a Treasure or firing a tap trigger. Set `mana_payment="auto"` to let the engine fund accepted payments, including color selection and spending. The default `"manual"` exposes useful taps. With `"usable"` or `"all"` it also offers extra payment taps. Both fields follow the checkpoint independently.

The default, `"off"`, is serialized explicitly in `model_dump()` and new
checkpoints; `architecture_identity` strips historical default omissions so
existing checkpoints keep their identity. It changes no buffer shape: a
checkpoint trained with it and one trained without it are admitted to the same
game.

Self-play with `SelfPlay.observation = all_floats` offers the taps to both learning
seats. The checkpoint saves the configuration, and evaluation seats each
player in the space it trained in:

| Seat holds | Receives the additional tap offers |
| --- | --- |
| a checkpoint saved with `mana_floats="all"` or `"usable"` | in its saved mode |
| any other checkpoint | no |
| heuristic, random, search or LLM player | no |

The evaluation runner applies the saved settings to the checkpoint's seat
and manual/off to its heuristic opponent. Swapping seats swaps the settings.
Replay checks the recorded player settings against the evaluation record.

A portable checkpoint records the levels in force at export for both native seats in
`hypers.training_setup.mana_payment` and `hypers.training_setup.mana_floats`,
including manual/off defaults, beside `skip_trivial`. Evaluation game
metadata records both actual seats in `match_hypers`. Academy traces record
the corresponding arrays in native seat order. These settings describe how
the agent trained and played and do not participate in checkpoint admission.
Earlier checkpoints without training setup metadata must be interpreted at
their writer revision. Before the corrected default, choice-output mana
abilities could appear at priority even with fixed-source floats disabled.

An update is a fixed number of decisions. Enabling taps can change both the
number of decisions in a turn and the length of a game. Compare runs by games
and training hours as well as by updates.

## Research program

[RESEARCH.md](RESEARCH.md) says what we are doing now, what the experiments
have shown, what we plan to do later, and how we measure results. Live work
and ownership remain in Linear; frozen predictions and results remain in
`experiments/`.

## Style

```python
"""
filename.py
One-line purpose of file

Instructions for collaborators on how to approach understanding and editing.
"""

# Standard library
import os

# Third-party imports
from torch import Tensor

# First-party imports
from manabot.policy.rows import PolicySpace

# Local imports
from .sibling import Thing
```

The learned compound-decision decoder has been removed; checkpoints and
configurations that select it fail validation. See
[compound decisions](../docs/training.md#compound-decisions-removed).

Self-play update diagnostics live in the run's Etude metrics and referenced
outcome tables. The [dashboard guide](../docs/training.md#monitoring)
covers reading them offline and separate checkpoint monitoring.

Optional [public recent-event input](../docs/observation-and-model.md#policy-inputs) uses the existing
semantic catalog and a bounded native history suffix. Recipe history-on/off is
independent of capacity and learning rules; comparison plans remain unexecuted.

Self-play [numerical health](../docs/training.md#numerical-health) records policy support,
selection, gradients and actual optimizer effects, with bounded private failure
artifacts. CPU correctness does not imply CUDA validation or improved play.

For exploratory same-deck checkpoint play, the [head-to-head runner](../experiments/reports/head-to-head.md#mirror-only-follow-up-mtg-131-2026-10-09)
accepts `--matchups mirrors`. This explicitly permits repeating exact checkpoint
roster decks/sideboards and carries them through replay;
it is not ordinary training-match admission or evidence of mirror competence.

### Etude-owned training jobs

A training job is a name, a recipe's `train` function and its config; an
experiment file's `training_jobs()` returns them as `etude.jobs.TrainingJob`
values, and nothing is submitted until `etude launch`:

```python
from etude.jobs import TrainingJob

from manabot.recipes.elemental import ElementalConfig, train

job = TrainingJob(
    name="elemental", train=train, config=ElementalConfig(), seeds=(197,), max_hours=12
)
```

On the machine Etude imports `train` from the committed source and calls it.
Etude owns attempts, deadlines, the stop signal, retries, the run directory's
carriage, cost, the run record and the saved state; the loop registers its
learner with `run.resume`, counts with `run.steps` and calls `run.save()`, so a
retried or stopped job carries on from its last saved update with its Adam and EMA
([remote training](../docs/training.md#remote-training),
[recovery](../docs/training.md#recovery)). The
[game-failures guide](../docs/training.md#game-failures) describes opt-in
`GameErrorPolicy.recover_capacity`, its recovery boundaries and evaluation limits.

### Program vocabulary

`Policy` embeds every card's typed rules program and runtime program tokens
through a shared word table bound by key from `managym.catalog_tokens()` and
`managym.runtime_tokens()` ([program-token vocabulary](../docs/engine.md#program-token-vocabulary)).
Checkpoints serialize the learned word keys and ordered node columns in
`writer_catalog`; loading binds rows by key against the running catalog so new
cards load without shifting existing weights.

### Explicit research evaluation matrices

`AuthoredMatchup(pack_key=..., role_a=..., role_b=...)` names two exact native
authored setups. Pass it to `PairingSpec(matchup=..., matchup_mode="all")` or
`--matchup` / `--include-mirrors` in `manabot.eval.head_to_head` to evaluate
A–B, B–A, A–A and B–B, each with both player seat assignments. The training
match must equal `matrix.match()`; arbitrary renaming or substituting a
different setup fails admission. Simple roles retain their own names, never
Allies/Lessons labels.

A matchup plays with open decklists unless it says otherwise:

```python
from manabot.sim.matchup import AuthoredMatchup

closed = AuthoredMatchup(
    pack_key="elemental-world-v2", role_a="elemental_ug", role_b="elemental_bg",
    decklists="closed",
)
closed.match().decklists            # 'closed'
```

Every leg of a closed matchup hides each player's list from the other, through
the same native setting as [closed training](#closed-decklists): the opponent's
`decklists` rows are zero and search players are refused. `decklists` is
`"open"` or `"closed"`, never mixed; play both matchups to compare them. An
open matchup serializes without the key, so existing matchups keep their
`content_suite`; a closed one has its own.

The simulator records the actual decks and Commands;
its ordinary replay checks still apply. The matrix identity is separate from
the historical selected-world suite. Omitting it preserves existing selected
protocol serialization. A native authored roster does not itself admit a neural
policy catalog. Research report presentation and Etude evaluation recording are
still separate remaining integration work.

Runtime configuration uses `Config` names (`PolicyConfig`, `MatchConfig`,
`RewardConfig`, `DecisionSettings`). Recipes declare tracking
through Etude and pass their seed to the self-play loop.
Launch files return Etude jobs. Built-in recipes live in `manabot/recipes/`.
Search distillation (the exp-10 BC/value loops and the `train_supervised`
regime stage) is retired; replaying that workflow requires pinned source. Historical checkpoint dictionary keys remain unchanged,
but old `ataraxos_move` recipes require pinned source rather than runtime aliases.


### Training and simulation ownership

Dependencies flow from training to simulation. Simulation does not import
training, experiment scheduling or reports, even when loading a frozen model.
The package-boundary tests import every simulation module and play a checkpoint
with those packages blocked.

- `policy/`: the framework-free policy contract: `PolicyConfig`, native
  policy-input reading (`PolicySpace`, `PolicyRows`), host preparation of the
  `Prepared` batch every backend's forward reads, and the `.safetensors`
  checkpoint container. It imports no array framework ([policy contract](policy/README.md)).
- `backends/`: PyTorch (`backends/torch/`) owns training, learner updates,
  collection, belief/deck/hand models, inference, and checkpoint I/O
  (`save_policy` / `load_policy` over `.safetensors`). Apple Silicon MLX
  (`backends/mlx/`) provides a forward-only Metal evaluation path over the same
  `.safetensors` checkpoints ([backends](backends/README.md), [mlx.md](backends/mlx.md)).
  Training and recipes import `manabot.backends.torch` directly; outside
  training, simulation, evaluation, belief, and verification library code
  receives a backend or loader from a composition root
  ([who chooses a backend](backends/README.md#who-chooses-a-backend)).
- `model/`: architecture receipts, the checkpoint catalog and world binding.
- `sim/`: registered players, bounded game execution, replay, native card evidence,
  search and batched games.
- `training/`: loops, seat-routed collection, learning rules and numerical
  health. `loops/self_play.py` is the self-play loop and its resumable state;
  `learning.py` holds learning settings; `report.py` holds the report panels
  experiments share.
- `training/rollout/`: on-policy collection from a recorded native vector,
  matchups and complete-game accounting.
- `training/updates/`: an update learns from one collected batch. The damped
  policy update (`damped_policy.py`, the default), the PPO control (`ppo.py`)
  and their host-side pieces: numerical health and selection diagnostics.
  Updates operate directly on PyTorch tensors, `Learner`, and `AdmittedRollout`
  ([training loops](../docs/training-loop.md#the-updates-we-maintain)).
- `training/loops/`: a loop keeps playing and updating until it is done; a
  one-page example (`minimal.py`).
- `training/state/`: game-failure ledgers and numerical incidents.
- `belief/`: viewer histories, world distributions and belief models;
  `collect.py` and `train.py` are the belief recipe's steps; `sampling_fit.py`
  scores hand samplers and `checkpoint.py` persists them; `deck_belief.py`,
  `deck_mixture.py`, `deck_hypothesis.py`, `deck_gameplay.py`, `deck_data.py`
  and `deck_eval.py` own closed-decklist deck beliefs, EM archetype mixtures,
  Torch-free learned hypothesizer wrapping and gameplay replay extraction,
  snapshot data and offline deck-belief scoring; `hand_prediction.py`,
  `hand_trajectories.py` and `hand_training.py` own the Torch-free hand-belief
  protocols, `LearnedHandBelief`, closed-game root extraction and replay state.
- `recipes/`: our recipes (`elemental.py`, `belief_sampler.py`, local and
  baseline) and the settings builders they share.
- `experiment/`: what an experiment file runs on its machine: setup of the
  pinned engine and environment, and the CUDA numerics gate.
- `eval/`: evaluation protocols, admission, comparisons, population ratings,
  GIH reduction/query and MTG Arena log export.
- `reports/`: readers of Etude training runs (update rows, the training-time
  cohort report, published evaluation curves), sampler quality and LLM
  receipts.
- `infra/`: runtime context, shared file operations and provenance identities.

A policy checkpoint can be loaded for play without a trainer. Resuming a run
needs its run folder: the save `out/state/current.json` names (weights, EMA,
Adam and the cumulative counts) and the `game-attempts/` ledgers. Moving files changes source identity;
it does not admit an old run under new source or alter its frozen world,
protocol or cost limits.

The Torch `Policy` encodes programs longer than two tokens with
a packed rotary Transformer (`program_depth=2` layers by default). Set
`encoder="gru"` (or `"separate-gru"`) for the contextual packed GRU; non-Transformer
encoders require `program_depth=2`. Programs of one or two tokens use the sum of
their raw embeddings. Both encoders require positive `width` and `heads`, with
`width` divisible by `heads`. Transformer head width must be even for rotary
positions. CUDA BF16 training requires a head width divisible by eight.

Set `mlp_mult` to change the board feed-forward multiplier (default: `heads`).
The default backbone uses LayerNorm and ReLU; `backbone="rmsnorm_swiglu"` uses
RMSNorm in the trunk, 64-aligned SwiGLU layers in both stacks and SiLU in the
readouts.

Fresh policies scale each stack's residual output projections by
`1 / sqrt(2 * num_layers)`. Edge-message outputs start at zero, and the
final actor and critic projections both use `gain=0.01`.

The default 20-column object layout
reads power and toughness on the battlefield. Set `card_frames=True` to read
them across visible zones and supply mana value, counters, card types,
legendary status, evergreen keywords and outside-game status on the same
attention token. Both layouts include viewer-disclosed sideboard inventory.

```python
from manabot.backends.torch.policy import Policy
from manabot.policy.config import PolicyConfig

# The anchor from the TLA architecture screen.
config = PolicyConfig(width=256, heads=4, depth=8, program_depth=4, mlp_mult=4)
policy = Policy.from_config(config)
```

Paired evaluation can seat checkpoints with different card frames, backbones,
or program encoders when their action capacities and overflow rules agree. It chooses a common device (`cuda`,
`mlx` on Apple Silicon with `--extra mlx`, `mps`, or `cpu`) for each deal and
records the backend and device in the batch results. On Apple Silicon, Academy
sessions run checkpoints through MLX (`bf16` at `width >= 160`,
`float32` below). Search and closed-deck Expert Iteration (`search_exit`)
accept every card-frame layout and program encoder. `agent_puct`,
`policy_prior_puct` and `local_update` players run on Torch CPU.
Game receipts record the shared decision settings.

Self-play takes a `PolicyConfig` and `DecisionSettings`, resumes from its
rolling save, and exports learner milestones by default. To start a fresh run,
pass a learner milestone or published raw or EMA policy to `SelfPlay.pretrained`.
[See how to reuse a published policy](../docs/training.md#reuse-a-published-policy).

The checkpoint records `"policy_input": "scene"` (retained as the serialized
format key), decision settings, architecture (all `PolicyConfig` fields plus
`"actor": "relu" | "silu"` and `"critic": "count_weighted_relu" | "count_weighted_silu"`),
learned word keys, and ordered node columns. Checkpoints must declare
`program_depth`, `mlp_mult`, and `backbone` explicitly; pre-`scene-backbone`
checkpoints and v11 checkpoints are refused naming `v0.3.4` as the last
compatible reader. `training_input` omits pinned historical defaults
(`program_depth=2`, `mlp_mult=None` or `== heads`, `backbone="layernorm_relu"`)
so existing configs keep identical input hashes. The compile cache also hashes
the policy source. Transformer checkpoints additionally record
`"program_encoder": "rope_qk_norm"` in the architecture receipt. Earlier
Transformer checkpoints without that field are refused on load as
`UnsupportedPolicy` naming their writing revision, while GRU checkpoints keep
their existing receipt unchanged. The loader also reports the writing revision
for unsupported layouts. Training saves also bind the printed-content digest.

Collection and learning pack program encoding, node projections and readouts by
execution chunk and apply numeric readings once per live node kind on the host.
Each game keeps its own attention sequence and legal action slots. Unreadable
decisions retain their layout for replay.
[Game failure ledger](../docs/training.md#game-failures)

The learner packs each execution chunk's card rules on the host, then encodes
them in one differentiable pass. Inference packs card rules on demand.
`Inference` caches one vector per definition and encodes all misses together.

Damped-policy updates also split a minibatch by graph size, so large
boards do not multiply learner memory.
[Execution budgets and micro-batching](../docs/training-loop.md#execution-budgets-and-micro-batching)

CUDA BF16 self-play compiles board scoring during collection and
Transformer program encoding during both collection and learning. This
includes runtime programs, card-rules cache misses and learner card batches.
Learner board scoring, tables containing only programs of at most two tokens,
GRU encoding and pooling stay eager. Use `Learner(..., compile_forward=False)`
for an eager learner, `eager_forward()` for a scoped comparison, or
`MANABOT_TORCH_COMPILE=0` to disable compilation across the process.
The policy owns its parameters and keeps compiled callables outside the module
tree. [Torch backend and cache settings](backends/README.md#scene-compile-cache)

Batch shape affects floating-point rounding. The collection-to-learner
log-probability tolerance is `1e-6` on CPU fp32 and `2e-3` on CUDA BF16 for
cold, partial and warm caches, including regrouped learner rows. Critic values
use the same tolerances except on CUDA BF16, where a partial or warm cache or
a regrouped minibatch allows `1e-2`.

The original w64l2 L4 run passed the collection-to-learner parity gate. On
the L4, CUDA BF16 on-policy critic parity remains open at w160l8 (MTG-744).
[Scene throughput report](../experiments/reports/tla_scene_throughput.md#december-4-l4-optimization)
On an RTX PRO 6000 Blackwell at w160l8, all four encoder and card-frame arms
passed the BF16 gate before and after fused Adam; the largest critic
difference was 0.00185 against the 0.002 tolerance.
[Blackwell gate](../experiments/reports/tla_scene_encoder_2x2.md#corrected-cohort)
The earlier, independent-printing study also passed the w160l8 Blackwell gate.
[Scene scaling parity](../experiments/reports/tla_scene_scale.md#printing-independent-cuda-gate)

Reports read Etude runs. Saved regime run records have no reader here
([saved regimes](../docs/training.md#saved-regimes)).

[GIH card evaluation](../docs/evaluation.md#card-data) uses simulation replay capture and Etude
tables for copy-weighted card rankings, explicit cohorts and offline Arena-log export.

Simulation imports no evaluation, training, experiment or report modules.
Shared registration types live in `sim.registration`; canonical byte identities
live in `infra.identity`. The former `manabot.arena` package is removed. Existing
serialized `arena_key`, `arena_version`, seed identifiers and retained artifact
paths preserve their original meaning; current source identities use the new paths.

For a standalone, inspectable pretrained-model decision over supplied text and
legal references, see the optional [LLM players](../docs/evaluation.md#llm-players). It owns
protocol recovery and inference evidence; observation rendering and Command
execution remain outside it.

### Managed evaluation inference

Etude owns the persistent worker pool, checkpoint-locality bucketing and retries
for managed evaluations (`EvalJob(play_batch=...)` and `--runner managed`). Each
worker resolves its device from `MANABOT_EVAL_DEVICE`, `ETUDE_EVAL_DEVICE`, or
the first available target, loads checkpoints through
`manabot.eval.agent_loader.load_with_precision` into a process-local
`PolicyCache`, and prepares observations and samples actions from each decision
seed in the same process. Native vectorized play (`eval/vector.py::play_pairings`)
and in-memory `managym.replay.walk` verification run inside the worker through
`manabot.eval.batch_play.play_deals`. See
[Etude evaluation](../docs/evaluation.md#etude-evaluation) for callback
contracts and compute identities.

For standalone local matchups (`manabot.eval.head_to_head` and `--runner vector`),
`manabot.eval.workers.eval_workers` runs the same per-worker vector and policy
cache; `head_to_head` persists and resumes results through local Etude
`evaluating(..., resume=True)` and `statsdb`. See
[quick local evaluation](../docs/evaluation.md#quick-local-evaluation) and
[in-process batched evaluation](../docs/evaluation.md#in-process-batched-evaluation).

### Native decision text

`semantic.text_observation.capture_text_decision(env, history_capacity=32)`
produces deterministic English and exact legal A references from one native
capture. `submit_response(env, decision, "A0")` parses an exact reference and
atomically checks origin, reset generation and current captured facts before
executing the ordinary Command. A cloned Env needs its own capture. Retained
JSON can be rendered with `render_decision` but cannot authorize submission.
Capture/text v4 labels each ordered target’s retained “Legal when resolution
began” fact; historical v3 captures retain unknown eligibility. The policy input
uses the same native fact, separately from current object presence. When a
permanent has lost its base abilities (`abilities_lost`) and still has
surviving activated abilities (`remaining_activated_abilities`), its
battlefield line replaces `has lost all abilities` with
`has lost base abilities; remaining activated ability <label>` (`abilities`
when more than one) — for example, `Dark Depths` under `Magus of the Moon`
reads `has lost base abilities; remaining activated ability {T}: Add {R}`,
while a stripped permanent with no surviving activated abilities keeps
`has lost all abilities`. When a permanent keeps its base abilities and gains
mana abilities (`granted_mana_abilities`), its battlefield line appends
`granted mana ability <label>` (`abilities` joined with ` | ` when more than
one) — for example, a `Forest` under `Chromatic Lantern` reads
`granted mana ability {T}: Add one mana of any color`, and a creature under
`Rok-Tahk, Budding Scientist` reads `granted mana ability {T}: Add {G}{G}`. Permanent history flags render only when set —
`has dealt damage`, `has dealt damage this turn` (distinct from legacy
`dealt damage this turn` for damage taken), `tapped this turn`, and
`opponent put counters on it this turn: <kinds>` beside
`controller put counters on it this turn: <kinds>` — so positions differing
only in prior damage dealt (such as Karakyk Guardian under ability loss) or
opponent-placed counters (such as Stalwart Successor) produce distinct text.

During a miracle reveal, the text agent shows the native choices
`Reveal for miracle` and `Don't reveal` followed by the drawn card.

Run the local response-stub proof with
`uv run python -m manabot.verify.text_observation --out .runs/text-observation`.
It retains native inputs, prompts, bindings, malformed/stale checks and execution
receipts. This uses bounded public policy history v1; it loads no model and has
no writable model memory. Tokenizer/model recovery belongs to the caller;
`TextDecision.check_token_budget` checks the complete prompt without truncation.

[Decklist file import](../docs/engine.md#decks) admits novel development decks
against the installed world for simulation and Academy play.
