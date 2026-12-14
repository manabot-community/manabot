# Post-Plateau Scene ExIt Hybrid vs. Pure-RL Continuation on TLA

*Pre-run design (no scored runs yet). Results will replace this notice after Stage 0, Stage 1, Stage 2, and Stage 3 complete.*

## Question & Pre-Run Design

Starting from our mature, post-plateau Scene champion (`w256l12-p6.2026-12-10@u1500-ema`: 19.6M params at current catalog, trained 76.8M learner decisions / 8.09 active hours on TLA trophy self-play to 75.31% ± 1.60% vs. `native-v4`), does online hybrid Expert Iteration (`exit-hybrid`) beat matched exact-quota pure-RL continuation (`pure-rl`) at **6.0 active hours (`21,600 s`)** and comparable Colab G4 cost on closed-deck TLA trophy self-play — and how does a **1:4 ExIt:RL** cadence compare to **1:1**?

The earlier compact `w160l8-p4` study (`small_exit_v2`) started at `u400` where `pure-rl` was still climbing rapidly (`46.3% → 68.6%` in 6h) and ran out of Colab CU at ~2.1h. That study proved the three `search_exit` distillation defaults (`target_alpha=0.0`, 1:1 unsearched `AnchorTarget` self-KL with `tau_mask=0`, `outcome_blend=1.0`) preserve land drops (`99.8%–99.9%`) and uncontested top-1 agreement (`99.2%`), while `exit-pure`'s critic drifted on ~3k games. We therefore **drop `exit-pure`** and test `exit-hybrid` where pure RL's marginal gain per hour is smaller and critic freshness is protected by exact-quota RL updates.

- **Control & arms (3 arms × 2 independent training seeds `91001`, `91002` = 6 packed runs on Colab G4, zero RunPod):**
  1. `pure-rl` *(control)*: standing `tla-v4` exact-quota damped-policy self-play (`batch_closure="exact-quota"`, `transitions=64`, `streams=256` → 16,384 decisions/update).
  2. `exit-hybrid-1to1`: 1 end-of-turn `flat_mirror` ExIt generation (`worlds=16`, `depth=48`, `turn_horizon=1`, `gate="no_mana_payment"`, `alpha=0.02`, `beta=0.05`, `prior_floor=0.01`, `rollout_mana_payment="auto"`, `search_probability=0.50`, `batch_roots=2048`, `target_alpha=0.0`, `target_beta=0.10`, `outcome_blend=1.0`, `unsearched_anchor_ratio=1.0`, `value_coef=0.0` during distillation) + 1 exact-quota RL step (`hybrid_rl_steps=1`).
  3. `exit-hybrid-1to4`: identical ExIt generation + 4 exact-quota RL steps (`hybrid_rl_steps=4`) to test whether 4× more on-policy critic and RL experience per search generation improves strength at matched active time.
