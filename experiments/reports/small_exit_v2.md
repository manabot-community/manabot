# Fixed Scene ExIt vs. Saved Pure-RL Controls on TLA

**Keep `pure-rl` as the standing Scene training loop. The six-hour comparison is still open.** At two active hours, the repaired Expert Iteration (ExIt) arms scored **44.14% [40.82, 47.46]** (`exit-hybrid`) and **24.22% [21.09, 27.54]** (`exit-pure`) head-to-head against saved `pure-rl` controls. Both training seeds trailed. Land drops recovered to **99.9%** and **99.5%**, respectively, close to the starting policy's 99.7%. Keep the three tested distillation defaults for ExIt.

## 1. What We Tried to Learn

With true end-of-turn Scene rollouts (`SceneRows.turns` fixed) and the three ExIt distillation leaks repaired, does online Expert Iteration (`exit-hybrid` or `exit-pure`) beat or match continued pure damped-policy self-play (`pure-rl`) at **6 active hours** and comparable dollar cost on compact `w160l8-p4` Scene (`5.78M` params) over closed-deck TLA trophy self-play?

The replication reused the saved anchors and controls. These three ExIt defaults were in place before it began. [Original `small_exit` study](small_exit.md)

1. **Pure mirror-descent distillation (`SearchTargetLearning.target_alpha = 0.0`).** The target is `pi_target ∝ pi_prior * exp(Q / target_beta)`. Setting `alpha=0.0` removes the previous 16.7% uniform exponent weight from distillation. Acting search keeps `SearchTeacher.alpha = 0.02`, and the learner's `tau = 0.01259` handles exploration on searched roots.
2. **Unsearched-state self-KL anchoring (`SearchExit.unsearched_anchor_ratio = 1.0`).** Multi-action decisions that skip search can contribute rows from completed games. Each ExIt batch samples these rows uniformly up to a 1:1 ratio with searched roots. An anchor row uses `policy_target = prior` and `tau_mask = 0` to preserve decision confidence, and receives a terminal-outcome target when `value_coef > 0`.
3. **Terminal-outcome critic targets (`SearchTargetLearning.outcome_blend = 1.0`).** `exit-pure` trains its critic on completed-game outcomes `{-1, 0, +1}` across both searched and anchor rows. `exit-hybrid` updates its critic in its interleaved RL step (`value_coef=0.0` during distillation).

- **Saved controls.** The `small_exit` `u400` anchors scored 46.29% [42.97, 49.61] versus `native-v4`. The saved `pure-rl` six-hour controls reached 68.55% [65.92, 71.19]. Only the repaired ExIt arms trained.
- **Matched clocks & seeds:** Two independent training seeds (`81001`, `81002`), forked with fresh Adam (`lr=1.0e-4`, `tau=0.01259`, 5-step warmup) for **6 active hours (`21,600 s`)** on shared Colab G4 (zero RunPod), exporting hourly raw checkpoints (`1h..6h`), under a **`$10.00`** total cost cap.
- **Paired held-out evaluation:** Closed-deck TLA trophy deals in `bf16` (4 crossed legs per deal, `$0` local M4 Max MLX): `64` deals/seed (`512` games pooled) at `1h..5h` vs. `native-v4` and `2h/4h` H2H, plus `128` deals/seed (`1,024` games pooled per pairing) at the `6h` endpoint, alongside gameplay (`behaviour`) rollups and the 16-game/seed `anchor-u400` uncontested-state retention and critic correlation audit.
- **Pre-run expectation:** Eliminating `SceneRows.turns`, `alpha=0.02` drift, unsearched forgetting, and `search_V` bootstrapping should keep land drops near `~99%`, entropy healthy, and `exit-pure`'s critic near `pure-rl`, with `exit-hybrid` our best guess to compete with `pure-rl` at equal active time.

## 2. Main Results

### 2.1 Held-Out Scores vs. `native-v4` (`0h–2h` Interim)

All four Stage 3 runs reached 2.09–2.13 active hours before Colab exhausted paid compute units. Interim M4 Max MLX scoring of the saved one- and two-hour checkpoints completed all 3,584 games with replay verification and zero failures. It used `bf16` on the same held-out deals `0..63` as `small_exit`. The 14 official Etude evaluation shards are still pending. All confidence intervals use 10,000 whole-deal bootstrap replicates with four games per deal.

