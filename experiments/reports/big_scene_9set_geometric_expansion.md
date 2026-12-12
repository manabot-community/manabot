# Big Scene 9-set geometric expansion curriculum with CRN probes and WSD LR

**Exploratory (single-seed screen, paused before learning-rate decay).** Does starting with fewer cards or sets lead to a stronger nine-set Limited policy after training on the full pool? The four arms reached early checkpoints (`u845–u1143`) before Colab ran out of paid compute units, so the consolidation comparison through `u2500` is still open.

At update 750, training on all nine sets from the start scored **60.76% against native-v4**. Set-by-set expansion scored **60.07%** and fast geometric expansion scored **58.68%**. Both paired-deal intervals include a tie. Slow geometric expansion scored **50.69%**, trailing flat training by **10.07 percentage points** (95% paired-deal interval −14.24 to −5.90). At update 1000, the two arms with checkpoints scored 65.80% (flat) and 63.37% (set by set).

Scoring all four `u750` checkpoints on their exact 8-set in-distribution intersections (excluding `MSH`, 128 deals = 512 games/cell) separates card-pool coverage from deck-distribution shift. On `cards-256`, both geometric arms beat `flat-9set` and `set-by-set-9` by **10–15 percentage points** in direct head-to-head (`60.35–64.65%`), with `geometric-expansion-fast` retaining its `cards-256` play 300 updates after leaving that stage (`48.63%` vs slow), while both real-deck arms dropped below their own real-deck scores on the heavily replaced (`38.4%`) projected decks. On `cards-1024` (`11.1%` replaced), `geometric-expansion-fast` tied `flat-9set` (`50.78%` H2H) and beat `set-by-set-9` (`53.52%`, 95% CI `50.59–56.45`), recovering `+17.2 pp` on `TLA`. On real unprojected decks across the 8 common sets, `flat-9set` and `set-by-set-9` played to a dead heat (`49.80%` H2H) and `geometric-expansion-fast` trailed both by `1.4–2.3 pp` despite zero updates on the full pool.

The restricted decks produced roughly 250 decisions per self-play game, versus 177 in flat training. Early geometric stages admitted as few as three nonbasics each from TLA and FIN, where the fast arm later had its biggest deficits. The slow arm scored 72.6% on its new-cohort progress probe while scoring 50.69% on the full held-out pool at the same checkpoint. These observations motivate testing faster expansion and a broader probe before using probe scores to advance stages automatically.

## Experiment design

The training pool contains 69,178 playable 17Lands trophy pools across nine sets and 2,360 eligible nonbasic cards. All four arms train from scratch at seed `40902` on standing `tla-v4` Scene `W384L12_P6` (41.4M parameters, `bf16` CUDA, `streams=256`, `transitions=64`, `minibatch_rows=256`, `epochs=1`, `ema=0.99` with warmup, `checkpoint_weights="ema"`, `tau` on standing 4,000-update `IterationSchedule`). The warmup-stable-decay (WSD) learning rate rises linearly over 25 updates to `1e-4`, holds through expansion, and decays by cosine to `1e-5`. Every arm runs observe-only common-random-number (CRN) progress probes every `50u` (`63` deals = 7 deals/set × 4 crossed legs = `252` games per cohort/opponent cell; `504` games single-cohort, `1,008` games two-cohort).

| Arm | Deck schedule (`same_group_prob=1.0`, equal 1/9 set weights at full pool) | Full pool reached | WSD cosine decay (`1e-4 -> 1e-5`) |
| --- | --- | --- | --- |
| `flat-9set` | Control: all 9 sets and all 69,178 real train pools from `u1` | `u1` | `u1501 -> u2500` (1,000u) |
| `geometric-expansion-fast` | Cross-set `64 -> 128 -> 256 -> 512 -> 1024 -> full` nonbasics, 150u/stage (10u blends) | `u751` | `u1501 -> u2500` (1,000u) |
| `geometric-expansion-slow` | Same nested card-pool ladder, 250u/stage (10u blends) | `u1251` | `u1751 -> u2500` (750u) |
| `set-by-set-9` | Uniform set-by-set `FDN -> VOW -> FRA -> TLA -> FIN -> SPM -> TMT -> HOB -> MSH`, 100u/stage (10u blends) | `u801` | `u1501 -> u2500` (1,000u) |

