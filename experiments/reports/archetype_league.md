# Archetype specialists and multi-policy league on 9-set Big Scene

**Exploratory (one seed, `$22.50` of `$25`).** We branched specialists from the warm 9-set generalist to see whether diverse, higher-skill opponents could push strength past plain self-play.

- **Specialists do specialize, and macro beats guild as the axis.** Aggro, midrange and control specialists each did best on their own slice (3/3 diagonals) and spread out in play: blocking rose `55.8% → 58.5% → 61.3%` from aggro to control. Guild specialists (RW, BU, BG) showed a shared-color gradient for RW and BU, while BG drifted.
- **No specialist beat plain two-seat self-play.** Every one-seat specialist trailed `s1-generalist-control` (`78.52%` vs `native-v4`) by `1.2–2.6` points overall. Even on its own slice, the best specialist only matched it. One-seat training against frozen opponents costs about 2.3× more per learner transition, and its policies chump-block more.
- **Resetting LR and entropy on warm weights hurts.** The reset aggro specialist lost `−5.25 ± 3.87` points to the conservative one on aggro decks.
- **The league question is still open.** The generalist-vs-specialist-pool run OOM'd and could not be resumed (source upload timeouts). The no-specialist self-pool ablation trailed two-seat control at `u300`.

**Best guess:** keep two-seat self-play as the 9-set continuation default. If a league comes back, build its pool from macro specialists and train symmetrically, so no seat plays against frozen opponents.

## Question

1. **Macro-strategic vs color-pair (guild) specialization (Stage 1A vs Stage 1B):** Branched from the same warm 9-set `u2500` anchor (`77.17%` vs `native-v4`), do 1-seat specialists trained 80% on a target slice / 20% natural anchor against the full within-set opposing field beat matched homogeneous continuation (`s1-generalist-control`) on their target held-out decks, how much do they forget off-slice, and which axis of the canonical Track 6 `Color (Guild) × Macro` space (`manabot.belief.deck_stats.summarize`, `guild_labels`) carries real playing-strength specialization signal?
2. **Warm-start schedule reset (Stage 1R):** Does resetting the learning-rate and entropy schedules (`peak_lr=1e-4`, fresh `tau_scale=0.1` power-law decay, 80% live self / 20% anchor) unlock stronger specialist headroom than conservative continuation (`peak_lr=5e-5`, mature `parent_tau ≈ 0.0067` + 250u pulse, 50/50 self/anchor)?
3. **Multi-policy Stage 2 league vs controls (Stage 2A):** Does training a 1-seat generalist via PFSP against the winning Stage 1 specialist pool (`s2-generalist-league`) beat homogeneous 2-seat continuation (`s2-generalist-control`) and a no-specialist PFSP lagged self-play ablation (`s2-generalist-self-pool`) at equal learner transitions and equal GPU wall time? *(Partial: `s2-generalist-control` completed `u1200`; `s2-generalist-self-pool` reached `u584+` with `u300` evaluated; `s2-generalist-league` was never resumed after its VRAM fix. See section 4.)*

## Main results

All held-out evaluations ran locally at **$0** on M4 Max MLX (`bf16`, `ETUDE_EVAL_WORKERS=1`) across the 8 non-MSH Limited sets (`FDN, VOW, FRA, TLA, FIN, TMT, HOB, SPM`; `MSH` excluded from automated sweeps due to deterministic Rust hang in `Game::finish_published_choice` filed as defect Task `4aa838`). Endpoints use **64 paired deals/set** (`512` deals = `2,048` crossed games per arm/matchup, `940` distinct held-out decks).

### 1. Stage 1A (Macro) vs Stage 1B (Guild) vs Stage 1R (Schedule Reset)

