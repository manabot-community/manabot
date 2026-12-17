# Scene `V(s)` Calibration Screen: `filter_scope=actor`, WDL (3-bin), and HL-Gauss

**Keep standing Scene defaults (`filter_scope="actor_critic"` with linear scalar MSE). None of the four challengers beat `control` on either Real-Game Value Lens calibration or held-out TLA playing strength at equal active training time (`3.0h`).** At matched 3.0h compute on shared Colab G4, `control` reached **65.62% `[60.55, 70.70]`** against `native-v4` (`1,573` updates / `25.77M` learner transitions), beat every challenger decisively in direct paired head-to-head (**56.6%–57.8%** across 64 deals / 256 games per pairing, every 95% CI excluding parity), and achieved the lowest split-half Value Lens `gap_mse` overall (**`0.0295 ± 0.0053`**, `17.2 pp` RMSE, Brier `0.1363`) and on contested boards (**`0.0197 ± 0.0059`**, `r = 0.676`).

Two distinct mechanisms explain why all four challengers lost — and point to two specific follow-ups worth keeping open:
1. **Unscaled 21-bin HL-Gauss cross-entropy flooded the shared global gradient clip:** at identical update rate (`1,575` vs. `1,573` updates), `critic-hl-gauss-filtered` ran with a **6.3×–8.3× larger pre-clip global gradient norm** (`7.07 → 6.69` vs. `control` `1.13 → 0.80`) and **3.4×–3.9× larger top-trunk gradients (`blocks_11`)**, starving actor updates inside Scene's shared `0.267` clip (`early KL 0.0040` vs. `0.0077`) and costing **−6.64 pp** vs. `native-v4` and **43.36% `[38.67, 48.05]`** H2H against `control`.
2. **`filter_scope="actor"` quadrupled optimizer steps per update (`64` vs. `16`), halving self-play volume:** keeping `minibatch_rows=256` across 100% of rows slowed the learning phase **3.5×** (`10.6s` vs. `3.0s`) and cut 3.0h experience to `11.4M–11.7M` transitions (`695–713` updates). At **equal learner decisions (`~11.4M–12.3M`)**, all three `actor`-only arms edged out `control@u751` by **+2.3 to +3.1 pp H2H** (`52.34%–53.12%`, CIs spanning 50%), and **`critic-wdl`** kept pre-clip gradient norms *smaller* than `control` (`0.46–0.62`), avoided scalar over-optimism drift, and recorded the lowest overall 10-bin ECE of all seven scored checkpoints (**`4.0 pp`** self-rollout vs. `6.4 pp` for `control@u751` and `6.5 pp` for `control@3h`).

## 1. What We Tested

On standing Scene `W256L12_P6` (19.25M parameters, RMSNorm + SwiGLU, 6-layer rotary Transformer program encoder, `card_frames=False`) trained from scratch on closed-deck TLA trophy self-play (`tla-v4`: `exact-quota`, `transitions=64`, `256` streams = `16,384` decisions/update, `160M`-decision schedule, `advantage_quantile=0.75`, `min_advantage=0.01`, `tau_scale=0.1`, `minibatch_rows=256`, `epochs=1`, `logit_z_loss=1e-4`, `ema=0.99` with warmup, EMA checkpoints), does removing critic advantage-censoring (`filter_scope="actor"`, supervising the critic on 100% of collected decisions instead of the top ~25% by `|advantage|`) and/or replacing the linear scalar MSE head with a bounded distributional critic (**3-bin WDL** via `categorical_value_loss` or **21-bin HL-Gauss**, `sigma_ratio=0.75`, centers over `[-1, +1]`) improve Real-Game Value Lens calibration and held-out playing strength?

