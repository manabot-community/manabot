# Fixed Scene ExIt vs. Saved Pure-RL Controls on TLA

> **Verdict: Inconclusive on 6h ExIt (paused at `2.1h / 6h` awaiting Colab CU top-up); keep the three distillation fixes as `search_exit` defaults and keep `pure-rl` as the standing Scene training loop.** After fixing `SceneRows.turns` (true ~2.7-ply end-of-turn rollouts) and three distillation leaks (`target_alpha=0.0`, 1:1 unsearched self-KL anchors with zero `tau` pull, `outcome_blend=1.0`), the post-fix throughput probe succeeded at **`26.05` labels/active-s** (`+0.0167` held-out Q gain, `93.4%` split-half agreement) and all four Stage 3 runs crossed **`2.09–2.13h` active** before Colab exhausted paid compute units (`~$1.59` settled, `~$7.51` of `$10.00` committed, zero active rentals; all 4 runs remain queued to auto-resume). Local `$0` interim scoring of the saved `1h` and `2h` checkpoints (`3,584 / 3,584` replay-verified closed-deck TLA games; `0` of `14` official `etude eval` shards played yet) shows the fixes **eliminated the `small_exit` behavioral collapse**: land-drop retention jumped to **`99.9%`** (`exit-hybrid`) and **`99.5%`** (`exit-pure`), `exit-hybrid` kept `99.2%` uncontested Top-1 agreement and critic `r(anchor) = 0.95–0.97`, and `exit-hybrid` climbed above `anchor-u400` (`46.3% → 48.6%` vs. `native-v4`, `+10.9 pp` over buggy `small_exit`). Even with all four defects fixed, however, both arms still trail `pure-rl` at `2h` on both seeds (`exit-hybrid` **`44.14%` `[40.82, 47.46]`** H2H; `exit-pure` **`24.22%` `[21.09, 27.54]`** H2H) because `pure-rl` sees `16–33×` more games per hour and `exit-pure`'s critic still overfits on `~2.7k–3.7k` binary terminal outcomes (`r(anchor) = 0.66–0.72`).

## 1. What We Tried to Learn

With true end-of-turn Scene rollouts (`SceneRows.turns` fixed) and the three ExIt distillation leaks repaired, does online Expert Iteration (`exit-hybrid` or `exit-pure`) beat or match continued pure damped-policy self-play (`pure-rl`) at **6 active hours** and comparable dollar cost on compact `w160l8-p4` Scene (`5.78M` params) over closed-deck TLA trophy self-play?

**What changed in `manabot/` before running (promoted as `search_exit` defaults with unit tests):**

1. **Pure mirror-descent distillation (`SearchTargetLearning.target_alpha = 0.0`):** `distillation_policy` and `search_target_quality` now default to `alpha=0.0` (`pi_target ∝ pi_prior * exp(Q / target_beta)`), removing the `16.7%` per-generation uniform magnet that previously collapsed a `0.97` prior to `0.36` over ~20 generations. Acting search keeps `SearchTeacher.alpha = 0.02`, and the learner's `tau = 0.01259` handles exploration on searched roots.
2. **Unsearched-state self-KL anchoring (`SearchExit.unsearched_anchor_ratio = 1.0`):** Multi-action live decisions that skip search (`prior.max() >= 0.98`, fewer than two retained offers, or gate-skipped `mana_payment` decisions) still spend zero search rollouts, but are collected from completed games as `AnchorTarget` rows and subsampled uniformly up to `1:1` with searched roots into every ExIt batch (`policy_target = prior`, `tau_mask = 0` so reverse-KL to uniform does not erode high-confidence priors, and terminal outcome critic target when `value_coef > 0`).
3. **Terminal-outcome critic anchoring (`SearchTargetLearning.outcome_blend = 1.0`):** `exit-pure`'s critic trains purely on completed-game outcomes `{-1, 0, +1}` across both searched and anchor rows, removing self-bootstrapping drift from shallow `search_V`. (`exit-hybrid` continues to leave critic updates to its interleaved RL step via `value_coef=0.0`.)

**Control, reused artifacts, and design:**