| Arm (`u800`, seed `40902`) | `native-v4` 64-deal (`n=2048`) | H2H vs `anchor-u2500` (`n=2048`) | H2H vs `s1-control` (`n=2048`) | KL vs `u2500` (`top1 agree`) | `H(p)` | Cost (L4) |
|---|---:|---:|---:|---:|---:|---:|
| `s1-generalist-control` (2-seat) | **78.52%** `[76.68, 80.24]` | **51.12%** `[48.96, 53.28]` | — | `0.1429` (`91.59%`) | `0.1948` | `$1.08` |
| `s1-specialist-aggro` (Macro) | 77.29% `[75.43, 79.06]` | **51.25%** `[49.08, 53.41]` | 48.93% `[46.76, 51.09]` | `0.1296` (`92.30%`) | `0.2098` | `$2.45` |
| `s1-specialist-midrange` (Macro) | 76.81% `[74.93, 78.58]` | 50.54% `[48.37, 52.70]` | 49.15% `[46.98, 51.31]` | `0.1194` (`93.04%`) | `0.2016` | `$2.54` |
| `s1-specialist-control` (Macro) | 76.42% `[74.53, 78.20]` | 49.95% `[47.79, 52.12]` | 48.83% `[46.67, 50.99]` | `0.1164` (`91.54%`) | `0.2061` | `$2.43` |
| `s1-guild-rw` (Guild) | 76.99% `[75.12, 78.76]` | 50.76% `[48.59, 52.92]` | 49.85% `[47.69, 52.02]` | `0.1237` (`92.52%`) | `0.2043` | `$2.60` |
| `s1-guild-bu` (Guild) | 77.20% `[75.33, 78.96]` | 50.93% `[48.76, 53.09]` | 49.07% `[46.91, 51.24]` | `0.1718` (`90.23%`) | `0.2094` | `$2.34` |
| `s1-guild-bg` (Guild) | 76.03% `[74.13, 77.82]` | 50.05% `[47.89, 52.21]` | **50.05%** `[47.89, 52.21]` | `0.1776` (`91.35%`) | `0.2105` | `$2.44` |
| `s1-specialist-aggro-reset` (1R) | 76.81% `[74.93, 78.58]` | 48.61% `[46.45, 50.77]` | 48.39% `[46.23, 50.55]` | `0.2069` (`89.87%`) | `0.1957` | `$2.38` |

**Why deconfounding intrinsic deck strength matters:** Raw single-seat guild slices in H2H conflate pilot skill with intrinsic held-out deck strength `D(d)` (e.g., `BU` and `GU` decks naturally win `<46%` against the field in the held-out sample regardless of pilot). Pairing each arm against `s1-generalist-control@u800` on the **exact same 940 held-out decks** cancels `D(d)` completely (both on `native-v4` CRN and in mirrored H2H via `Δ_skill(d) = (score_spec(d) - score_ctrl(d)) - 0.5 * mean_all`).

### 2. Deck-strength-deconfounded `Guild × Macro` transfer tables (`u800`, 940 paired decks)

**A. Paired CRN delta vs `s1-generalist-control@u800` against `native-v4` (percentage points, `± 95% CI`):**

