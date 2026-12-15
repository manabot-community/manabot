# Post-Plateau Scene ExIt Hybrid vs. Pure-RL Continuation on TLA

**Keep `pure-rl` as the standing Scene training loop. Online `exit-hybrid` failed to beat either `pure-rl` or the starting `u1500-ema` anchor after six active hours, even after the search teacher passed the pre-gate at 60.94%.** Continuing `w256l12-p6@u1500-ema` with exact-quota `pure-rl` on a flat `3.0e-5` learning rate pushed held-out TLA win rate against `native-v4` from **75.31% `[72.50, 78.28]`** to **79.45% `[77.34, 81.48]`** (paired **+4.14 pp `[+2.03, +6.25]`**, **56.88% `[54.77, 58.91]`** head-to-head over `u1500-ema`). Both repaired hybrid Expert Iteration cadences stalled at the starting policy (**74.53%** for `1:1`, **75.47%** for `1:4` vs. `native-v4`; **51.41%** and **49.77%** H2H vs. `u1500-ema`) and lost decisively head-to-head to `pure-rl` (**43.83% `[41.64, 46.02]`** and **43.75% `[41.72, 45.78]`** across 1,280 games per pairing, matching sign on both seeds).

## 1. What We Tested

Starting from our mature Scene champion (`w256l12-p6.2026-12-10@u1500-ema`, trained 76.8M decisions / 8.09 active hours to 75.31% vs. `native-v4`), does repaired online hybrid Expert Iteration (`exit-hybrid`, with `target_alpha=0.0`, 1:1 unsearched `AnchorTarget` self-KL with `tau_mask=0`, `outcome_blend=1.0`, and true end-of-turn `flat_mirror` rollouts) beat matched exact-quota pure-RL continuation (`pure-rl`) at **6.0 active hours (`21,600 s`)** on closed-deck TLA trophy self-play — and does a **1:4 ExIt:RL** cadence improve over **1:1**?

- **Arms & seeds:** `pure-rl` *(control)*, `exit-hybrid-1to1` (`hybrid_rl_steps=1`), and `exit-hybrid-1to4` (`hybrid_rl_steps=4`), across two independent continuation seeds (`91001`, `91002`), all forked from the exact same `u1500-ema` weights (`sha256=2bd2fafef222673338866102e8dec5069a5a0ac73143a4226706f8399f75d5c8`) with fresh Adam, 5-minibatch warmup (`1,280` transitions), `ema=0.99` (`ema_warmup=True`, `checkpoint_weights="ema"`), and a shared decision-indexed low-LR plateau (`WsdSchedule(peak_lr=3.0e-5, final_lr=3.0e-5)`, `tau_scale=0.00786271`, `tau_power=0.0`).
- **Compute & evaluation:** All six runs packed symmetrically on Colab G4 (`11 GiB` VRAM / `12 GiB` RAM / `2` vCPUs, `max_hours=11.9`, zero RunPod) for **~$9.23** total paid spend (including the Stage 1 probe) against the **$15.00** cap. All **23,296** evaluation games (96 Stage 0 deals + 5,728 Stage 3 deals, 4 crossed legs per deal, 100% replay-verified, zero failures) and Real-Game Value Lens audits ran locally on M4 Max MLX `bf16` at **$0.00**.

## 2. Main Results

### 2.1 Stage 0 Search-Lift Pre-Gate (32 Open-Deck TLA Deals, `$0` MLX `bf16`)

Before spending GPU compute, the exact acting teacher (`flat_mirror`, `worlds=16`, `depth=48`, `turns=1`, `gate="no_mana_payment"`, `beta=0.05`, `rollout_mana_payment="auto"`) cleared the pre-gate decisively on `CONFIRM[:32]` (deals `208..239`, disjoint from Stage 3 deals `0..159`):

| Matchup (32 deals / 128 games each) | Points | Win Rate `[95% CI]` | Mean / p50 / p95 Decision Time |
| --- | ---: | ---: | ---: |
| **`flat_mirror` vs. raw `u1500-ema`** | `78.0 / 128` | **60.94%** `[57.03, 65.62]` | `0.025s / 0.005s / 0.135s` |
| `flat_mirror` vs. `native-v4` | `98.0 / 128` | **76.56%** `[71.09, 82.03]` | `0.025s / 0.004s / 0.160s` |
| raw `u1500-ema` vs. `native-v4` | `88.0 / 128` | **68.75%** `[61.72, 75.02]` | `0.003s / 0.000s / 0.009s` |
| **Paired lift vs. `native-v4`** | — | **+7.81 pp** `[+0.78, +14.84]` | — |