- **Zero redundant control compute:** Reuses the saved `small_exit` `u400` raw anchors (`46.29% [42.97, 49.61]` vs. `native-v4`) and hourly `1h..6h` `pure-rl` raw controls (`68.55% [65.92, 71.19]` vs. `native-v4` at `6h`) directly from R2. Only fixed `exit-pure` and `exit-hybrid` train.
- **Matched clocks & seeds:** Two independent training seeds (`81001`, `81002`), forked with fresh Adam (`lr=1.0e-4`, `tau=0.01259`, 5-step warmup) for **6 active hours (`21,600 s`)** on shared Colab G4 (zero RunPod), exporting hourly raw checkpoints (`1h..6h`), under a **`$10.00`** total cost cap.
- **Paired held-out evaluation:** Closed-deck TLA trophy deals in `bf16` (4 crossed legs per deal, `$0` local M4 Max MLX): `64` deals/seed (`512` games pooled) at `1h..5h` vs. `native-v4` and `2h/4h` H2H, plus `128` deals/seed (`1,024` games pooled per pairing) at the `6h` endpoint, alongside gameplay (`behaviour`) rollups and the 16-game/seed `anchor-u400` uncontested-state retention and critic correlation audit.
- **Pre-run expectation:** Eliminating `SceneRows.turns`, `alpha=0.02` drift, unsearched forgetting, and `search_V` bootstrapping should keep land drops near `~99%`, entropy healthy, and `exit-pure`'s critic near `pure-rl`, with `exit-hybrid` our best guess to compete with `pure-rl` at equal active time.

## 2. Main Results

### 2.1 Stage 2 Post-Fix Throughput Probe (**Exploratory** — Completed)

Measured from `anchor-u400@81001` on shared Colab G4 (`RTX PRO 6000 Blackwell`, `bf16`, `48` host vCPUs, 5 concurrent runs, `workers=4, threads=2`, `~3.13 CU / ~$0.31` settled) with all four fixes active (true end-of-turn `~2.7`-ply rollouts, `target_alpha=0.0`, `1:1` unsearched anchors, `outcome_blend=1.0`):

| Cell | Active s (Wall s) | Gen/hr | Roots (`Anchors` / `Cand`) | Labels / active-s | Reprod Overrides/s | `held_out_q_gain` | `split_half` | `median_gap_se` | `override_rate` | `kl_search` | Cache Hit (Misses) | Peak RSS | Peak VRAM | New Graphs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `exit-s64-f512-auto` | 109.7 (111.1) | 32.4 | 1,785 (`1,785` / `6,235`) | 16.27 | 1.19 | `+0.0143` | 94.62% | `0.00680` | 10.14% | `0.0660` | 99.94% (281) | 4.99 GiB | 2.35 GiB | 1 |
| `exit-s128-f1024-auto` | 158.0 (160.1) | 22.5 | 3,556 (`3,556` / `12,561`) | 22.51 | 1.84 | `+0.0163` | 93.19% | `0.00747` | 11.75% | `0.0714` | 99.96% (298) | 5.14 GiB | 2.41 GiB | 0 |
| **`exit-s192-f1024-auto`** | **204.4 (207.2)** | **17.4** | **5,324 (`5,324` / `18,172`)** | **26.05** | **1.98** | **`+0.0167`** | **93.37%** | **`0.00665`** | **10.95%** | **`0.0709`** | **99.97% (310)** | **4.38 GiB** | **2.44 GiB** | **0** |