| Held-out Slice (`d` decks) | `aggro` | `aggro-reset` | `midrange` | `control` | `guild-rw` | `guild-bu` | `guild-bg` |
|---|---:|---:|---:|---:|---:|---:|---:|
| **ALL** (`940`) | `-1.25 ± 1.78` | `-1.70 ± 1.78` | `-1.89 ± 1.71` | `-2.15 ± 1.69` | `-1.52 ± 1.70` | `-1.36 ± 1.64` | `-2.58 ± 1.74` |
| `macro:aggro` (`311`) | **`+1.13 ± 3.04`** | `-2.01 ± 3.31` | `-2.65 ± 3.04` | `-4.18 ± 3.03` | `-1.61 ± 2.79` | `-0.64 ± 3.03` | `-1.93 ± 3.04` |
| `macro:midrange` (`309`) | `-2.75 ± 3.15` | `-1.62 ± 3.00` | **`-1.21 ± 2.95`** | `-2.10 ± 2.95` | `-1.78 ± 3.13` | `-3.80 ± 2.85` | `-4.21 ± 3.04` |
| `macro:control` (`320`) | `-2.11 ± 3.06` | `-1.48 ± 2.93` | `-1.80 ± 2.89` | **`-0.23 ± 2.80`** | `-1.17 ± 2.90` | `+0.31 ± 2.63` | `-1.64 ± 2.98` |
| `guild:RW` (`69`) | `+2.17 ± 6.54` | `+2.90 ± 6.28` | `-1.81 ± 7.18` | `+2.54 ± 6.49` | **`+3.26 ± 5.34`** | `+0.72 ± 6.63` | `-2.90 ± 5.77` |
| `guild:BU` (`105`) | `-5.24 ± 6.21` | `-1.90 ± 6.35` | `-2.14 ± 5.63` | `-4.05 ± 5.43` | `-5.48 ± 5.55` | **`+0.00 ± 5.14`** | `-4.29 ± 6.48` |
| `guild:BG` (`106`) | `-3.30 ± 5.42` | `-5.19 ± 5.48` | `-1.89 ± 4.09` | `-3.77 ± 4.30` | `-0.47 ± 4.60` | `-1.65 ± 4.01` | **`-3.07 ± 4.99`** |

**B. Paired deconfounded H2H pilot skill delta vs `s1-generalist-control@u800` (deck strength cancelled):**

| Held-out Slice (`d` decks) | `aggro` | `aggro-reset` | `midrange` | `control` | `guild-rw` | `guild-bu` | `guild-bg` |
|---|---:|---:|---:|---:|---:|---:|---:|
| **ALL** (`940`) | `-1.21 ± 2.27` | `-1.18 ± 2.54` | `-0.68 ± 2.37` | `-1.21 ± 2.36` | `+0.05 ± 2.31` | `-0.66 ± 2.25` | `+0.03 ± 2.40` |
| `macro:aggro` (`311`) | **`-0.16 ± 3.92`** | `-1.87 ± 4.14` | `-0.20 ± 4.01` | `-1.60 ± 4.06` | `-2.06 ± 3.64` | `+0.66 ± 3.87` | `+1.42 ± 4.32` |
| `macro:midrange` (`309`) | `-2.84 ± 3.87` | `-2.70 ± 4.79` | **`+0.52 ± 4.06`** | `-2.75 ± 4.02` | `+1.65 ± 3.96` | `-0.71 ± 4.20` | `+0.46 ± 4.09` |
| `macro:control` (`320`) | `-0.66 ± 3.98` | `+0.95 ± 4.27` | `-2.31 ± 4.23` | **`+0.66 ± 4.20`** | `+0.57 ± 4.33` | `-1.91 ± 3.65` | `-1.75 ± 4.05` |
| `guild:RW` (`69`) | `+4.83 ± 7.66` | `-7.15 ± 9.84` | `-0.04 ± 8.46` | `+0.85 ± 7.74` | **`-4.04 ± 9.14`** | `+1.39 ± 7.29` | `+1.06 ± 9.57` |
| `guild:BU` (`105`) | `-4.74 ± 6.48` | `+7.14 ± 8.00` | `+3.06 ± 7.69` | `-3.31 ± 7.87` | `+0.42 ± 6.39` | **`+1.38 ± 6.91`** | `-1.46 ± 7.32` |
| `guild:BG` (`106`) | `-5.63 ± 6.84` | `+0.00 ± 8.29` | `-6.39 ± 7.25` | `-1.86 ± 6.59` | `+5.14 ± 8.06` | `+0.43 ± 6.58` | **`-4.04 ± 7.69`** |