### 2.2 Held-Out Closed-Deck Strength vs. `native-v4` (`0h–6h` Active Time)

All confidence intervals use 10,000 whole-deal bootstrap replicates (4 crossed legs per deal; `160` deals = `640` games at `0h`, `64` deals/seed = `512` games pooled at `1h–5h`, `160` deals/seed = `1,280` games pooled per arm at `6h`):

| Active Time | `pure-rl` *(control)* | `exit-hybrid-1to1` | `exit-hybrid-1to4` |
| --- | ---: | ---: | ---: |
| **0h** (`u1500-ema`, 640g) | **75.31%** `[72.50, 78.28]` | — | — |
| **1h** (512g/arm) | **76.56%** `[73.05, 79.88]`<br>*(s1 77.73 / s2 75.39)* | 72.46% `[68.75, 76.17]`<br>*(s1 73.44 / s2 71.48)* | 72.46% `[68.75, 76.17]`<br>*(s1 73.44 / s2 71.48)* |
| **2h** (512g/arm) | **78.52%** `[75.39, 81.64]`<br>*(s1 78.52 / s2 78.52)* | 71.68% `[68.16, 75.20]`<br>*(s1 74.22 / s2 69.14)* | 71.29% `[67.58, 75.00]`<br>*(s1 71.09 / s2 71.48)* |
| **3h** (512g/arm) | **79.49%** `[76.17, 82.62]`<br>*(s1 78.91 / s2 80.08)* | 72.85% `[69.53, 76.17]`<br>*(s1 73.83 / s2 71.88)* | 73.63% `[70.31, 76.95]`<br>*(s1 72.27 / s2 75.00)* |
| **4h** (512g/arm) | **77.34%** `[74.22, 80.47]`<br>*(s1 75.78 / s2 78.91)* | 70.31% `[66.60, 73.83]`<br>*(s1 71.09 / s2 69.53)* | 72.66% `[69.34, 75.98]`<br>*(s1 73.44 / s2 71.88)* |
| **5h** (512g/arm) | **79.10%** `[75.78, 82.42]`<br>*(s1 77.34 / s2 80.86)* | 73.44% `[70.12, 76.76]`<br>*(s1 73.83 / s2 73.05)* | 72.85% `[69.14, 76.37]`<br>*(s1 71.88 / s2 73.83)* |
| **6h** (1,280g/arm) | **79.45%** `[77.34, 81.48]`<br>*(s1 79.38 / s2 79.53)* | **74.53%** `[72.27, 76.80]`<br>*(s1 73.28 / s2 75.78)* | **75.47%** `[73.28, 77.66]`<br>*(s1 75.94 / s2 75.00)* |
| **Paired Δ vs. `0h` anchor (6h)** | **+4.14 pp** `[+2.03, +6.25]` | −0.78 pp `[−3.05, +1.56]` | +0.16 pp `[−2.03, +2.42]` |
| **Paired Δ vs. `pure-rl` (6h)** | — | **−4.92 pp** `[−7.27, −2.58]` | **−3.98 pp** `[−6.17, −1.72]` |

The identical `1h` cells for the two ExIt arms are a coincidence, not a copy: different checkpoints (`1:1` update 21, `1:4` update 46 on both seeds) happened to score the same 188/256 and 183/256 per seed.

### 2.3 Direct Paired Head-to-Head (`2h`, `4h`, `6h` and `6h` vs. `0h` Anchor)

Both seeds agree in sign on every ExIt vs. `pure-rl` matchup at every hour (`128` paired deals / `512` games pooled at `2h`/`4h`; `320` paired deals / `1,280` games pooled at `6h`):

