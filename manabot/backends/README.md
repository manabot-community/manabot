# Framework backends

```python
from manabot.backends import resolve

policy, space = resolve("torch").load_policy(".runs/example/self-play-raw.safetensors")
rows = space.encode(env)  # live managym.Env at a decision
batch = policy.prepare(rows, inference=True)
logits, values = policy.evaluate(batch)
```

The policy reads a live decision and prepares the graph on the host.
The forward returns one logit per action slot and one value per decision.
Fixed weights can cache encoded card programs across decisions.

| Backend | Role | Guide |
| --- | --- | --- |
| `torch` | training, belief/deck/hand models, evaluation, local scalar eval, CLI and Academy | [below](#the-torch-backend) |
| `mlx` | forward-only Apple Silicon Metal evaluation and Academy sessions for portable `.safetensors` checkpoints | [mlx.md](mlx.md) |

## Which backend on Apple Silicon

- The local PyTorch recipe defaults to `cpu`. Pass `device="mps"` for
  float32 self-play on Apple Silicon.
  [Training devices](../../docs/training.md#run-training) ·
  [Training precision](../../docs/training.md#reduced-precision)
- **Managed evaluation:** `manabot.eval.agent_loader` selects `cuda`, `mlx`,
  `mps`, or `cpu` in order. On Apple Silicon with `--extra mlx`,
  managed evaluations use Metal and default to `bf16` at width ≥ 160.
  Both backends require the same policy checkpoint format.
  [Etude evaluation](../../docs/evaluation.md#etude-evaluation) ·
  [MLX Metal evaluation](mlx.md) · [Scene profiling on M4 Max](mlx.md#scene-profiling-on-m4-max)

## Layout

`manabot/backends/torch/` holds the complete training, belief, and inference
backend:

| File | Holds |
| --- | --- |
| `__init__.py` | lazy attribute access so playing a policy does not import training |
| `arrays.py` | host/device transfers (`from_numpy`, `to_numpy`, `on_device`), single-readback helpers |
| `runtime.py` | device setup, execution admission (`admit_execution`), fresh policy construction |
| `policy.py` | `ActorCritic`, `PolicyInference`, `ObjectEncoder`, and policy sub-encoders (`semantic_cards.py`, `facts.py`, `shared_effects.py`, `records.py`, `recent_events.py`, `name_candidates.py`, `continuation.py`, `packed_gru.py`, `object_attention.py`, `decision_memory.py`, `scene_policy.py`) |
| `collection.py` | frozen collection forwards (`CollectionSession`) and the collector's private RNG |
| `compile.py`, `compile_cache.py` | dynamic-shape CUDA Inductor dispatch (`eager_forward`, `MANABOT_TORCH_COMPILE`) and local/R2 MegaCache persistence |
| `rl.py` | policy terms, losses, returns, selection, and `NumericalError` over `torch.Tensor` |
| `learner.py` | `Learner`: Adam optimizer, gradient clipping, guarded step, EMA, precision contexts |
| `rollout.py` | `AdmittedRollout`: admitted `Prepared` learner batches and one-ahead prefetch |
| `state.py` | portable continuation tensors (`learner.safetensors`, `sampling.safetensors`) and `IncidentCapture` |
| `capture.py` | record and read the inputs to a Torch update for compiled-vs-eager checks |
| `checkpoint.py` | portable `.safetensors` loading and saving, `TorchBackend` / `BACKEND` |
| `belief.py`, `belief_fit.py` | open-decklist belief sampling (`SamplerCodec` / `BeliefSampling`) and fitting (`BeliefTrainer`) |
| `deck_hypothesis.py`, `deck_hypothesis_fit.py` | closed-decklist `OpponentDeckHypothesizer` inference/checkpointing and `DeckHypothesisTrainer` co-training |
| `hand_prediction.py`, `hand_prediction_fit.py` | closed-decklist `OpponentHandPredictor` inference/checkpointing and `HandPredictionTrainer` co-training |
| `bot.py`, `decision_memory_probe.py`, `verify_decision_memory.py` | single-observation evaluation (`evaluate_observation`) and decision-memory probes |

Model changes start in Torch. Implement the corresponding MLX forward for
Metal support. Package boundary tests keep the backends independent. The
MLX tests compare both backends on the same decisions and saved weights.

The `v3-parity-rerun` job in `experiments/tla_compile.py` compares compiled and
eager CUDA forwards on the same captured Torch update. `torch/capture.py`
records and reloads the minibatches and their loss settings.
[Recorded comparison](../../experiments/reports/tla_compile.md#same-row-v3-numerical-check-tla_compilev3-parity-rerun40901)

## Who chooses a backend

Training code in `manabot/training/` and `manabot/recipes/` uses PyTorch
directly (`torch.Tensor`, `torch.device`, `Learner`, `AdmittedRollout`, and
`manabot.backends.torch.*`); there is no `backend` parameter on updates, loops,
or recipes.

Outside training, library modules in simulation, evaluation, belief, and
verification stay independent of framework imports (receiving a `BackendPolicy`,
`PolicyLoader`, or `CheckpointReader`). Only composition roots choose a backend:

- `experiments/` and `scripts/`;
- CLI and child-process entry points;
- managed evaluation loading (`manabot/eval/agent_loader.py`);
- Academy's policy provider (`manabot/sim/policy_provider.py`);
- the backends' own tests.

They name a backend once, by import or through `manabot.backends.resolve`:

```python
import manabot.backends

backend = manabot.backends.resolve("torch")
policy, space = backend.load_policy(".runs/example/self-play-raw.safetensors")
```

`resolve(name, *, precision=None)` imports the framework on first use:

- `resolve("torch")` returns `TorchBackend` (accepts omitted precision or
  `"float32"`; training precision is configured on `Learner`).
- `resolve("mlx", precision=...)` returns `MLXBackend` for Metal evaluation
  (exposing only `name`, `precision`, `gpu_available()`,
  `clear_allocator_cache()`, and `load_policy(path)`). Omitting `precision`
  follows each loaded policy's width (`bfloat16` at `width >= 160`, `float32` below).
- Missing optional extras raise `ImportError` naming the extra; unknown names
  raise `ValueError` listing the available backends.

Managed evaluation uses `eval.agent_loader.load_with_precision`, selecting
CUDA, MLX, MPS, or CPU in that order. Code players, replay, and evaluation child
helpers import no array framework.

`tests/test_package_boundaries.py` refuses an import of `manabot.backends.*` in
simulation, evaluation, belief, and verification library modules outside
explicit composition roots and entry-point scopes.

### Fresh collection and portable export

`fresh_iteration(settings, seed=..., out=...)` runs one Torch collection,
learner update, and EMA step in a new directory. It returns the live policies
and counts and writes raw and EMA `.safetensors` checkpoints via
`backends.torch.checkpoint.save_policy`.

The collector receives a `CollectionSession` (`manabot.backends.torch.collection`)
that owns policy inference, precision, and Torch's private generator seeded at
`seed + 1` (shared by learner actions and current-self opponent actions).
Tracked saves record that RNG in `sampling.safetensors` under `torch:<device>`
so same-domain resumes continue the same stream; cross-device resumes reseed
deterministically from `(run.seed, counts.updates)`.

### Continuing a run

Every tracked self-play run writes four files into `out/state/save-NNNNNNNN/`
through Etude's `run.resume(export=, restore=, extra=)` API:

| File | Content |
| --- | --- |
| `state.json` | Etude clocks, seed, commit, file inventory and `Counts` (updates, transitions, optimizer steps, saved model and learning settings, producing run, admitted-setup digest and snapshot-bank state) |
| `continuation.json` | Framework-free `HostContinuation` (schema 2): global-slot stream roots and committed action prefixes, `learned_game_rows`, opponent RNG, minibatch RNG and Python/NumPy RNGs |
| `learner.safetensors` | Canonical float32 `raw/<canonical>`, optional `ema/<canonical>`, `adam/step`, `adam/exp_avg/<canonical>` and `adam/exp_avg_sq/<canonical>` for stepped parameters, plus the `schema="canonical-v1"` manifest (`precision`, `has_ema`, per-parameter `param_steps`, observation config, admitted setup with input readings and lookup-buffer digests, `counts_sha256`, `continuation_sha256`, `sampling_sha256`, `sampling_domain`) |
| `sampling.safetensors` | Torch sampling RNG arrays keyed by `sampling_domain` (`torch:cpu`, `torch:cuda`, `torch:mps`) |

Any Torch device that supports the saved model and precision can continue a
save. For a launched run, supply the new device in `--config` when continuing
from the parent's saved output (Etude queues the child in the parent's worker
pool, so that pool must provide the requested device):

```sh
uv run etude continue --run RUN --until updates=4 --config '{"device":"mps"}'
```

Within the same `sampling_domain`, resume restores the learner, EMA, Adam,
counts, native games, and sampling streams. In bounded CPU float32 self-play,
the next update reproduces the host and sampling files byte for byte, every
learner tensor, and every work counter. Each attempt measures its own elapsed
training time, which contributes to the learner header's `counts_sha256`. Across
Torch devices (`torch:cuda` ↔ `torch:mps` ↔ `torch:cpu`), resume still verifies
`sampling_sha256`, reseeds sampling deterministically from
`(run.seed, counts.updates)`, and logs `run/sampling_reseeded=1` on the first
resumed update.

Because PyTorch `Adam` skips `state[p]["step"]` when a conditional module
receives `grad is None`, `learner.safetensors` records per-parameter
`param_steps` (`0` means unstepped and omits zero moment tensors) and restores
each parameter's moments and update count.

Published policy milestones (`out/policies/NNNNNNNN-{raw,ema}.safetensors`)
stay separate from `out/state/save-NNNNNNNN/`: milestones carry `world_binding`,
`checkpoint_source`, and forward-compatible catalog rebinding, while training
saves are strict exact-match continuation snapshots that validate every header,
buffer digest, parameter, Adam tensor, host state, and sampling digest before
installing weights.

Retired and pre-portable saves are refused before model/reading diffing or
tensor loading, leaving save bytes and live weights untouched:

- Saves with `sampling_domain == "mlx"` raise `ValueError` explaining that MLX
  training was removed and to start a fresh run warm-started from the run's
  published policy checkpoint.
- Legacy Torch saves (`learner.pt`) point to manabot 0.2.5 or warm-starting
  from the published policy.
- Pre-portable MLX `training.safetensors` saves are refused explicitly.

See [training recovery](../../docs/training.md#recovery). Numerical incident
evidence writes `.pt` files under `numerical-incident/`, and
`manabot/training/loops/minimal.py` remains a standalone Torch tutorial loop.

### Inspection and belief

Frozen-choice inspection accepts a `PolicyLoader`. It permutes native
`managym.Observation` offers and objects, encodes them via
`managym.encode_observation_batch`, and evaluates them through
`policy.prepare(..., inference=True)`.

Belief, deck-hypothesis, and hand-prediction models run on PyTorch while their
wrapper and protocol modules (`manabot/belief/`, `manabot/sim/search/`) remain
Torch-free:

- `manabot.backends.torch.belief` (`SamplerCodec` / `BeliefSampling`) and
  `manabot.backends.torch.belief_fit`
  (`BeliefTrainer`) read and write `belief.safetensors`
  (`manabot.belief.checkpoint`); non-safetensors payloads (including legacy
  `.pt` archives) raise `ValueError` naming `"unknown sampler checkpoint format"`.
- `manabot.backends.torch.deck_hypothesis` (`OpponentDeckHypothesizer`,
  `opponent-deck-hypothesizer/v1`) and `manabot.backends.torch.deck_hypothesis_fit`
  (`DeckHypothesisTrainer`) persist `deck_belief.{safetensors,meta.json,optimizer.safetensors,buffer.npz}`.
- `manabot.backends.torch.hand_prediction` (`OpponentHandPredictor`,
  `opponent-hand-predictor/v1`) and `manabot.backends.torch.hand_prediction_fit`
  (`HandPredictionTrainer`) persist `hand_belief.{safetensors,meta.json,optimizer.safetensors,buffer.npz}`.

Health reporting keeps step and rejection counters on the host behind one
`StepRecorder` protocol (`manabot.training.updates.health.StepRecorder`).
`Learner` supplies sampled gradient and parameter measurements on the first
optimizer step of iteration 1 and every 25th iteration, retaining the pre-step
gradient sample if Adam produces a nonfinite parameter.

## The torch backend

`load_policy` returns the Torch policy and its input space. `evaluate` takes the NumPy batch,
moves it to the model's device and runs without gradients. Training calls the
module itself, which reads a `Prepared` batch whose arrays are already tensors
on the model's device:

```python
from manabot.backends.torch.arrays import on_device
from manabot.backends.torch.checkpoint import load_policy
from manabot.backends.torch.learner import Learner

agent, obs_space = load_policy(".runs/example/self-play-raw.safetensors")
learner = Learner(agent, "cuda", minibatch_rows=64)

batch = on_device(agent.prepare(obs_space.encode(env)), "cuda")  # one pinned copy per dtype
logits, value = agent(batch)                   # tensors: logits [B,A], value [B]
```

`agent(batch)` and `forward_distribution(batch)` do no raw-observation
validation or index discovery; `prepare` did both. They raise `TypeError` for
anything but a `Prepared` batch of tensors (an observation dictionary, or the
NumPy batch before `on_device`) and `ValueError` for a batch prepared by a
policy with another model or observation configuration. A batch belongs to a
configuration, not to one instance: a restored, target, or averaged copy of the
model reads it.

Use `prepare(rows, inference=True)` when weights are fixed so the policy can
reuse encoded card rules across decisions.

Each GRU for printed and runtime programs
goes through `packed_gru`
(`torch/packed_gru.py`); `tests/model/test_packed_gru.py` enforces that no other
module under `manabot/backends/torch/` constructs `PackedSequence`:

```python
from manabot.backends.torch.packed_gru import packed_gru

outputs, final = packed_gru(self.gru, data, sizes, initial)
```

On CPU, MPS, and CUDA, `packed_gru` disables autocast, casts `data` and any
`initial` state to `gru.weight_ih_l0.dtype`, and returns packed step outputs
`[N,H]` and sorted final states `[sizes[0],H]` in that parameter dtype without
detaching gradients. Under `bf16` autocast, recurrences stay float32 alongside
their float32 weights instead of letting CUDA's fused GRU return `float16` or
`bfloat16` into float32 join tables. CPU and CUDA call `nn.GRU`; MPS projects
all packed rows once and runs a hand-written backward that carries only the
state gradient through the reverse step loop, avoiding MPS `nn.GRU`'s roughly
twenty dispatched ops per step over a `PackedSequence`. The v11 catalog
encoder splits long programs into 64-step chunks (`semantic_cards.py`) to
avoid cuDNN's per-step packed-backward slice copy. Scene calls `packed_gru`
once per program table.

Scene pools each program span in token order. The final critic MLP runs in
float32 under autocast. On CUDA the node column projections also use float32
so the learner can regroup the same decisions into batches with different
numbers of rows per node kind.

`Learner` and `forward_precision` accept `"float32"`, `"tf32"`, and `"bf16"`,
refusing unknown precision names and `"bf16"` on CPU with `ValueError` rather
than silently falling back to float32.

Read v11 card-program rows through `SemanticCardEncoder.lookup`
(`manabot/backends/torch/semantic_cards.py`), never `table[rows]`. Card and fact
IDs repeat heavily in a batch; under CUDA autograd `lookup` uses embedding
backward, which groups repeated rows, where advanced indexing accumulates each
row separately and made PPO updates 2.17× slower on an L4
(`experiments/reports/ppo_cuda.md`). CPU results are identical either way.
Scene indexes its program, node and edge tables directly. In the matched L4
timing, eager w64l2 Scene used 0.837× the active time per collected row of eager
w64l2 v11. [Scene throughput report](../../experiments/reports/tla_scene_throughput.md#timing)

The reusable pieces in `rl.py`, `learner.py`, and `arrays.py` depend only on
PyTorch, the shared host returns, and the profiler at runtime; they load neither
the policy network nor the training configuration.

### Scene compile cache

Scene's board scorer and Transformer program encoder share a MegaCache key for
the same architecture, runtime and inference mode. On first use Manabot checks
local disk (`~/.cache/manabot/torch-compile/` or `MANABOT_COMPILE_CACHE_DIR`),
then R2 (`MANABOT_COMPILE_CACHE_URI`). Normal process exit takes one snapshot
of the accumulated artifacts, including any learner backward graphs. Each used
key gets that snapshot if its local file is missing or contains fewer artifacts.

## Policy checkpoints

```python
from manabot.backends.torch.checkpoint import load_policy, save_policy

save_policy(agent, agent.observation_space, "policy.safetensors", player_configs=None)
agent, space = load_policy("policy.safetensors")
```

Pass the training setups in `player_configs` to bind a policy to those decks.
Passing `None` binds it to the world and allows any admitted deck.

Torch and MLX read the same float32 parameters from a single
[Safetensors](https://huggingface.co/docs/safetensors) file. The JSON header
records the model and decision settings in `hypers`, the `architecture`
receipt, `world_binding`, `writer_catalog`, `source`, and the serialized input
identifier `"policy_input": "scene"`. Both loaders rebind learned embedding
rows by word key. New words receive zero vectors.

Use `manabot.policy.checkpoint.read_metadata(path)` to inspect the header
without reading tensors or importing Torch. For play, the model settings
and architecture receipt must explicitly agree on all dimensions, encoder,
card frames, program depth, MLP multiplier and backbone. Read v11 policies,
legacy PyTorch archives and implicit checkpoints on v0.3.4. Changing the file
extension or converting the archive alone cannot change the model input.

[Training recovery](#continuing-a-run) uses separate optimizer and sampling state.