| Active Time | `pure-rl` (saved `small_exit`) | Old `exit-hybrid` *(1-ply bug)* | **Fixed `exit-hybrid` (`v2`, interim)** | Old `exit-pure` *(1-ply bug)* | **Fixed `exit-pure` (`v2`, interim)** |
| --- | --- | --- | --- | --- | --- |
| **0h** (`u400`, 512g) | **46.29%** `[42.97, 49.61]` | — | — | — | — |
| **1h** (512g/arm) | **53.32%** `[49.61, 57.03]`<br>*(s1 54.69 / s2 51.95)* | 40.23% | **48.05%** `[44.34, 51.76]`<br>*(s1 46.48 / s2 49.61)* | 15.04% | **37.30%** `[33.40, 41.21]`<br>*(s1 36.33 / s2 38.28)* |
| **2h** (512g/arm) | **53.91%** `[49.80, 58.01]`<br>*(s1 53.91 / s2 53.91)* | 37.70% | **48.63%** `[44.53, 52.73]`<br>*(s1 46.88 / s2 50.39)* | 17.58% | **32.62%** `[28.91, 36.33]`<br>*(s1 33.59 / s2 31.64)* |
| **3h–5h** (`1,536g/arm` sched.) | 62.11% → 66.60% → 63.28% | 41.2%–44.7% | *0/1,536 played (paused at 2.1h)* | 10.7%–15.2% | *0/1,536 played (paused at 2.1h)* |
| **6h** (`1,024g/arm` sched.) | **68.55%** `[65.92, 71.19]` | 43.65% | *0/1,024 played (paused at 2.1h)* | 13.67% | *0/1,024 played (paused at 2.1h)* |

### 2.2 Direct Head-to-Head at `2h` (128 Paired Deals, 512 Games per Pairing)

Both training seeds agree in sign across all three pairings:

| Pairing (`2h` vs. `2h`) | Old `small_exit` *(1-ply bug)* | **Fixed `small_exit_v2` (`2h`, interim)** | Per-Seed (`64` deals / `256` games each) |
| --- | ---: | ---: | --- |
| `exit-hybrid` vs. `pure-rl` | 35.55% | **44.14%** `[40.82, 47.46]` (**+8.6 pp**) | `s81001`: **41.02%** `[37.11, 44.92]` · `s81002`: **47.27%** `[41.80, 52.34]` |
| `exit-pure` vs. `pure-rl` | 9.77% | **24.22%** `[21.09, 27.54]` (**+14.5 pp**) | `s81001`: **21.88%** `[17.58, 26.17]` · `s81002`: **26.56%** `[22.27, 30.86]` |
| `exit-hybrid` vs. `exit-pure` | 80.08% | **69.92%** `[66.41, 73.24]` | `s81001`: **63.67%** `[58.59, 68.75]` · `s81002`: **76.17%** `[72.27, 80.09]` |

*(At `4h` and `6h`, `0 / 512` and `0 / 1,024` H2H games per pairing have been played yet because Stage 3 paused at `~2.1h`.)*

### 2.3 Training Throughput and Numerical Guards Through `~2.1h`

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

At the matched one-hour checkpoint, land drops rose from 95.5% to 99.8% in `exit-hybrid` and from 90.5% to 99.7% in `exit-pure`. Off-turn casting fell from 39.4% to 16.6% in the hybrid and from 50.0% to 17.6% in pure ExIt. By two hours, the hybrid chump-attacked less often than `anchor-u400` (8.2% versus 9.9%). Pure ExIt still chump-attacked 11.6% of the time, and its off-turn cast rate rose again to 25.1%.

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

### 3.3 What the Training Logs Suggest

1. **Unsearched decisions held up best in the hybrid.** Self-KL anchors make those decisions part of the policy loss. Removing uniform smoothing from the search targets and the `tau` term from anchor rows removes two pressures toward higher entropy. At two hours the hybrid still picked the anchor's top action on 99.2% of uncontested states in both seeds, with 0.962–0.973 mean probability on that action. Pure ExIt agreed 96.8–97.2% of the time, and its probability fell to 0.847–0.876 as entropy increased from hour one to hour two.
2. **Pure ExIt's critic still drifted.** We expected terminal-outcome targets to keep correlation with the anchor critic near `pure-rl`. At two hours, `r(anchor)` was 0.664–0.715 for `exit-pure` and 0.981 for `pure-rl`. Limited outcome data is a plausible contributor. Pure ExIt saw 2,693–3,662 games per seed by the pause, versus about 90,000 for `pure-rl` by two hours. The critic supplies the search leaf value. Pure ExIt's override split-half agreement fell from 73.8% to 48.6%, and its share of uncontested decisions fell to 27–31%. As more decisions qualified for search, the first seed had only 8,352 anchor rows for 10,610 searched roots in its last generation. These trends suggest a feedback loop worth testing. The correlation measures drift from the anchor, and critic accuracy against game outcomes remains open.
3. **The hybrid gained strength slowly.** Its point estimate versus `native-v4` rose from 46.29% at the anchor to 48.63% at two hours. It finished 18–20 RL updates and the same number of ExIt updates per seed by the pause. Pure RL finished 346–359 updates per seed by two hours. That gap in experience is a plausible reason for the hybrid's head-to-head deficit. The experiment matches active time and leaves learning per game unresolved.

### 3.4 Strongest Confounds & Limits