| Pairing | `2h` (512g) | `4h` (512g) | **`6h` Endpoint (1,280g)** | `6h` Per-Seed (`s91001` / `s91002`, 640g each) |
| --- | ---: | ---: | ---: | --- |
| `exit-hybrid-1to1` vs. `pure-rl` | 44.53% `[41.41, 47.66]` | 43.16% `[40.23, 46.09]` | **43.83%** `[41.64, 46.02]` | `42.81%` `[39.69, 46.09]` · `44.84%` `[41.88, 47.81]` |
| `exit-hybrid-1to4` vs. `pure-rl` | 45.90% `[42.77, 49.02]` | 43.55% `[40.23, 46.88]` | **43.75%** `[41.72, 45.78]` | `43.91%` `[40.94, 46.72]` · `43.59%` `[40.78, 46.41]` |
| `exit-hybrid-1to4` vs. `exit-hybrid-1to1` | 50.59% `[47.27, 53.91]` | 51.56% `[48.44, 54.49]` | **51.41%** `[49.45, 53.44]` | `53.28%` `[50.47, 56.09]` · `49.53%` `[46.56, 52.50]` |
| **`pure-rl` (`6h`) vs. `0h` `u1500-ema`** | — | — | **56.88%** `[54.77, 58.91]` | `57.19%` `[54.37, 60.00]` · `56.56%` `[53.59, 59.54]` |
| `exit-hybrid-1to1` (`6h`) vs. `0h` `u1500-ema` | — | — | 51.41% `[49.38, 53.44]` | `51.88%` `[48.91, 55.00]` · `50.94%` `[48.12, 53.75]` |
| `exit-hybrid-1to4` (`6h`) vs. `0h` `u1500-ema` | — | — | 49.77% `[47.66, 51.88]` | `49.53%` `[46.72, 52.34]` · `50.00%` `[46.88, 53.12]` |

### 2.4 Training Throughput, Scale, and Stability (`0h → 6.0h` Active Time)

| Run | Updates *(ExIt + RL)* | Active s (`Wall h`) | Games | Learner Transitions | Roots / Anchors | `kl_search_to_raw` (`start → last`) | `held_out_q_gain` (`start → last`) | Fallbacks / Underflows | Peak RSS / VRAM |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `s91001 pure-rl` | 3,546 *(0 + 3,546)* | 21,601 (`8.09h`) | 258,500 | 58.10M | — | — | — | `— / 0` | `3.65 / 6.25 GiB` |
| `s91002 pure-rl` | 3,556 *(0 + 3,556)* | 21,603 (`8.10h`) | 260,500 | 58.26M | — | — | — | `— / 0` | `3.62 / 6.35 GiB` |
| `s91001 exit-1to1` | 119 *(60 + 59)* | 21,900 (`6.19h`) | 17,130 | 1.60M | 316.4k / 316.4k | `0.0506 → 0.0318` | `+0.0117 → +0.0068` | `11 / 0` | `3.78 / 6.72 GiB` |
| `s91002 exit-1to1` | 110 *(55 + 55)* | 21,600 (`6.09h`) | 15,570 | 1.49M | 296.3k / 296.3k | `0.0450 → 0.0261` | `+0.0095 → +0.0055` | `13 / 0` | `3.73 / 6.47 GiB` |
| `s91001 exit-1to4` | 266 *(54 + 212)* | 21,688 (`6.22h`) | 27,890 | 4.04M | 284.8k / 284.8k | `0.0423 → 0.0333` | `+0.0092 → +0.0071` | `0 / 0` | `3.80 / 6.56 GiB` |
| `s91002 exit-1to4` | 271 *(55 + 216)* | 21,801 (`6.25h`) | 28,580 | 4.12M | 291.8k / 291.8k | `0.0448 → 0.0418` | `+0.0097 → +0.0093` | `4 / 0` | `3.76 / 6.72 GiB` |

Every run hit its exact 6.0h active-time target cleanly with zero legal underflows and comfortable memory headroom (`<= 3.80 GiB` RSS, `<= 6.72 GiB` VRAM against the `12 / 11 GiB` slot budget).

## 3. Beyond the Numbers: Gameplay, Retention, Critic Calibration, and Causes

### 3.1 Realized Gameplay (`behaviour` Rollups Pooled vs. `native-v4`)