- **What the probe learned:** True end-of-turn search on `w160l8-p4` reaches **`26.05` labels/active-s** (nearly `2×` `v11-w384l8`'s `14.1` labels/s, and ~`4.3×` slower than the buggy 1-ply `111.6` labels/s, matching ~`2.7`-ply rollout depth). Label signal is strong and well-calibrated: `held_out_q_gain = +0.0143` to `+0.0167`, `split_half_agreement = 93.2%–94.6%`, `median_top_two_gap_se = 0.0067–0.0075` (`~250×` above buggy 1-ply `2.7e-5`), `99.97%` card-vector cache hit rate, `0` fallbacks, and exact `1:1` unsearched anchors drawn from `60.3%–61.2%` uncontested decisions.
- **Next step taken:** Selected **`192/1024`** (`+15.7%` throughput over `128/1024`, highest reproducible overrides/s `1.98`, lowest RSS `4.38 GiB`, zero fallbacks) for Stage 3.

### 2.2 Held-Out Scores vs. `native-v4` (`0h–2h` Interim; `3h–6h` Missing / Paused)

All four Stage 3 runs crossed `2.09–2.13h` active before Colab exhausted paid compute units (`35%` of the `6.0h` target; `0` of `14` official R2 `etude eval` shards run yet). To inspect learning dynamics before committing the remaining `~3.9h` of CU, we scored the saved `1h` and `2h` raw checkpoints locally on Apple M4 Max MLX (`$0.00`, `bf16`, `0.84 GiB` peak RSS, **`3,584 / 3,584`** replay-verified games valid, `0` failures, scratch-only on the same held-out deal IDs `0..63` as `small_exit`). All CIs are 95% whole-deal bootstraps (`10,000` replicates, `4` games/deal).

| Active Time | `pure-rl` (saved `small_exit`) | Old `exit-hybrid` *(1-ply bug)* | **Fixed `exit-hybrid` (`v2`, interim)** | Old `exit-pure` *(1-ply bug)* | **Fixed `exit-pure` (`v2`, interim)** |
| --- | --- | --- | --- | --- | --- |
| **0h** (`u400`, 512g) | **46.29%** `[42.97, 49.61]` | — | — | — | — |
| **1h** (512g/arm) | **53.32%** `[49.61, 57.03]`<br>*(s1 54.69 / s2 51.95)* | 40.23% | **48.05%** `[44.34, 51.76]`<br>*(s1 46.48 / s2 49.61)* | 15.04% | **37.30%** `[33.40, 41.21]`<br>*(s1 36.33 / s2 38.28)* |
| **2h** (512g/arm) | **53.91%** `[49.80, 58.01]`<br>*(s1 53.91 / s2 53.91)* | 37.70% | **48.63%** `[44.53, 52.73]`<br>*(s1 46.88 / s2 50.39)* | 17.58% | **32.62%** `[28.91, 36.33]`<br>*(s1 33.59 / s2 31.64)* |
| **3h–5h** (`1,536g/arm` sched.) | 62.11% → 66.60% → 63.28% | 41.2%–44.7% | *0/1,536 played (paused at 2.1h)* | 10.7%–15.2% | *0/1,536 played (paused at 2.1h)* |
| **6h** (`1,024g/arm` sched.) | **68.55%** `[65.92, 71.19]` | 43.65% | *0/1,024 played (paused at 2.1h)* | 13.67% | *0/1,024 played (paused at 2.1h)* |

### 2.3 Direct Head-to-Head at `2h` (Paired, 128 Deals / 512 Games Pooled per Pairing)

Both training seeds agree in sign across all three pairings:

| Pairing (`2h` vs. `2h`) | Old `small_exit` *(1-ply bug)* | **Fixed `small_exit_v2` (`2h`, interim)** | Per-Seed (`64` deals / `256` games each) |
| --- | ---: | ---: | --- |
| `exit-hybrid` vs. `pure-rl` | 35.55% | **44.14%** `[40.82, 47.46]` (**+8.6 pp**) | `s81001`: **41.02%** `[37.11, 44.92]` · `s81002`: **47.27%** `[41.80, 52.34]` |
| `exit-pure` vs. `pure-rl` | 9.77% | **24.22%** `[21.09, 27.54]` (**+14.5 pp**) | `s81001`: **21.88%** `[17.58, 26.17]` · `s81002`: **26.56%** `[22.27, 30.86]` |
| `exit-hybrid` vs. `exit-pure` | 80.08% | **69.92%** `[66.41, 73.24]` | `s81001`: **63.67%** `[58.59, 68.75]` · `s81002`: **76.17%** `[72.27, 80.09]` |

*(At `4h` and `6h`, `0 / 512` and `0 / 1,024` H2H games per pairing have been played yet because Stage 3 paused at `~2.1h`.)*

### 2.4 Stage 3 Runtime, Throughput & Numerical Guards Through `~2.1h` (R2 Training Logs)

| Run (`0h → ~2.1h` active) | Updates | Active s | Games | Learner Transitions | `uncontested_frac` (`start → last`) | `roots / anchors` (`last gen`) | `held_out_q_gain` (`start → last`) | Peak RSS | Peak VRAM | Rejected / Nonfinite |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `s81001-u400-exit-hybrid` | 36 *(18+18)* | 7,660.2 | 4,906 | 568,946 | `60.0% → 52.0%` | `8,391 / 8,391` | `+0.0151 → +0.0131` | 3.71 GiB | 2.76 GiB | `0 / 0` |
| `s81002-u400-exit-hybrid` | 40 *(20+20)* | 7,524.8 | 5,487 | 610,464 | `58.1% → 53.1%` | `7,293 / 7,293` | `+0.0124 → +0.0089` | 3.67 GiB | 2.82 GiB | `0 / 0` |
| `s81001-u400-exit-pure` | 19 | 7,604.7 | 3,662 | 324,647 | `59.7% → 26.9%` | `10,610 / 8,352` | `+0.0142 → +0.0157` | 3.46 GiB | 2.74 GiB | — |
| `s81002-u400-exit-pure` | 14 | 7,683.5 | 2,693 | 277,431 | `56.5% → 30.8%` | `11,360 / 11,270` | `+0.0118 → +0.0163` | 3.50 GiB | 2.87 GiB | — |
| *Ref: saved `pure-rl` (`2h`)* | *346–359* | *7,201–7,203* | *~90,000* | *~18M* | *—* | *—* | *—* | *4.05–4.09 GiB* | *3.64–3.85 GiB* | *`0 / 0`* |

Both `exit-hybrid` seeds completed zero rejected or nonfinite steps and zero search fallbacks (`s81002-u400-exit-pure` logged up to `30` search fallbacks in one late generation as its policy flattened).

## 3. Beyond the Numbers: Gameplay, Retention, and Why Things Worked or Failed

### 3.1 Realized Gameplay (`behaviour` Table Pooled vs. `native-v4`, 512 Games/Row)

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

**The fixes cured the behavioral collapse:** land drops rose from `93.6% → 99.9%` (`4,044/4,047`) in `exit-hybrid` and `90.1% → 99.5%` (`4,036/4,057`) in `exit-pure`; chump attacks improved below `anchor-u400` in `exit-hybrid` (`9.9% → 8.2%`) and nearly halved in `exit-pure` (`20.2% → 11.6%`); off-turn instant spam fell from `40.7% → 16.6%` (`exit-hybrid`) and `56.3% → 25.1%` (`exit-pure`).

### 3.2 Uncontested-State Retention & Critic Correlation Audit (16 `anchor-u400` Games/Seed)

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

### 3.3 Why Things Worked — and Why Both Arms Still Trail `pure-rl` at `2h`

1. **What worked (`target_alpha=0.0` + 1:1 unsearched self-KL anchors with `tau_mask=0`):** In `exit-hybrid`, live `uncontested_fraction` stayed flat (`52%–53%`), exact `1:1` anchors held on every generation, uncontested `anchorTopP` (`0.962–0.973`) matched `pure-rl-6h` (`0.959–0.963`), and uncontested Top-1 agreement stayed `99.2%` on both seeds. Even in `exit-pure`, uncontested Top-1 agreement rose from `85.7% → 96.8%–97.2%` and land drops rose from `90.1% → 99.5%`.
2. **Refutation — `outcome_blend=1.0` alone did NOT prevent `exit-pure` critic drift:** Before running, we expected pure terminal-outcome critic targets (`{-1, 0, +1}`) to keep `exit-pure`'s critic near `pure-rl` (`r ≈ 0.95+`). Instead, `exit-pure`'s critic correlation still fell to **`r(anchor) = 0.664–0.715`** by `2h` (matching the `0.693–0.705` drift in old `small_exit`). The cause is sample size, not `search_V` bootstrapping: `exit-pure` fits its value head solely to high-variance binary outcomes across only `~192` games per generation (`2,693–3,662` games in 2h vs. `~90,000` for `pure-rl`). Because the search leaf evaluator *is* the value head, critic drift immediately degrades search label quality (`override_split_half_agreement` fell `73.8% → 48.6%` in `exit-pure` vs. holding `66%–69%` in `exit-hybrid`), pulls `uncontested_fraction` down to `27%–31%`, doubles searched `roots/gen` (`5.4k–7.3k → 10.6k–11.4k`), slows generation rate (`14` gens in `2.13h` on `s2`), and eventually starves unsearched anchors below `1:1` (`8,352` vs. `10,610` on `s1`).
3. **Why `exit-hybrid` still trails `pure-rl` at `2h` despite healthy internals:** `exit-hybrid` has everything working cleanly — healthy critic (`r=0.95–0.97`), strong search labels (`+0.009–0.015` held-out Q gain, `93%` split-half), `99.9%` land drops, and net improvement over `anchor-u400` (`46.3% → 48.6%`). The remaining drag at `2h` is pure throughput: in `2.1h`, `exit-hybrid` completed `36–40` total updates (`18–20` ExIt + `18–20` RL, `4,906–5,487` games) whereas `pure-rl` completed `346–359` updates (`~90,000` games, `16–18×` more games) while still climbing steeply from `u400`.

### 3.4 Strongest Confounds & Limits

1. **Incomplete `6h` horizon (primary limit):** Stage 3 paused at `2.09–2.13h / 6.0h`. On `s81002`, `exit-hybrid` is already `47.27% [41.80, 52.34]` H2H vs. `pure-rl` at `2h`; whether `exit-hybrid` narrows or closes the gap over `2h → 6h` remains open until the queued runs finish.
2. **Co-changed fixes vs. old `small_exit`:** Both `SceneRows.turns` (1-ply → ~2.7-ply) and the three distillation fixes changed between `small_exit` and `small_exit_v2`. The `+10.9/+15.0 pp` win-rate jump reflects all four fixes together, while uncontested land-drop and `anchorTopP` retention directly isolate the distillation fixes.
3. **Two-seed variance:** At `2h`, `s81001` (`41.0%` H2H) and `s81002` (`47.3%` H2H) differ by `6.2 pp`; a final method claim across close margins needs both seeds agreeing at `6h` (and a third seed if split).
4. **Interim local scoring & shared host packing:** `1h/2h` numbers come from scratch local M4 Max MLX `bf16` scoring (zero failed games, same `0..63` deals) rather than persisted R2 `etude eval` tournaments, and Stage 3 ran `6–7`-wide on Colab G4 vs. `6`-wide for saved `pure-rl` (`~1.01–1.05` vs. `1.08–1.09` wall/active ratio).

## 4. Recommendation & What Would Make Us Revisit

**Best-guess recommendation from current evidence:**

1. **Keep the three distillation fixes as `search_exit` defaults (`target_alpha=0.0`, `unsearched_anchor_ratio=1.0` with `tau_mask=0`, `outcome_blend=1.0`).** Already landed and unit-tested on this branch; they cleanly eliminate uncontested-state forgetting (`99.5%–99.9%` land drops) and uniform-entropy drift at negligible compute cost.
2. **Keep `pure-rl` as the standing Scene training loop.** It leads both fixed ExIt arms at `2h` on both seeds (`55.9%` vs. `exit-hybrid`, `75.8%` vs. `exit-pure`) with `16–33×` higher game throughput.
3. **Finish the paused `2.1h → 6.0h` replication once Colab CU is topped up (`~25–30 CU` / `~$2.50–$3.00`),** then run official local `$0` `etude eval` (`~15–20 min`, `<1 GiB` RSS) to settle `exit-hybrid` vs. `pure-rl` at `6h` before deciding whether to keep investing in `u400` ExIt.

**What would make us revisit:**

- **Immediate resume (`6h` endpoint):** Top up Colab CU so the 4 queued Stage 3 runs auto-resume from `~2.1h` to `6.0h` with zero lost progress, then run official `etude eval` and update this report and `ledger.tsv`.
- **If `exit-hybrid` still trails `pure-rl` at `6h` from `u400`:** (a) Fork ExIt from the saved mature **`u1402`/`u1446` `pure-rl` checkpoints** (`68.6%` vs. `native-v4`) where pure RL's marginal gain per hour is smaller, and/or (b) raise **`hybrid_rl_steps`** (e.g., `4–8` RL updates per ExIt generation) so `exit-hybrid` retains RL game throughput while still distilling high-leverage search overrides.
- **Before retrying `exit-pure`:** Fix low-game-count critic drift (`~192` games/gen) — e.g., regularize the critic toward its EMA/anchor or train the value head on cheap unsearched RL games — because `outcome_blend=1.0` alone does not stabilize `exit-pure`'s leaf evaluator.

<details>
<summary>Operational Log, Run Provenance &amp; Resume Commands</summary>

### Operational Log &amp; Spend

- **2026-12-12 (commit `e1b218b6ccf9`):** Landed the three ExIt distillation defaults (`target_alpha=0.0`, 1:1 unsearched self-KL anchors with `tau_mask=0`, `outcome_blend=1.0`), unit tests (`tests/training/test_search_exit.py`), docs (`docs/training-loop.md`), and `experiments/small_exit_v2.py` pre-run design.
- **2026-12-12 16:00–16:58 UTC (commit `75f3a9e531`):** `server.etude.gg` outage (`HTTP 503` / `server_request_refused`). No runs launched, `$0.00` spent.
- **2026-12-12 17:36–17:58 UTC (commit `4274f58848ed`):** `server.etude.gg` recovered with `colab-g4-s8-e3b5f703af8e` live. Set `$10.00` cap on `small_exit_v2` and completed Stage 2 probe `small_exit_v2/throughput-probe-colab-g4@81001` (`595947db66ff4a298a3688d27bea868d`, `1/3` attempts, `exit_code=0`, `~3.13 CU / ~$0.31` settled; shared by 5 runs). Selected `--search-streams 192 --forward-rows 1024`.
- **2026-12-12 18:02–20:32 UTC (commit `4274f58848ed`):** Launched Stage 3 (`--stage train --search-streams 192 --forward-rows 1024 --rent colab-g4-s8`; shared by 7 runs on `colab-g4-s8-e3b5f703af8e`):
  - `s81001-u400-exit-pure@81001` (`f91cb7e9bc6f40fc86b467616892731a`): `u19` logged (`20` server updates), `7,604.7 s` (`2.11h` active), `1h` (`u11`, `3,853.8 s`) &amp; `2h` (`u19`, `7,604.7 s`) raw checkpoints + resume state saved in R2, `~3.26 CU (~$0.33)` settled, `2/12` attempts.
  - `s81001-u400-exit-hybrid@81001` (`72374487a58c444bb65b4179dfbe1d5b`): `u36` logged (`37` server updates), `7,660.2 s` (`2.13h` active), `1h` (`u19`, `3,736.3 s`) &amp; `2h` (`u33`, `7,211.6 s`) raw checkpoints + resume state saved in R2, `~3.25 CU (~$0.32)` settled, `2/12` attempts.
  - `s81002-u400-exit-pure@81002` (`3f7df50475fa4cbbacf3518663d19e6e`): `u14` logged (`15` server updates), `7,683.5 s` (`2.13h` active), `1h` (`u8`, `3,938.7 s`) &amp; `2h` (`u14`, `7,683.5 s`) raw checkpoints + resume state saved in R2, `~3.15 CU (~$0.32)` settled, `2/12` attempts.
  - `s81002-u400-exit-hybrid@81002` (`50be104f781046878e9c91d62f13dcf1`): `u40` logged (`41` server updates), `7,524.8 s` (`2.09h` active), `1h` (`u17`, `3,662.3 s`) &amp; `2h` (`u39`, `7,520.3 s`) raw checkpoints + resume state saved in R2, `~3.14 CU (~$0.31)` settled, `2/12` attempts.
- **2026-12-12 20:32 UTC:** Colab exhausted paid compute units (`Colab account has no paid compute units remaining`), terminating `colab-g4-s8-e3b5f703af8e`. Zero active rentals (`etude machines`); all 4 Stage 3 runs remain safely queued (`~$1.59` settled across all 5 runs; `~$7.51` of `$10.00` committed including `$5.92` in-flight reservations).
- **2026-12-12 20:54–21:02 UTC:** Completed local M4 Max MLX interim diagnostics (`$0.00`, zero R2 writes): 16-game/seed uncontested-state retention &amp; critic audit (`46 s`, `1.16 GiB` RSS) plus `1h`/`2h` held-out TLA scoring (`3,584` replay-verified games, `0` failures, `301 s`, `0.84 GiB` peak RSS).

### Resume &amp; Official Evaluation Commands

Once paid Colab CU is topped up (~`25–30 CU`), all 4 queued runs auto-resume on `server.etude.gg`. After all 4 runs end at `6.0h`, run official local M4 Max MLX evaluation (`$0.00`, `~15–20 min`):

```sh
ETUDE_EVAL_WORKERS=1 ETUDE_EVAL_DEVICE=mlx OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 \
  doppler run -p loopflow -c prd -- uv run etude eval experiments/small_exit_v2.py --source r2://manabot/jobs
doppler run -p loopflow -c prd -- uv run etude report experiments/small_exit_v2.py --source r2://manabot/jobs --open
```

</details>