Held-out evaluation plays 16 disjoint playable held-out deals per set (`144` deals = `576` crossed games per checkpoint) against `native-v4` locally on M4 Max MLX (`bf16`, `ETUDE_EVAL_WORKERS=1`, `$0` rental). Whole-deal 95% confidence intervals resample the 144 paired deals (10,000 bootstrap draws).

## Held-out results before learning-rate decay (`u250`–`u1000`)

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

1. **Geometric expansion used more learner transitions by the same update.** By `u750`, the fast and slow arms had processed 24–27% more transitions than `flat-9set` and 18–21% more than `set-by-set-9`. They took 20–22% more active time than `set-by-set-9` on the shared G4 (`5.32–5.39h` vs `4.43h`). At about six active G4 hours, `set-by-set-9` had reached `u1000` (`63.37%`), while the latest scored checkpoint for both geometric arms was `u750`.
2. **Through `u750`, the set-by-set deficit was concentrated on unseen sets.** Splitting `set-by-set-9` into seen vs unseen sets against `flat-9set` on matched deals:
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

At `u750`, `geometric-expansion-fast` scored higher than `flat-9set` on `TMT` (`+7.8 pp`), `VOW` (`+6.2 pp`), `FRA` (`+4.7 pp`), and `FDN` (`+3.1 pp`). Its largest deficits were on `TLA` (`-15.6 pp`, `45.3%` vs `60.9%`) and `FIN` (`-10.9 pp`, `51.6%` vs `62.5%`). Each set estimate uses 16 deals.

## u750 In-Distribution Intersection

At `u750` (the latest checkpoint shared by all four arms), `set-by-set-9` had not yet seen `MSH` (entering at `u801`), `geometric-expansion-fast` had trained only up to `cards-1024`, and `geometric-expansion-slow` had trained only up to `cards-256`. To separate in-distribution playing strength from out-of-distribution card exposure, all four `u750` checkpoints were scored on their exact 8-set intersections (`{FDN, VOW, FRA, TLA, FIN, SPM, TMT, HOB}`, excluding `MSH`) across 16 disjoint held-out deals per set (`128` deals = `512` crossed games/cell, M4 Max MLX `bf16`, `ETUDE_EVAL_WORKERS=1`, `$0.00` rental). Projections use the frozen 2,360-card training vocabulary from launch (the first 256 and 1,024 nonbasics in nested order), keeping exact deal-pair alignment with the existing real-deck `u750` evaluations across all 8 sets. All 95% confidence intervals resample the 128 whole deals (10,000 bootstrap draws).

### 1. Four-arm intersection on `cards-256` (256 nonbasics + basics)

Held-out maindeck replacement share on `cards-256` is **38.4%** (`28.1%` on `HOB` to `45.4%` on `FRA`/`FIN`; `31.1–37.3%` duplicate nonbasics).

**vs `native-v4` (`512` games/arm; `64` games/set):**

| Arm (`u750`) | 8-set pooled (95% CI) | Paired vs `flat-9set` (95% CI) | FDN | VOW | FRA | TLA | FIN | SPM | TMT | HOB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `geometric-expansion-fast` | **69.73%** [66.02, 73.44] | **+11.72 pp** [+7.62, +16.02] | 68.8% | 67.2% | 70.3% | 62.5% | 64.1% | 75.0% | 79.7% | 70.3% |
| `geometric-expansion-slow` | **69.14%** [65.43, 72.85] | **+11.13 pp** [+7.23, +15.04] | 71.9% | 59.4% | 75.0% | 50.0% | 65.6% | 73.4% | 84.4% | 73.4% |
| `set-by-set-9` | **59.18%** [55.47, 63.09] | +1.17 pp [−2.93, +5.27] | 65.6% | 50.0% | 75.0% | 54.7% | 53.1% | 53.1% | 65.6% | 56.2% |
| `flat-9set` | **58.01%** [54.49, 61.72] | — | 65.6% | 54.7% | 59.4% | 46.9% | 54.7% | 54.7% | 64.1% | 64.1% |

**Direct pairwise head-to-head on `cards-256` (row win rate vs column, 8-set pooled, `512` games/pair):**

