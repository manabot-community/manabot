# Fixed Scene ExIt vs. Saved Pure-RL Controls on TLA

> **Status: Paused at `2h / 6h` (blocked on Colab CU top-up).** Stage 2 post-fix throughput probe succeeded (`~$0.10`, `26.05` true end-of-turn labels/active-s at `192/1024`, `+0.0167` held-out Q gain, `93.4%` split-half agreement) and all four Stage 3 runs (`2 seeds × 2 arms`, `--search-streams 192 --forward-rows 1024`) crossed **`2.09–2.13h` active** cleanly on `colab-g4-s8-e3b5f703af8e` before Colab exhausted paid compute units at `20:32 UTC` (`~$1.38` settled so far; zero active rentals; full learner resume states and `1h`/`2h` raw checkpoints saved in R2; all 4 runs remain safely queued on `server.etude.gg` to auto-resume once Colab CU is topped up). Local `$0` M4 Max MLX interim scoring of the saved `1h` and `2h` checkpoints (`3,584` replay-verified games, `0` failures) confirms that **the three fixes eliminated the `small_exit` pathology**: land-drop retention jumped to **`99.9%`** (`exit-hybrid`) and **`99.5%`** (`exit-pure`), `exit-hybrid` kept `99.2%` uncontested Top-1 agreement and critic `r(anchor) = 0.95–0.97`, and `exit-hybrid` climbed above `anchor-u400` (`46.3% → 48.6%` vs. `native-v4`, `+10.9 pp` over old `small_exit`). Even after fixing all four bugs, however, both arms still trail `pure-rl` at `2h` (`exit-hybrid` **`44.14%` `[40.82, 47.46]`** H2H vs. `pure-rl`; `exit-pure` **`24.22%` `[21.09, 27.54]`** H2H, with critic `r(anchor)` still drifting to `0.66–0.72` on ~3.6k Monte Carlo games). Final verdict waits for hours `2h → 6h` and official `etude eval`.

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

**Strongest confounds:**

1. **Host packing density vs. saved `pure-rl`:** The saved `small_exit` `pure-rl` controls ran 6-wide (`Resources(vram_gb=6, ram_gb=9, vcpus=2)`) on a single `colab-g4-s8`. During hours `0h–2h`, Stage 3 ran 6-to-7-wide on `colab-g4-s8-e3b5f703af8e` alongside `big_scene_9set_jace_r2`, yielding a tight `~1.01–1.05` wall/active ratio.
2. **Two-seed variance:** Two seeds (`81001`, `81002`) catch gross failures and measure cross-seed consistency, but opposite-sign seeds remain inconclusive without a third seed.
3. **Throughput vs. sample-efficiency trade-off at `u400`:** True end-of-turn (~2.7 ply) search runs `~18–26` labels/active-s (`~10–11` ExIt gens/hr at `192` streams) while `pure-rl` runs `~170 updates/hr` (`~45k games/hr`) on `w160l8-p4`.

**Cost cap & expectation:**

- **Cost cap:** **`$10.00` total** (well under `$25.00`): Stage 2 probe cap `$1.50` (actual **`~$0.10`**), Stage 3 4 runs × `$1.80` cap = `$7.20` (`~$1.28` spent through `2.1h`, projected `~$3.70` total across 6h), Stage 4 local M4 Max MLX evals `$0.00`.
- **Expectation (no pre-set verdict bar):** Fixing `SceneRows.turns`, `target_alpha=0.0`, unsearched anchoring, and `outcome_blend=1.0` should eliminate the `small_exit` collapse — keeping uncontested land drops near `~99%`, live entropy healthy, and `exit-pure` critic correlation near `pure-rl`. Between the two ExIt arms, `exit-hybrid` is our best guess to compete with or beat `pure-rl` at equal active time; final recommendation will weigh endpoint H2H, `native-v4` curves, seed agreement, behavioral health, and realized CU cost together.

## 2. Stage 2 Post-Fix Throughput Probe

Measured from `anchor-u400@81001` on `colab-g4-s8-e3b5f703af8e` (`NVIDIA RTX PRO 6000 Blackwell Server Edition`, `bf16`, `48` host vCPUs, shared by 5 runs, `workers=4, threads=2`, `~1.03 CU / ~$0.10` settled). All four fixes active (true end-of-turn `~2.7`-ply rollouts, `target_alpha=0.0`, `1:1` unsearched anchors, `outcome_blend=1.0`):

