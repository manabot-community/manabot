# Small-Model Scene ExIt vs. Pure RL on TLA

> **Verdict: Inconclusive on end-of-turn ExIt — critical `SceneRows.turns` defect caught and fixed, plus two independent ExIt pathologies diagnosed.** All four stages ran to 100% evaluation coverage (**4,352 paired deals / 17,408 replay-verified games**, `0` failures, **`~$8.37` of `$25.00`** committed on Colab G4 + `$0` local M4 Max evals). Compact `w160l8-p4` RMSNorm+SwiGLU Scene `pure-rl` climbed cleanly from **46.29%** (`u400`) to **68.55% [65.92, 71.19]** vs. `native-v4` over 6 active hours (`u1402`/`u1446`, both seeds agreeing at `68.75%` and `68.36%`). Both ExIt arms collapsed immediately (`exit-pure` **6.15% [4.79, 7.62]** and `exit-hybrid` **27.93% [25.68, 30.18]** H2H vs. `pure-rl`), which traced directly to a silent bug in PR #1013 (`15c5b2`): `SceneRows.turns` returned the `Turn` graph-node index (`~30`) instead of `clock.turn_number`, truncating **every** Stage 2 and Stage 3 Scene end-of-turn rollout to **1 ply** (`commands/branch = 1.00`, `max = 1`). Beyond that bug (now fixed with a regression test in `manabot/scene/rows.py`), cross-checkpoint diagnostics exposed two real algorithmic pathologies in `search_exit` that survive the fix: **catastrophic forgetting on unsearched states** (land-drop accuracy fell from `99.7%` to `90.1%` / `93.6%`) and **uniform entropy drift** from `alpha=0.02` in iterated `regularized_update`.

## 1. What We Tried to Learn

Can online Expert Iteration (ExIt) beat pure damped-policy self-play (`pure-rl`) at **equal active wall time and equal dollar cost** on a compact Scene model where search rollouts are fast?

We ran a four-stage trial on a **5.78M-parameter `w160l8-p4` RMSNorm+SwiGLU Scene Transformer** (`5×32` BF16-aligned heads, `card_frames=False`, `ema=0.99` with warmup, scoring raw checkpoints uniformly across all arms) over closed-deck TLA trophy self-play:

1. **Stage 1 (`anchor`):** Train two independent warm `u400` anchors (`81001`, `81002`) on `colab-g4-s8`.
2. **Stage 2 (`probe`):** Measure throughput, phase breakdown, card-vector cache hit rate, RSS, and VRAM across `64/128/192/256` streams and `auto` vs. `manual` rollout mana.
3. **Stage 3 (`train`):** Fork `pure-rl`, `exit-hybrid` (1 ExIt + 1 RL step), and `exit-pure` from each seed's `u400` anchor with fresh Adam (`lr=1.0e-4`, `tau=0.01259`, 5-step warmup) for **6 active hours (`21,600 s`)**, packed symmetrically under `g4-6arm` (`6 GiB VRAM, 9 GiB RAM, 2 vCPUs` per arm) on `colab-g4-s8`.
4. **Stage 4 (`evaluate`):** Score `0h..6h` hourly checkpoints vs. `native-v4` (`64` deals/seed at `0h..5h`, `128` deals/seed at `6h`) and `2h/4h/6h` direct head-to-head (`64` deals/seed at `2h/4h`, `128` deals/seed = **1,024 replay-verified games per pairing pooled** at `6h`).

**Pre-committed control & clocks:** Control is `u400-pure-rl` on the same GPU and active-time clock (`21,600 s`). Realized wall/active ratios stayed within `4.4%` across arms (`pure-rl` `1.082–1.089`, `exit-hybrid` `1.049–1.050`, `exit-pure` `1.044–1.045`; below the pre-committed `5%` flag). All training ran on Colab G4 (`colab-g4-s8`) per the approved hardware change (no RunPod), staying well under the `$25.00` cap.

**Validity boundary:** Stage 1 (`anchor-u400`) and Stage 3 `pure-rl` did not invoke search and are **fully valid**. Stage 2 and Stage 3 `exit-pure` / `exit-hybrid` inadvertently executed **1-ply critic-lookahead ExIt** due to the `SceneRows.turns` bug; their strength and throughput numbers therefore **do not** answer the intended end-of-turn ExIt question and are recorded below as exploratory/diagnostic evidence.