| Row vs Col (`cards-256`) | `flat-9set` | `set-by-set-9` | `geo-fast` | `geo-slow` |
| --- | ---: | ---: | ---: | ---: |
| `flat-9set` | — | 50.59% [46.88, 54.30] | **39.65%** [36.33, 42.77] | **35.74%** [32.23, 39.26] |
| `set-by-set-9` | 49.41% [45.70, 53.12] | — | **36.52%** [32.81, 40.23] | **35.35%** [31.84, 38.67] |
| `geometric-expansion-fast` | **60.35%** [57.23, 63.67] | **63.48%** [59.77, 67.19] | — | 48.63% [45.70, 51.76] |
| `geometric-expansion-slow` | **64.26%** [60.74, 67.77] | **64.65%** [61.33, 68.16] | 51.37% [48.24, 54.30] | — |

Per-set `cards-256` H2H (first arm's win rate, `64` games/set):

| Pair (`cards-256`) | 8-set mean (95% CI) | FDN | VOW | FRA | TLA | FIN | SPM | TMT | HOB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `flat-9set` vs `set-by-set-9` | 50.59% [46.88, 54.30] | 51.6% | 46.9% | 42.2% | 54.7% | 56.2% | 51.6% | 46.9% | 54.7% |
| `geo-fast` vs `flat-9set` | **60.35%** [57.23, 63.67] | 59.4% | 67.2% | 64.1% | 59.4% | 56.2% | 59.4% | 62.5% | 54.7% |
| `geo-slow` vs `flat-9set` | **64.26%** [60.74, 67.77] | 64.1% | 73.4% | 75.0% | 53.1% | 51.6% | 60.9% | 73.4% | 62.5% |
| `geo-fast` vs `set-by-set-9` | **63.48%** [59.77, 67.19] | 59.4% | 70.3% | 62.5% | 71.9% | 62.5% | 56.2% | 62.5% | 62.5% |
| `geo-slow` vs `set-by-set-9` | **64.65%** [61.33, 68.16] | 71.9% | 68.8% | 62.5% | 62.5% | 60.9% | 64.1% | 64.1% | 62.5% |
| `geo-fast` vs `geo-slow` | 48.63% [45.70, 51.76] | 46.9% | 43.8% | 54.7% | 51.6% | 50.0% | 45.3% | 46.9% | 50.0% |

### 2. Three-arm intersection on `cards-1024` (1,024 nonbasics + basics)

Held-out maindeck replacement share on `cards-1024` drops to **11.1%** (`7.6%` on `SPM` to `14.7%` on `TLA`; `17.5–27.5%` duplicate nonbasics).

**vs `native-v4` (`512` games/arm; `64` games/set):**

| Arm (`u750`) | 8-set pooled (95% CI) | Paired vs `flat-9set` (95% CI) | FDN | VOW | FRA | TLA | FIN | SPM | TMT | HOB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `flat-9set` | **60.74%** [57.42, 64.06] | — | 51.6% | 60.9% | 60.9% | 64.1% | 67.2% | 60.9% | 65.6% | 54.7% |
| `geometric-expansion-fast` | **59.18%** [55.27, 62.90] | −1.56 pp [−5.86, +2.73] | 53.1% | 48.4% | 62.5% | 62.5% | 54.7% | 65.6% | 67.2% | 59.4% |
| `set-by-set-9` | **57.42%** [53.71, 61.13] | −3.32 pp [−7.23, +0.59] | 51.6% | 50.0% | 60.9% | 56.2% | 60.9% | 59.4% | 65.6% | 54.7% |

**Direct pairwise head-to-head on `cards-1024` (row win rate vs column, 8-set pooled, `512` games/pair):**

| Row vs Col (`cards-1024`) | `flat-9set` | `set-by-set-9` | `geo-fast` |
| --- | ---: | ---: | ---: |
| `flat-9set` | — | 51.37% [48.24, 54.49] | 49.22% [45.90, 52.54] |
| `set-by-set-9` | 48.63% [45.51, 51.76] | — | **46.48%** [43.55, 49.41] |
| `geometric-expansion-fast` | 50.78% [47.46, 54.10] | **53.52%** [50.59, 56.45] | — |

Per-set `cards-1024` H2H (first arm's win rate, `64` games/set):

| Pair (`cards-1024`) | 8-set mean (95% CI) | FDN | VOW | FRA | TLA | FIN | SPM | TMT | HOB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `flat-9set` vs `set-by-set-9` | 51.37% [48.24, 54.49] | 50.0% | 57.8% | 42.2% | 48.4% | 51.6% | 53.1% | 53.1% | 54.7% |
| `geo-fast` vs `flat-9set` | 50.78% [47.46, 54.10] | 51.6% | 51.6% | 53.1% | 46.9% | 50.0% | 50.0% | 53.1% | 50.0% |
| `geo-fast` vs `set-by-set-9` | **53.52%** [50.59, 56.45] | 50.0% | 56.2% | 54.7% | 54.7% | 48.4% | 54.7% | 53.1% | 56.2% |

### 3. Real unprojected held-out decks on the 8 common sets (excluding `MSH`)

Pooling the existing real-deck `u750` vs `native-v4` evaluations over the same 8 common sets (`512` games/arm): `set-by-set-9` scored **61.72%** `[57.62, 65.82]` (`+0.59 pp` `[−3.52, +4.69]` vs `flat-9set`), `flat-9set` scored **61.13%** `[57.03, 65.23]`, `geometric-expansion-fast` scored **58.79%** `[54.69, 62.89]` (`−2.34 pp` `[−6.84, +1.95]`), and `geometric-expansion-slow` (out-of-distribution above `cards-256`) scored **50.98%** `[46.48, 55.27]` (`−10.16 pp` `[−14.65, −5.66]`).

**Direct pairwise head-to-head on real unprojected 8-set decks (row win rate vs column, `512` games/pair):**

| Row vs Col (`real`, 8 sets) | `flat-9set` | `set-by-set-9` | `geo-fast` |
| --- | ---: | ---: | ---: |
| `flat-9set` | — | 49.80% [46.68, 52.93] | 52.34% [48.83, 55.86] |
| `set-by-set-9` | 50.20% [47.07, 53.32] | — | 51.37% [48.24, 54.30] |
| `geometric-expansion-fast` | 47.66% [44.14, 51.17] | 48.63% [45.70, 51.76] | — |

Per-set real-deck H2H (first arm's win rate, `64` games/set):

| Pair (`real`, 8 sets) | 8-set mean (95% CI) | FDN | VOW | FRA | TLA | FIN | SPM | TMT | HOB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `flat-9set` vs `set-by-set-9` | 49.80% [46.68, 52.93] | 50.0% | 50.0% | 46.9% | 51.6% | 46.9% | 50.0% | 50.0% | 53.1% |
| `flat-9set` vs `geo-fast` | 52.34% [48.83, 55.86] | 43.8% | 48.4% | 53.1% | 56.2% | 56.2% | 51.6% | 48.4% | 60.9% |
| `set-by-set-9` vs `geo-fast` | 51.37% [48.24, 54.30] | 56.2% | 48.4% | 59.4% | 54.7% | 54.7% | 45.3% | 42.2% | 50.0% |

### What the `u750` intersection reveals

Three structural findings stand out across the three regimes:

1. **Both geometric arms specialized strongly to projected `cards-256` decks, and `geometric-expansion-fast` did not forget that skill.** On `cards-256`, both geometric arms beat `flat-9set` and `set-by-set-9` in every single set (`60.35–64.65%` H2H, `+11.1–11.7 pp` vs `native-v4`), and `geometric-expansion-fast` essentially tied `geometric-expansion-slow` (`48.63%` `[45.70, 51.76]`) despite leaving `cards-256` 300 updates earlier. However, `flat-9set` and `set-by-set-9` scored *lower* on `cards-256` (`58.01%`, `59.18%`) than on real decks (`61.13%`, `61.72%`), games stretched by ~2.5 turns (`22.48–23.62` vs `20.98–21.29` on real decks), and combat confidence flipped (`geo-fast`/`geo-slow` attacked `50.2–50.9%` with `12.0–14.6%` chump blocks vs `45.5–46.6%` attack and `18.0–18.1%` chump blocks for the real-deck arms). Much of the `cards-256` gap therefore reflects deck-composition shift from 38.4% cross-set projection replacements plus concentrated exposure to those 256 cards, not pure general strength.
2. **At `cards-1024`, where games match real play (`21.0–21.4` turns, 11.1% replaced), `geometric-expansion-fast` matches `flat-9set` and beats `set-by-set-9` in H2H.** The +10–14 pp `cards-256` edge over `flat-9set` disappears (`50.78%` `[47.46, 54.10]` H2H; `−1.56 pp` vs `native-v4`), while `geometric-expansion-fast` beats `set-by-set-9` **53.52%** `[50.59, 56.45]` (winning 6 of 8 sets, tying `FDN`, losing only `FIN` `48.4%`). Crucially, `geometric-expansion-fast`'s `TLA` score vs `native-v4` jumped `+17.2 pp` from `real` (`45.3%`) to `cards-1024` (`62.5%`, nearly matching `flat-9set`'s `64.1%`), confirming that its real-deck `TLA` deficit came from the unseen tail 24% of `TLA` maindeck copies rather than weak play on cards it had trained on.
3. **On real 8-set decks, `flat-9set` and `set-by-set-9` are dead even and `geometric-expansion-fast` is already within 2.3 pp before entering `full`.** `flat-9set` vs `set-by-set-9` finished `49.80%` `[46.68, 52.93]` (`255–257` across `512` games). `geometric-expansion-fast` trailed `flat-9set` (`47.66%` `[44.14, 51.17]`) and `set-by-set-9` (`48.63%` `[45.70, 51.76]`) by only 1.4–2.3 pp despite having zero updates on the remaining 1,336 nonbasics. Whether `geometric-expansion-fast` turns its `cards-1024` parity into a real-deck lead after full-pool consolidation (`u751–u2500`) remains the key question once Colab resumes.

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

- **All four arms chump-attacked less and spent more early mana by their last scored checkpoint.** On `flat-9set`, chump attacks fell from `11.1%` to `4.7%` and early mana rose from `1.54` to `1.67` by `u1000`. Both geometric arms cast in the second main phase more often at `u250` (`48.6–52.0%` vs `14.4%` for flat training). By `u1000`, set-by-set was at `56.9%` and flat was at `35.2%`.
- **Set-by-set attacked more often on `MSH` after adding it to training.** At `u750` it attacked `41.3%` and blocked `84.1%` (`25.6%` chump blocks) on `MSH`, compared with `52.2%` attack and `72.8%` block (`20.7%` chump blocks) for `flat-9set`. By `u1000`, after 200 updates in the final stage, set-by-set attacked `48.6%` and chump-blocked `15.4%` as its `MSH` score rose about nine points. The fast geometric arm showed a similar passive pattern on `FIN` at `u750` (`49.3%` attack and `24.9%` chump blocks vs `59.6%` and `15.2%` for flat). On the better-covered `TMT` it attacked more often (`57.2%` vs `52.8%`) and finished sooner (`19.86` vs `21.09` turns).
- **Self-play took about 42% more decisions per game in narrow projected pools.** In self-play, `flat-9set` and `set-by-set-9` averaged `172–180` and `173–202` decision rows per game (`~46k–51k` rows/update). During `cards-256` and `cards-512` (`25–38%` replaced maindecks, `27–34%` duplicate nonbasics), the geometric arms logged **`243–255` decisions/game** (`~66k` rows/update) while value loss dipped from `~0.071` to `~0.050–0.058`. Repeated cards are one possible contributor. When the fast arm switched to full real pools, self-play dropped back to `187.5` decisions/game (`49.5k` rows/update).

## Card coverage, progress probes, and training cost

### 1. Unstratified cross-set frequency starved `TLA` and `FIN` 4:1

The card-frequency ranker normalized each card's copy count by the number of training pools in its set so huge corpora wouldn't drown out small corpora — **but did not normalize by set size (distinct card count)**. Small sets (`HOB`: 185 nonbasics, `SPM`: 195, `TMT`: 208) naturally have ~1.6–1.8× higher per-card copy rates than large sets (`TLA`: 324, `FIN`: 327). Ranking globally by copies/pool therefore handed small sets 4× as many slots in early stages:

| Stage | `FDN` (279) | `VOW` (265) | `FRA` (287) | `TLA` (324) | `FIN` (327) | `TMT` (208) | `MSH` (286) | `HOB` (185) | `SPM` (195) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `cards-64` | 5 (6.8%) | 6 (9.3%) | 3 (5.0%) | **3 (4.3%)** | **3 (4.1%)** | **12 (22.4%)** | 12 (19.4%) | **14 (27.3%)** | **11 (20.0%)** |
| `cards-128` | 11 (15.4%) | 14 (20.4%) | 11 (15.2%) | **7 (10.2%)** | **11 (14.5%)** | **22 (36.2%)** | 15 (23.9%) | **24 (40.3%)** | **18 (30.0%)** |
| `cards-256` | 25 (30.0%) | 30 (36.3%) | 26 (30.8%) | 26 (30.8%) | 25 (29.5%) | **36 (50.5%)** | 23 (33.2%) | **38 (54.8%)** | **35 (47.2%)** |
| `cards-512` | 57 (51.7%) | 58 (57.7%) | 57 (53.2%) | **48 (46.8%)** | 53 (50.1%) | **65 (71.6%)** | 54 (55.4%) | **61 (72.9%)** | **68 (71.5%)** |
| `cards-1024` | 122 (79.3%) | 117 (81.9%) | 129 (80.4%) | 126 (76.0%) | 122 (77.2%) | 104 (87.5%) | 106 (76.1%) | 101 (88.4%) | 109 (87.3%) |

Cells show eligible nonbasics admitted and the share of real maindeck nonbasic copies covered. TLA had seven or fewer eligible cards through the first 300–500 updates. Its `u750` deficits of `15.6 pp` (fast) and `31.2 pp` (slow) are consistent with limited early coverage and the weak transfer observed in the [FRA/VOW curriculum study](fra_vow_curriculum.md). TMT had 22% coverage in the first stage and reached 88% at `cards-1024`. Its `u750` scores were `73.4%` (fast) and `68.8%` (slow). A stratified arm would test how much of this split came from the ranking.

### 2. What the CRN Progress Probes revealed (and how to calibrate closed-loop expansion)

<!-- etude:crn_probes -->

The observe-only CRN probes logged `58,464` games with zero invalid games.

- **Old-cohort probe scores stayed near or above parity with stage-start weights.** In all three curriculum arms, `progress_probe/old/stage_start/score` stayed **`>= 48.8%`** on the observed post-transition probes (mostly `50.4–57.9%`, with `66.3–67.9%` on early stages). This measures retention on the old probe pools at the sampled checkpoints.
- **In-stage mastery decoupled sharply from full-pool generalization on narrow pools.** At `u750`, `geometric-expansion-slow` (`cards-256`) scored **`71.4 ± 2.5%` (old) / `72.6 ± 2.8%` (new)** against `native-v4` on its in-stage CRN probe — `+10.3 pp` higher than `flat-9set`'s `62.3 ± 2.6%` — yet trailed `flat-9set` by **`-10.07 pp`** (`50.69%` vs `60.76%`) on the full 9-set held-out pools. Similarly, when `geometric-expansion-fast` crossed from `cards-1024` into `full` at `u751`, its `new/heuristic` probe dropped from `63.5%` (`u750`) to `58.7%` (`u800`) while `old/heuristic` stayed `68.3%` (`-9.6 pp` generalization gap).
- **The slow arm’s `cards-128` probe plateaued after the first 150 updates.** Its score against stage-start weights climbed from `54.8%` at `u300` to `63.5%` at `u350` and `65.1%` at `u400`. It scored `64.7%` at `u450` and `65.1%` at `u500`. This is one stage where an earlier transition could be tested.
- **New sets entered with different gaps.** The new-cohort probe against native-v4 opened ahead of the old cohort for TMT (`64.7%` vs `57.1%`) and even for HOB (`63.1%`). TLA (`42.1%` vs `52.8%`) and MSH (`57.5%` vs `68.3%`) opened more than ten points behind. MSH’s score against stage-start weights continued climbing through `u1000` (`50.8%` to `61.5%`). Those trajectories motivate testing different stage lengths.
- **Probe cost and cohort telemetry caveat.** At `progress_probe_every=50`, probes consumed `5.7%` of wall time on `flat-9set` (single cohort, `504g`/probe, mean `113s`) and `10.0–10.7%` on curriculum arms (two cohorts, `1,008g`/probe, mean `126–163s` on shared G4). Also note that `cohort/old/*` training losses only populate during the 10u blend on replacement curricula (`geometric-expansion-*`, where prior stage groups drop to weight `0.0`), whereas additive `set-by-set-9` emits continuous `cohort/old/*` telemetry throughout every stage.

### 3. Operational and scaling findings on 9-set Big Scene

- **All numerical guards stayed spotless across `3,803` logged updates (`~1.01M` self-play games):** `0` nonfinite counts, `0` rejected steps, `0` skipped steps in all four arms; max selected behavior log-ratio stayed `0.062–0.068` (well below the `0.2` clip bound; all-action mean `0.0035–0.0040`).
- **Reserved VRAM grew monotonically with card-vocabulary size, exceeding the 16 GiB slot estimate.** On `W384L12_P6` with `#1000` micro-batch caps, peak reserved VRAM climbed cleanly with active unique cards: `6.22 GiB` (`cards-64`) -> `7.52 GiB` (`cards-256`) -> `9.11 GiB` (`cards-512` max on `geo-slow`) -> `10.74 GiB` (`cards-1024`) -> `17.19 GiB` (`geo-fast` after entering `full`), `18.32 GiB` (`flat-9set`), and **`24.76 GiB`** (`set-by-set-9` at full 9-set vocabulary; `rss_bytes` stayed `5.38–7.43 GiB` across all four runs). Packing 9-set `W384L12_P6` runs at `16 GiB`/slot relies on staggered peaks and risks OOM on 24 GiB L4s or tightly packed 96 GiB G4s unless per-slot VRAM reservations or caching-allocator caps are raised.
- **Reproducible FIN `CoupledSearch::visit` hang + OOM.** `flat-9set` hit `exit 137` at `u502` on a single `FIN` game where `Ancient Adamantoise` created 10 Treasure tokens while `Gogo, Master of Mimicry` (`{X}{X}, {T}`) was on board; probing unpayable `X` values caused exponential 5-color branching and unbounded `GameState` memo cloning in `managym/src/flow/mana/coupled.rs` (`>600s` stall -> OOM kill). Resuming from the clean `u500` checkpoint bypassed that seed, but any 9-set run with `FIN` can re-hit this until `CoupledSearch` bounds nodes/clones.

## Best guess going forward and revisit triggers

**Review status: open.** The interim best guess is to keep flat training as the multi-set default until consolidation runs finish. In the [four-set curriculum experiment](four_set_curriculum.md), uniform expansion went from trailing by 4.69 pp at the end of staging to leading by 4.19 pp after 200 consolidation updates; this nine-set screen has not yet measured that endpoint.

1. **Finish the consolidation readout first.** Training is paused pending Colab compute units on a second account. Once Colab is available and resumption is authorized, continue the four parked `big_scene_9set_jace_r2` runs through `u2500`. Score `u1250`, `u1750`, and `u2500` against `native-v4` plus all six `u2500` head-to-head pairs locally on M4 Max MLX.
2. **Fix per-set slot stratification before any follow-up geometric-expansion trial.** Replace global `copies / len(pools)` ranking with round-robin within-set rank selection so large sets (`TLA`, `FIN`) get equal representation alongside small sets (`HOB`, `SPM`, `TMT`) at every stage.
3. **Test shorter stages or a probe-guided schedule in a follow-up.** Use 100–150 updates per stage as the fixed comparator. For the adaptive arm, a candidate rule is to wait at least 100 updates and require `old/stage_start >= 48%`. Then advance if `new/stage_start` improves by less than 2 pp over two probes or `new/heuristic` is within 2 pp of `old/heuristic` or higher. A 100-update probe cadence would roughly halve the measured overhead if the cost per probe stays comparable. The rule and cadence remain untested.
4. **Harden 9-set infrastructure before multi-seed findings.** Bound `CoupledSearch::visit` in `managym/src/flow/mana/coupled.rs` (eliminating the `FIN` Treasure + `{X}{X}` hang) and account for `18–25 GiB` reserved VRAM on full 9-set `W384L12_P6` runs when packing shared GPUs.

**Strongest confounds:** Single training seed (`40902`) per arm (cannot separate 2–3 pp gaps from seed variance); `flat-9set` trained on `colab-l4-4x-s2` fallback (`35.8 s/u` average, speeding up from `~43 s/u` to `~23 s/u` after `u600`) while all three curriculum arms shared `colab-g4-s8` (`22.4–26.6 s/u`), making cross-arm equal-time comparisons vs `flat-9set` invalid (G4-to-G4 active time among the three curriculum arms is comparable); early projected geometric-expansion stages move pool size, card power, duplicate copies, deck coherence, and self-play game length together; `geometric-expansion-slow` delays WSD decay to `u1751` (`750u` vs `1,000u`).

**Revisit when:** (a) the four parked runs complete `u1250`–`u2500` consolidation and `u2500` H2H; (b) per-set stratified geometric expansion removes the 4:1 `TLA`/`FIN` starvation bias; or (c) closed-loop CRN-gated expansion is tested on multiple seeds after `CoupledSearch` is bounded.

---

## Appendix: Provenance, audit, and operational log

### Run provenance and cost (`big_scene_9set_jace_r2`, commit `ab5398067400`)

Combined launcher cost across active runs (`~$8.68`) plus superseded pre-fix runs (`~$2.71`) is **`~$11.39`** against the `$24.00` declared cap (`$22.50` / `$5.60` per run on `big_scene_9set_jace_r2`; `$0.00` rental for all 278 M4 Max MLX evals).

| Arm | Frozen R2 run (`big_scene_9set_jace_r2`) | Logged / saved / reached | Stored checkpoints | Peak RSS / VRAM | State | Launcher cost |
| --- | --- | --- | --- | --- | --- | --- |
| `flat-9set` | [`2e409ff326ed4ede8cfd5c44e11cd67f`](https://server.etude.gg/runs/2e409ff326ed4ede8cfd5c44e11cd67f) (`flat-9set@40902`) | `u1142` / `u1138` / `u1143` | `u0, u250, u500, u750, u1000` | `5.44` / `18.32 GiB` | `queued` (0 Colab CU) | `~37.69 CU (~$3.77)` |
| `geometric-expansion-fast` | [`a6e51d1f59b943b9930c771d21903df1`](https://server.etude.gg/runs/a6e51d1f59b943b9930c771d21903df1) (`jace-geometric-fast@40902`) | `u838` / `u832` / `u845` | `u0, u250, u500, u750` | `6.72` / `17.19 GiB` | `queued` (0 Colab CU) | `~15.69 CU (~$1.57)` |
| `geometric-expansion-slow` | [`f43184dd73c645d4bd21e3c872b9a050`](https://server.etude.gg/runs/f43184dd73c645d4bd21e3c872b9a050) (`jace-geometric-slow@40902`) | `u816` / `u815` / `u865` | `u0, u250, u500, u750` | `7.43` / `9.11 GiB` | `queued` (0 Colab CU) | `~16.72 CU (~$1.67)` |
| `set-by-set-9` | [`9a3ec8ed56b24043a04d64c160c1cd51`](https://server.etude.gg/runs/9a3ec8ed56b24043a04d64c160c1cd51) (`set-by-set-9@40902`) | `u1007`\* / `u1026` / `u1049` | `u0, u250, u500, u750, u1000` | `5.38` / `24.76 GiB` | `queued` (0 Colab CU) | `~16.72 CU (~$1.67)` |

\*When Colab terminated `colab-g4-s8-e3b5f703af8e` at 0 CU, `set-by-set-9@40902`'s metric manifest had registered trailing block `2-00001010-00001037-19c862748219.blk` before its R2 upload completed (blocks through `u1009` and the `u1026` state save are intact). Direct `etude report --source r2://manabot/jobs` export fails on that missing block until `set-by-set-9@40902` resumes or the trailing manifest entry is cleared.

**Evaluation receipts:** `278/278` tournaments finished (`126` ladder vs `native-v4` + `152` `u750` in-distribution intersection: `80` `cards-256`, `48` `cards-1024`, `24` `real` H2H), `4,448/4,448` deals complete (`4/4` valid crossed legs per deal, `17,792/17,792` valid games, `0` failed, `0` truncated), single uniform target (`backend="mlx"`, `device="mps"`, `precision="bf16"`, compiled MLX Scene policy on local M4 Max, `ETUDE_EVAL_WORKERS=1`, `$0.00` rental).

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
- **2026-12-12 (`u750` in-distribution intersection MLX evals):** While training remained paused on Colab (`0` active rentals), added and ran all `152` local M4 Max MLX `u750` intersection tournaments (`2,432` deals, `9,728` valid games, `0` failed, `$0.00` rental, commit `a0ce6d2105`) across the 8 common sets excluding `MSH`. Excluded the 79 post-`ab5398067400` newly-eligible bonus-sheet cards added on `main` (`R2_POST_LAUNCH_NEWLY_ELIGIBLE`) so projected `cards-256`/`cards-1024` vocabularies and all 128 held-out deals match the frozen `ab5398067400` R2 training and real-deck eval pools bit-for-bit.