| Policy (Hour, Games) | Turns | Land Drop % | Casts / Game | Early Mana % | Mid Mana % | Chump Attack % | Chump Block % | Off-Turn Cast % | Main 2 Cast % |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `u1500-ema` (`0h`, 640g) | 19.58 | 99.57% | 9.74 | 60.23% | 81.94% | 4.49% | 28.14% | 3.61% | 51.19% |
| `pure-rl` (`1h`, 512g) | 19.81 | 99.34% | 9.75 | 60.28% | 82.19% | 4.69% | 24.32% | 4.53% | 43.94% |
| **`pure-rl` (`6h`, 1,280g)** | 19.32 | 99.30% | 9.51 | 60.55% | 81.98% | **3.45%** | **27.27%** | **4.79%** | **41.95%** |
| `exit-hybrid-1to1` (`1h`, 512g) | 19.62 | 99.82% | 10.00 | 61.44% | 83.13% | 4.38% | 27.65% | 3.59% | **60.84%** |
| **`exit-hybrid-1to1` (`6h`, 1,280g)** | 19.39 | **99.85%** | 9.83 | 59.37% | 82.22% | 4.37% | **30.97%** | 3.44% | **57.79%** |
| `exit-hybrid-1to4` (`1h`, 512g) | 19.92 | 99.57% | 9.78 | 61.47% | 81.99% | 5.18% | 27.68% | 4.39% | 47.31% |
| **`exit-hybrid-1to4` (`6h`, 1,280g)** | 19.39 | **99.91%** | 9.75 | 60.95% | 82.51% | 4.53% | 28.52% | 3.50% | 51.01% |

### 3.2 Uncontested-State Retention & Contested Policy Movement (24 `u1500-ema` Games)

Evaluated on `6,037` identical multi-action `u1500-ema` decisions (`4,194` uncontested `>= 0.98` [69.5%], `1,843` contested):

| Checkpoint | All Ent (`s1 / s2`) | Unc Ent (`s1 / s2`) | Unc `ancTopP` (`s1 / s2`) | Unc Top-1 Agr (`s1 / s2`) | Con Ent (`s1 / s2`) | Con Top-1 Agr (`s1 / s2`) | Critic `r(ancV)` (`s1 / s2`) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `0h u1500-ema` | `0.206` | `0.006` | `0.9989` | `100.00%` | `0.659` | `100.00%` | `1.0000` |
| **`6h pure-rl`** | `0.207 / 0.216` | `0.040 / 0.043` | `0.9724 / 0.9723` | `98.04% / 97.73%` | **`0.586 / 0.611`** | **`72.38% / 69.72%`** | `0.9916 / 0.9842` |
| `6h exit-hybrid-1to1` | `0.238 / 0.236` | `0.055 / 0.054` | `0.9729 / 0.9728` | `98.43% / 98.38%` | `0.656 / 0.651` | `76.23% / 78.13%` | `0.9909 / 0.9888` |
| `6h exit-hybrid-1to4` | `0.231 / 0.228` | `0.044 / 0.046` | **`0.9818 / 0.9772`** | **`99.21% / 98.71%`** | `0.658 / 0.642` | `76.13% / 72.54%` | `0.9934 / 0.9862` |

### 3.3 Real-Game Value Lens Calibration (128 TLA Roots, `0/6,144` Censored Rollouts)

Parent-continuation split-half GapMSE across all six `6h` endpoints (plus candidate self-rollout GapMSE on `s91001`):

| Checkpoint | Parent Overall `gap_mse` (`RMSE pp`) | Parent Contested `15–85%` `gap_mse` (`corr`) | Parent `T8+` `gap_mse` | Parent `miss20%` | Self-Rollout Overall `gap_mse` (`s1`) | Self-Rollout `miss20%` (`s1`) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `0h u1500-ema` | `0.0320` (`17.9`) | `0.0406` (`0.398`) | `0.0306` | `27.3%` | — | — |
| **`6h pure-rl`** (`s1 / s2`) | **`0.0302 / 0.0295`** (`17.4 / 17.2`) | **`0.0396 / 0.0368`** (`0.400 / 0.427`) | **`0.0215 / 0.0227`** | **`26.6% / 24.2%`** | **`0.0373`** (`19.3 pp`) | **`24.2%`** |
| `6h exit-hybrid-1to4` (`s1 / s2`) | `0.0351 / 0.0328` (`18.7 / 18.1`) | `0.0417 / 0.0375` (`0.378 / 0.409`) | `0.0310 / 0.0243` | `29.7% / 28.1%` | `0.0376` (`19.4 pp`) | `27.3%` |
| `6h exit-hybrid-1to1` (`s1 / s2`) | `0.0351 / 0.0334` (`18.7 / 18.3`) | `0.0421 / 0.0392` (`0.367 / 0.374`) | `0.0327 / 0.0309` | `28.1% / 32.0%` | `0.0408` (`20.2 pp`) | `28.1%` |

