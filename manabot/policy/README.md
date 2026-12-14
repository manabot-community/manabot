# manabot.policy

The policy reads a viewer's live decision as a graph of nodes, edges, card
programs and offers. Both backends use the same host preparation. The
[package boundary tests](../../tests/test_package_boundaries.py) keep this
package independent of Torch, MLX and JAX.

```python
from manabot.backends.torch.checkpoint import load_policy

policy, space = load_policy("policy.safetensors")
rows = space.encode(env)  # env is a live managym.Env at a decision
batch = policy.prepare(rows, inference=True)
logits, values = policy.evaluate(batch)
scores = logits[0, :env.action_count()]
```

- `rows.py` reads a decision into a `PolicyRow`. Each row refers to immutable
  native tables owned by `PackedInputs`. A `PolicyRows` selection can repeat,
  reorder and combine rows without copying those tables. The offer slots
  still index the original decision. Vector callers register `step_buffers(n)`
  with `VectorEnv.set_step_outcomes` and select live slots after stepping.
- `input.py` binds the installed words and card programs to the column readings.
  The Rust preparer checks selected rows, rebases node and edge references
  and writes three contiguous buffers (`float32`, `int64`, `bool`) with the
  GIL released. Each native float view starts at a 64-byte boundary.
- `prepare.py` defines the `Prepared` batch shared by Torch and MLX. It carries
  the graph, program table, legal mask and offer slots. The learning reference
  `reference_distribution(rows, kind)` reads action metadata directly from
  the retained rows and gives illegal slots zero probability.
- `checkpoint.py` handles the portable safetensors container. Inspect
  `read_metadata(path)` for the JSON header alone. Policy admission checks
  explicit architecture settings and column names, then binds learned rows
  by word key. See [policy checkpoints](../backends/README.md#policy-checkpoints)
  for the file format and migration guidance.
- `returns.py` holds `TrajectoryBoundaries`, the return estimators
  (`transition_gae`, `categorical_lambda_returns`) and advantage-selection
  helpers (`selection_mask`, `quantile`) over host NumPy `[T, E]` rows.

  ```python
  import numpy as np
  from manabot.policy.returns import TrajectoryBoundaries, transition_gae

  # One packed column: a two-row win followed by a one-row horizon cut.
  boundaries = TrajectoryBoundaries(
      terminals=np.array([[False], [True], [False]]),
      bootstrap_indexes=np.array([[-1], [-1], [0]]),
  )
  rewards = np.array([[0.0], [1.0], [0.0]], np.float32)
  values = np.array([[0.125], [0.5], [0.25]], np.float32)
  next_value = np.array([0.5], np.float32)

  advantages, returns = transition_gae(
      rewards, values, boundaries, next_value, gamma=1.0, lam=0.5
  )
  # advantages: [[0.625], [0.5], [0.25]], returns: [[0.75], [1.0], [0.5]]
  # boundaries.terminal_distances(): [[1], [0], [-1]]
  # boundaries.bootstrapped_tail_fraction: 0.5
  ```

  Each trajectory ends at a terminal reward or at a cut. At a cut,
  `bootstrap_indexes` identifies the frozen observation of the same viewer.
  It is `-1` elsewhere. For column-wise rollouts, `of_columns(terminals)`
  assigns each open column its own bootstrap index. Both estimators accept a
  `counter` from `credit_clock.clock_counter` to decay the trace on another clock.

  For a collected rollout, `trajectory_boundaries(batch)` in
  `manabot.training.rollout.collection` resolves endpoints in decision order.
  The learner shares `BatchTargets.boundaries` across estimators, snapshot
  sibling credit and diagnostics. Each categorical endpoint holds its one-hot
  outcome or exact frozen distribution. A batch containing only completed
  trajectories skips the bootstrap critic forward pass.
