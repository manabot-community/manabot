# Big Scene 9-set geometric expansion curriculum with CRN probes and WSD LR

**Exploratory — paused pre-consolidation at `u845`–`u1143` (Colab account exhausted paid compute units; all four runs are parked cleanly in R2 for auto-resume).**

This four-arm Colab study tests whether staging a 9-set Limited self-play run (`W384L12_P6`, 41.4M params, 69,178 playable real 17Lands trophy pools across `FDN, VOW, FRA, TLA, FIN, TMT, MSH, HOB, SPM`, 2,360 eligible nonbasic cards) through a cross-set geometric card-pool expansion curriculum (`64 -> 128 -> 256 -> 512 -> 1024 -> 2,360` nonbasics) or uniform set-by-set expansion improves held-out 9-set playing strength over flat 9-set training under a Warmup-Stable-Decay (WSD) learning-rate schedule. It also runs observe-only Periodic CRN Progress Probes every 50 updates to calibrate dynamic stage-advancement triggers before wiring closed-loop control.

**Headline interim read (all 126 local M4 Max MLX held-out tournaments complete: 2,016/2,016 deals, 8,064/8,064 valid games, 0 failed):** Before consolidation (`u250`–`u1000`), `flat-9set` leads at `60.76%` (`u750`) and `65.80%` (`u1000`) against `native-v4`, but both fast curricula stay within noise of it despite restricted training pools: `geometric-expansion-fast` tied `flat-9set` at `u500` (`51.22%` vs `51.22%`, paired `0.00 pp [-3.99, +3.99]`) using only 512 nonbasic cards (22% of the pool) and trailed by just `-2.08 pp [-6.25, +1.91]` at `u750` (`58.68%` vs `60.76%`) before playing a single update on the full 2,360-card pool; `set-by-set-9` trailed by `-0.69 pp [-4.69, +3.30]` at `u750` (`60.07%`, without having seen `MSH`) and `-2.43 pp [-6.08, +1.05]` at `u1000` (`63.37%`). In contrast, `geometric-expansion-slow` (250u/stage, still on 256 cards at `u750`) fell `-10.07 pp [-14.24, -5.90]` behind (`50.69%`). The primary curriculum question remains **open** until all four arms finish `u1250`–`u2500` WSD consolidation and direct `u2500` head-to-head — in E1 (`four_set_curriculum.md`), uniform expansion trailed joint by `-4.69 pp` at the end of staging before overtaking it by `+4.19 pp` after 200 consolidation updates.

Even before consolidation, the runs already answered four concrete design questions: (1) our cross-set card ranking had a 4:1 small-set bias that starved `TLA` and `FIN` while over-feeding `TMT`, `HOB`, and `SPM`; (2) `250u`/stage over-invested in narrow projected pools, saturating `cards-128` by `+150u` while diverging 22 pp between in-stage mastery and full-pool strength; (3) projected early stages inflated self-play games by `+42%` (`~250` vs `~177` decisions/game), adding `+24–27%` learner transitions and `+20%` active G4 time per update; and (4) observe-only CRN probes confirmed zero catastrophic forgetting (`old/stage_start >= 48.8%` across every transition) and gave clean thresholds for a future closed-loop trigger.

## Experiment design

All four arms train from scratch at seed `40902` on standing `tla-v4` Scene `W384L12_P6` (`bf16` CUDA, `streams=256`, `transitions=64`, `minibatch_rows=256`, `epochs=1`, `ema=0.99` with warmup, `checkpoint_weights="ema"`, `tau` on standing 4,000-update `IterationSchedule`). WSD LR warms linearly over 25 updates to `1e-4`, holds flat through all expansion stages, and decays by cosine to `1e-5` during final consolidation. Every arm runs observe-only CRN progress probes every `50u` (`63` deals = 7 deals/set × 4 crossed legs = `252` games per cohort/opponent cell; `504` games single-cohort, `1,008` games two-cohort).

| Arm | Deck schedule (`same_group_prob=1.0`, equal 1/9 set weights at full pool) | Full pool reached | WSD cosine decay (`1e-4 -> 1e-5`) |
| --- | --- | --- | --- |
| `flat-9set` | Control: all 9 sets and all 69,178 real train pools from `u1` | `u1` | `u1501 -> u2500` (1,000u) |
| `geometric-expansion-fast` | Cross-set `64 -> 128 -> 256 -> 512 -> 1024 -> full` nonbasics, 150u/stage (10u blends) | `u751` | `u1501 -> u2500` (1,000u) |
| `geometric-expansion-slow` | Same nested card-pool ladder, 250u/stage (10u blends) | `u1251` | `u1751 -> u2500` (750u) |
| `set-by-set-9` | Uniform set-by-set `FDN -> VOW -> FRA -> TLA -> FIN -> SPM -> TMT -> HOB -> MSH`, 100u/stage (10u blends) | `u801` | `u1501 -> u2500` (1,000u) |