1. **Incomplete `6h` horizon (primary limit):** Stage 3 paused at `2.09–2.13h / 6.0h`. On `s81002`, `exit-hybrid` is already `47.27% [41.80, 52.34]` H2H vs. `pure-rl` at `2h`; whether `exit-hybrid` narrows or closes the gap over `2h → 6h` remains open until the queued runs finish.
2. **Combined changes since `small_exit`.** The repaired end-of-turn horizon and three distillation changes all shipped together. The two-hour scores versus `native-v4` improved by 10.93 and 15.04 percentage points for the hybrid and pure arms, respectively. Separate contributions to strength and decision retention are unresolved.
3. **Two training seeds.** The hybrid scored 41.02% and 47.27% head-to-head against `pure-rl`, a 6.25 percentage-point gap. The confidence intervals resample deals within this cohort. Evidence across training seeds comes from the two independent forks.
4. **Interim local scoring & shared host packing:** `1h/2h` numbers come from scratch local M4 Max MLX `bf16` scoring (zero failed games, same `0..63` deals) rather than persisted R2 `etude eval` tournaments, and Stage 3 ran `6–7`-wide on Colab G4 vs. `6`-wide for saved `pure-rl` (`~1.01–1.05` vs. `1.08–1.09` wall/active ratio).

## 4. Recommendation & What Would Make Us Revisit

Keep the three tested `search_exit` defaults on this branch. The repaired arms retained basic gameplay better through the interim checkpoints, particularly the hybrid's choices on uncontested states. Keep `pure-rl` for Scene training on current evidence. It led both arms on both seeds at two hours and gathered about 90,000 games per seed, compared with 2,693–5,487 per ExIt run by the pause.

On December 12, Jack Heart directed the campaign to pause after Colab exhausted its paid compute units.

> Do NOT rent RunPod or relaunch training right now — park cleanly at after-experiment-review with the interim status so we can resume from the saved R2 checkpoints once the second Colab account is wired up.

- Revisit the training-loop decision when the original four runs reach six active hours and the official held-out games are scored. Once the second Colab account is available and continuation is authorized, check the existing run IDs. The jobs are already queued and may resume when capacity returns.
- If `exit-hybrid` still trails at six hours, test it from the saved mature `u1402`/`u1446` pure-RL checkpoints or evaluate more RL updates per ExIt generation.
- Revisit `exit-pure` when a critic change can be tested against outcomes with more games or explicit critic regularization.

<details>
<summary>Exploratory Stage 2 throughput probe</summary>

The probe screened search batch sizes at `anchor-u400@81001` on shared Colab G4 (`bf16`, five concurrent runs, `workers=4`, `threads=2`). The earlier horizon diagnostic measured about 2.7 rollout commands per branch after the turn-number fix.

| Search streams / forward rows | Active s (wall s) | Gen/hr | Roots (anchors / candidates) | Labels / active-s | Reproducible overrides / active-s | Held-out Q gain | Split-half agreement | Median gap SE | Override rate | Search KL | Cache hit (misses) | Peak RSS | Peak VRAM | New graphs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `64/512` | 109.7 (111.1) | 32.4 | 1,785 (1,785 / 6,235) | 16.27 | 1.19 | +0.0143 | 94.62% | 0.00680 | 10.14% | 0.0660 | 99.94% (281) | 4.99 GiB | 2.35 GiB | 1 |
| `128/1024` | 158.0 (160.1) | 22.5 | 3,556 (3,556 / 12,561) | 22.51 | 1.84 | +0.0163 | 93.19% | 0.00747 | 11.75% | 0.0714 | 99.96% (298) | 5.14 GiB | 2.41 GiB | 0 |
| `192/1024` | 204.4 (207.2) | 17.4 | 5,324 (5,324 / 18,172) | 26.05 | 1.98 | +0.0167 | 93.37% | 0.00665 | 10.95% | 0.0709 | 99.97% (310) | 4.38 GiB | 2.44 GiB | 0 |

The replication used `192/1024`. It gave the highest label throughput and reproducible overrides per active second in this screen, with zero search fallbacks.

</details>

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
- **2026-12-12 21:25 UTC:** The hosted run list still showed all four original jobs queued for `colab-g4-s8` with no paid compute units available, each at two of 12 attempts.

### Resume &amp; Official Evaluation Commands

After authorized continuation, check the existing queue and verify all four runs reached six active hours. Recover the run source at `4274f58848ed` and verify the evaluation environment there before scoring. Run the official evaluation on M4 Max MLX with one worker, then build the report from the scoring revision.

```sh
ETUDE_EVAL_WORKERS=1 ETUDE_EVAL_DEVICE=mlx OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 \
  doppler run -p loopflow -c prd -- uv run --no-sync python -m etude eval experiments/small_exit_v2.py --source r2://manabot/jobs
doppler run -p loopflow -c prd -- uv run --no-sync python -m etude report experiments/small_exit_v2.py --source r2://manabot/jobs --open
```

</details>