- **Shared starting weights & schedule:** Every run forks from the exact same `w256l12-p6@u1500-ema` weights (`r2://manabot/jobs/tla_scene_big_screen/swiglu-w256l12-p6@40903/out/policies/00001500-ema.safetensors`, `sha256=2bd2fafef222673338866102e8dec5069a5a0ac73143a4226706f8399f75d5c8`) with fresh Adam, 5-minibatch warmup (`1,280` transitions), `ema=0.99` (`ema_warmup=True`, `checkpoint_weights="ema"`), and a shared decision-indexed low-LR plateau (`LearnerDecisionSchedule(transitions=160_000_000)` + `WsdSchedule(peak_lr=3.0e-5, final_lr=3.0e-5)`, `tau_scale=0.00786271`, `tau_power=0.0`) so update-rate differences create zero schedule-clock confound.
- **Matching clock & cost cap:** **6.0 active hours (`21,600 s`)** of collection + learning with hourly EMA checkpoints (`1h..6h`), packed symmetrically on `colab-g4-s8` (`max_hours=11.9`, `11 GiB VRAM / 12 GiB RAM / 2 vCPUs` per run). Hard paid cost cap: **`$15.00` total** (`$1.50` Stage 1 probe + `6 × $2.25` Stage 2 training; expected actual spend `~$6–$8`). All evaluations run locally on M4 Max MLX `bf16` at `$0.00`.
- **Stage 0 search-lift pre-gate (`$0` local M4 Max MLX `bf16`, `ETUDE_EVAL_WORKERS=1`):** Before spending any GPU compute, evaluate the exact `flat_mirror` teacher (`worlds=16`, `turns=1`, `depth=48`, `gate="no_mana_payment"`, `beta=0.05`, `rollout_mana_payment="auto"`) head-to-head against raw sampled `w256l12-p6@u1500-ema` and against `native-v4` on `32` held-out open-deck TLA deals (`208..239`, `128` replay-verified games/pairing). Only proceed to Colab if search delivers a clear positive H2H margin over raw `u1500-ema`.
- **Stage 1 throughput & VRAM probe (exploratory, Colab G4, `~$0.30–$0.50`):** Screen `search_streams / forward_rows` (`64/512`, `128/1024`, `192/1024`) on `w256l12-p6@u1500-ema` to pick the fastest batch size fitting within the `11 GiB` VRAM / `12 GiB` RAM slot budget.
- **Stage 3 held-out scoring (`$0` local M4 Max MLX `bf16`, `ETUDE_EVAL_WORKERS=1`, 4 crossed legs/deal, replay-verified):**
  - Closed-deck TLA trophy deals vs. `native-v4`: `0h` anchor (`160` deals / `640` games), `1h..5h` curves (`64` deals/seed = `512` games pooled), `6h` endpoint (`160` deals/seed = `1,280` games pooled per arm).
  - Direct paired H2H: `2h` and `4h` (`64` deals/seed = `512` games pooled/pairing), `6h` endpoint (`160` deals/seed = `1,280` games pooled/pairing across all 3 pairs, plus each `6h` endpoint vs. `0h` `u1500-ema`).
  - Critic accuracy & gameplay: Real-Game Value Lens (`manabot/eval/value_lens.py`, split-half GapMSE on `128` contested closed-deck roots, parent and self continuations) on `0h` + `6h` endpoints, alongside `CARD_ROLLUPS` (`behaviour` metrics) and uncontested-state retention.
- **Strongest confounds:** (1) All 6 runs fork from one warm parent (`u1500-ema`, seed `40903`) with two independent continuation seeds, so deal CIs measure deal variance conditional on this two-seed cohort; (2) fresh Adam + restarted `ema_warmup` from an EMA-only checkpoint (shared identically by every arm); (3) experience-volume gap (~50M RL decisions for `pure-rl` vs. ~2–8M for `exit-hybrid` in 6h) is the real equal-time trade-off tested by comparing `1:1` and `1:4`; (4) open-deck teacher determinizes the opponent's submitted decklist during training while evaluation is closed-deck policy-only.
- **Pre-run expectation:** If Stage 0 shows a clear search lift on `w256l12-p6@u1500-ema`, `pure-rl` should gain modestly from `u1500-ema` and `exit-hybrid-1to4` is our best guess among the ExIt arms to compete with or beat `pure-rl` by combining search-override policy targets with 4× more exact-quota RL/critic updates per generation than `1:1`. No pre-set switch bar; the recommendation will weigh paired H2H, `native-v4` gain, Value Lens GapMSE, gameplay retention, throughput, and memory together.

## Execution Commands

1. **Stage 0 — `$0` Local M4 Max MLX Search-Lift Pre-Gate:**
   ```sh
   ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx doppler run -p loopflow -c prd -- \
       uv run etude eval experiments/post_plateau_exit.py --source r2://manabot/jobs
   doppler run -p loopflow -c prd -- \
       uv run python experiments/post_plateau_exit.py --summary gate --source r2://manabot/jobs
   ```
2. **Stage 1 — Colab G4 Throughput & VRAM Probe (after Stage 0 passes):**
   ```sh
   doppler run -p manabot -c prd -- \
       uv run etude launch experiments/post_plateau_exit.py --stage probe --rent colab-g4-s8
   ```
3. **Stage 2 — 6h Matched Post-Plateau Training on Colab G4 (using winning probe `--search-streams` / `--forward-rows`):**
   ```sh
   doppler run -p manabot -c prd -- \
       uv run etude launch experiments/post_plateau_exit.py --stage train \
       --search-streams <S> --forward-rows <F> --rent colab-g4-s8
   ```
4. **Stage 3 — `$0` Local M4 Max MLX Scoring + Value Lens (one eval process at a time):**
   ```sh
   ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx doppler run -p loopflow -c prd -- \
       uv run etude eval experiments/post_plateau_exit.py --source r2://manabot/jobs
   ```