### 3.4 Why `pure-rl` Won and `exit-hybrid` Stalled

1. **`u1500-ema` was not at a pure-RL ceiling.** Continuing `pure-rl` at flat `3.0e-5` LR processed **258.5k–260.5k games (58.1–58.3M transitions)** in six active hours and kept climbing cleanly: **+4.14 pp** vs. `native-v4` (`75.31% → 79.45%`), **56.88%** H2H over `u1500-ema`, sharper contested decisions (`conEnt 0.659 → 0.586–0.611`), lower chump-attack rate (`4.49% → 3.45%`), higher off-turn instant casting (`3.61% → 4.79%`), and better critic calibration on both seeds (`overall gap_mse 0.0320 → 0.0295–0.0302`, `T8+ 0.0306 → 0.0215–0.0227`).
2. **Distillation mechanics worked, yet absorbing the 1-turn open-deck teacher caused an early dip (`−3` to `−5 pp`) and flat endpoint.** Unlike the old `small_exit` bug, there was zero land-drop collapse (`99.85%–99.91%`), high uncontested retention (`98.4%–99.2%`), high critic correlation (`r = 0.986–0.993`), and genuine convergence toward the teacher (`labels/kl_search_to_raw` fell 37–42% in `1:1`; `override_rate` fell from 7.6–9.2% to 5.8–5.9%). Yet both ExIt arms dropped to `70.3%–72.7%` vs. `native-v4` in hours `1h–4h` before recovering only to `0h` parity (`74.5%–75.5%`). Three concrete signals explain why:
   - **1-turn (`turn_horizon=1`) + open-deck teacher bias vs. closed-deck play:** `exit-hybrid-1to1` immediately spiked Main 2 casting from `51.19% → 60.84%` in hour 1 (`57.79%` at `6h`, while `pure-rl` dropped to `41.95%`), stayed flat/lower on off-turn instant casting (`3.44%–3.50%` vs. `pure-rl` `4.79%`), and rose in chump blocks (`28.14% → 30.97%`). A 1-turn rollout horizon rewards tapping out to grow the board before end-of-turn without seeing the opponent's reply, and open-deck teacher targets can rely on opponent hand information unavailable to the closed-deck student.
   - **14×–38× experience deficit at matched active time:** `1:1` saw only **15.6k–17.1k games** (`1.49M–1.60M` transitions) and `1:4` saw **27.9k–28.6k games** (`4.04M–4.12M` transitions) vs. `pure-rl`'s **258.5k–260.5k games** (`58.1M–58.3M` transitions). Even at `1:4`, one search generation still consumed ~83% of wall time (~208s vs. ~40s for 4 RL updates).
   - **Shared-trunk critic drift under `value_coef=0.0` distillation:** both ExIt arms worsened overall parent Value Lens `gap_mse` on both seeds (`0.0320 → 0.0328–0.0351`) while `pure-rl` improved it (`0.0295–0.0302`). Updating the shared Scene trunk during distillation without updating the value head shifts trunk features underneath the critic, which directly feeds back into search leaf values.
3. **`1:4` vs. `1:1` cadence barely moved the needle.** Adding 4× more RL updates per generation (`212–216` vs. `55–59`) kept uncontested agreement slightly higher (`98.7–99.2%` vs. `98.4%`), avoided the Main 2 cast spike (`51.0%` vs. `57.8%`), and nudged `native-v4` from `74.53% → 75.47%` (`51.41%` H2H, split `53.28% / 49.53%` across seeds), but trailed `pure-rl` by the exact same margin (`43.75%` vs. `43.83%`).

### 3.5 Strongest Confounds & Limits

