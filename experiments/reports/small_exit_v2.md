# Fixed Scene ExIt vs. Saved Pure-RL Controls on TLA

> **Status: Not run yet.** The code fixes and this design landed, but no training, probe, or evaluation has happened: hosted Etude Server (`server.etude.gg`) refused or timed out every request from about 16:00 to 16:58 UTC on 2026-12-12, so the Stage 2 probe was never launched and nothing was spent. There are no results below; the question stays open. This experiment fixes the three structural ExIt distillation pathologies diagnosed in [`small_exit`](small_exit.md) (`target_alpha=0.0`, 1:1 unsearched-state self-KL anchoring with zero `tau` pull, and terminal-outcome critic anchoring `outcome_blend=1.0`, on top of the already-landed `SceneRows.turns` end-of-turn fix) and will test `exit-hybrid` and `exit-pure` against the already-saved `u400` anchors and `0h..6h` `pure-rl` controls (`68.55% [65.92, 71.19]` vs. `native-v4`) at equal active time.

## 1. Question & Experimental Design

**Question:** With true end-of-turn Scene rollouts (`SceneRows.turns` fixed) and the three ExIt distillation leaks repaired (`target_alpha=0.0`, unsearched-state self-KL anchors, and `outcome_blend=1.0`), does online Expert Iteration (`exit-hybrid` or `exit-pure`) beat or match continued pure damped-policy self-play (`pure-rl`) at **6 active hours** and comparable dollar cost on compact `w160l8-p4` Scene (`5.78M` params) over closed-deck TLA trophy self-play?

**What changed in `manabot/` before running:**

1. **Pure mirror-descent distillation (`SearchTargetLearning.target_alpha = 0.0`):** `distillation_policy` and `search_target_quality` now default to `alpha=0.0` (`pi_target ∝ pi_prior * exp(Q / target_beta)`), eliminating the `16.7%` per-generation uniform magnet that previously collapsed a `0.97` prior to `0.36` over ~20 generations. Acting search keeps `SearchTeacher.alpha = 0.02`, and the learner's `tau = 0.01259` handles exploration on searched roots.
2. **Unsearched-state self-KL anchoring (`SearchExit.unsearched_anchor_ratio = 1.0`):** Multi-action live decisions that skip search (`prior.max() >= 0.98`, fewer than two retained offers, or gate-skipped `mana_payment` decisions) still spend zero search rollouts, but are collected from completed games as `AnchorTarget` rows and subsampled uniformly up to `1:1` with searched roots into every ExIt batch (`policy_target = prior`, `tau_mask = 0` so reverse-KL to uniform does not erode high-confidence priors, and terminal outcome critic target when `value_coef > 0`).
3. **Terminal-outcome critic anchoring (`SearchTargetLearning.outcome_blend = 1.0`):** `exit-pure`'s critic trains purely on completed-game outcomes `{-1, 0, +1}` across both searched and anchor rows, removing self-bootstrapping drift from shallow `search_V`. (`exit-hybrid` continues to leave critic updates to its interleaved RL step via `value_coef=0.0`.)

**Control, clocks, seeds, and paired deals:**

- **Control & reused artifacts (zero redundant compute):** Reuses the saved `small_exit` `u400` raw anchors (`small_exit/anchor-u400@81001` and `@81002`, `46.29% [42.97, 49.61]` vs. `native-v4`) and the saved `small_exit` hourly `1h..6h` `pure-rl` raw checkpoints (`small_exit/s81001-u400-pure-rl@81001` and `s81002-u400-pure-rl@81002`, climbing to `68.55% [65.92, 71.19]` vs. `native-v4` at `6h`). Only `exit-pure` and `exit-hybrid` are trained.
- **Matching clocks & seeds:** Two independent training seeds (`81001`, `81002`), each forked with fresh Adam (`lr=1.0e-4`, `tau=0.01259`, 5-step warmup) for **6 active hours (`21,600 s`)** on Colab G4 (`colab-g4-s8`, `max_hours=11.9`, `max_attempts=12`, zero RunPod), saving hourly raw milestones (`1h..6h`).
- **Paired held-out evaluation (local M4 Max MLX, `$0`):** Closed-deck TLA trophy deals in `bf16` (`ETUDE_EVAL_WORKERS=1`, `ETUDE_EVAL_DEVICE=mlx`, reading R2 via `doppler run -p loopflow -c prd`), 4 crossed legs per deal:
  - `1h..5h`: `64` deals/seed (`512` games pooled) vs. `native-v4` for both ExIt arms; direct H2H (`exit-hybrid` vs. `pure-rl`, `exit-pure` vs. `pure-rl`, `exit-hybrid` vs. `exit-pure`) at `2h` and `4h`.
  - `6h` endpoint: `128` deals/seed (`1,024` games pooled per pairing) vs. `native-v4` and direct H2H against the saved `6h` `pure-rl` checkpoints (`u1002` / `u1046`).
  - Behavioral & retention diagnostics: `behaviour` rollups (land-drop %, chump attacks/blocks, off-turn casts) plus the 16-game `anchor-u400` uncontested-state (`anchor max_p >= 0.98`) confidence/entropy and critic correlation `r(anchor)` audit.

**Stage 2 throughput gate (`~$0.30` before Stage 3):**