Held-out evaluation plays 16 disjoint playable held-out deals per set (`144` deals = `576` crossed games per checkpoint) against `native-v4` locally on M4 Max MLX (`bf16`, `ETUDE_EVAL_WORKERS=1`, `$0` rental). Whole-deal 95% confidence intervals resample the 144 paired deals (10,000 bootstrap draws).

## Pre-consolidation held-out results (`u250`–`u1000`)

| Checkpoint | Arm | Active stage at save | 9-set score vs `native-v4` (95% CI) | Paired vs `flat-9set` (95% CI) | Active train (h) | Transitions |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| `u250` | `flat-9set` | `all-9set` (2,360 cards) | **39.76%** [36.28, 43.23] | — | 2.81 (L4) | 10.91M |
| `u250` | `set-by-set-9` | 3/9 sets (`FDN..FRA`) | **35.07%** [31.77, 38.54] | −4.69 pp [−8.68, −0.69] | 1.22 (G4) | 10.88M |
| `u250` | `geometric-expansion-fast` | `cards-128` | **32.29%** [28.47, 36.11] | −7.47 pp [−11.63, −3.30] | 1.26 (G4) | 11.95M |
| `u250` | `geometric-expansion-slow` | `cards-64` | **30.56%** [27.26, 34.03] | −9.20 pp [−13.19, −5.21] | 1.15 (G4) | 11.38M |
| `u500` | `flat-9set` | `all-9set` (2,360 cards) | **51.22%** [47.57, 54.86] | — | 6.07 (L4) | 22.82M |
| `u500` | `geometric-expansion-fast` | `cards-512` (22% of pool) | **51.22%** [47.40, 55.03] | +0.00 pp [−3.99, +3.99] | 3.17 (G4) | 27.97M |
| `u500` | `set-by-set-9` | 5/9 sets (`FDN..FIN`) | **50.69%** [46.88, 54.34] | −0.52 pp [−4.69, +3.47] | 2.80 (G4) | 23.86M |
| `u500` | `geometric-expansion-slow` | `cards-128` | **40.10%** [36.46, 43.75] | −11.11 pp [−15.10, −7.12] | 3.01 (G4) | 27.00M |
| `u750` | `flat-9set` | `all-9set` (2,360 cards) | **60.76%** [57.12, 64.41] | — | 8.11 (L4) | 34.55M |
| `u750` | `set-by-set-9` | 8/9 sets (all except `MSH`) | **60.07%** [56.25, 63.89] | −0.69 pp [−4.69, +3.30] | 4.43 (G4) | 36.28M |
| `u750` | `geometric-expansion-fast` | `cards-1024` (0u on `full`) | **58.68%** [55.03, 62.50] | −2.08 pp [−6.25, +1.91] | 5.32 (G4) | 42.81M |
| `u750` | `geometric-expansion-slow` | `cards-256` | **50.69%** [46.53, 54.69] | −10.07 pp [−14.24, −5.90] | 5.39 (G4) | 43.82M |
| `u1000` | `flat-9set` | `all-9set` | **65.80%** [62.33, 69.27] | — | 9.70 (L4) | 46.45M |
| `u1000` | `set-by-set-9` | `all-9set` (full from `u801`) | **63.37%** [59.90, 67.01] | −2.43 pp [−6.08, +1.05] | 6.22 (G4) | 47.75M |

Two contrasts jump out when separating updates from exposure and active time:

1. **Equal-update scores mask a 24–27% transition surplus on the geometric-expansion arms.** By `u750`, `geometric-expansion-fast` (`42.81M`) and `geometric-expansion-slow` (`43.82M`) had processed roughly a quarter more learner transitions than `flat-9set` (`34.55M`) and `set-by-set-9` (`36.28M`), and took 20–22% more active G4 hours per update than `set-by-set-9` (`5.32–5.39h` vs `4.43h` on the same shared G4 host). At matched G4 active hours (`~6.1h`), `set-by-set-9` was already at `u1000` (`63.37%`) while `geometric-expansion-fast` and `slow` were paused around `u838`–`u816`.
2. **On `set-by-set-9`, the entire pre-consolidation gap sits on unseen sets.** Splitting `set-by-set-9` into seen vs unseen sets against `flat-9set` on matched deals:
   - `u250`: seen (3 sets) `+0.52 pp [-6.77, +7.81]` (`38.02%` vs `37.50%`); unseen (6 sets) `-7.29 pp [-11.98, -2.34]` (`33.59%` vs `40.89%`).
   - `u500`: seen (5 sets) `+3.12 pp [-2.19, +8.44]` (`51.88%` vs `48.75%`); unseen (4 sets) `-5.08 pp [-11.72, +1.56]` (`49.22%` vs `54.30%`).
   - `u750`: seen (8 sets) `+0.59 pp [-3.52, +4.49]` (`61.72%` vs `61.13%`); unseen (`MSH` only, 16 deals) `-10.94 pp [-25.00, +3.12]` (`46.88%` vs `57.81%`).
   Once `MSH` entered at `u801`, `set-by-set-9`'s `MSH` score jumped `+9.3 pp` (`46.9% -> 56.2%`) by `u1000`.

### Per-set breakdown (`64` valid games per set/arm/update)

| Checkpoint & arm | FDN | VOW | FRA | TLA | FIN | TMT | MSH | HOB | SPM | 9-set mean |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `u250` `flat-9set` | 35.9% | 37.5% | 39.1% | 32.8% | 32.8% | 50.0% | 43.8% | 42.2% | 43.8% | **39.8%** |
| `u250` `set-by-set-9` (3/9) | 39.1% | 34.4% | 40.6% | 26.6% | 34.4% | 46.9% | 25.0% | 37.5% | 31.2% | **35.1%** |
| `u250` `geo-fast` (`128`) | 26.6% | 34.4% | 31.2% | 17.2% | 29.7% | 50.0% | 31.2% | 34.4% | 35.9% | **32.3%** |
| `u250` `geo-slow` (`64`) | 26.6% | 28.1% | 23.4% | 20.3% | 23.4% | 50.0% | 31.2% | 35.9% | 35.9% | **30.6%** |
| `u500` `flat-9set` | 40.6% | 51.6% | 54.7% | 42.2% | 54.7% | 60.9% | 46.9% | 62.5% | 46.9% | **51.2%** |
| `u500` `geo-fast` (`512`) | 39.1% | 51.6% | 54.7% | 43.8% | 46.9% | 65.6% | 50.0% | 60.9% | 48.4% | **51.2%** |
| `u500` `set-by-set-9` (5/9) | 56.2% | 54.7% | 54.7% | 43.8% | 50.0% | 62.5% | 43.8% | 43.8% | 46.9% | **50.7%** |
| `u500` `geo-slow` (`128`) | 35.9% | 37.5% | 37.5% | 23.4% | 45.3% | 50.0% | 35.9% | 56.2% | 39.1% | **40.1%** |
| `u750` `flat-9set` | 53.1% | 54.7% | 64.1% | 60.9% | 62.5% | 65.6% | 57.8% | 67.2% | 60.9% | **60.8%** |
| `u750` `set-by-set-9` (8/9) | 56.2% | 62.5% | 67.2% | 59.4% | 60.9% | 67.2% | 46.9% | 59.4% | 60.9% | **60.1%** |
| `u750` `geo-fast` (`1024`) | 56.2% | 60.9% | 68.8% | 45.3% | 51.6% | 73.4% | 57.8% | 59.4% | 54.7% | **58.7%** |
| `u750` `geo-slow` (`256`) | 42.2% | 43.8% | 60.9% | 29.7% | 57.8% | 68.8% | 48.4% | 51.6% | 53.1% | **50.7%** |
| `u1000` `flat-9set` | 62.5% | 67.2% | 75.0% | 59.4% | 67.2% | 68.8% | 64.1% | 67.2% | 60.9% | **65.8%** |
| `u1000` `set-by-set-9` (9/9) | 59.4% | 62.5% | 70.3% | 57.8% | 60.9% | 71.9% | 56.2% | 65.6% | 65.6% | **63.4%** |

At `u750`, `geometric-expansion-fast` beat `flat-9set` on `TMT` (`+7.8 pp`), `VOW` (`+6.2 pp`), `FRA` (`+4.7 pp`), and `FDN` (`+3.1 pp`) — yet lost the 9-set mean because of a steep deficit on `TLA` (`-15.6 pp`, `45.3%` vs `60.9%`) and `FIN` (`-10.9 pp`, `51.6%` vs `62.5%`). The next two sections explain why.

## Beyond win rate: how gameplay and self-play changed

