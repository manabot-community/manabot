# v0.4.0

<!-- loopflow:release-notes=narrative;gate=safe -->

This minor release makes the graph/program policy input and policy architecture the sole architecture across `managym` and `manabot`, deletes the deprecated policy input v11 / flat observation stack, removes live `Scene` naming qualifiers, and drops all `0.3.x` compatibility layers scheduled for `0.4.0`.

## Single graph/program policy input and steady-state `manabot` API

`managym` and `manabot` now have one policy input (the native viewer-safe graph of nodes, typed edges, card rules programs, and offered actions) and one policy architecture (Transformer or GRU card-program encoder over packed graph attention and edge message passing). Live `Scene` module, class, and function prefixes are replaced with steady-state names while serialized checkpoint keys (`"policy_input": "scene"`, parameter names, `writer_catalog`, and `GameAttempt.scene_settings`) remain unchanged.

- **Steady-state published modules:** Publish `manabot.policy.config.PolicyConfig`, `manabot.env.decision_settings.DecisionSettings`, `manabot.policy.rows.PolicySpace`, `manabot.backends.torch.policy.Policy`, and `manabot.backends.torch.checkpoint.{load_policy, save_policy}` alongside the surviving `manabot` library modules.
- **Retired policy input v11 and flat-layout stack:** Removed `manabot.env.observation`, `manabot.env.memory_store`, `manabot.env.decision_memory`, `manabot.env.shared_effects`, `manabot.backends.torch.bot` (`evaluate_observation`), `manabot.model.{architecture, interface, writer_catalog}`, `manabot.managym` (use `import managym`), `ObservationConfig`, `ModelConfig`, `UnsupportedPolicyInput`, `PolicyInputVersion`, `POLICY_INPUT_VERSION`, `ActorCritic`, `PolicyInference`, `load_checkpoint`, `save_checkpoint`, `stabilized_w384l8`, and the v11 embedded-belief wrapper (`BeliefRows`, `BeliefCheckpointBinding`, `Manabot`, `ManabotPlayer`, and `manabot belief-demo`). `manabot belief-learn-demo`, deck belief, and `OpponentHandPredictor` (rebased onto `Policy` and `PolicyConfig`) remain available.
- **Single-path checkpoint admission:** Hosted default checkpoints (such as `w256l12-p6.2026-12-10@u1500-ema`) and explicit `0.3.x` graph checkpoints load directly on PyTorch and Apple Silicon MLX with no conversion. Any v11 checkpoint (`.safetensors` without `"policy_input": "scene"` or legacy `.pt`), implicit `0.3.x` training save, or pre-`scene-backbone` checkpoint missing explicit `program_depth`/`mlp_mult`/`backbone` fields is refused with `UnsupportedPolicy` or `ValueError` naming [`v0.3.4`](https://github.com/manabot-community/manabot/releases/tag/v0.3.4) as the last compatible reader. Checkpoints requiring v11 belief input (`belief_schema_identity` / `belief_content_manifest_identity`) are likewise refused.

Hand prediction uses the same board encoder as the playing policy with independent weights. For flat `opponent-hand-predictor/v1` saves, use v0.3.4 to read the old weights or fit a new predictor on 0.4.0 from the original closed-game journals.

### Quick migration example

```python
from pathlib import Path
import managym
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

## Removed `managym`, protocol, and training compatibility layers

- **Removed v11 flat-layout `managym` bindings:** Removed `ObservationLimits`, `ObservationLayout`, `observation_layout`, `ObservationBatch`, `encode_observation_batch`, `ObservationRead`, `ObservationValueLayout`, `ObservationColumnLayout`, `ObservationArrayLayout`, `record_vocabulary`, `decision_memory_names`, `unrepresentable_state`, `VectorEnv.{step_observation_batch, set_observation_layout, observation_rows, observations_for_players, decision_memory_cursors, decision_memory_counts}`, and `RolloutPool.{set_observation_layout, encode_active_batch, step_active_batch}`. Register buffered outcomes with `VectorEnv.set_step_outcomes(state)`. Viewer observations and opt-in decision memory remain available. `buffered_call_timings()` reports gameplay time and explicit policy read time separately.
- **Cleaned up `experience-v1` wire schema and Academy replay records:** Removed unused compound-choice schema types (`ChoiceStep`, `CandidateSource`, `ChoiceAnswer`, `Candidate`, `CandidateValue`) from `managym/src/experience.rs`, `managym/experience.py`, `academy/ui/src/lib/types.ts`, and `protocol/experience-v1.schema.json`, and removed legacy canonical replay record fallbacks in `managym/academy/attempts.py` and `academy/ui/src/lib/replay.svelte.ts`.
- **Removed update-indexed training schedules and legacy training shims:** Removed `IterationSchedule`, `Kickstart.fade_updates`, `WsdSchedule.{decay_start_update, decay_updates}`, update-indexed `DeckSchedule` / `guild_curriculum` / `tla_trophy` schedule options (use decision-indexed `LearnerDecisionSchedule`, `fade_transitions`, `decay_start_transitions`, `decay_transitions`, and `schedule_transitions`), implicit `0.3.x` training saves, `bucketed_shapes`/`live_tokens` execution-shape parameters, `SelfPlay` legacy execution-shape fields, the `Scene` v11 model companion shim, and legacy cross-set deck-hypothesis readout headers.

Build `SelfPlay` with `policy=PolicyConfig(...)` and `decisions=DecisionSettings(...)`.
Run records retain the serialized architecture key `scene`. Resume older runs
with implicit settings or update schedules on their original 0.3.x revision.
For kickstarting, provide a published teacher with matching decision settings
and card frames.

## Public API rollover (`0.4` line)

`tests/public_api.json` advances to `"line": "0.4"`. In addition to removing the APIs deprecated in `0.3.4`, the following non-deprecated v11 transition fields and parameters are removed on `0.4.0`:

| Removed symbol / parameter | Reason | Migration |
| --- | --- | --- |
| `VectorEnv.step_isolated_into_buffers(recover_capacity=...)` | Buffered steps no longer encode observations | Pass actions and the active mask. Handle `ObservationCapacity` when reading policy offers. |
| `GameAttempt.observation` | Carried v11 `ObservationConfig` on v11 failure attempts | Read v11 failure ledgers on `v0.3.4`; surviving attempts carry `GameAttempt.scene_settings` (`DecisionSettings`) |
| `GameAttempt.decision_memory` | Recorded v11 decision-memory enablement | Read v11 failure ledgers on `v0.3.4` |
| `CollectionSession.__init__(layout=...)` | Selected v11 `InferenceLayout` | Drop `layout=`; policies have a single preparation layout |
| `RolloutBatch.observation_needs` | Carried v11 host bucket-need telemetry | Drop reads of `observation_needs` |
| `RolloutBatch.layout` | Carried v11 `InferenceLayout` | Drop reads of `layout` |

Published signatures whose argument or attribute types move from v11 types to the steady-state types without changing parameter names:

- `open_collector(observation_space, ...)`: takes `PolicySpace` (previously `ObservationSpace`).
- `AdmittedRollout(agent, batch)`: takes `Policy` (previously `ActorCritic`).
- `ActionRows.observation` and `RolloutBatch.observation_selection`: hold `PolicyRows` (previously `ObservationSelection`).

`GameAttempt.scene_settings` and `GameAttempt.unreadable_site` keep their serialized field names so `0.3.x` graph failure ledgers validate directly on `0.4.0`.

## Upgrade and compatibility notes

- **Upgrading from `0.3.x`:** If you need to load v11 checkpoints, read v11 `.pt` files, resume implicit `0.3.x` training saves, inspect v11 `GameAttempt` ledgers, or migrate off `0.3.x` deprecation warnings step-by-step, stay on [`v0.3.4`](https://github.com/manabot-community/manabot/releases/tag/v0.3.4). Active `0.3.x` graph training runs that will continue across the cutover must write an explicit save on `0.3.4`.
- **Dependencies:** `manabot==0.4.0` requires `managym==0.4.0`.
