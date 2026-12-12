# `flat-9set@40902` u502 crash diagnosis (`2e409ff326ed4ede8cfd5c44e11cd67f`)

## Summary

`big_scene_9set_jace_r2/flat-9set@40902` did **not** crash from GPU/training instability or a Scene projection bug. It hit a **reproducible Rust engine hang + OOM (`phase run: exit 137`)** inside `CoupledSearch::visit` ([coupled.rs](file:///Users/jack/.lf/workspaces/manabot-c912e343/7de330-run-big-scene/managym/src/flow/mana/coupled.rs)) during rollout collection at update 501 (right after the u500 checkpoint `save-00000072` was saved).

## R2 Evidence (`doppler run -p loopflow -c prd`)

- `jobs/big_scene_9set_jace_r2/flat-9set@40902/out/state/save-00000072/state.json`: clean checkpoint at `updates=500`, `commit=ab5398067400196722083aefb0516aacb52cf7b8`.
- `jobs/big_scene_9set_jace_r2/flat-9set@40902/out/game-journals/escalations.jsonl`:
  - `10:04:54 UTC`: `{"automatic": true, "event": "escalate", "operation": "collection", "reason": "operation has not returned for 600 seconds"}`.
- `jobs/big_scene_9set_jace_r2/flat-9set@40902/out/game-journals/stacks.txt`:
  - Main thread hung inside `managym/recording.py:2229` -> `self.native.step_isolated_into_buffers(...)`.
- `etude logs --run big_scene_9set_jace_r2/flat-9set@40902`:
  - `phase run: exit 137` (SIGKILL / OOM kill at `10:09:34 UTC`, ~4.5 min after the 600s escalation).
- `jobs/big_scene_9set_jace_r2/flat-9set@40902/out/game-journals/vector-0.snapshot.json`:
  - Out of 256 games, **only Game #61** has an uncommitted in-flight action (`committed=390`, `len(actions)=391`, `seed=184595`, `FIN:22cfacfe7d8a47c49b77594acfd07e15` vs `FIN:370cc459120d4d7d9d13ef302c3fc6d4`).

## Local Reproduction (verified in 5s)

Downloading `vector-0.snapshot.json` and running:

```bash
uv run python -m managym.replay --seconds 5 --allow-changed-runtime /Users/jack/.gemini/antigravity-cli/brain/e4635c30-aa8a-4a0f-8a56-0c7d16101894/scratch/vector-0.snapshot.json
```

returns immediately after 5s with:

```json
{"status": "replay_timeout", "seconds": 5.0}
```

Replaying Game #61 alone via `RecordWalker` hangs right after step 386 (`Turn 30 PostcombatMain`, right after `Ancient Adamantoise` dies and creates 10 Treasure tokens while `Gogo, Master of Mimicry` (`{X}{X}, {T}`) is on the battlefield).

## Rust Stack Trace (`sample` on hanging process)

```
PyEnv::step
 -> Env::step_and_settle
  -> Game::step -> finish_published_choice -> tick -> turn_tick
   -> Game::priority_action_space
    -> Game::legal_activation_announcements (RangeInclusive<i32> X-announcement loop)
     -> Game::activation_payable -> activation_operation_payable -> can_pay_announced_activation
      -> managym_engine::flow::mana::coupled::CoupledSearch::visit
       -> CoupledMemoKey + GameState::clone_with_events
```

## Root Cause

When `legal_activation_announcements` probes unpayable `X` values (e.g., `Gogo, Master of Mimicry`'s `{X}{X}`), the presence of 10 Treasure tokens (`facts.sacrifices = true`, 5-color `ManaChoice` each) combined with a board static/replacement that triggers `CoupledPayment::new` sends the unpayable query into `CoupledSearch::visit`.

In `CoupledSearch::visit` / `expand` / `mana_output` ([coupled.rs](file:///Users/jack/.lf/workspaces/manabot-c912e343/7de330-run-big-scene/managym/src/flow/mana/coupled.rs#L839-L1305)):
- Every 5-color Treasure branches across all 5 colors even when the obligation is purely generic (or when a color choice is indistinguishable for remaining obligations).
- Every failed state clones the full `GameState` into `CoupledMemoKey` inside `self.failed: FastHashSet<CoupledMemoKey>` with no node/memory bound, causing combinatorial blowup (`>600s` stall) and eventual OOM (`exit 137`).

## Resume Caution

Because `save-00000072` (u500) is clean on R2, resuming `flat-9set@40902` from u500 on the current commit (`ab53980674`) without fixing `CoupledSearch` risks re-hitting the exact same FIN Treasure + X-cost hang (and any of the other 3 arms can hit it once FIN enters their pool).