Candidate-seat behavior pooled across all nine held-out sets (`576` games per row):

| Checkpoint & arm | Mean turns | Land drop | Cast rate | Attack rate | Block rate | Chump atk | Chump blk | Main-2 cast | Early mana |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `u250` `flat-9set` | 20.47 | 100.0% | 95.4% | 53.0% | 77.9% | 11.1% | 23.5% | 14.4% | 1.54 |
| `u250` `geo-fast` | 20.66 | 98.1% | 94.9% | 42.1% | 68.0% | 11.1% | 21.8% | 52.0% | 1.46 |
| `u250` `geo-slow` | 19.84 | 98.7% | 96.5% | 51.2% | 83.0% | 11.9% | 25.3% | 48.6% | 1.45 |
| `u250` `set-by-set-9` | 20.81 | 99.3% | 94.6% | 53.4% | 90.4% | 10.7% | 28.7% | 17.6% | 1.50 |
| `u500` `flat-9set` | 20.73 | 99.9% | 96.8% | 48.2% | 72.5% | 7.3% | 20.8% | 33.0% | 1.59 |
| `u500` `geo-fast` | 21.64 | 99.5% | 94.8% | 38.1% | 75.7% | 5.4% | 17.9% | 44.6% | 1.51 |
| `u500` `geo-slow` | 20.24 | 98.7% | 95.2% | 44.8% | 64.4% | 7.9% | 21.7% | 44.1% | 1.49 |
| `u500` `set-by-set-9` | 20.91 | 99.7% | 96.0% | 50.4% | 78.1% | 7.4% | 28.4% | 41.7% | 1.58 |
| `u750` `flat-9set` | 20.80 | 99.8% | 95.8% | 53.2% | 76.4% | 5.8% | 21.0% | 36.1% | 1.60 |
| `u750` `geo-fast` | 20.92 | 99.3% | 95.7% | 49.7% | 78.9% | 6.2% | 20.9% | 58.1% | 1.59 |
| `u750` `geo-slow` | 21.01 | 98.9% | 95.7% | 44.9% | 74.7% | 5.9% | 18.3% | 48.0% | 1.56 |
| `u750` `set-by-set-9` | 21.14 | 100.0% | 95.3% | 49.3% | 77.0% | 5.4% | 23.9% | 42.5% | 1.60 |
| `u1000` `flat-9set` | 20.76 | 99.7% | 95.7% | 51.5% | 70.1% | 4.7% | 20.0% | 35.2% | 1.67 |
| `u1000` `set-by-set-9` | 20.51 | 99.7% | 95.9% | 56.4% | 73.5% | 6.0% | 21.4% | 56.9% | 1.64 |

Three behavioral patterns stand out across checkpoints:

- **Combat discipline and tempo improve steadily in all four arms.** Chump-attack rate falls by more than half from `u250` to `u1000` (`11.1% -> 4.7%` on `flat-9set`), while early-turn mana expenditure climbs monotonically (`1.54 -> 1.67`). Notably, both geometric-expansion arms developed stronger **Main-2 spell discipline** much earlier (`48.6–52.0%` Main-2 cast rate at `u250` and `58.1%` at `u750` on `geo-fast`, vs `14.4% -> 35.2%` on `flat-9set`), and `set-by-set-9` caught up to `56.9%` at `u1000`.
- **Under-exposed sets induce a passive, chump-blocking combat posture that flips immediately on exposure.** At `u750`, before `MSH` entered `set-by-set-9`, it attacked only `41.3%` and blocked `84.1%` (`25.6%` chump blocks) on `MSH`, compared with `52.2%` attack / `72.8%` block (`20.7%` chump blocks) for `flat-9set`. Two hundred updates into `MSH` exposure (`u1000`), `set-by-set-9` flipped to `48.6%` attack and `15.4%` chump blocks (`-10.2 pp`) as its `MSH` win rate jumped `+9.3 pp`. The exact same signature explains `geometric-expansion-fast`'s split at `u750`: passive on starved `FIN` (`49.3%` attack, `85.4%` block, `24.9%` chump blocks vs `flat-9set`'s `59.6%` / `76.5%` / `15.2%`) and `TLA` (`53.4%` attack, `82.0%` block), yet *more aggressive and faster* than `flat-9set` on well-covered `TMT` (`57.2%` vs `52.8%` attack, `19.86` vs `21.09` turns, `73.4%` win rate).
- **Narrow projected pools made self-play games 42% longer.** In self-play, `flat-9set` and `set-by-set-9` averaged `172–180` and `173–202` decision rows per game (`~46k–51k` rows/update). During `cards-256` and `cards-512` (`25–38%` replaced maindecks, `27–34%` duplicate nonbasics), `geometric-expansion-fast` and `slow` jumped to **`243–255` decisions/game** (`~66k` rows/update) while value loss dipped from `~0.071` to `~0.050–0.058`. High-redundancy removal/common mirrors dragged boards out and made outcomes more predictable. As soon as `geometric-expansion-fast` hit `full` real pools at `u751`, self-play dropped right back to `187.5` decisions/game (`49.5k` rows/update).

