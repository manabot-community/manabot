# MLX Metal evaluation (Apple Silicon)

`manabot.backends.mlx` is a forward-only [MLX](https://ml-explore.github.io/mlx/)
inference backend for fast Apple Silicon Metal evaluation. It loads portable
`.safetensors` policy checkpoints
([policy checkpoints](README.md#policy-checkpoints)) and scores host-prepared
[`Prepared`](../policy/README.md) batches. Vector
and managed Etude workers load policies through `manabot.eval.agent_loader` and
keep them resident in `manabot.eval.agents.PolicyCache`. Academy sessions use
the same inference backend to read policy logits and critic values, and to
search.

Training, belief and hand-prediction models use PyTorch. [Backend guide](README.md)

## Quickstart

Install the optional `mlx` extra on Apple Silicon:

```sh
uv sync --extra mlx
```

On Apple Silicon, managed and standalone vector evaluations select MLX for
portable policies and use `bf16` by default at width ≥ 160.
Standalone vector evaluation defaults to two workers when there are enough
games to fill both vectors. Fetch the held-out trophy corpus and play two
deals with a saved policy on MLX `bf16` (or pass `--random-width 160`
in place of `--checkpoint` for a seeded `w160l8` smoke):

```sh
uv run --extra artifacts python -m manabot.data fetch experiments/data/mtg409/pools-v2/corpus.json
uv run --extra mlx python -m experiments.eval_throughput \
  --checkpoint .runs/example/w160l8.safetensors \
  --device mlx --precision bf16 \
  --deals 2 --slots 4 --replay-workers 1 --workers 1 \
  --output-dir .runs/mlx-eval-check
```

`experiments.eval_throughput` writes `.runs/mlx-eval-check/summary.json` with
`"device": "mlx"`, `"precision": "bf16"`, `"layout": null`,
replay-verified game counts, and throughput (`games_per_hour`,
`play_games_per_hour`, `process_peak_rss_bytes`).
Pass `--profile-inference` to write per-phase forward timings (`prepare`,
`model`, `sync`, `readback`) to `performance.json`. The evaluation guide
describes Etude's worker pool and CLI options.
[Etude evaluation](../../docs/evaluation.md#etude-evaluation)

Score the next decision of a live `managym.Env` with the same evaluator as Torch.

```python
from pathlib import Path
from manabot.backends.inference import load_evaluator

evaluator = load_evaluator(Path("policy.safetensors"), "bf16", device="mlx")
rows = evaluator.policy.observation_space.encode(env)
batch = evaluator.prepare(rows)
logits = evaluator(batch)  # float32 [B, A], illegal entries -inf
logits, values = evaluator.forward(batch)  # acting-viewer values [B]
```

## Install and boundaries

The `mlx` extra installs only on macOS with Apple Silicon. Without it,
`resolve("mlx")` raises `ImportError` naming the extra, and
`agent_loader.mlx_available()` returns `False` so automatic selection falls
back to Torch MPS or CPU. Only `manabot/backends/mlx/` imports `mlx`.

## Supported checkpoints

Managed evaluation and Academy play support both card-frame layouts, both
backbones (`layernorm_relu` and `rmsnorm_swiglu` with `RMSNorm(..., eps=1e-5)`,
`SwiGLU`, and `SiLU`), configurable `program_depth` and `mlp_mult`, and all
three program encoders (`gru`, `separate-gru`, and `transformer` with
`rope_qk_norm`). The [checkpoint reader](README.md#policy-checkpoints)
requires an explicit printed-program architecture. Use v0.3.4 for v11,
legacy PyTorch archives and implicit settings.

## Surface and layout mapping

`MLXBackend.load_policy(path)` checks parameter names and shapes before
installing weights. PyTorch GRU leaves map to `Wx`, `Wh`, `input_bias` and
`hidden_bias` in reset, update, new gate order. Sequential indices `N` map
to `layers.N`. SwiGLU projections keep their names. Both backends bind
`words.weight` by word key.

The policy encodes missing card rules together in length-grouped batches
and caches the vectors on Metal. The board scorer rounds capacities to
powers of two for up to four games to reuse compiled traces. Larger batches
use smaller padding increments to limit attention work. Requesting only
logits skips the value head.

## Scene profiling on M4 Max

A one-worker, four-slot smoke with MLX 0.32.4 and Torch 2.15.0 replay-verified
all four legs of the first held-out TLA trophy deal per arm. Both Scene
precisions and the v11 comparison used trained `w160l8` checkpoints.
`performance.json` reports cumulative phase seconds. Divide by the number
of policy forwards to compare batch latency across runs.

| Checkpoint and runtime | Games/hour | Model + sync (ms/forward) |
| --- | ---: | ---: |
| Scene MLX bf16, compiled trunk | 5,530–8,190 | 9.8–16.9 |
| Scene MLX float32, compiled trunk | 5,095 | 13.7 |
| Scene Torch CPU float32 | 4,221 | 13.6 |
| Scene Torch MPS float32 | 2,706 | 28.3 |
| v11 MLX bf16 | 3,194 | 7.4 |

Rates on this small panel varied with host activity and game length. The MLX
bf16 Scene arm made 69 policy forwards, Torch Scene made 109, and MLX v11
made 257. Compare the figures as smoke measurements of full games and use
fixed decision batches for kernel comparisons.

Power-of-two padding cut the number of new trunk shapes from 14 to 9 in the
bf16 smoke and shortened the sum of first forwards for those shapes from
0.47–0.54 s to 0.14–0.24 s. The trunk also delivered more games per hour
than compiling each block with the same power-of-two padding in the paired
bf16 and float32 smokes. A fixed 64-row native fixture took 17.2 ms per
warm forward with tighter padding and 23.7 ms with power-of-two padding.
An Academy Watch smoke traced one trunk for its first five policy decisions.
The first choice took 199 ms, including host preparation and cold card
encoding. A separate cold forward that encoded the longest installed card
program (1,339 tokens) peaked at 450 MiB process RSS and 61 MiB Metal memory
on the 128 GiB host.

## Compute precision

`manabot.backends.mlx.arrays.default_precision(hidden_dim)` returns `"bfloat16"`
at width ≥ 160 and
`"float32"` below it. The evaluation loader uses the same cutoff and spells its
precision `"bf16"`.

- Passing `precision="float32"` or `precision="bfloat16"` to `resolve("mlx", precision=...)`
  fixes the compute dtype; omitting `precision` follows the loaded policy's
  width.
- The evaluation loader raises `ValueError` with `precision bf16 requires MLX
  with Metal support` when asked for MLX `bf16` without Metal. On MLX, `tf32`
  raises `ValueError` with `precision tf32 requires CUDA`.
- Floating weights and activations run in the selected dtype. The policy uses `float32` for rotary frequencies, pooling program tokens,
  accumulating edge messages, count-weighted node pooling, and the critic
  `value` MLP. Board attention runs batched `mx.fast.scaled_dot_product_attention`
  with additive `log_count` / `-inf` masks inside the bucketed compiled scorer.
  Final logits and values are promoted to `float32` before returning to the host.

Compare MLX logits and values with PyTorch on Apple Silicon in `float32` and
`bfloat16`. The suite covers all three
program encoders, both `card_frames` layouts, both `layernorm_relu` and
`rmsnorm_swiglu` backbones, vocabulary rebinding, and bucketed compilation.
The hosted-default test verifies the downloaded digest and compares a live
decision with Torch in float32. It skips when the network is unavailable.

```sh
uv run --extra dev --extra mlx python -m pytest \
  tests/model/test_mlx_backend.py tests/model/test_policy_vector.py \
  tests/eval/test_etude_agents.py -q
```