1. **Single warm parent (`u1500-ema`, seed `40903`):** Both continuation seeds forked from one warm checkpoint; deal CIs capture held-out deal variance conditional on this two-seed cohort, though both seeds agreed in sign on every primary comparison.
2. **Active-time vs. wall-time asymmetry:** Matching `21,600 s` active time gave `pure-rl` `8.09–8.10` running hours (`~1.35×` wall/active from ~590 update/hr checkpoint/logging overhead) vs. `6.09–6.25` running hours (`~1.03×`) for ExIt; however, `pure-rl` already led by `+6.8 to +7.2 pp` at `2h` (`2.6h` wall) and beat ExIt `55.5%–56.8%` H2H at `2h` and `4h`, well before any wall-time gap mattered.
3. **Open-deck search teacher vs. closed-deck student:** The teacher determinized the opponent's known decklist during training while evaluation was closed-deck policy-only. Whether a closed-deck (or 2-turn-horizon) teacher with a much faster/asynchronous search actor would eliminate the early dip remains untested.

## 4. Recommendation & Revisit Triggers

**Keep exact-quota `pure-rl` as the standing Scene training loop; do not replace it with synchronous online `exit-hybrid` (`1:1` or `1:4`).** On `w256l12-p6@u1500-ema`, pure RL still has substantial headroom at `lr=3.0e-5` (`75.31% → 79.45%` vs. `native-v4`, `56.88%` H2H over `u1500-ema` in 6h for `~$1.42`/run on Colab G4), while synchronous ExIt spent 83–95% of its compute on 1-turn open-deck rollouts and finished flat with the starting checkpoint. Keep `flat_mirror` search as an **inference-time** strength multiplier (`+10.9 pp` H2H over raw `u1500-ema` at `25 ms` mean decision time on M4 Max MLX).

**Deferred win:** the `6h` `pure-rl` EMA checkpoints (`s91001` update 3,546: 79.38% vs. `native-v4`, 57.19% H2H over `u1500-ema`; `s91002` update 3,556: 79.53%, 56.56%) are now our strongest Scene policies and should replace `w256l12-p6.2026-12-10@u1500-ema` as the hosted default once published to `policies.manabot.gg`. Continuing the run beyond 6h at flat `3.0e-5` is the cheapest next strength gain (~`$1.42` per 6h seat on Colab G4), and the curve had not flattened.

- **Revisit online ExIt only if** (1) pure-RL continuation genuinely flattens on a much stronger checkpoint (e.g. after `u5000+` / `>200M` decisions where 6h pure RL gains `< 1 pp` H2H over its anchor), **and** (2) search distillation either runs asynchronously on spare workers / offline replay buffers without starving RL experience volume, **or** fixes the `turn_horizon=1` / open-deck teacher mismatch (verified by zero `1h` dip and no Main 2 cast-rate spike when distilling onto a frozen anchor).

---

<details>
<summary>Stage 1 Colab G4 throughput &amp; VRAM probe (exploratory)</summary>

Run `post_plateau_exit/throughput-probe-colab-g4@91001` (`2f17f975a2e24ee4ae225013b3fa7337`, commit `96667bdb0d`, `colab-g4-s8-fecd4e162668`, `~6.72 CU` / `~$0.67`) screened `w256l12-p6@u1500-ema` end-of-turn ExIt cells (`workers=4`, `threads=2`, `bf16`, `rollout_mana_payment="auto"`):

| Search streams / forward rows | Active s (wall s) | Gen/hr | Retained roots (anchors / candidates) | Roots / active-s | Reproducible overrides / s | Held-out Q gain | Split-half agr | Override rate | Search KL | Cache hit (misses) | Peak RSS | Peak VRAM | Fallbacks / New graphs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `64 / 512` | 89.1 (90.5) | 39.8 | 1,553 (1,553 / 10,173) | 17.43 | 1.01 | +0.0089 | 96.01% | 7.73% | 0.0414 | 99.95% (284) | 5.03 GiB | 6.18 GiB | `0 / 0` |
| `128 / 1024` | 152.0 (153.9) | 23.4 | 3,013 (3,013 / 19,721) | 19.82 | 1.09 | +0.0096 | 95.09% | 7.90% | 0.0437 | 99.97% (300) | 4.32 GiB | 6.29 GiB | `0 / 0` |
| **`192 / 1024`** *(selected)* | 208.0 (210.5) | 17.1 | 4,560 (4,560 / 29,261) | **21.92** | **1.21** | +0.0103 | 94.87% | 7.96% | 0.0470 | 99.97% (306) | **4.55 GiB** | **6.58 GiB** | `0 / 0` |