**Pairwise specialist-vs-specialist H2H (`n=2048` each, deconfounded):**
- **Stage 1A Macro triangle:** `midrange` vs `control` separated cleanly on their targets (`midrange` **`+4.48 ± 4.12 pp`** on `macro:midrange`, `control` **`+2.16 ± 3.94 pp`** on `macro:control`), and `aggro` beat `midrange` overall (`51.17%`, `+1.43 pp` on aggro).
- **Stage 1B Guild pairwise:** `guild-rw` beat `guild-bg` (`51.76%`, `+1.96 pp` on RW) and `guild-bu` (`50.76%`, `+2.88 pp` on RW), while `guild-bu` vs `guild-bg` showed no clean diagonal (`-0.55 pp` on BU, `+5.12 pp` on BG).
- **Stage 1R direct test (`s1-specialist-aggro-reset` vs `s1-specialist-aggro`):** `48.24%` `[46.08, 50.41]` overall (`n=2048`), and **`-5.25 ± 3.87 pp`** (`d=311`) on its own `macro:aggro` slice!

### 3. Track 6 `Color × Macro` distance decay

Projecting every specialist's deconfounded per-deck delta onto standardized `manabot.belief.deck_stats.summarize` coordinates (`Color`: 5D WUBRG pip simplex / `0.2`; `Macro`: 7D non-land `creature/spell/mv_1..5p` / `MACRO_SCALES`):

- **Macro specialists carry consistent `Macro`-axis decay on CRN vs `native-v4`:** All three Stage 1A arms show negative `corr(macro_dist, delta)` (`aggro -0.025`, `midrange -0.029`, `control -0.044`, with Q1-nearest outperforming Q4-farthest by `+2.45`, `+1.27`, and `+2.56 pp`), while `corr(color_dist, delta)` is flat/positive (`+0.001`, `+0.036`, `+0.012`).
- **Guild specialists show shared-color gradients on `RW` and `BU`, but fail on `BG`:**
  - `s1-guild-rw` (CRN vs `v4`): monotonic shared-color decay **`shared=2 (+3.26 pp)` → `shared=1 (-1.65 pp)` → `shared=0 (-2.42 pp)`**, `corr(color_dist, delta) = -0.0680` (strongest single-axis correlation in Stage 1; Q1 `+1.06 pp` vs Q4 `-2.77 pp`), though noisy on H2H (`d=69` RW decks).
  - `s1-guild-bu`: monotonic shared-color decay on BOTH CRN (`+0.00 -> -0.95 -> -3.07 pp`) and H2H (`+1.38 -> -0.04 -> -3.28 pp`).
  - `s1-guild-bg`: no color gradient on either metric (`shared=2: -4.04 pp` H2H / `-3.07 pp` CRN, `corr(color_dist) = +0.017 / +0.022`).

### 4. Stage 2A generalist continuation (partial; `s2-generalist-league` blocked on upload timeout)