## 2. Main Results

### 2.1 Valid Baseline: Compact `w160l8-p4` Scene `pure-rl` Is Fast and Strong

Starting from two independent `u400` anchors (`46.29% [42.97, 49.61]` vs. `native-v4`), `pure-rl` packed 6-wide on a single Colab G4 (`~170 updates/hr`, `~44k–45k games/hr`, `4.05–4.09 GiB` peak RSS, `3.64–3.85 GiB` peak VRAM) gained **+22.26 pp** over 6 active hours, reaching **68.55% [65.92, 71.19]** vs. `native-v4` at `u1402` (`s81001`) and `u1446` (`s81002`) with near-identical seed trajectories. Both endpoints saved full learner checkpoints in R2 (`~u1400+` mature Scene anchors ready for future forks at `$0` extra cost).

### 2.2 Held-Out Scores vs. `native-v4` (`0h–6h`, Deduplicated, 100% Valid)

All intervals are 95% whole-deal bootstrap CIs (`10,000` replicates, `4` games/deal).

| Active Time | `pure-rl` (valid) | `exit-hybrid` *(1-ply bug)* | `exit-pure` *(1-ply bug)* | `exit-hybrid − pure-rl` (paired) | `exit-pure − pure-rl` (paired) |
| --- | --- | --- | --- | --- | --- |
| **0h** (`u400`, 512g) | **46.29%** `[42.97, 49.61]`<br>*(s1 45.70 / s2 46.88)* | — | — | — | — |
| **1h** (512g/arm) | **53.32%** `[49.61, 57.03]`<br>*(s1 54.69 / s2 51.95)* | **40.23%** `[36.33, 44.14]`<br>*(s1 37.89 / s2 42.58)* | **15.04%** `[11.91, 18.16]`<br>*(s1 16.02 / s2 14.06)* | **−13.09 pp** `[−17.58, −8.79]` | **−38.28 pp** `[−42.78, −33.79]` |
| **2h** (512g/arm) | **53.91%** `[49.80, 58.01]`<br>*(s1 53.91 / s2 53.91)* | **37.70%** `[33.79, 41.60]`<br>*(s1 32.81 / s2 42.58)* | **17.58%** `[14.84, 20.51]`<br>*(s1 18.36 / s2 16.80)* | **−16.21 pp** `[−20.70, −11.91]` | **−36.33 pp** `[−41.02, −31.64]` |
| **3h** (512g/arm) | **62.11%** `[58.01, 66.21]`<br>*(s1 64.06 / s2 60.16)* | **41.21%** `[36.91, 45.31]`<br>*(s1 42.19 / s2 40.23)* | **11.72%** `[8.98, 14.65]`<br>*(s1 12.50 / s2 10.94)* | **−20.90 pp** `[−25.78, −15.82]` | **−50.39 pp** `[−55.08, −45.70]` |
| **4h** (512g/arm) | **66.60%** `[63.09, 70.12]`<br>*(s1 68.36 / s2 64.84)* | **43.95%** `[39.84, 48.05]`<br>*(s1 44.53 / s2 43.36)* | **10.74%** `[8.01, 13.67]`<br>*(s1 9.77 / s2 11.72)* | **−22.66 pp** `[−27.54, −17.97]` | **−55.86 pp** `[−60.55, −51.17]` |
| **5h** (512g/arm) | **63.28%** `[59.38, 67.19]`<br>*(s1 64.45 / s2 62.11)* | **44.73%** `[40.62, 48.63]`<br>*(s1 46.09 / s2 43.36)* | **15.23%** `[12.11, 18.55]`<br>*(s1 19.14 / s2 11.33)* | **−18.55 pp** `[−23.44, −13.67]` | **−48.05 pp** `[−52.54, −43.75]` |
| **6h** (1,024g/arm) | **68.55%** `[65.92, 71.19]`<br>*(s1 68.75 / s2 68.36)* | **43.65%** `[40.92, 46.39]`<br>*(s1 40.23 / s2 47.07)* | **13.67%** `[11.62, 15.72]`<br>*(s1 14.84 / s2 12.50)* | **−24.90 pp** `[−28.12, −21.58]` | **−54.88 pp** `[−58.01, −51.76]` |

### 2.3 Direct Head-to-Head (`2h`, `4h`, `6h` — Both Seeds Agree in Sign at Every Point)