## Why things worked — and where the design broke

### 1. Unstratified cross-set frequency starved `TLA` and `FIN` 4:1

`_normalized_frequency` normalized each card's copy count by the number of training pools in its set so huge corpora wouldn't drown out small corpora — **but did not normalize by set size (distinct card count)**. Small sets (`HOB`: 185 nonbasics, `SPM`: 195, `TMT`: 208) naturally have ~1.6–1.8× higher per-card copy rates than large sets (`TLA`: 324, `FIN`: 327). Ranking globally by copies/pool therefore handed small sets 4× as many slots in early stages:

| Stage | `FDN` (279) | `VOW` (265) | `FRA` (287) | `TLA` (324) | `FIN` (327) | `TMT` (208) | `MSH` (286) | `HOB` (185) | `SPM` (195) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `cards-64` | 5 (6.8%) | 6 (9.3%) | 3 (5.0%) | **3 (4.3%)** | **3 (4.1%)** | **12 (22.4%)** | 12 (19.4%) | **14 (27.3%)** | **11 (20.0%)** |
| `cards-128` | 11 (15.4%) | 14 (20.4%) | 11 (15.2%) | **7 (10.2%)** | **11 (14.5%)** | **22 (36.2%)** | 15 (23.9%) | **24 (40.3%)** | **18 (30.0%)** |
| `cards-256` | 25 (30.0%) | 30 (36.3%) | 26 (30.8%) | 26 (30.8%) | 25 (29.5%) | **36 (50.5%)** | 23 (33.2%) | **38 (54.8%)** | **35 (47.2%)** |
| `cards-512` | 57 (51.7%) | 58 (57.7%) | 57 (53.2%) | **48 (46.8%)** | 53 (50.1%) | **65 (71.6%)** | 54 (55.4%) | **61 (72.9%)** | **68 (71.5%)** |
| `cards-1024` | 122 (79.3%) | 117 (81.9%) | 129 (80.4%) | 126 (76.0%) | 122 (77.2%) | 104 (87.5%) | 106 (76.1%) | 101 (88.4%) | 109 (87.3%) |

Cells show eligible nonbasics admitted (and share of real maindeck nonbasic copies covered). Because `TLA` is also mechanically distinct with weak zero-shot transfer (already seen in `fra_vow_curriculum.md`), starving `TLA` to 3–7 cards for the first 300–500 updates directly produced the `-15.6 pp` (`fast`) and `-31.2 pp` (`slow`) `TLA` deficits at `u750` — while `TMT` (`22–88%` coverage from `u1`) scored `73.4%` (`fast`) and `68.8%` (`slow`).

### 2. What the CRN Progress Probes revealed (and how to calibrate closed-loop expansion)

<!-- etude:crn_probes -->

Across `58,464` probe games (`0` invalid), the observe-only CRN probes cleanly separated four regimes that a fixed update timer could not see:

- **Zero catastrophic forgetting across all stage transitions.** In all three curriculum arms, `progress_probe/old/stage_start/score` stayed **`>= 48.8%`** on every single 50u probe after a stage boundary (mostly `50.4–57.9%`, with `66.3–67.9%` on early stages). Warm Adam + flat WSD LR + 10u blends preserved prior skills without replay buffers or KL anchors.
- **In-stage mastery decoupled sharply from full-pool generalization on narrow pools.** At `u750`, `geometric-expansion-slow` (`cards-256`) scored **`71.4 ± 2.5%` (old) / `72.6 ± 2.8%` (new)** against `native-v4` on its in-stage CRN probe — `+10.3 pp` higher than `flat-9set`'s `62.3 ± 2.6%` — yet trailed `flat-9set` by **`-10.07 pp`** (`50.69%` vs `60.76%`) on the full 9-set held-out pools. Similarly, when `geometric-expansion-fast` crossed from `cards-1024` into `full` at `u751`, its `new/heuristic` probe dropped from `63.5%` (`u750`) to `58.7%` (`u800`) while `old/heuristic` stayed `68.3%` (`-9.6 pp` generalization gap).
- **`250u`/stage wasted ~100 updates on plateaued pools.** On `geometric-expansion-slow`, `cards-128` (`u251`–`u500`) climbed rapidly against `pi_{stage_start}` over its first 150 updates (`54.8%` at `u300` -> `63.5%` at `u350` -> `65.1%` at `u400`), then went completely flat (`64.7%` at `u450`, `65.1%` at `u500`). Meanwhile `geometric-expansion-fast`'s `150u` cadence advanced right as `new/stage_start` peaked (`67.9%` at `u300`, `63.1%` at `u450`, `60.3%` at `u600`, `57.1%` at `u750`).
- **Set additions had wildly uneven difficulty — ideal for dynamic gating.** In `set-by-set-9`, easy sets entered already near parity with earlier sets (`+TMT` at `u601`: `new/heur` jumped immediately to `64.7%` vs `old/heur` `57.1%`, with `new/stage_start` flat at `50.8–54.0%`; `+HOB` at `u701`: `63.1%` vs `63.1%`). Mechanically distinct sets opened with a 10+ pp deficit (`+TLA` at `u301`: `42.1%` vs `52.8%`; `+MSH` at `u801`: `57.5%` vs `68.3%`, with `new/stage_start` still climbing `50.8% -> 56.0% -> 57.9% -> 61.5%` through `u1000`). A fixed 100u timer over-spent on `TMT`/`HOB` and under-spent on `TLA`/`MSH`.
- **Probe cost and cohort telemetry caveat.** At `progress_probe_every=50`, probes consumed `5.7%` of wall time on `flat-9set` (single cohort, `504g`/probe, mean `113s`) and `10.0–10.7%` on curriculum arms (two cohorts, `1,008g`/probe, mean `126–163s` on shared G4). Also note that `cohort/old/*` training losses only populate during the 10u blend on replacement curricula (`geometric-expansion-*`, where prior stage groups drop to weight `0.0`), whereas additive `set-by-set-9` emits continuous `cohort/old/*` telemetry throughout every stage.

### 3. Operational and scaling findings on 9-set Big Scene

- **All numerical guards stayed spotless across `3,803` logged updates (`~1.01M` self-play games):** `0` nonfinite counts, `0` rejected steps, `0` skipped steps in all four arms; max selected behavior log-ratio stayed `0.062–0.068` (well below the `0.2` clip bound; all-action mean `0.0035–0.0040`).
- **Reserved VRAM grew monotonically with card-vocabulary size, exceeding the 16 GiB slot estimate.** On `W384L12_P6` with `#1000` micro-batch caps, peak reserved VRAM climbed cleanly with active unique cards: `6.22 GiB` (`cards-64`) -> `7.52 GiB` (`cards-256`) -> `9.11 GiB` (`cards-512` max on `geo-slow`) -> `10.74 GiB` (`cards-1024`) -> `17.19 GiB` (`geo-fast` after entering `full`), `18.32 GiB` (`flat-9set`), and **`24.76 GiB`** (`set-by-set-9` at full 9-set vocabulary; `rss_bytes` stayed `5.38–7.43 GiB` across all four runs). Packing 9-set `W384L12_P6` runs at `16 GiB`/slot relies on staggered peaks and risks OOM on 24 GiB L4s or tightly packed 96 GiB G4s unless per-slot VRAM reservations or caching-allocator caps are raised.
- **Reproducible FIN `CoupledSearch::visit` hang + OOM.** `flat-9set` hit `exit 137` at `u502` on a single `FIN` game where `Ancient Adamantoise` created 10 Treasure tokens while `Gogo, Master of Mimicry` (`{X}{X}, {T}`) was on board; probing unpayable `X` values caused exponential 5-color branching and unbounded `GameState` memo cloning in `managym/src/flow/mana/coupled.rs` (`>600s` stall -> OOM kill). Resuming from the clean `u500` checkpoint bypassed that seed, but any 9-set run with `FIN` can re-hit this until `CoupledSearch` bounds nodes/clones.

## Best guess going forward and revisit triggers

**Do not promote any curriculum default yet, and do not write off staging before consolidation.** Our best guess from the full evidence:

