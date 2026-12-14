# v0.4.0

<!-- loopflow:release-notes=narrative;gate=safe -->

`manabot==0.4.0` installs `managym==0.4.0`. Training, evaluation, search and
Academy now use the same policy input, a graph of visible game objects,
relationships, card programs and legal actions. The policy uses a Transformer
by default to encode card programs. GRU encoders remain available.
`managym.Observation` still provides the viewer’s board, including opt-in
decision memory.

## Before upgrading

- The hosted default `w256l12-p6.2026-12-10@u1500-ema` and explicit 0.3.x graph
  checkpoints load directly on PyTorch and Apple Silicon MLX. The Python API
  drops the `Scene` prefix. Saved weights, `writer_catalog` and
  `"policy_input": "scene"` keep their original names.
- Use [v0.3.4](https://github.com/manabot-community/manabot/releases/tag/v0.3.4)
  to play v11 policies, including `tla-trophies-tau-x2-1000`, or to read old
  PyTorch archives, v11 belief inputs and flat failure ledgers. A v11 run
  cannot resume on 0.4.0.
- For an ongoing graph training run, write an explicit save on 0.3.4 before
  upgrading. Implicit training settings and older checkpoints missing
  `program_depth`, `mlp_mult` or `backbone` require the 0.3.4 reader.
  Resume runs with update-based schedules on their original 0.3.x revision.
- For an Academy game stored with `canonical_replay`, resume it in 0.3.4 and
  make a move to save it in the compact format. If a decision bookmark shows
  an unavailable position, choose a saved position in Replay.

## Python migration

Import the engine directly with `import managym`. Replace `ModelConfig`,
`ObservationConfig` and `ObservationSpace` with `PolicyConfig`,
`DecisionSettings` and `PolicySpace`. Use `Policy.from_config` in place of
`ActorCritic` and `save_policy` and `load_policy` for portable weights.

```python
from pathlib import Path
from manabot.backends.torch.checkpoint import load_policy, save_policy
from manabot.backends.torch.policy import Policy
from manabot.env.decision_settings import DecisionSettings
from manabot.env.match import Match
from manabot.infra.config import MatchConfig
from manabot.policy.config import PolicyConfig
from manabot.policy.rows import PolicySpace

space = PolicySpace(DecisionSettings())
config = PolicyConfig(width=16, heads=2, depth=2)
policy = Policy.from_config(config, space=space)

match = Match(MatchConfig())
path = Path("policy.safetensors")
save_policy(policy, space, path, player_configs=match.to_rust())
loaded, loaded_space = load_policy(path)
```

To score a live decision, call `rows = loaded_space.encode(env)` and then
`loaded.evaluate(loaded.prepare(rows, inference=True))`. Slice the logits
to the number of legal offers before applying softmax. This replaces
`evaluate_observation` and `PolicyInference`.

The 0.4 API contract removes 42 previously deprecated entries, including the
flat observation layouts, batch encoders, memory archives, column helpers
and version constants. The following eight changes affect calls or fields
that were still public without a deprecation warning in 0.3.4.

| Removed parameter or field | Why it went away | Migration |
| --- | --- | --- |
| `CollectionSession.__init__(layout=...)` | Only v11 needed an inference layout. | Create the session with `device`, `seed` and optional `precision`. |
| `RolloutBatch.__init__(layout=...)` | The policy prepares its own inputs. | Omit `layout` when building batches. |
| `RolloutBatch.__init__(observation_needs=...)` | Packed rows need no flat buffer sizes. | Omit `observation_needs`. Pass `clock_readings` by keyword if supplying it. |
| `RolloutBatch.layout` | The batch no longer selects an inference layout. | Use `AdmittedRollout(agent, batch)` to prepare minibatches. |
| `RolloutBatch.observation_needs` | Flat buffer sizing telemetry has no graph equivalent. | Remove metrics based on those sizes. |
| `GameAttempt.decision_memory` | This switch enabled the v11 memory prefix. | Inspect historical prefix settings on 0.3.4. |
| `GameAttempt.observation` | This stored flat encoder limits for replay. | Replay v11 failures on 0.3.4. For graph failures read `scene_settings` and `unreadable_site`. |
| `VectorEnv.step_isolated_into_buffers(recover_capacity=...)` | Buffered steps advance games. Capacity checks happen when reading offers. | Pass `actions` and `active`. Handle `ObservationCapacity` on the policy read. |

Some parameter names stay the same while their types change. Pass a
`PolicySpace` to `open_collector(observation_space, ...)` and a `Policy` to
`collect`, `CollectionSession.scope` and `AdmittedRollout(agent, batch)`.
`ActionRows.observation`, `RolloutBatch.observation_selection` and
`RolloutBatch.next_obs` now hold `PolicyRows`. Pass those rows directly to
`PackedActions.pack` or the policy. Graph failure ledgers keep the serialized
keys `GameAttempt.scene_settings` and `GameAttempt.unreadable_site`.

## Managym and Academy

Register reward, termination and truncation buffers with
`VectorEnv.set_step_outcomes(state)`. Use `PolicySpace.read` for active vector
slots and `PolicySpace.read_pool` for a `RolloutPool`. The two values from
`buffered_call_timings()` measure gameplay and policy reads separately.

Omit `InteractionOffer.choices` and `Command.answers` from `experience-v1`
messages, even when empty. Use `decision_group_command` for grouped choices.

## Training and belief models

Build `SelfPlay` with `policy=PolicyConfig(...)` and
`decisions=DecisionSettings(...)`. Drop `bucketed_shapes` and `live_tokens`.
Run records retain the architecture key `scene`. For kickstarting, provide
a published teacher with matching decision settings and card frames.

Use `LearnerDecisionSchedule` in place of `IterationSchedule`. Count completed
learner decisions for `Kickstart.fade_transitions`, `WsdSchedule.decay_start_transitions`,
`WsdSchedule.decay_transitions` and the `tla_trophy` recipe’s `schedule_transitions`.
Deck schedules and guild curricula also count decisions.

`OpponentHandPredictor` uses the playing policy’s board encoder with independent
weights. To replace a flat `opponent-hand-predictor/v1` save, fit a new predictor
from the original closed-game journals. Deck belief and `manabot belief-learn-demo`
remain available. The v11 embedded-belief wrapper, `manabot belief-demo` and
legacy cross-set readout headers have been removed.