| Pairing | 2h (128d / 512g) | 4h (128d / 512g) | 6h Endpoint (256d / 1,024g) | Per-Seed at 6h (128d / 512g each) |
| --- | --- | --- | --- | --- |
| `exit-hybrid` vs. `pure-rl` | **35.55%** `[31.84, 39.26]` | **30.47%** `[26.95, 33.79]` | **27.93%** `[25.68, 30.18]` | `s81001`: **25.59%** `[22.46, 28.71]` · `s81002`: **30.27%** `[26.95, 33.59]` |
| `exit-pure` vs. `pure-rl` | **9.77%** `[7.42, 12.30]` | **6.25%** `[4.30, 8.40]` | **6.15%** `[4.79, 7.62]` | `s81001`: **7.42%** `[5.27, 9.77]` · `s81002`: **4.88%** `[3.12, 6.64]` |
| `exit-hybrid` vs. `exit-pure` | **80.08%** `[76.95, 83.01]` | **83.98%** `[80.86, 86.91]` | **84.47%** `[82.42, 86.43]` | `s81001`: **80.86%** `[77.73, 83.98]` · `s81002`: **88.09%** `[85.55, 90.43]` |

## 3. Beyond the Score: How Gameplay Changed

The `behaviour` table (pooled vs. `native-v4`) shows *exactly* how the three arms diverged starting in Hour 1:

| Policy (Hour) | Games | Turns | Land Drop % | Casts / Game | Early Mana Use | Attack Decl % | Chump Attack % | Chump Block % | Opp-Turn Cast Rate |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `anchor-u400` (`0h`) | 512 | 20.14 | **99.7%** | 10.07 | 55.0% | 59.4% | 9.9% | 28.8% | 13.7% |
| `pure-rl` (`1h`) | 512 | 19.68 | 99.6% | 9.81 | 56.1% | 63.9% | 9.7% | 30.7% | 10.4% |
| **`pure-rl` (`6h`)** | **1,024** | **20.06** | **99.3%** | **9.90** | **59.1%** | **51.3%** | **4.5%** | **26.2%** | **9.2%** |
| `exit-hybrid` (`1h`) | 512 | 20.36 | 95.5% | 9.94 | 56.7% | 51.6% | 12.3% | 34.9% | 39.4% |
| `exit-hybrid` (`6h`) | 1,024 | 20.10 | **93.6%** | 9.74 | 54.5% | 62.0% | **11.6%** | **37.5%** | **40.7%** |
| `exit-pure` (`1h`) | 512 | 18.63 | **90.5%** | 8.27 | 49.4% | 60.8% | **18.0%** | **47.2%** | **50.0%** |
| `exit-pure` (`6h`) | 1,024 | 18.87 | **90.1%** | **8.40** | **50.6%** | 58.4% | **20.2%** | **47.1%** | **56.3%** |

- **`pure-rl`** tightened every combat fundamental: chump attacks dropped more than in half (`9.9% → 4.5%`), early mana efficiency rose (`55.0% → 59.1%`), and land drops stayed rock-solid (`99.3%`).
- **`exit-pure`** unlearned basic Magic inside the first 60 minutes: it started **missing ~10% of land drops** (`99.7% → 90.5%`), **doubled suicidal chump attacks** (`9.9% → 18.0% → 20.2%`), **nearly doubled chump blocks** (`28.8% → 47.2%`), cast `1.7` fewer spells per game, and fired instants off-turn whenever offered (`13.7% → 56.3%`).
- **`exit-hybrid`** showed every single symptom at half dose (`93.6%` land drops, `11.6%` chump attacks, `37.5%` chump blocks, `40.7%` opp-turn casts), confirming that the ExIt updates were actively fighting and overwhelming the interleaved RL updates.

## 4. Root-Cause Investigation: One Silent Engine Bug + Two Real ExIt Pathologies

### 4.1 Primary Cause of Collapse (and Inflated Stage 2 Speed): `SceneRows.turns` Returned the Graph Node Index

Inspecting the Stage 3 logs surfaced an immediate clue: `labels/median_top_two_gap_se` started at `2.7e-5` (nearly zero variance across 16 determinized opponent hands!) while `exit/roots` doubled in 15 minutes (`3,926 → 8,934`). Replaying the saved `anchor-u400@81001` checkpoint locally exposed the exact bug introduced in PR #1013 (`7ed1c397`, Task `15c5b2`):