| Cell | Active s (Wall s) | Gen/hr | Roots (`Anchors` / `Cand`) | Labels / active-s | Reprod Overrides/s | `held_out_q_gain` | `split_half` | `median_gap_se` | `override_rate` | `kl_search` | Cache Hit (Misses) | Peak RSS | Peak VRAM | New Graphs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `exit-s64-f512-auto` | 109.7 (111.1) | 32.4 | 1,785 (`1,785` / `6,235`) | 16.27 | 1.19 | `+0.0143` | 94.62% | `0.00680` | 10.14% | `0.0660` | 99.94% (281) | 4.99 GiB | 2.35 GiB | 1 |
| `exit-s128-f1024-auto` | 158.0 (160.1) | 22.5 | 3,556 (`3,556` / `12,561`) | 22.51 | 1.84 | `+0.0163` | 93.19% | `0.00747` | 11.75% | `0.0714` | 99.96% (298) | 5.14 GiB | 2.41 GiB | 0 |
| **`exit-s192-f1024-auto`** | **204.4 (207.2)** | **17.4** | **5,324 (`5,324` / `18,172`)** | **26.05** | **1.98** | **`+0.0167`** | **93.37%** | **`0.00665`** | **10.95%** | **`0.0709`** | **99.97% (310)** | **4.38 GiB** | **2.44 GiB** | **0** |