`192/1024` won every throughput metric (`+10.6%` retained roots/active-s and `+11.6%` reproducible overrides/s over `128/1024`) while fitting comfortably inside the `11 GiB` VRAM / `12 GiB` RAM slot budget.

</details>

<details>
<summary>Run IDs, commits, cost accounting, and operational log</summary>

- **Commits:** Stage 0 pre-gate & Stage 1 probe: `96667bdb0d`; Stage 2 training: `6676fb9d70` (fixed `--summary gate` CLI helper only; zero change to training/eval logic); Stage 3 eval: added `role="policy"` to `ANCHOR_CHECKPOINT` so Etude resolved the cross-experiment `tla_scene_big_screen` anchor alongside `post_plateau_exit` lines without changing Stage 0/3 identities.
- **Stage 0 eval runs (R2, `$0.00`):**
  - `u1500-ema-confirm-pre-gate-flat_mirror-vs-raw-edae4beb3f2c` (`32/32`, `0` failed)
  - `u1500-ema-confirm-pre-gate-flat_mirror-vs-heuristic-cec8399fcdcb` (`32/32`, `0` failed)
  - `u1500-ema-confirm-pre-gate-raw-vs-heuristic-236a1df5dac2` (`32/32`, `0` failed)
- **Stage 1 & Stage 2 training runs (Etude Server / Colab G4, settled `~$9.23` of `$15.00` cap, zero active rentals):**
  - `throughput-probe-colab-g4@91001`: `2f17f975a2e24ee4ae225013b3fa7337` (`~6.72 CU` / `~$0.67`, `colab-g4-s8-fecd4e162668`)
  - `s91001-u1500-pure-rl@91001`: `34dddc8473184317b465356981de45ad` (`~14.19 CU` / `~$1.42`)
  - `s91001-u1500-exit-hybrid-1to1@91001`: `80903a13120941cfacfcbd9d2657fb32` (`~14.21 CU` / `~$1.42`)
  - `s91001-u1500-exit-hybrid-1to4@91001`: `d031ffe3538e4134b6d1188d8e006bcd` (`~14.20 CU` / `~$1.42`)
  - `s91002-u1500-pure-rl@91002`: `fa1f27179d224c449d20f49e54c0308f` (`~14.20 CU` / `~$1.42`)
  - `s91002-u1500-exit-hybrid-1to1@91002`: `6e039793dff44dc4b277f195efbebd51` (`~14.19 CU` / `~$1.42`)
  - `s91002-u1500-exit-hybrid-1to4@91002`: `664362b5a6504d79a69c91d7978ded81` (`~14.16 CU` / `~$1.42`)
- **Stage 3 eval shards (R2, `$0.00`, local M4 Max MLX `bf16`, `ETUDE_EVAL_WORKERS=1`, 5,728 / 5,728 deals, 0 failed):** `post-plateau-exit-0h-anchor-native-agents-v1` (`160`), `1h/3h/5h-s{91001,91002}` (`192` each), `2h/4h-s{91001,91002}` (`384` each), `6h-{native,h2h,anchor}-s{91001,91002}` (`480` each).
- **Operational log:**
  - `2026-12-14`: Stage 1 queued at `17:06 UTC`; Colab G4 initially returned `HTTP 503` until `18:20 UTC`, when `colab-g4-s8-fecd4e162668` was acquired. Stage 1 completed in 11m and all 6 Stage 2 runs launched symmetrically on that machine at `18:39 UTC`. At the `22:45 UTC` Colab lease boundary, all 6 runs rolled over cleanly via checkpoint resume (attempt 3 of 12) onto `colab-g4-s8-12b54eba22ff` and finished 6.0 active hours by `2026-12-15 03:42 UTC`, with `colab-g4-s8-12b54eba22ff` terminating cleanly after completion.
  - `2026-12-15`: Added `role="policy"` to `ANCHOR_CHECKPOINT` in `experiments/post_plateau_exit.py` after `etude eval` raised `policy_not_found` for the cross-experiment `tla_scene_big_screen` anchor once `post_plateau_exit` training lines existed; Stage 0 match identities were unchanged and all 5,728 Stage 3 deals completed with zero failures in 57m53s.

</details>