1. **Finish the consolidation readout first.** Once Colab paid compute units are restored on the second account, resume all four parked `big_scene_9set_jace_r2` runs through `u2500` WSD decay and score `u1250`, `u1750`, `u2500` vs `native-v4` plus all six `u2500` head-to-head pairs locally on M4 Max MLX. That directly tests whether E1's consolidation reversal holds at 9-set Big Scene scale.
2. **Fix per-set slot stratification before any follow-up geometric-expansion trial.** Replace global `copies / len(pools)` ranking with round-robin within-set rank selection so large sets (`TLA`, `FIN`) get equal representation alongside small sets (`HOB`, `SPM`, `TMT`) at every stage.
3. **Drop the 250u/stage slow cadence; move to 100–150u or closed-loop CRN gating.** `geometric-expansion-slow` over-spent on saturated narrow pools and burned 20%+ extra G4 wall time on 250-decision projected mirror games. For a closed-loop dynamic trigger, start with: **advance when `old/stage_start >= 48%` AND (`new/stage_start` improves `< 2 pp` over two consecutive probes OR `new/heuristic >= old/heuristic - 2 pp`)**, with a minimum dwell of `100u` and `progress_probe_every=100` (cutting the probe tax from `10.4%` to `~5%`).
4. **Harden 9-set infrastructure before multi-seed findings.** Bound `CoupledSearch::visit` in `managym/src/flow/mana/coupled.rs` (eliminating the `FIN` Treasure + `{X}{X}` hang) and account for `18–25 GiB` reserved VRAM on full 9-set `W384L12_P6` runs when packing shared GPUs.

**Strongest confounds:** Single training seed (`40902`) per arm (cannot separate 2–3 pp gaps from seed variance); `flat-9set` trained on `colab-l4-4x-s2` fallback (`35.8 s/u` average, speeding up from `~43 s/u` to `~23 s/u` after `u600`) while all three curriculum arms shared `colab-g4-s8` (`22.4–26.6 s/u`), making cross-arm equal-time comparisons vs `flat-9set` invalid (G4-to-G4 active time among the three curriculum arms is comparable); early projected geometric-expansion stages move pool size, card power, duplicate copies, deck coherence, and self-play game length together; `geometric-expansion-slow` delays WSD decay to `u1751` (`750u` vs `1,000u`).

**Revisit when:** (a) the four parked runs complete `u1250`–`u2500` consolidation and `u2500` H2H; (b) per-set stratified geometric expansion removes the 4:1 `TLA`/`FIN` starvation bias; or (c) closed-loop CRN-gated expansion is tested on multiple seeds after `CoupledSearch` is bounded.

---

## Appendix: Provenance, audit, and operational log

### Run provenance and cost (`big_scene_9set_jace_r2`, commit `ab5398067400`)

Combined launcher cost across active runs (`~$8.68`) plus superseded pre-fix runs (`~$2.71`) is **`~$11.39`** against the `$24.00` declared cap (`$22.50` / `$5.60` per run on `big_scene_9set_jace_r2`; `$0.00` rental for all 126 M4 Max MLX evals).