**Probe takeaways:**
- True end-of-turn search on `w160l8-p4` reaches **`26.05` labels/active-s** (nearly `2×` `v11-w384l8`'s `14.1` labels/s, and ~`4.3×` slower than the buggy 1-ply `111.6` labels/s, matching the expected ~`2.7`-ply rollout depth).
- Search signal is genuinely strong and well-calibrated: `held_out_q_gain = +0.0143` to `+0.0167`, `split_half_agreement = 93.2%–94.6%`, `median_top_two_gap_se = 0.0067–0.0075` (250× above the buggy 1-ply `2.7e-5`), `99.97%` card-vector cache hit rate, `0` fallbacks, and exact `1:1` unsearched anchors drawn from `60.3%–61.2%` uncontested decisions.
- Selected **`192/1024`** (`--search-streams 192 --forward-rows 1024`) for Stage 3: highest throughput (`+15.7%` over `128/1024`), highest reproducible overrides/s (`1.98`), lowest RSS (`4.38 GiB`), and zero fallbacks.

## 3. Interim Results Through `2h` (Stage 3 Paused at `~2.1h / 6h` Pending Colab CU Top-Up)

All four Stage 3 runs crossed `2.09–2.13h` active on `colab-g4-s8-e3b5f703af8e` before Colab exhausted paid compute units (`20:32 UTC`). To inspect learning dynamics before committing the remaining `4h` of CU, we scored the saved `1h` and `2h` checkpoints locally on Apple M4 Max MLX (`$0.00`, `bf16`, `ETUDE_EVAL_WORKERS=1`, `0.84 GiB` peak RSS, `3,584` replay-verified games, `0` failures, scratch-only — official R2 `etude eval` will run once all 4 runs reach `6h`). All CIs are 95% whole-deal bootstraps (`10,000` replicates, `4` games/deal).

### 3.1 Held-Out Scores vs. `native-v4` (`0h–2h`, 128 Deals / 512 Games Pooled per Point)

| Active Time | `pure-rl` (saved `small_exit`) | Old `exit-hybrid` *(1-ply bug)* | **Fixed `exit-hybrid` (`v2`)** | Old `exit-pure` *(1-ply bug)* | **Fixed `exit-pure` (`v2`)** |
| --- | --- | --- | --- | --- | --- |
| **0h** (`u400`) | **46.29%** `[42.97, 49.61]` | — | — | — | — |
| **1h** (512g) | **53.32%** `[49.61, 57.03]`<br>*(s1 54.69 / s2 51.95)* | 40.23% | **48.05%** `[44.34, 51.76]`<br>*(s1 46.48 / s2 49.61)* | 15.04% | **37.30%** `[33.40, 41.21]`<br>*(s1 36.33 / s2 38.28)* |
| **2h** (512g) | **53.91%** `[49.80, 58.01]`<br>*(s1 53.91 / s2 53.91)* | 37.70% | **48.63%** `[44.53, 52.73]`<br>*(s1 46.88 / s2 50.39)* | 17.58% | **32.62%** `[28.91, 36.33]`<br>*(s1 33.59 / s2 31.64)* |
| **3h–6h** | climbs to **68.55%** at `6h` | 41.2–44.7% | *paused at 2.1h (queued)* | 10.7–15.2% | *paused at 2.1h (queued)* |

### 3.2 Direct Head-to-Head at `2h` (128 Deals / 512 Games Pooled per Pairing)

| Pairing (`2h` vs. `2h`) | Old `small_exit` *(1-ply bug)* | **Fixed `small_exit_v2` (`2h`)** | Per-Seed (`64` deals / `256` games each) |
| --- | ---: | ---: | --- |
| `exit-hybrid` vs. `pure-rl` | 35.55% | **44.14%** `[40.82, 47.46]` (**+8.6 pp**) | `s81001`: **41.02%** `[37.11, 44.92]` · `s81002`: **47.27%** `[41.80, 52.34]` |
| `exit-pure` vs. `pure-rl` | 9.77% | **24.22%** `[21.09, 27.54]` (**+14.5 pp**) | `s81001`: **21.88%** `[17.58, 26.17]` · `s81002`: **26.56%** `[22.27, 30.86]` |
| `exit-hybrid` vs. `exit-pure` | 80.08% | **69.92%** `[66.41, 73.24]` | `s81001`: **63.67%** `[58.59, 68.75]` · `s81002`: **76.17%** `[72.27, 80.09]` |

**Early signal at `2h`:**
- Both ExIt arms jumped dramatically over `small_exit` (`+10.9 pp` for `exit-hybrid` vs. `native-v4`, `+15.0 pp` for `exit-pure`), and `exit-hybrid` is now **net positive** over `anchor-u400` on both seeds (`46.3% → 48.6%`) and nearly even with `pure-rl` on `s81002` (`47.3%`).
- However, at equal active time (`2h`), `pure-rl` still leads both arms on both seeds (`exit-hybrid` `44.1%` H2H, `exit-pure` `24.2%` H2H). In `2h`, `exit-hybrid` completed only `36–40` total updates (`18–20` ExIt + `18–20` RL) vs. `~350` updates for `pure-rl` — so `pure-rl` sees `~15×` more games per active hour.
- `exit-pure` still regresses below `anchor-u400` (`46.3% → 37.3% → 32.6%`) even with land drops fixed (see §4 for why).

## 4. Gameplay, Land-Drop Retention & Entropy Health (`1h–2h`)

### 4.1 Realized Gameplay (`behaviour` Table Pooled vs. `native-v4`, 512 Games/Row)

| Policy (Hour) | Turns | Land Drop % | Casts / Game | Early Mana Use | Chump Attack % | Chump Block % | Opp-Turn Cast Rate |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `anchor-u400` (`0h`, `small_exit`) | 20.14 | **99.7%** | 10.07 | 55.0% | 9.9% | 28.8% | 13.7% |
| `pure-rl` (`1h`, `small_exit`) | 19.68 | 99.6% | 9.81 | 56.1% | 9.7% | 30.7% | 10.4% |
| `exit-hybrid` (`1h`, old bug) | 20.36 | 95.5% | 9.94 | 56.7% | 12.3% | 34.9% | 39.4% |
| **`v2 exit-hybrid` (`1h`)** | 19.77 | **99.8%** | 9.74 | 54.1% | **9.4%** | **29.6%** | **16.6%** |
| **`v2 exit-hybrid` (`2h`)** | 20.83 | **99.9%** | 10.38 | 53.7% | **8.2%** | **30.8%** | **16.6%** |
| `exit-pure` (`1h`, old bug) | 18.63 | 90.5% | 8.27 | 49.4% | 18.0% | 47.2% | 50.0% |
| **`v2 exit-pure` (`1h`)** | 20.46 | **99.7%** | 10.02 | 51.3% | **11.5%** | **34.5%** | **17.6%** |
| **`v2 exit-pure` (`2h`)** | 20.64 | **99.5%** | 10.10 | 52.1% | **11.6%** | **33.6%** | **25.1%** |

**The three fixes completely cured the behavioral collapse:**
- Land drops rose from `93.6% → 99.9%` (`4,044/4,047`) in `exit-hybrid` and `90.1% → 99.5%` (`4,036/4,057`) in `exit-pure`.
- Chump attacks improved below `anchor-u400` in `exit-hybrid` (`9.9% → 8.2%`) and nearly halved in `exit-pure` (`20.2% → 11.6%`); off-turn instant spam dropped from `40.7% → 16.6%` (`exit-hybrid`) and `56.3% → 25.1%` (`exit-pure`).

### 4.2 Uncontested-State Retention & Critic Correlation Audit (16 `anchor-u400` Games/Seed)

Evaluated on identical multi-action `anchor-u400` states (`s81001`: `2,387` decisions, `1,243` uncontested `>= 0.98`; `s81002`: `3,201` decisions, `1,387` uncontested):

| Checkpoint | All Ent (`s1 / s2`) | Unc Ent (`s1 / s2`) | Unc `anchorTopP` (`s1 / s2`) | Unc Top-1 Agr (`s1 / s2`) | Con Ent (`s1 / s2`) | Critic `r(anchor)` (`s1 / s2`) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `anchor-u400` (`0h`) | `0.315 / 0.414` | `0.016 / 0.022` | `0.997 / 0.996` | `100.0% / 100.0%` | `0.641 / 0.714` | `1.000 / 1.000` |
| `pure-rl` (`2h`) | `0.323 / 0.328` | `0.040 / 0.026` | `0.984 / 0.987` | `99.2% / 99.3%` | `0.631 / 0.559` | `0.981 / 0.981` |
| `pure-rl` (`6h`) | `0.304 / 0.362` | `0.068 / 0.069` | `0.959 / 0.963` | `97.0% / 97.5%` | `0.560 / 0.586` | `0.971 / 0.973` |
| **`v2 exit-hybrid` (`1h`)** | `0.392 / 0.428` | `0.081 / 0.063` | **`0.976 / 0.976`** | **`99.8% / 99.0%`** | `0.730 / 0.707` | **`0.947 / 0.985`** |
| **`v2 exit-hybrid` (`2h`)** | `0.409 / 0.417` | `0.113 / 0.083` | **`0.962 / 0.973`** | **`99.2% / 99.2%`** | `0.731 / 0.671` | **`0.949 / 0.971`** |
| **`v2 exit-pure` (`1h`)** | `0.566 / 0.557` | `0.292 / 0.190` | `0.899 / 0.935` | `99.4% / 98.8%` | `0.864 / 0.838` | **`0.740 / 0.749`** |
| **`v2 exit-pure` (`2h`)** | `0.632 / 0.629` | `0.389 / 0.328` | `0.847 / 0.876` | **`96.8% / 97.2%`** | `0.897 / 0.858` | **`0.664 / 0.715`** |

**Diagnostic insight on why `exit-pure` still regresses despite fixed land drops (`99.5%`):**
- In **`exit-hybrid`**, RL updates keep the critic rock-solid (`r(anchor) = 0.949–0.971`, live `EV = 0.938–0.955`), live `uncontested_fraction` stays flat at `52–57%`, and uncontested `anchorTopP` (`0.962–0.973`) matches `pure-rl-6h` (`0.959–0.963`).
- In **`exit-pure`**, uncontested Top-1 agreement is fixed (`96.8%–97.2%`), **but critic `r(anchor)` still falls to `0.664–0.715`** (almost identical to the `0.693–0.705` drift in old `small_exit`!) and live `uncontested_fraction` drops to `27–31%`. Because `exit-pure` fits its value head solely to high-variance binary terminal outcomes `{-1, +1}` across only `~192` games per generation (`~3,600` games in 2h vs. `~90,000` for `pure-rl`), the value head overfits/degrades on the small game sample — and because the search leaf evaluator IS the value head, critic drift immediately degrades search label quality (`override_split_half_agreement` fell `73.8% → 48.6%` in `exit-pure` vs. holding steady at `66–69%` in `exit-hybrid`!).

## 5. Recommendation & Resume Instructions

No final verdict yet: Stage 3 is paused at `2.1h / 6.0h` awaiting Colab CU top-up (`pure-rl` remains the standing default).

**What is needed to finish:**

1. **Top up paid Colab compute units** (~`25–30 CU` / `~$2.50–$3.00` needed to finish the remaining `~3.9h` across all 4 runs on one shared `colab-g4-s8`). All 4 Stage 3 runs remain safely **queued** on `server.etude.gg` (`2 of 12 attempts used`) with full learner/optimizer resume checkpoints (`out/state/save-*`) already in R2 — once Colab CU is available, Etude's provisioner will automatically resume all 4 runs from `~2.1h` to `6.0h` (`0` lost progress, well within the `$10.00` cap).
2. **Once all 4 runs end (`6.0h` active), run official local M4 Max MLX evaluation (`$0.00`):**
   ```bash
   ETUDE_EVAL_WORKERS=1 ETUDE_EVAL_DEVICE=mlx OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 \
     doppler run -p loopflow -c prd -- uv run etude eval experiments/small_exit_v2.py --source r2://manabot/jobs
   ```
   (Based on the `3,584`-game / `5 min` benchmark above, full official Stage 4 scoring across `1h–6h` will take `~15–20 min` at `< 1 GiB` RSS and `$0.00`.)
3. **Update this report, `experiments/small_exit_v2.py` `report()` verdict/summary, and `experiments/ledger.tsv`** once `6h` scoring completes.

<details>
<summary>Operational Log &amp; Run Provenance</summary>

- **2026-12-12:** Pre-run design committed alongside the three ExIt fixes (`target_alpha=0.0`, 1:1 unsearched self-KL anchoring with zero `tau` pull, `outcome_blend=1.0`) and unit tests in `tests/training/test_search_exit.py`.
- **2026-12-12 16:00–16:58 UTC:** `server.etude.gg` outage (`HTTP 503` / `server_request_refused`). No runs launched, `$0.00` spent.
- **2026-12-12 17:36–17:58 UTC:** `server.etude.gg` recovered with `colab-g4-s8-e3b5f703af8e` live. Set `$10.00` cap on `small_exit_v2` and completed Stage 2 post-fix throughput probe `small_exit_v2/throughput-probe-colab-g4@81001` (`595947db66ff4a298a3688d27bea868d`, commit `4274f58848ed`, `1/3` attempts, `exit_code=0`, `~1.03 CU / ~$0.10`). Selected `--search-streams 192 --forward-rows 1024` (`26.05` labels/active-s, `0` fallbacks, `4.38 GiB` RSS).
- **2026-12-12 18:02–20:32 UTC:** Launched Stage 3 at commit `4274f58848ed` (`--stage train --search-streams 192 --forward-rows 1024 --rent colab-g4-s8`):
  - `s81001-u400-exit-pure@81001` (`f91cb7e9bc6f40fc86b467616892731a`): reached `u19`, `7,604.7 s` (`2.11h`), `1h` (`u11`) & `2h` (`u19`) raw checkpoints + `out/state/save-00000019` saved in R2, `~3.26 CU (~$0.33)`, `2/12` attempts.
  - `s81001-u400-exit-hybrid@81001` (`72374487a58c444bb65b4179dfbe1d5b`): reached `u36`, `7,660.2 s` (`2.13h`), `1h` (`u19`) & `2h` (`u33`) raw checkpoints + `out/state` saved in R2, `~3.25 CU (~$0.32)`, `2/12` attempts.
  - `s81002-u400-exit-pure@81002` (`3f7df50475fa4cbbacf3518663d19e6e`): reached `u14`, `7,683.5 s` (`2.13h`), `1h` (`u8`) & `2h` (`u14`) raw checkpoints + `out/state` saved in R2, `~3.15 CU (~$0.32)`, `2/12` attempts.
  - `s81002-u400-exit-hybrid@81002` (`50be104f781046878e9c91d62f13dcf1`): reached `u40`, `7,524.8 s` (`2.09h`), `1h` (`u17`) & `2h` (`u39`) raw checkpoints + `out/state/save-00000040` saved in R2, `~3.14 CU (~$0.31)`, `2/12` attempts.
- **2026-12-12 20:32 UTC:** Colab exhausted paid compute units (`Colab account has no paid compute units remaining`), terminating `colab-g4-s8-e3b5f703af8e`. Confirmed zero active rentals (`etude machines`); all 4 Stage 3 runs remain safely queued (`~$1.38` settled; `$7.51` of `$10.00` committed including `$5.92` in-flight reservations).
- **2026-12-12 20:54–21:02 UTC:** Completed local M4 Max MLX interim diagnostics (`$0.00`, zero R2 writes): 16-game uncontested-state retention & critic audit (`46 s`, `1.16 GiB` RSS) plus `1h`/`2h` held-out TLA scoring (`3,584` replay-verified games, `0` failures, `301 s`, `0.84 GiB` peak RSS).

</details>