- Run `experiments/small_exit_v2.py --stage probe` on Colab G4 (`64/512`, `128/1024`, `192/1024` streams/forward rows, `auto` rollout mana, all three fixes active) to measure true end-of-turn (~2.7 ply) labels/s, card-vector cache hit rate, split-half agreement, `held_out_q_gain`, `median_top_two_gap_se`, and anchor counts before committing Stage 3.

**Strongest confounds:**

1. **Host packing density vs. saved `pure-rl`:** The saved `small_exit` `pure-rl` controls ran 6-wide (`Resources(vram_gb=6, ram_gb=9, vcpus=2)`) on a single `colab-g4-s8`, whereas Stage 3 launches only the 4 fixed ExIt runs (`2 seeds × 2 arms`) under the same per-run resource request. If the 4 runs occupy an otherwise empty 16-vCPU G4, ExIt could enjoy slightly lower CPU contention than 6-wide `pure-rl`; we will record realized wall/active ratios, GPU utilization, and per-run CU spend alongside active time and inspect whether any active-time edge survives dollar-cost accounting.
2. **Two-seed variance:** Two seeds (`81001`, `81002`) catch gross failures and measure cross-seed consistency, but opposite-sign seeds remain inconclusive without a third seed.
3. **Throughput vs. sample-efficiency trade-off at `u400`:** True end-of-turn (~2.7 ply) search costs roughly `2.5–3×` more per root than the buggy 1-ply rollouts, while `pure-rl` runs `~170 updates/hr` (`~45k games/hr`) on `w160l8-p4`. Even with healthy labels and zero forgetting, `pure-rl` may still outpace ExIt on active wall time at `u400` (a regime where raw RL still gains `+22.3 pp` in 6h).

**Cost cap & expectation:**

- **Cost cap:** **`$10.00` total** (well under `$25.00`): Stage 2 probe cap `$1.50` (expected `~$0.25–$0.35`), Stage 3 4 runs × `$1.80` cap = `$7.20` (expected `~$2.50–$4.50`), Stage 4 local M4 Max MLX evals `$0.00`.
- **Expectation (no pre-set verdict bar):** Fixing `SceneRows.turns`, `target_alpha=0.0`, unsearched anchoring, and `outcome_blend=1.0` should eliminate the `small_exit` collapse — keeping uncontested land drops near `~99%`, live entropy healthy, and `exit-pure` critic correlation near `pure-rl`. Between the two ExIt arms, `exit-hybrid` is our best guess to compete with or beat `pure-rl` at equal active time; final recommendation will weigh endpoint H2H, `native-v4` curves, seed agreement, behavioral health, and realized CU cost together.

## 2. Stage 2 Post-Fix Throughput Probe

*Not run (Etude Server outage, see status).* Local fixture smokes passed for the probe and both Stage 3 arms; they exercise the code path only and say nothing about label quality or throughput.

## 3. Main Results (`1h–6h` vs. `native-v4` & Direct H2H vs. Saved `pure-rl`)

*Not run.*

## 4. Gameplay, Land-Drop Retention & Entropy Health

*Not run.*

## 5. Recommendation & Revisit Triggers

No verdict: there is no data. The best guess is unchanged from the design: with the three fixes, `exit-hybrid` is the arm most likely to match `pure-rl` at equal active time, and `pure-rl` stays the default ExIt-free recipe until the replication says otherwise. The fixes are unit-tested defaults in `manabot/training/` (`target_alpha=0.0`, `unsearched_anchor_ratio=1.0`, `outcome_blend=1.0`), but none has yet been shown to change full-game strength.

**Resume when `server.etude.gg` answers** (`doppler run -p manabot -c prd -- uv run etude status small_exit_v2`):

```bash
doppler run -p manabot -c prd -- uv run etude limit set small_exit_v2 --max-usd 10.00
doppler run -p manabot -c prd -- uv run etude launch experiments/small_exit_v2.py \
  --revision <this branch's HEAD> --stage probe --rent colab-g4-s8
```

Inspect `probe_summary.json`, then launch `--stage train --rent colab-g4-s8` and score locally on the M4 Max (MLX, `ETUDE_EVAL_WORKERS=1`). Check the Colab CU balance first: 44.55 CU with one G4 already rented at the last successful status read, and Stage 3 needs four 6-hour runs.

<details>
<summary>Operational Log &amp; Run Provenance</summary>

- **2026-12-12:** Pre-run design committed alongside the three ExIt fixes (`target_alpha=0.0`, 1:1 unsearched self-KL anchoring with zero `tau` pull, `outcome_blend=1.0`) and unit tests in `tests/training/test_search_exit.py`.
- **2026-12-12:** Offline validation and local fixture smokes passed (probe 10.5 s, `s81001-u400-exit-pure` 7.6 s, `s81001-u400-exit-hybrid` 8.0 s). The saved `small_exit` anchors and hourly `pure-rl` checkpoints were confirmed readable in `r2://manabot/jobs/small_exit`.
- **2026-12-12 16:00–16:58 UTC:** `server.etude.gg` returned `HTTP 503` / `server_request_refused` / `server_request_timeout` (also stalling deliveries for unrelated `big_scene_9set_jace_r2` runs). The `$10.00` limit and the probe launch never succeeded; no `small_exit_v2` runs exist and `$0.00` was spent.

</details>