| Arm | `filter_scope` | Critic rows / upd | Value head | Critic loss | What it isolates |
| --- | --- | ---: | --- | --- | --- |
| `control` | `actor_critic` | ~25% (`~4,096`) | Scalar (`1`) | MSE on `[-1, +1]` | Standing `tla-v4` Scene baseline |
| `critic-all-rows` | `actor` | 100% (`16,384`) | Scalar (`1`) | MSE on `[-1, +1]` | Removing critic advantage-censoring alone |
| `critic-wdl` | `actor` | 100% (`16,384`) | 3-bin WDL (`3`) | Categorical CE vs. `categorical_lambda_returns` | WDL vs. scalar MSE on 100% critic rows |
| `critic-hl-gauss-filtered` | `actor_critic` | ~25% (`~4,096`) | 21-bin HL-Gauss (`21`) | Cross-entropy vs. Gaussian-smoothed TD(`λ`) | HL-Gauss alone at ~1.0× control speed |
| `critic-hl-gauss` | `actor` | 100% (`16,384`) | 21-bin HL-Gauss (`21`) | Cross-entropy vs. Gaussian-smoothed TD(`λ`) | HL-Gauss + 100% critic rows interaction |

- **Compute & cost:** All five arms (shared seed `84201`, `3.0` active hours = `10,800 s`, checkpointing every `0.5h`) packed concurrently onto one Colab G4 (`colab-g4-s8-a50ef13e463e`, zero RunPod) for **~$3.62** total against the **$15.00** cap (`$0.72–$0.73`/arm).
- **Evaluation (`$0.00` local M4 Max MLX `bf16`):** `1,856` closed-deck TLA deals (`7,424` games, zero failed/invalid rows) across `1h`/`2h`/`3h` and equal-decision checkpoints (`u751` `control` at `12.30M` transitions and `u754` `critic-hl-gauss-filtered` at `12.35M`, closest `0.5h`-grid match to the `actor`-only arms' `11.39M–11.68M`), plus 13 Real-Game Value Lens audits (`128` shared held-out TLA roots captured from `control@3h`, `pilot=16`, `half=16`, `0/6,144` censored rollouts per run) under both parent continuations and candidate self-rollouts.

## 2. Main Results

### 2.1 Held-Out Closed-Deck Strength vs. `native-v4` (`64` Deals / `256` Games per Cell)

All 95% confidence intervals use 10,000 whole-deal bootstrap replicates (4 crossed legs per deal):

| Arm | `1h` Active | `1.5h` *(Eq-Dec)* | `2h` Active | **`3h` Endpoint** | Paired Δ vs. `control` (`3h`) | Paired Δ vs. `control` (`1.5h` Eq-Dec) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| **`control`** | **43.36%** `[39.06, 47.66]` | **50.39%** `[45.31, 55.47]` | **58.98%** `[53.90, 64.45]` | **65.62%** `[60.55, 70.70]` | — | — |
| `critic-hl-gauss-filtered` | 28.91% `[23.44, 34.38]` | 39.45% `[33.59, 45.31]` | 46.48% `[40.23, 52.34]` | 58.98% `[53.52, 64.45]` | **−6.64 pp** `[−12.50, −1.17]` | **−10.94 pp** `[−17.58, −4.30]` |
| `critic-all-rows` | 38.28% `[32.42, 43.75]` | — | 48.44% `[43.36, 53.52]` | 54.69% `[49.22, 59.77]` | **−10.94 pp** `[−16.80, −5.08]` | +4.30 pp `[−1.56, +9.77]` |
| `critic-hl-gauss` | 31.25% `[25.78, 36.33]` | — | 49.61% `[43.75, 55.08]` | 51.95% `[46.88, 57.03]` | **−13.67 pp** `[−19.53, −7.81]` | +1.56 pp `[−3.91, +7.03]` |
| `critic-wdl` | 39.84% `[33.98, 45.70]` | — | 47.66% `[42.19, 53.12]` | 51.17% `[45.70, 56.25]` | **−14.45 pp** `[−21.48, −7.81]` | +0.78 pp `[−5.08, +6.64]` |

### 2.2 Direct Paired Head-to-Head (`64` Deals / `256` Games per Pairing)

| Pairing | `3h` Equal Active Time | Equal Learner Decisions (`~11.4M–12.3M`) |
| --- | ---: | ---: |
| `critic-hl-gauss-filtered` vs. `control` | **43.36%** `[38.67, 48.05]` | — |
| `critic-all-rows` vs. `control` | **42.97%** `[37.89, 47.66]` | 52.73% `[47.66, 57.81]` |
| `critic-wdl` vs. `control` | **42.97%** `[38.67, 47.27]` | 52.34% `[47.66, 57.03]` |
| `critic-hl-gauss` vs. `control` | **42.19%** `[37.89, 46.48]` | 53.12% `[48.44, 57.81]` |
| `critic-hl-gauss` vs. `critic-hl-gauss-filtered` | 45.31% `[40.62, 50.00]` | **58.20%** `[53.52, 62.89]` |
| `critic-hl-gauss` vs. `critic-all-rows` | 50.39% `[45.70, 55.47]` | — |
| `critic-wdl` vs. `critic-all-rows` | 49.22% `[44.14, 54.30]` | — |
| `critic-hl-gauss` vs. `critic-wdl` | 47.66% `[42.19, 53.12]` | — |

At `3.0h` active time, `control` beats every challenger by **+6.6 to +7.8 pp** in direct H2H with every 95% CI cleanly away from 50%. Among the three `actor`-only arms (`critic-all-rows`, `critic-wdl`, `critic-hl-gauss`), pairwise H2H is dead parity (`47.7%–50.4%`), and all three nudge ahead of `control@u751` by `+2.3` to `+3.1 pp` at equal decisions (with ~6% fewer decisions, `11.4–11.7M` vs. `12.30M`, but ~3.7× more AdamW steps).

### 2.3 Real-Game Value Lens Calibration (`128` TLA Roots, `0/6,144` Censored Rollouts)

Bias is reported as `outcome − prediction` (`bias_pp < 0` means the critic is **over-optimistic**). Parent continuations replay all checkpoints against the fixed `control@3h` root-pack rollouts; self-rollout continuations replay both scoring halves with each candidate (`control@3h` is the parent, so its parent and self rows are identical).

#### Overall (`n = 128`) and Contested `15–85%` (`n = 50`)

| Checkpoint | Clock | Parent Overall `gap_mse` (Brier / ECE / Bias / `r`) | Parent Contested `gap_mse` (Brier / ECE / Bias / `r`) | Self Overall `gap_mse` (Brier / ECE / Bias / `r`) | Self Contested `gap_mse` (Brier / ECE / Bias / `r`) |
| --- | --- | --- | --- | --- | --- |
| **`control` (`3h`, `u1573`)** | 25.8M | **`0.0295 ± 0.0053`** (`0.1363` / `6.5` / `−1.3` / **`0.887`**) | **`0.0197 ± 0.0059`** (`0.2274` / `6.4` / `−4.1` / **`0.676`**) | **`0.0295 ± 0.0053`** (`0.1363` / `6.5` / `−1.3` / **`0.887`**) | **`0.0197 ± 0.0059`** (`0.2274` / `6.4` / `−4.1` / **`0.676`**) |
| `critic-hl-gauss-filtered` (`3h`, `u1575`) | 25.8M | `0.0333 ± 0.0051` (`0.1401` / `9.2` / `−1.5` / `0.880`) | `0.0257 ± 0.0068` (`0.2334` / `6.7` / `−5.2` / `0.603`) | `0.0377 ± 0.0070` (`0.1451` / `7.2` / `−2.0` / `0.863`) | `0.0365 ± 0.0108` (`0.2444` / `8.7` / `−4.3` / `0.453`) |
| `control` (`1.5h`, `u751`) | 12.3M | `0.0381 ± 0.0068` (`0.1449` / `7.1` / `−2.7` / `0.855`) | `0.0234 ± 0.0063` (`0.2311` / `7.5` / `−5.6` / `0.645`) | `0.0424 ± 0.0084` (`0.1525` / `6.4` / `−3.6` / `0.838`) | `0.0354 ± 0.0094` (`0.2367` / `9.2` / `−4.9` / `0.548`) |
| `critic-hl-gauss-filtered` (`1.5h`, `u754`) | 12.4M | `0.0398 ± 0.0059` (`0.1465` / `9.0` / `−1.5` / `0.857`) | `0.0201 ± 0.0054` (`0.2278` / **`5.7`** / `−4.7` / `0.680`) | `0.0382 ± 0.0064` (`0.1496` / `8.1` / `−3.1` / `0.864`) | `0.0318 ± 0.0069` (`0.2271` / **`6.1`** / `−5.7` / `0.644`) |
| `critic-all-rows` (`3h`, `u704`) | 11.5M | `0.0396 ± 0.0078` (`0.1464` / `9.0` / **`−7.3`** / `0.859`) | `0.0361 ± 0.0081` (`0.2438` / `12.8` / **`−12.3`** / `0.646`) | `0.0412 ± 0.0095` (`0.1531` / `8.6` / **`−7.6`** / `0.852`) | `0.0430 ± 0.0137` (`0.2455` / `13.4` / **`−11.6`** / `0.600`) |
| `critic-wdl` (`3h`, `u713`) | 11.7M | `0.0379 ± 0.0087` (`0.1447` / **`5.3`** / `−3.5` / `0.847`) | `0.0260 ± 0.0072` (`0.2337` / `7.9` / `−5.2` / `0.642`) | `0.0419 ± 0.0093` (`0.1489` / **`4.0`** / `−2.9` / `0.834`) | `0.0382 ± 0.0078` (`0.2316` / `8.3` / **`−3.0`** / `0.601`) |
| `critic-hl-gauss` (`3h`, `u695`) | 11.4M | `0.0367 ± 0.0074` (`0.1435` / `6.1` / `−2.7` / `0.853`) | `0.0268 ± 0.0074` (`0.2345` / `7.4` / `−6.1` / `0.637`) | `0.0439 ± 0.0087` (`0.1531` / `6.7` / `−3.9` / `0.826`) | `0.0524 ± 0.0151` (`0.2448` / `11.8` / `−5.7` / `0.463`) |

#### Phase Breakdown (`gap_mse` under Candidate Self-Rollouts; `n` in Parentheses)

| Checkpoint | Contested Mid `T2–7` (`31`) | Contested Late `T6+` (`23`) | `T0–1` (`7`) | `T2–4` (`22`) | `T5–7` (`51`) | `T8+` (`48`) | Overall `miss20%` / `flip%` |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **`control` (`3h`, `u1573`)** | **`0.0135`** | **`0.0364`** | **`0.0123`** | **`0.0160`** | `0.0346` | **`0.0328`** | `26.6% / 2.3%` |
| `critic-hl-gauss-filtered` (`3h`, `u1575`) | `0.0242` | `0.0645` | `0.0187` | `0.0255` | **`0.0320`** | `0.0521` | `28.1% / 2.3%` |
| `control` (`1.5h`, `u751`) | `0.0265` | `0.0556` | `0.0202` | `0.0284` | `0.0399` | `0.0546` | `24.2% / 3.1%` |
| `critic-hl-gauss-filtered` (`1.5h`, `u754`) | `0.0245` | `0.0424` | `0.0214` | `0.0292` | `0.0323` | `0.0510` | `33.6% / 1.6%` |
| `critic-all-rows` (`3h`, `u704`) | `0.0411` | `0.0623` | `0.0256` | `0.0340` | `0.0379` | `0.0503` | **`21.1%`** `/ 3.1%` |
| `critic-wdl` (`3h`, `u713`) | `0.0270` | `0.0547` | `0.0383` | `0.0253` | `0.0369` | `0.0555` | `24.2% / 3.9%` |
| `critic-hl-gauss` (`3h`, `u695`) | `0.0349` | `0.0796` | `0.0415` | `0.0287` | `0.0333` | `0.0624` | `28.1% / 3.1%` |

### 2.4 Training Throughput, Gradient Norms, and Stability (`0h → 3.0h` Active Time)

| Arm | Updates | Learner Trans | AdamW Steps (`/upd`) | Games | `t_col / t_lrn` (`u50–150`) | `vloss` (`early → final`) | `gnorm_pre` (`early → final`) | `gnorm_val / gnorm_act / blk11` (`early`) | `early KL / clip` | `pmean / tmean` (`final`) | Peak VRAM |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- | --- | --- | ---: |
| `control` | `1,573` | `25.77M` | `25,142` (`16`) | `129,226` | `4.25s / 2.98s` | `0.068 → 0.051` | `1.13 → 0.80` | `0.77 / 0.053 / 0.038` | `0.0077 / 0.083` | `+0.036 / +0.038` | `7.53 GB` |
| `critic-hl-gauss-filtered` | `1,575` | `25.80M` | `25,122` (`16`) | `128,315` | `4.27s / 2.95s` | `2.246 → 2.097` | **`7.07 → 6.69`** | **`2.08`** `/ 0.052 /` **`0.147`** | **`0.0040 / 0.046`** | `+0.042 / +0.043` | `6.93 GB` |
| `critic-all-rows` | `704` | `11.53M` | `45,056` (`64`) | `59,873` | `4.97s / 10.56s` | `0.030 → 0.023` | `0.62 → 0.84` | `0.41 / 0.106 / 0.024` | `0.0116 / 0.099` | **`+0.257 / +0.252`** | `9.44 GB` |
| `critic-wdl` | `713` | `11.68M` | `45,632` (`64`) | `63,833` | `4.61s / 10.56s` | `0.474 → 0.390` | **`0.46 → 0.62`** | **`0.20`** `/ 0.104 / 0.020` | `0.0112 / 0.093` | `+0.114 / +0.117` | `8.35 GB` |
| `critic-hl-gauss` | `695` | `11.39M` | `44,480` (`64`) | `63,425` | `4.55s / 10.54s` | `1.763 → 1.700` | **`6.93 → 4.69`** | **`1.45`** `/ 0.108 /` **`0.147`** | `0.0071 / 0.071` | `+0.116 / +0.115` | `7.20 GB` |

Every run hit its exact 3.0h active-time target cleanly with post-clip global gradient norm clamped to `0.2670` and zero NaNs or OOMs inside the `10 GiB` VRAM slot budget.

## 3. Beyond the Numbers: Gameplay, Causes, and Limits

### 3.1 Realized Gameplay (`behaviour` Rollups vs. `native-v4`, `256` Games Each)

| Checkpoint | Turns | Land Drop % | Casts / Game | Early Mana % | Mid Mana % | Chump Attack % | Chump Block % | Off-Turn Cast % | Main 2 Cast % |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **`control` (`3h`, `u1573`)** | `20.07` | `99.70%` | `10.04` | `53.70%` | `82.24%` | **`4.87%`** | **`20.50%`** | `3.15%` | `45.85%` |
| `critic-hl-gauss-filtered` (`3h`, `u1575`) | `20.45` | `99.51%` | `10.21` | `53.16%` | `83.32%` | `7.48%` | `23.26%` | `4.44%` | `42.43%` |
| `control` (`1.5h`, `u751`) | `20.81` | `99.90%` | `10.32` | `53.87%` | `82.23%` | `8.45%` | `24.28%` | `4.62%` | `44.24%` |
| `critic-hl-gauss-filtered` (`1.5h`, `u754`) | `20.29` | `99.50%` | `10.04` | `52.61%` | `80.21%` | `11.49%` | `33.87%` | `5.76%` | `33.40%` |
| `critic-all-rows` (`3h`, `u704`) | `20.94` | `99.90%` | `10.66` | `56.69%` | `82.56%` | `8.56%` | `22.70%` | `2.97%` | `47.06%` |
| `critic-wdl` (`3h`, `u713`) | `20.27` | `100.00%` | `10.27` | `55.44%` | `82.60%` | `8.04%` | `24.10%` | `3.73%` | `48.06%` |
| `critic-hl-gauss` (`3h`, `u695`) | `20.07` | `99.80%` | `9.92` | `52.53%` | `81.33%` | `9.44%` | `20.20%` | `4.77%` | **`22.18%`** |

None of the value-head changes broke land drops (`99.5%–100.0%`) or mid-game mana efficiency (`80.2%–83.3%`). The playing-strength gap shows up directly in combat discipline: `control@3h` cut chump-attack rate to **4.87%** and chump-block rate to **20.50%**, whereas `critic-hl-gauss-filtered@3h` remained stuck near `1.5h` combat quality (**7.48%** chump attacks, **23.26%** chump blocks; at `1.5h` it was still at **11.49%** / **33.87%**), and `critic-hl-gauss` dropped Main 2 casting to **22.18%**.

### 3.2 Root Causes

1. **Unscaled 21-bin HL-Gauss cross-entropy (`value_weight = 1.0`) starved actor updates inside global gradient clipping.** `minibatch_objective` adds `policy_loss + value_loss` directly without head-specific rescaling. Replacing scalar MSE (`vloss ~ 0.051`) with 21-bin cross-entropy (`vloss ~ 2.10`) pushed `gnorm_pre` from `1.13 → 0.80` (`control`) up to **`7.07 → 6.69`** (`critic-hl-gauss-filtered`, **6.3×–8.3× larger**) and inflated top-trunk `blocks_11` gradients **3.4×–3.9×** (`0.147–0.155` vs. `0.038–0.045`), while the actor readout gradient (`gnorm_act`) stayed unchanged (`0.052` vs. `0.053`). Because Scene applies a single global clip (`0.2670`), effective actor gradient scaling collapsed from `~0.24×` to `~0.038×` — directly halving early `collection_kl` (`0.0040` vs. `0.0077`) and `clip_fraction` (`0.046` vs. `0.083`), putting `critic-hl-gauss-filtered` **−14.45 pp** behind at `1h` (`28.91%` vs. `43.36%`) and **−6.64 pp** behind at `3h`. Notably, `critic-hl-gauss-filtered` actually looked *well-calibrated* on contested boards at `1.5h` (`self contested gap_mse 0.0318`, `ece 6.1 pp`, `r = 0.644` vs. `control@1.5h` `0.0354` / `9.2 pp` / `0.548`), then **degraded** between `1.5h` and `3h` (`self contested gap_mse 0.0318 → 0.0365`, `r 0.644 → 0.453`, `contested late 0.0424 → 0.0645`) while `control` improved sharply (`0.0354 → 0.0197`, `r 0.548 → 0.676`).
2. **`filter_scope="actor"` coupled 100% critic coverage with a 4× increase in optimizer steps per update (`minibatch_rows=256`), costing 2.23× throughput.** Packing all `16,384` rows into `256`-row minibatches ran **`64` AdamW steps/update** instead of `16` (each with ~64 actor rows and 256 critic rows), tripling learner wall time (`10.56s` vs. `2.98s`) and cutting 3h experience from `25.77M` to `11.39M–11.68M` transitions (`59.9k–63.8k` vs. `129.2k` games). At equal decisions (`~11.5M`), those ~3.7× extra AdamW steps explain why all three `actor`-only arms led `control@u751` by `+2.3` to `+3.1 pp` H2H and why `critic-hl-gauss` beat `critic-hl-gauss-filtered` by **+8.20 pp** (`58.20%` H2H — 4× more optimizer steps partially offset HL-Gauss's grad-clip actor starvation). At equal compute, halving self-play experience overwhelmed the per-decision gain.
3. **Uncensoring an unbounded scalar MSE critic caused severe positive optimism drift, whereas 3-bin WDL stayed bounded and well-calibrated.** Training linear scalar MSE on 100% of rows (`critic-all-rows`) inflated training `pmean / tmean` to **`+0.257 / +0.252`** (vs. `+0.036 / +0.038` in `control`), producing **`−7.3 / −7.6 pp`** overall and **`−12.3 / −11.6 pp`** contested over-optimism on Value Lens (`contested gap_mse 0.0361 / 0.0430`, `ece 12.8 / 13.4 pp` — the worst contested calibration of any arm). By contrast, **3-bin WDL (`critic-wdl`)** produced *smaller* pre-clip gradients than `control` (`0.46 → 0.62` vs. `1.13 → 0.80`; `gnorm_val 0.20 → 0.11` vs. `0.77 → 0.35`), kept bias modest (`−2.9 pp` overall / `−3.0 pp` contested self-rollout), beat `control@u751` on self-rollout overall Brier (`0.1489` vs. `0.1525`), contested Brier (`0.2316` vs. `0.2367`), and contested correlation (`0.601` vs. `0.548`), and achieved the **lowest overall 10-bin ECE of all seven checkpoints (`4.0 pp` self / `5.3 pp` parent)**.

### 3.3 Strongest Confounds & Limits

1. **One training seed (`84201`) and 3.0h horizon (`11.4M–25.8M` transitions):** Deal CIs capture held-out deal variance on one seed; however, every 3h H2H CI vs. `control` excluded 50% by wide margins and the gradient-norm / optimizer-step causes are deterministic structural effects, not seed noise.
2. **Untested `critic-wdl-filtered` cell:** This 5-arm screen tested WDL only under `filter_scope="actor"` (`2.23×` slower), never under `filter_scope="actor_critic"` at `1.0×` control speed.
3. **Confounded knobs inside `filter_scope="actor"` and HL-Gauss:** `filter_scope="actor"` changed both critic row coverage (25% → 100%) and optimizer steps per update (16 → 64) at fixed `minibatch_rows=256`; HL-Gauss was tested only at unscaled `value_weight=1.0` inside the shared `0.267` global clip.

## 4. Recommendation & Revisit Triggers

**Keep standing Scene defaults (`filter_scope="actor_critic"` and linear scalar MSE).** Do not promote `filter_scope="actor"`, unscaled 21-bin HL-Gauss, or `filter_scope="actor"` + WDL into `tla-v4` Scene defaults; keep the opt-in `ValueHeadConfig` (`categorical_wdl`, `hl_gauss`) implementation internal and off `PUBLIC_MODULES`.

- **Revisit 3-bin WDL** with a cheap 2-arm `1.0×`-speed screen (`critic-wdl-filtered`: `filter_scope="actor_critic"` + `WDL_VALUE_HEAD` vs. `control`) — WDL is the only distributional head here that kept pre-clip gradient norms below `control` (`0.46–0.62`) and hit `4.0 pp` overall ECE, and it has not yet been tested without `filter_scope="actor"`'s 2.23× throughput penalty.
- **Revisit 21-bin HL-Gauss or `filter_scope="actor"` only after decoupling the two structural confounds:** down-weight HL-Gauss critic loss (e.g., `value_coef ≈ 0.1–0.2`) or clip critic gradients separately so `gnorm_pre` matches `control` (`~1.0`) without starving actor steps, and match optimizer steps/update (e.g., larger `minibatch_rows` or critic-only auxiliary updates) before re-testing 100% critic supervision.

---

<details>
<summary>Run IDs, commits, cost accounting, and operational log</summary>

- **Queue item:** `q_b492a12768` (`credit-assignment`).
- **Commits:** Training runs launched from `65d52928bb` (*Design Scene V(s) calibration screen with opt-in WDL and HL-Gauss value heads*); `eval_jobs` helper signatures fixed in `d4994d14a7` (*Fix eval_jobs environment, heuristic, and CheckpointPlayer names in scene_value_calibration*, zero training-code change).
- **Training runs (Etude Server / Colab G4 `colab-g4-s8-a50ef13e463e`, settled `~$3.62` of `$15.00` cap, zero active rentals):**
  - `scene_value_calibration/control@84201`: `8809fee3a36f44549f79a5983ae417c6` (`u1573`, `~7.29 CU` / `~$0.73`, 2 of 8 attempts)
  - `scene_value_calibration/critic-all-rows@84201`: `e05152593d3441559e232327e32e33a1` (`u704`, `~7.24 CU` / `~$0.72`, 2 of 8 attempts)
  - `scene_value_calibration/critic-wdl@84201`: `611cdd4749c049549903d5f7f1650eb2` (`u713`, `~7.23 CU` / `~$0.72`, 2 of 8 attempts)
  - `scene_value_calibration/critic-hl-gauss-filtered@84201`: `c12e09dbc06b4359b27035c328abe3b1` (`u1575`, `~7.23 CU` / `~$0.72`, 2 of 8 attempts)
  - `scene_value_calibration/critic-hl-gauss@84201`: `bebd34aae77a40469fd295080203bd1a` (`u695`, `~7.27 CU` / `~$0.73`, 2 of 8 attempts)
- **Held-out & H2H eval shards (R2 `r2://manabot/jobs`, `$0.00`, local M4 Max MLX `bf16`, `ETUDE_EVAL_WORKERS=1`, `1,856 / 1,856` deals = `7,424` games, `0` failed, `0` invalid):**
  - `svc-1h-native-3284127caafa` (`320` deals), `svc-2h-native-940c37a7af4e` (`320` deals), `svc-3h-native-456d4d4fec36` (`320` deals), `svc-eqdec-native-58e6579b31d8` (`128` deals), `svc-endpoint-h2h-ac813ea53c1c` (`512` deals), `svc-eqdec-h2h-adef3ba1596c` (`256` deals).
- **Real-Game Value Lens (`$0.00`, local M4 Max MLX `bf16`, `--population tla --games 128 --roots 128 --pilot 16 --half 16 --streams 16 --seed 78801`):**
  - Shared root pack captured on `control@3h` (`00001573-ema.safetensors`, `sha256=22f7646132034d50840db4d015bed10a7afc1f1b4a0a9448aef65ecc51a188fb`, `128/128` roots, `0` failed games).
  - Scored all 7 checkpoints (`control@3h`, `critic-hl-gauss-filtered@3h`, `control@1.5h/u751`, `critic-hl-gauss-filtered@1.5h/u754`, `critic-all-rows@3h`, `critic-wdl@3h`, `critic-hl-gauss@3h`) under parent continuations and candidate `--self-rollouts` (`128/128` critic reads, `0/2,048` pilot and `0/4,096` scoring censored rollouts in every run).
- **Operational log:**
  - `2026-12-16`: All 5 arms packed onto live Colab G4 `colab-g4-s8-a50ef13e463e` (shared alongside 1 other active run); after a routine checkpoint stop (`exit_code=75`) at ~2.18 running hours, all 5 resumed cleanly on attempt 2 of 8 and finished 3.0 active hours with zero lost state.
  - `2026-12-16`: Fixed `eval_jobs` helper signatures in `d4994d14a7`, ran all 6 local MLX `etude eval` shards to `0` undelivered / `0` invalid, and completed the final interrupted Value Lens self-rollout (`critic-hl-gauss-filtered@1.5h`, peak RSS `771 MB`).

</details>