- `s2-generalist-control@u1200` (2-seat homogeneous continuation, `$1.61` on L4): **`77.39%`** `[75.53, 79.15]` vs `native-v4` (`n=2048`; ladder `u300: 76.17% -> u600: 75.78% -> u900: 77.34% -> u1200: 76.95%`), and **`51.61%`** `[49.45, 53.77]` H2H vs `anchor-u2500` (`n=2048`, extending `s1-generalist-control@u800`'s `51.12%`).
- `s2-generalist-self-pool@u300` (1-seat PFSP lagged self-play without specialists): `74.02%` `[70.06, 77.63]` (`n=512`, trailing `s2-generalist-control@u300`'s `76.17%` by `-2.15 pp`); run reached `u584+` (`$2.39`) before exhausting its `$2.40` run cap / attempt limit.
- `s2-generalist-league@40902`: OOM'd at `u16` (`$0.12`, `21.43 / 22.03 GiB` with 7 compiled external opponent policies resident on L4). The fix (opponent policies and EMA offloaded to CPU; see appendix) held on the `s2-generalist-self-pool` resume, but resuming `s2-generalist-league` hit 5 consecutive Etude Server `408 server_request_timeout` / `Broken pipe` errors while uploading the `41 MB` base64 source archive. `$2.50` remains unspent inside the `$25.00` cap for resuming `s2-generalist-league` (`u16 -> u600`) from a higher-upload link.

## Behaviour changes

Averaged across 2,048 games vs `native-v4` (`u800`, 8 sets):

| Arm | Turns | Attack% | Block% | Chump-Atk% | Chump-Blk% | Early Mana% | Off-Turn% |
|---|---:|---:|---:|---:|---:|---:|---:|
| `s1-generalist-control` | 19.54 | 56.7% | 58.1% | 3.6% | **21.2%** | 60.8% | 3.0% |
| `s1-specialist-aggro` | 19.50 (`18.66` aggro) | 55.7% (`58.8%` aggro) | **55.8%** | 3.1% | 22.7% | **61.9%** | 3.1% |
| `s1-specialist-midrange` | 19.79 | 54.2% | **58.5%** | 3.1% | 24.2% | 61.6% | 2.9% |
| `s1-specialist-control` | 19.82 (`19.95` ctrl) | 54.0% | **61.3%** | 3.1% | 23.5% | 60.9% | 2.9% |
| `s1-guild-rw` | 19.57 | 57.9% (`60.3%` aggro) | 55.7% | 3.5% | 23.9% | 61.2% | 3.0% |
| `s1-guild-bu` | 19.67 | 57.1% | 54.3% | 3.4% | 24.0% | 61.2% | 3.1% |
| `s1-guild-bg` | 19.29 | 60.2% | 55.4% | 3.6% | 24.2% | 61.7% | 3.0% |
| `s1-specialist-aggro-reset` | 19.54 | 57.8% | 53.2% | 3.4% | **25.8%** | 61.0% | **2.5%** |
| `s2-generalist-control@u1200` | 19.61 | 58.1% | 54.4% | 3.5% | 23.3% | 61.0% | 3.0% |

Two clear behavioural mechanisms explain the strength results:
1. **Clean macro-strategic combat continuum vs noisy guild drift:** Stage 1A macro specialists separated monotonically in blocking (`55.8% -> 58.5% -> 61.3%`) and game tempo (`18.66 -> 19.95` turns on target decks), whereas Stage 1B guild specialists drifted into uniform low-blocking / high-attacking play (`BU` dropped blocking to `54.3%`; `BG` spiked attacking to `60.2%`) without beating the generalist on `BG`.
2. **1-seat frozen-opponent drag and reset damage:** Every 1-seat specialist kept `chump_b` elevated (`22.7–24.2%` vs `21.2%` for 2-seat `s1-generalist-control`) and policy entropy higher (`0.202–0.211` vs `0.195`). Resetting LR/`tau` (`s1-specialist-aggro-reset`) sharpened entropy (`0.1957`) at the cost of collapsing blocking discipline (`chump_b = 25.8%`, `off_turn = 2.5%`).

## League training dynamics

<!-- etude:league_dynamics -->

## Limits

- **One seed.** Every arm is seed `40902`; most single-slice gaps sit inside their 95% intervals, so the diagonal pattern, not any one cell, carries the macro-vs-guild result.
- **Strongest confound: one-seat versus two-seat training.** Specialists learn from one seat against frozen opponents, while the control learns from both seats of games against itself. The no-specialist self-pool ablation also trailed the control (`-2.15` points at `u300`). So part of the specialist deficit comes from the one-seat regime, not from specialization itself. Co-evolution is the test that separates the two.
- **MSH is excluded.** A deterministic engine hang (Task `4aa838`) kept MSH out of the eval sweeps, so the results cover 8 of the 9 training sets.

## Recommendation and revisit triggers

- **Keep homogeneous 2-seat self-play (`s1/s2-generalist-control`) as the standing 9-set continuation default** (`78.52%` at `u800`, `51.61%` vs `u0` at `u1200`, at `2.3×` lower L4 cost per learner transition than 1-seat `pool_league`).
- **Use Macro-Strategic (`aggro`/`midrange`/`control`) rather than Guild (`RW`/`BU`/`BG`) partitioning** when constructing specialist pools for league training: 3/3 clean on-slice diagonals, monotonic combat differentiation, and `3×` larger per-set training pools.
- **Do NOT reset LR/`tau` to fresh early-training scales (`1e-4`, `tau_scale=0.1`) on warm `u2500` weights:** keep conservative continuation (`PEAK_LR=5e-5`, mature `parent_tau`) to preserve combat discipline.
- **Revisit triggers:**
  1. Complete `s2-generalist-league@40902` (`u16 -> u600`) once Etude Server ingress upload clears and score equal-decision (`u600`) + equal-wall-time (`u1200`) H2H against `s2-generalist-control`.
  2. Test **symmetric 1-seat-per-learner co-evolution (`s2-specialist-coev`)** on shared `colab-g4-s8` or RunPod: co-evolution eliminates the 50% frozen-anchor drag and restores `2×` simulation efficiency (training both seats strictly on-policy).
  3. Fix `MSH` deterministic eval hang (Task `4aa838`) before re-enabling 9-set automated `etude eval` sweeps.

<details>
<summary>Appendix: Protocol, operational log, commits, run IDs, and settled spend</summary>

### Design committed before scoring
- **Warm anchor:** `big_scene_9set_jace_r2/jace-geometric-fast@40902` `u2500-ema` (`131,781,371` transitions, `sha256=d108602d94f5f6b9b2a5a1763571e0a9b9e3a51d80c555762d178e8cdcfda9ca`, `168,156,896` bytes).
- **Seed & cap:** Seed `40902` (exploratory single-seed screen), hard cap `$25.00` (`etude limit set archetype_league --max-usd 25`), Colab-only rentals + `$0` local M4 Max MLX `bf16` evals.
- **Defect filed:** Task `4aa838` — deterministic runaway memory/quicksort hang in `Game::finish_published_choice` on `msh-native-v4-16-s1-generalist-control-40902-u400` (unfinished seeds `97001, 97004, 97014`, `39.5 GiB` footprint).

### Dated operational log (same scientific questions)
- **2026-12-17:** Lowered `TRAIN_RESOURCES` (`vram_gb=18`) and `COEV_RESOURCES` (`vram_gb=20`) (`6ce7bb428e`, `4d3dc0acfc`) to fit 4-way packing inside `colab-g4-s8` (`80 GiB` usable VRAM). After 12.5h of continuous Colab G4 `HTTP 503`, switched cleanly to planned `colab-l4-4x-s2` fallback (`$0.00` spent on stalled G4 queue).
- **2026-12-18:** Fixed 22.03 GiB L4 CUDA fragmentation OOM (`PYTORCH_CUDA_ALLOC_CONF=expandable_segments:True` + `torch.cuda.empty_cache()` in `league.py`, `4d3dc0acfc`) and CUDA resume RNG device bug (`numerics_rng.to(device="cpu", dtype=torch.uint8)`, `87b0383382`). Added Stage 1B guild specialists (`RW, BU, BG`) on shared Track 6 `deck_stats` + `guild_labels` coordinates (`4d3dc0acfc`). Added `MANABOT_EVAL_POPS` filter (`7b5f42d366`) to evaluate all 8 non-MSH sets cleanly around defect `4aa838`.
- **2026-12-19:** Raised `STAGE1_MAX_USD` to `$3.00` and `TRAIN_MAX_ATTEMPTS` to `12` (`348414f131`, `dbb8a3649a`) after `s1-specialist-midrange` paused at `u790` on L4 lease boundary (`$2.47/$2.50`). Completed all 7 Stage 1A + Stage 1B runs and 440 sealed 8-set MLX eval runs (`0` failed).
- **2026-12-20:** Added Stage 1R schedule-reset probe (`s1-specialist-aggro-reset`, `9fa4f678ba`) and pinned winning Stage 1A specialist endpoints. Completed `s1-specialist-aggro-reset` (`u800`, `$2.38`, 64 new eval runs = 504 total).
- **2026-12-21–23:** Launched Stage 2A (`1047497346`, `control 1200u`, `self-pool 600u`, `league 600u`). `s2-generalist-control` succeeded at `u1200` (`$1.61`, 48 eval runs = 560 total). `s2-generalist-self-pool` paused at `u575` (`over_budget`), resumed cleanly on `3d9b8c8c9b` to `u584+` (`$2.39`, 12/12 attempts). `s2-generalist-league` OOM'd at `u16` (`21.43/22.03 GiB` with 7 compiled external opponent models on L4); fixed in `3d9b8c8c9b` by disabling per-opponent Inductor graphs for large pools (`external > 2`), keeping inactive lags on CPU, and offloading active opponent policies + EMA to CPU during `update_damped_iteration`. Five resume attempts for `s2-generalist-league` failed at ~3.5–4.3m with Etude Server `408 server_request_timeout` / `Broken pipe` on the `41 MB` base64 source archive upload; stopped cleanly at `$22.50` of `$25.00` with zero active rentals.

### Run ledger (`~$22.50` of `$25.00` settled as of 2026-12-23)

| Run (`@40902`) | Etude Run ID | Commit(s) | Status | Updates | Attempts | Settled Cost (L4) |
|---|---|---|---|---:|---:|---:|
| `s1-generalist-control` | `a17ca493d62d4501a9d03de00324205b` | `6ce7bb428e` | `done: succeeded` | 800 | 1/8 | `~10.80 CU (~$1.08)` |
| `s1-specialist-aggro` | `2c3731ad27604593999be01e3b2ade6d` | `87b0383382` | `done: succeeded` | 800 | 3/8 | `~24.50 CU (~$2.45)` |
| `s1-specialist-midrange` | `e7eb1459a0874919bbe490e79e8b252a` | `4d3dc0acfc`→`dbb8a3649a` | `done: succeeded` | 800 | 9/12 | `~25.44 CU (~$2.54)` |
| `s1-specialist-control` | `f64d3cd7f57a47b4920187ae0b6d8319` | `87b0383382` | `done: succeeded` | 800 | 2/8 | `~24.31 CU (~$2.43)` |
| `s1-guild-rw` | `7714d183e63c4704aa799f91f965d726` | `dbb8a3649a` | `done: succeeded` | 800 | 1/12 | `~26.01 CU (~$2.60)` |
| `s1-guild-bu` | `2968b8b273aa493290c3072d62b8e1c7` | `dbb8a3649a` | `done: succeeded` | 800 | 1/12 | `~23.44 CU (~$2.34)` |
| `s1-guild-bg` | `dbdb0e4c22074ef09559aa575718ae08` | `dbb8a3649a` | `done: succeeded` | 800 | 1/12 | `~24.39 CU (~$2.44)` |
| `s1-specialist-aggro-reset` | `59c8e232893f471e95b3730d0c124266` | `9fa4f678ba` | `done: succeeded` | 800 | 1/12 | `~23.77 CU (~$2.38)` |
| `s2-generalist-control` | `e66c01be50104e72b11a615e3c9d4be7` | `1047497346` | `done: succeeded` | 1,200 | 1/12 | `~16.09 CU (~$1.61)` |
| `s2-generalist-self-pool` | `87ec2723a7054eb0a5e2dc398e38d84c` | `1047497346`→`3d9b8c8c9b` | `done: lost (cap/attempts)` | 584+ (`u300` sealed) | 12/12 | `~23.91 CU (~$2.39)` |
| `s2-generalist-league` | `44e8db69d44f485ab422b959b01f8f74` | `1047497346` | `done: failed` (OOM at `u16`, fixed in `3d9b8c8c9b`) | 16 | 1/12 | `~1.19 CU (~$0.12)` |

</details>