- In Rust (`managym/src/scene/mod.rs:1323`), `Scene.turn` stores the **node index** of the `Turn` node in `scene.nodes` (typically `25–45`), while the actual `clock.turn_number` lives in the `Turn` node's first value column (`NodeData::Turn(Turn { turn: clock.turn_number, ... })`, `managym/src/scene/nodes.rs:198`).
- `manabot/scene/rows.py` exposed `SceneRows.turns` as `[row.turn for row in self.scenes]` — returning the `Turn` **node index** instead of the **game turn number**.
- In `managym/search.py:rollout_values`, `turn_horizon=1` stops a rollout branch when `turn >= root_turn + 1`. Because the `Turn` node index (`~30`) almost always exceeded `root_turn + 1`, **every Scene end-of-turn rollout terminated immediately at ply 1**:

| Metric on `anchor-u400@81001` (`turn_horizon=1`, 16 worlds) | Before Fix (what Stage 2 & 3 ran) | After Fix (`manabot/scene/rows.py`) |
| --- | ---: | ---: |
| Rollout commands / branch (`mean` / `median` / `p90` / `max`) | **1.00 / 1.0 / 1.0 / 1** | **2.66 / 2.0 / 6.0 / 16** |
| `leaf_turn − root_turn` (`min` / `median` / `max`) | **+21 / +30 / +41** (node index!) | **1.0 / 1.0 / 2.0** |
| `labels/median_top_two_gap_se` (cross-world spread) | `0.000226` | `0.004299` (**19×** higher) |
| `labels/override_rate` | `19.84%` (1-ply critic blind spots) | `4.65%` |
| `labels/kl_search_to_raw` | `0.1401` | `0.0193` |

Because 1-ply lookahead evaluates `V(s')` **before the opponent blocks or responds**, the policy learned to exploit 1-ply critic blind spots (suicidal chump attacks and premature casts that transiently bump `V(s')`), while `exit-pure`'s critic trained on `0.5 * search_V(1-ply) + 0.5 * outcome` and drifted sharply (`r(anchor)` fell to `0.693`).