| Arm | Frozen R2 run (`big_scene_9set_jace_r2`) | Logged / saved / reached | Stored checkpoints | Peak RSS / VRAM | State | Launcher cost |
| --- | --- | --- | --- | --- | --- | --- |
| `flat-9set` | [`2e409ff326ed4ede8cfd5c44e11cd67f`](https://server.etude.gg/runs/2e409ff326ed4ede8cfd5c44e11cd67f) (`flat-9set@40902`) | `u1142` / `u1138` / `u1143` | `u0, u250, u500, u750, u1000` | `5.44` / `18.32 GiB` | `queued` (0 Colab CU) | `~37.69 CU (~$3.77)` |
| `geometric-expansion-fast` | [`a6e51d1f59b943b9930c771d21903df1`](https://server.etude.gg/runs/a6e51d1f59b943b9930c771d21903df1) (`jace-geometric-fast@40902`) | `u838` / `u832` / `u845` | `u0, u250, u500, u750` | `6.72` / `17.19 GiB` | `queued` (0 Colab CU) | `~15.69 CU (~$1.57)` |
| `geometric-expansion-slow` | [`f43184dd73c645d4bd21e3c872b9a050`](https://server.etude.gg/runs/f43184dd73c645d4bd21e3c872b9a050) (`jace-geometric-slow@40902`) | `u816` / `u815` / `u865` | `u0, u250, u500, u750` | `7.43` / `9.11 GiB` | `queued` (0 Colab CU) | `~16.72 CU (~$1.67)` |
| `set-by-set-9` | [`9a3ec8ed56b24043a04d64c160c1cd51`](https://server.etude.gg/runs/9a3ec8ed56b24043a04d64c160c1cd51) (`set-by-set-9@40902`) | `u1007`\* / `u1026` / `u1049` | `u0, u250, u500, u750, u1000` | `5.38` / `24.76 GiB` | `queued` (0 Colab CU) | `~16.72 CU (~$1.67)` |

\*When Colab terminated `colab-g4-s8-e3b5f703af8e` at 0 CU, `set-by-set-9@40902`'s metric manifest had registered trailing block `2-00001010-00001037-19c862748219.blk` before its R2 upload completed (blocks through `u1009` and the `u1026` state save are intact).

**Evaluation receipts:** `126/126` tournaments finished, `2,016/2,016` deals complete (`4/4` valid crossed legs per deal, `8,064/8,064` valid games, `0` failed, `0` truncated), single uniform target (`backend="mlx"`, `device="mps"`, `precision="bf16"`, compiled MLX Scene policy on local M4 Max, `ETUDE_EVAL_WORKERS=1`).

### Projected geometric-expansion deck audit (`out/deck-pool-audit.json`)

| Stage | Eligible nonbasics | Creatures / spells / lands | Maindeck replaced share | Duplicate nonbasic copy share |
| --- | ---: | --- | ---: | ---: |
| `cards-64` | 64 | 29 / 31 / 4 | 53.9% | 48.8% |
| `cards-128` | 128 | 64 / 56 / 8 | 47.9% | 42.0% |
| `cards-256` | 256 | 131 / 109 / 16 | 38.4% | 33.9% |
| `cards-512` | 512 | 281 / 203 / 28 | 25.5% | 26.8% |
| `cards-1024` | 1,024 | 604 / 356 / 64 | 11.4% | 21.7% |
| `full` | 2,360 | 1,345 / 879 / 136 | 0.0% | 19.6% |

Projected stages (`cards-64`..`cards-1024`) subsample 1,024 deterministic train pools per set (9,216 decks/stage, 115,258 total decks across 54 groups, ~2.7 GiB admission RSS); `full` uses all 69,178 unchanged real train pools.

### Dated operational log

- **2026-12-11 (lease cap):** Updated `max_hours` from `120.0` to `11.9` at commit `002984f8176f` before any run started (cancelling the `$0.00` admission at `051de89692`) to comply with the Colab G4 11.9h lease rule.
- **2026-12-11 (R2 account split):** Initial placement on `colab-g4-s8-4cea2837dde6` failed `input_undelivered` (`~$0.04` committed) because the five new corpora (`FIN, TMT, MSH, HOB, SPM`) were only in the legacy R2 account rather than active Etude Server R2 account `0c2116589ccf3a86ed97e12f122b37e4`.
- **2026-12-12 (5 Scene projection fixes across 9-set mechanics):** After copying the five corpora, `flat-9set` failed at `u1` (`570a39058a64`) on `MSH` `Ward—GetCounters` (`scene/choices.rs`) and `SPM` `Effect::ChooseValue(CardName)` (`scene/replacements.rs`). Cancelled the three sibling runs (`u0`–`u16`, `~$2.71` total on superseded `big_scene_9set_jace`: `cbed8053`, `dde25fb3`, `f1080ea5`, `86a6fcd9`), fixed those two bugs plus three more found via a local 9-set Scene sweep (`FIN` `Proliferated`, `FRA` `ExileLinked`, `HOB` `AnyOf` mana purpose — 0 errors across 2,304 games / 457,693 decisions) at commit `ab5398067400`.
- **2026-12-12 (clean `big_scene_9set_jace_r2` launch, L4 fallback, `u502` hang, and G4 packing):** Launched all four arms fresh from `u0` at `ab5398067400`. While G4 returned 503, `flat-9set@40902` trained on `colab-l4-4x-s2` fallback (`u0 -> u502` where attempt 2 hit the `FIN` `CoupledSearch` hang / `exit 137`, resumed cleanly from `u500`; extended to `max_hours=23.8` after hitting 11.9h at `u1058`). All three curriculum arms trained together on 11.9h G4 `colab-g4-s8-e3b5f703af8e`.
- **2026-12-12 (Colab CU exhaustion, MLX evals, and vocabulary rename):** At `~20:31 UTC`, Colab paid compute units reached `0`, ending both active rentals cleanly with 0 active rentals and all four runs auto-queued with R2 state saves (`u815`–`u1138`). Completed all 126 local M4 Max MLX held-out evals (`2,016` deals, `0` failed). Renamed curriculum vocabulary from `jace` to `geometric expansion` while preserving frozen `big_scene_9set_jace_r2` launch IDs via `LAUNCH_ALIASES` and `Report.labels`.