**Fix landed on this branch:** Added `SceneRow.turn_number` (reading the `Turn` node's `value_start` entry), wired `SceneRows.turns` to return `row.turn_number` (`160/160` live TLA decisions verified identical to `obs.turn.turn_number`), and added a `SceneSpace` turn-limit parity regression test to `tests/sim/test_rollout_values.py` (which previously tested `_turn_limits` only on v11 and only checked `leaf_turns >= 1` on Scene).

### 4.2 Secondary Finding (Independent of the Bug): Unsearched-State Forgetting & `alpha=0.02` Uniform Entropy Drift

Evaluating all 5 checkpoints on the **same 1,756 decisions** sampled from 16 `anchor-u400` games (split into **973 uncontested** states with `anchor max_p >= 0.98`, such as playing lands, vs. **783 contested** states with `max_p < 0.98`) revealed a second failure mode that does **not** vanish when `SceneRows.turns` is fixed:

| Checkpoint | All Entropy | Uncontested (`>=0.98`) Entropy | Uncontested `anchorTopP` | Uncontested Top-1 Agr | Contested Entropy | Critic `r(anchor)` |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `anchor-u400` | `0.292` | `0.012` | `0.998` | `100.0%` | `0.640` | `1.000` |
| **`pure-rl` (`6h`)** | **`0.251`** | **`0.033`** | **`0.978`** | **`98.2%`** | **`0.522`** | **`0.921`** |
| `exit-hybrid` (`6h`) | `0.519` | **`0.294`** | **`0.854`** | `92.3%` | `0.800` | **`0.945`** |
| `exit-pure` (`1h`) | `0.702` | **`0.537`** | **`0.715`** | `83.8%` | `0.909` | `0.693` |
| `exit-pure` (`6h`) | `0.788` | **`0.625`** | **`0.681`** | `85.7%` | `0.991` | `0.705` |

Two structural mechanisms in `search_exit` / `search_target` drive this even when the critic is healthy (note `exit-hybrid` kept critic `EV = 0.933`, `r(anchor) = 0.945` via RL, yet still dropped uncontested `anchorTopP` from `0.998 → 0.854` and doubled live entropy from `0.35 → 0.66`):

1. **Zero constraint on unsearched states (`prior.max() >= 0.98`):** `select_search_roots` excludes every uncontested decision (including `99.7%` land drops), so `exit-pure` runs `~17,000` Adam steps (`~70 steps/gen × 245 gens`) exclusively on contested states with zero replay or KL anchor on uncontested states. The shared transformer trunk drifts on unsearched states, pulling land-drop confidence from `99.8%` down to `68.1%` (`90.1%` realized land drops) and pushing `96.7%` of all live decisions below `0.98` (tripling `roots/game` from `27 → 75`).
2. **Iterated `regularized_update` fixed point (`alpha=0.02`, `target_beta=0.10`):** Each generation computes $\pi_{t+1} \propto \pi_t^{\beta/(\alpha+\beta)} u^{\alpha/(\alpha+\beta)} \exp(Q/(\alpha+\beta))$ — putting `16.7%` exponent weight on the uniform distribution $u$ every step. Iterated across generations, the fixed point is $\pi_\infty(a) \propto \exp(Q(a)/\alpha)$. On a 4-action root with true `Q` gap `0.01`, $\pi_\infty$ collapses from `0.97` down to **`0.36`** in ~20 generations! With fixed end-of-turn search giving small true `Q` gains (`held_out_q_gain ≈ 0.0033` at `u400`), `alpha=0.02` acts as a strong entropy flattener on top of `learning.tau=0.01259` reverse-KL to `action_type_uniform`.

## 5. Recommendation & What Would Make Us Revisit

1. **Do NOT adopt `search_exit` as-is; keep `pure-rl` as the standing Scene training loop.** Even on compact `w160l8-p4` (5.78M params), `pure-rl` reached `68.55%` vs. `native-v4` in 6h on a shared 6-way Colab G4 (`~5.5 CU / ~$0.55` per seed!).
2. **Keep the Stage 0 throughput & infrastructure wins already landed on this branch** (persistent `_RolloutVectorCache`, `_load_slots_unencoded`, Rust parallel `_sample_closed_deck_worlds`, `rollout_mana_payment="auto"`, `checkpoint_every_seconds`, `SceneInference` card-vector cache counters, and the **`SceneRows.turns` fix + regression test**). Note that `SceneRows.turns` also fixed end-of-turn `flat_mirror` search for Scene checkpoints in Academy, evaluation, and Forge.
3. **Before re-running Stage 2 & Stage 3 on the existing `u400` anchors (~$6–8 budget):**
   - First re-run the cheap Stage 2 probe (`~$0.10–$0.50`) with the fixed `SceneRows.turns` to measure true end-of-turn (`~2.7` avg plies) Scene ExIt throughput and confirm how much faster than `v11-w384l8` (`14.1` labels/s) small-model Scene ExIt really is.
   - Decide whether the clean replication should keep the locked teacher (`alpha=0.02`) or first fix the two algorithmic leaks diagnosed above: (a) **set distillation `alpha=0`** (or keep `alpha` only in acting, letting the learner's `tau` handle exploration instead of compounding a `16.7%` uniform magnet every generation), and (b) **mix unsearched/uncontested self-play states (or anchor-KL / RL replay)** so `exit-pure` cannot forget land drops.
   - **Revisit triggers:** (1) Clean post-fix Stage 2 probe showing `>= 35–40` retained true end-of-turn labels/s at `w160l8-p4`; (2) a fixed-`alpha` + unsearched-anchor ExIt screen beating `pure-rl` at `u400` or on the already-saved `u1402`/`u1446` mature `pure-rl` checkpoints; (3) extending `manabot/eval/value_lens.py` to `ScenePolicy` to verify critic GapMSE before scaling to `w256l8-p4`.

## 6. Stage 2 Probe & Stage 3 Run Summary (Diagnostic Reference)

### Stage 2: 1-Ply Scene ExIt Throughput Probe (`colab-g4-s8`, RTX PRO 6000 Blackwell, BF16)

Measured from `anchor-u400@81001` on `colab-g4-s8-4cea2837dde6` (`48` host vCPUs, shared by 5 runs, `workers=4, threads=2`; ExIt cells ran **1-ply** due to `SceneRows.turns`, while `pure-rl-s256` and card-vector cache hit rates are valid):

| Cell | Streams / FwdRows | Rollout Mana | Active s | Rate | Retained Roots | Labels / active-s *(1-ply)* | Card-Vec Cache Hit | Peak RSS | Peak VRAM | New Dynamo Graphs |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `pure-rl-s256` *(valid)* | 256 / 512 | manual | 61.73 (4 upd) | 229.5 upd/hr | — | 2,815 tr/s | — | 5.50 GiB | 2.12 GiB | 0 |
| `exit-s64-f512-auto` | 64 / 512 | auto | 32.74 | 105.3 gen/hr | 1,796 | 54.9 | 99.75% (281) | 5.50 GiB | 2.35 GiB | 1 |
| `exit-s128-f1024-auto` | 128 / 1024 | auto | 32.02 | 105.8 gen/hr | 3,390 | 105.9 | 99.75% (297) | 5.59 GiB | 2.41 GiB | 0 |
| `exit-s192-f1024-auto` | 192 / 1024 | auto | 45.18 | 75.2 gen/hr | 5,042 | 111.6 | 99.78% (308) | 5.73 GiB | 2.44 GiB | 0 |
| `exit-s256-f2048-auto` | 256 / 2048 | auto | 57.24 | 59.5 gen/hr | 6,569 | 114.8 | 99.79% (312) | 4.94 GiB | 2.47 GiB | 0 |
| `exit-s128-f1024-manual` | 128 / 1024 | manual | 32.33 | 104.7 gen/hr | 3,454 | 106.8 | 99.76% (298) | 4.58 GiB | 2.47 GiB | 0 |

### Stage 1 & Stage 3 Realized Clocks, Footprint, and Endpoint Digests

| Run | Updates | Active s | Wall s (`w/a`) | Games | Learner Transitions | Opt Steps | Max RSS | Max VRAM | Final Checkpoint (`out/policies/...`) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| `anchor-u400@81001` *(valid)* | 400 | 7,508.2 | 7,662.3 (`1.021`) | 106,310 | 19,511,881 | 19,219 | 4.42 GiB | 3.83 GiB | `00000400-raw.safetensors` (`3a34aa53...1400b`) |
| `anchor-u400@81002` *(valid)* | 400 | 5,795.6 | 5,850.6 (`1.009`) | 106,407 | 20,116,339 | 19,801 | 4.61 GiB | 3.55 GiB | `00000400-raw.safetensors` (`69463716...3899`) |
| `s81001-u400-pure-rl@81001` *(valid)* | 1,002 | 21,608.5 | 23,384.9 (`1.082`) | 264,620 | 53,141,197 | 52,395 | 4.05 GiB | 3.64 GiB | `00001002-raw.safetensors` (`70114fef...7b9e`) |
| `s81002-u400-pure-rl@81002` *(valid)* | 1,046 | 21,607.3 | 23,530.2 (`1.089`) | 272,648 | 56,810,703 | 56,008 | 4.09 GiB | 3.85 GiB | `00001046-raw.safetensors` (`2b82e4f0...698f`) |
| `s81001-u400-exit-hybrid@81001` *(1-ply)* | 511 | 21,619.4 | 22,685.0 (`1.049`) | 101,645 | 12,592,881 | 24,488 | 3.79 GiB | 3.16 GiB | `00000511-raw.safetensors` (`78c7c327...e376`) |
| `s81002-u400-exit-hybrid@81002` *(1-ply)* | 537 | 21,631.8 | 22,709.6 (`1.050`) | 106,888 | 13,391,424 | 25,936 | 3.77 GiB | 2.96 GiB | `00000537-raw.safetensors` (`64c3a602...27bf`) |
| `s81001-u400-exit-pure@81001` *(1-ply)* | 244 | 21,662.9 | 22,618.6 (`1.044`) | 31,308 | 2,115,242 | 16,782 | 3.37 GiB | 2.98 GiB | `00000244-raw.safetensors` (`424e4ef7...2001`) |
| `s81002-u400-exit-pure@81002` *(1-ply)* | 246 | 21,610.3 | 22,582.8 (`1.045`) | 31,548 | 2,194,269 | 17,380 | 3.44 GiB | 2.89 GiB | `00000246-raw.safetensors` (`6b772928...c012`) |

<details>
<summary>Operational Log &amp; Run Provenance (Run IDs, Commits, Launcher Spend)</summary>

### Operational Log

- **2026-12-11:** Design approved with one operational hardware change (keeping the same question, model, teacher, and equal-active-time matching): run all GPU stages on Colab only (`colab-g4-s8` preferred, `colab-l4-4x-s2` fallback; no RunPod). Set `max_hours=11.9` on Colab G4 jobs so short anchors/probes never truncate scarce G4 leases.
- **2026-12-11:** Stage 1 warm `u400` anchors completed on `colab-g4-s8` (commit `e45f91b3e3ec`): `anchor-u400@81001` (`9d5533537cf94e2db3134376ea96a3f8`, `~11.14 CU / ~$1.11`) and `anchor-u400@81002` (`41e4939de2a649eeb42718f42df3e5ab`, `~14.52 CU / ~$1.45`).
- **2026-12-12:** Stage 2 6-cell probe (`31a0f05cffc043de9e8d7ad41f0e6a16`, commit `9a7b4221a833`) completed on `colab-g4-s8-4cea2837dde6` (`~4.49 CU / ~$0.45` settled). Stage 4 `0h` anchors (`small_exit/evals-9ce515dd9648`, 128/128 deals) completed (`~3.81 CU / ~$0.38`).
- **2026-12-12:** Launched Stage 3 6-arm trial (`g4-6arm`, commit `e62df7436456`, `max_training_seconds=21600`, `checkpoint_every_seconds=3600`): `s81001-u400-pure-rl@81001` (`186c68a6fe6b4641b73f26aa2f0c5627`, `~5.56 CU / ~$0.56`), `s81001-u400-exit-pure@81001` (`b65a3cbdc1fe45f8aec76b4278881bc6`, `~5.48 CU / ~$0.55`), `s81001-u400-exit-hybrid@81001` (`27d1d36bc0f5422ba3a3ab1ca5294b1b`, `~5.46 CU / ~$0.55`), `s81002-u400-pure-rl@81002` (`2b5efe7e26014386be008a47c408a3ef`, `~9.19 CU / ~$0.92`), `s81002-u400-exit-pure@81002` (`3f8cb46c4ea140c0bbab03d585ccf797`, `~11.31 CU / ~$1.13`), `s81002-u400-exit-hybrid@81002` (`7d22027c32e94602b8b12e3099ec6168`, `~10.79 CU / ~$1.08`).
- **2026-12-12:** `s81002-u400-pure-rl@81002` hit a truncated trailing JSONL line in `game_errors.open_ledger` after host ENOSPC around `u462–u463`; fixed in commit `e3279c520d0b` and resumed in place. Raised `COLAB_MAX_ATTEMPTS = 12` (`cbc24ce5fd5d`) so runs crossing ~65-minute Colab `exit 75` cycles finished `21,600 s` cleanly. When `colab-g4-s8-4cea2837dde6`'s courier later wedged during an Etude Server timeout storm, all three `81002` runs were resumed from clean R2 `exit 75` checkpoints onto a fresh 11.9h `colab-g4-s8` where all 3 reached `6.00–6.01h` active.
- **2026-12-12:** Completed Stage 4 held-out scoring (`100%` of 4,352 deduplicated deals / 17,408 valid games, `0` dropped, `0` failed): `s81001` `0h/1h/2h/3h/5h/6h-native` + `s81002` `0h` on Colab (`~$0.44` total across shards `evals-9ce515dd9648`, `evals-8cd4e70b1e5e`, `evals-d42232d44a59`, `evals-a60159fe4c8d-2`, `evals-e8f7fa725a11-2`, `evals-6e598db07f8d-2`), and remaining `2,880` deals (`s81001` `4h`/`6h-h2h` and `s81002` `1h..6h`) locally on 128 GB Apple M4 Max (`ETUDE_EVAL_WORKERS=1`, `$0.00`, `~3.2 GiB` peak RSS, commit `dfbda6db15`). Note: an earlier unsplit `small-exit-6h-s81001-agents-v1` tournament shares the exact `768` match IDs of the split `6h-native`/`6h-h2h` shards; all tables above deduplicate by `match` ID.
- **2026-12-12:** Total launcher spend across all four stages settled at **`~$8.37` of `$25.00`** committed (`$0.00` in flight; zero orphan `small_exit` runs or rentals).
- **2026-12-12:** Root-caused ExIt collapse to `SceneRows.turns` returning the `Turn` node index instead of `clock.turn_number` (`manabot/scene/rows.py`), plus unsearched-state forgetting and `alpha=0.02` uniform entropy drift. Fixed `SceneRows.turns` with a `SceneSpace` turn-limit parity regression test in `tests/sim/test_rollout_values.py`.

</details>
