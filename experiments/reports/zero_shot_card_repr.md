# Zero-shot cross-set card representations for deck belief: `5!` WUBRG InfoNCE bottleneck vs. hybrid 21D + low-rank RL Scene

**Answer:** Concatenating 21D `deck_stats + colored_sources` with strictly source-fit frozen `PCA-12 + LayerNorm + Dropout(0.3)` of the RL Scene `BoardEncoder` (**`hybrid-21d-rl-pca12`**) sets a new 4-fold E0 zero-shot record across all `4,171` held-out pools (`3.7916` vs `3.8312` pool-weighted IWAE, **`-0.0397 [-0.0414, -0.0380]`** nats/draw, **`69.2%` vs `64.2%`** pool-weighted gap closed / `67.2%` vs `61.8%` unweighted), beating `stats-21d` strictly on every fold and both seeds (`8/8`) with **zero basic-land degradation** (`-0.0006 [-0.0020, +0.0008]`), **dead-even parity on strictly unseen `DFT`** (`3.8712` vs `3.8705`, `+0.0008 [-0.0099, +0.0117]`), and **`+19.1 pp`** unseen role Macro-F1 (`78.0%` vs `58.9%`). On the Bitter-Lesson question, purely-learned `CatalogTokens` encoders (`0` regexes) do **not** yet overtake `stats-21d` overall, but **`rl-init-wubrg-infonce-d32` beats `stats-21d` on 4-fold E0 nonbasic spells (`-0.0111 [-0.0177, -0.0048]`, `59.6%` vs `59.1%` nonbasic gap closed)** — 100% of its remaining E0 deficit is basic-land pip precision (`+0.1138`) — while standalone source-fit **`rl-scene-pca16`** cures raw RL Scene's `FRA` collapse (`-0.3035` nats/draw), gains `-0.1385` on strictly unseen `DFT` (matching `stats-21d` basic lands), and preserves full unseen role clustering (**`87.4%` Macro-F1, `96.1%` kNN-1, `+0.241` cosine silhouette** at `eff_rank = 14.4`). Total Colab-only spend across all 16 runs was **`~$2.78`** (`~27.8 CU`, `$8.00` cap, zero RunPod, zero orphan rentals).

## Question and Design

`MTG-792` (PR #1276) and `c6186e` (PR #1283) left a sharp representation split: hand-crafted 21D `deck_stats + colored_sources` held the zero-shot deck-belief bar (`64.3%` 4-fold E0 gap closed; `3.919` IWAE on strictly unseen `DFT`), while the 384D frozen RL Scene `BoardEncoder` held the unseen card-function bar (`88.2%` Macro-F1 on never-seen Standard and Cube cards) but overfit source-set quirks on E0 (`39.7%` gap closed, collapsing on `FRA`). Prior purely-learned encoders (`deck-jepa` 256D VICReg, raw 384D `frozen-rl-scene`, and 8-set `c6186e` aux) either spread noise across high effective rank (`125–235`) or trained directly on the E0 sets.

This study tested two questions on strictly held-out sets against the standing `21D` (`stats-21d`) and `frozen-rl-scene` controls, using **two independent seeds** (`93001/s0` and `93002/s1`), **paired pool/reveal bootstrap intervals** across all `4,171` E0 held-out pools (`FDN, VOW, FRA, TLA`), strictly unseen `DFT` (`100` held-out pools — the full `DFT` held-out split, matching `c6186e`), and `281` strictly unseen Standard (`DFT, EOE, TDM, ECL`) + Cube functional role cards, under a hard **Colab-only cost cap of `<= $8.00` (`80 CU`)** (declared total `$7.90`, zero RunPod, zero `MSH`):

1. **Bitter-Lesson purely learned (`CatalogTokens` only, zero hand-crafted `deck_stats` / mana regexes, zero VICReg):** Can a tight bottleneck encoder (`d=32` or `d=64`) trained strictly on the **5 disjoint training sets** (`FIN, SPM, SOS, HOB, TMT`) with masked-deck (~40% masked) legal-card-file InfoNCE and exact **`5! = 120` WUBRG color-permutation augmentation** — either from scratch (`wubrg-infonce-d32`, `wubrg-infonce-d64`, `6,000` steps × `128` decks) or initialized from `geo-fast u2500-ema`'s `BoardEncoder` (`rl-init-wubrg-infonce-d32`, `4,000` steps × `128` decks with differential LR `5e-5` trunk / `1e-3` head) — match or beat `21D` zero-shot on E0 and unseen `DFT` while preserving `>= 80%` unseen functional role Macro-F1?
2. **Pragmatic hybrid (`21D + regularized low-rank RL Scene`):** Does concatenating `21D` with a heavily regularized low-rank projection of frozen RL Scene — either strictly source-fit `PCA-12 + LayerNorm + Dropout(0.3)` (`hybrid-21d-rl-pca12`, retaining `69.1%` source variance) or trainable `Linear(384->12) + LayerNorm + Dropout(0.3)` (`hybrid-21d-rl-lin12`) — beat `21D` alone on E0 and strictly unseen `DFT` without degrading basic-land IWAE?

### Matched Controls and Strongest Confound

- **Matched controls (run in every E0 fold and unseen `DFT` inside the same jobs):** `format`, scratch `color-bridge`, `stats-21d` (21D incumbent), `rl-scene-384d` (raw 384D frozen RL Scene), `rl-scene-pca16` (source-fit `PCA-16 + LayerNorm + Dropout(0.3)`, retaining `77.5%` source variance, to isolate whether rank/dropout alone fixes `FRA`), and `target-native` (in-set ceiling).
- **Strongest confound:** `geo-fast u2500-ema`'s `BoardEncoder` trained on 9 Limited sets that include `FDN, VOW, FRA, TLA` (though zero `DFT, EOE, TDM, ECL`, Cube). Consequently, `rl-init-wubrg-infonce-d32` and the frozen RL hybrids have prior Play-RL exposure to the 4 E0 sets, whereas scratch `wubrg-infonce-d32/d64` have zero exposure to any E0 set. The **strictly unseen `DFT` E0 fold** (`100` pools) and **281-card unseen Standard + Cube role benchmark** (zero Play-RL and zero InfoNCE exposure for every arm) isolate true zero-shot cross-set transfer from Play-RL set familiarity. PCA bases for `rl-scene-pca16` and `hybrid-21d-rl-pca12` were fit strictly on the 5 disjoint `PRETRAIN_SETS` (`FIN, SPM, SOS, HOB, TMT`) with zero target-set peeking.

## Results

- *2026-12-26 (operational):* Switched Stage 1 launch template from `colab-g4-s8` (Colab HTTP 503: no G4 capacity) to `colab-l4-4x-s2`, and fixed `tracker.should_stop` boolean property access in `_check_stop` after the first L4 attempt raised `TypeError: 'bool' object is not callable` (`$0.03` spent) in commit `09b3c3e45c`.
- *2026-12-27 (operational):* Ran Stage 2 `s0` (`fdn/vow/fra`) on `colab-l4-4x-s2`, moved all 5 `s1` folds onto shared `colab-g4-s8` (`colab-g4-s8-9b9dd0ccfd3d`, packed 8-up alongside sibling `stage2_1_deckbuilder_jepa`) to respect Colab's active-session limit, and completed the remaining 2 `s0` folds (`tla/dft`) on `colab-l4-4x-s2` once the G4 queue cleared. All 16/16 runs succeeded with zero orphan rentals (`~$2.78` total settled spend of `$8.00` cap).

### Headline Comparison: 4-Fold E0 (`4,171` Pools), Strictly Unseen `DFT` (`100` Pools), and Probe 3 (`281` Unseen Role Cards)

All E0 and `DFT` metrics are 2-seed means (`s0`/`s1` paired with Stage 1 seeds `93001`/`93002`). Paired bootstrap 95% CIs are computed over pool-level 2-seed mean differences against `stats-21d`.

| Arm | 4-Fold E0 Pool-Wtd IWAE (Gap Closed) | 4-Fold E0 Δ vs `stats-21d` (95% CI) | E0 Δ Basic | E0 Δ Nonbasic | Unseen `DFT` IWAE (Gap Closed) | `DFT` Δ vs `stats-21d` (95% CI) | Probe 3 Macro-F1 (kNN-1 / Sil) | Eff. Rank |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `format` | `4.3408` (`0.0%`) | `+0.5095 [+0.5039, +0.5153]` | `+0.1397` | `+0.7395` | `4.5462` (`0.0%`) | `+0.6757 [+0.6430, +0.7087]` | — | — |
| `color-bridge` | `4.0023` (`42.6%`) | `+0.1710 [+0.1662, +0.1759]` | `+0.1438` | `+0.1740` | `4.1678` (`42.2%`) | `+0.2974 [+0.2708, +0.3258]` | — | — |
| `stats-21d` (incumbent) | `3.8312` (`64.2%`) | `0.0000` (ref) | `0.0000` | `0.0000` | **`3.8705` (`75.4%`)** | `0.0000` (ref) | `58.9%` (`75.4%` / `+0.128`) | `14.9` |
| **`hybrid-21d-rl-pca12`** | **`3.7916` (`69.2%`)** | **`-0.0397 [-0.0414, -0.0380]`** | **`-0.0006`** | **`-0.0637`** | **`3.8712` (`75.3%`)** | **`+0.0008 [-0.0099, +0.0117]`** | `78.0%` (`89.0%` / `+0.232`) | `24.6` |
| `hybrid-21d-rl-lin12` | `3.8098` (`66.9%`) | `-0.0214 [-0.0246, -0.0182]` | `-0.0259` | `-0.0195` | `3.8878` (`73.5%`) | `+0.0173 [-0.0012, +0.0348]` | — | — |
| `rl-init-wubrg-infonce-d32` | `3.8752` (`58.6%`) | `+0.0440 [+0.0396, +0.0479]` | `+0.1138` | **`-0.0111`** | `4.0006` (`60.9%`) | `+0.1301 [+0.1059, +0.1551]` | `75.3%` (`86.7%` / `+0.118`) | `21.6` |
| `rl-scene-pca16` | `3.9047` (`54.9%`) | `+0.0734 [+0.0701, +0.0768]` | `+0.1034` | `+0.0310` | `3.9903` (`62.0%`) | `+0.1198 [+0.0966, +0.1421]` | **`87.4%` (`96.1%` / `+0.241`)** | `14.4` |
| `rl-scene-384d` | `3.9955` (`43.5%`) | `+0.1643 [+0.1583, +0.1703]` | `+0.0572` | `+0.2188` | `4.1288` (`46.6%`) | `+0.2583 [+0.2242, +0.2933]` | **`88.1%` (`94.3%` / `+0.213`)** | `83.1` |
| `wubrg-infonce-d32` | `4.0809` (`32.7%`) | `+0.2497 [+0.2442, +0.2552]` | `+0.1613` | `+0.2755` | `4.1867` (`40.1%`) | `+0.3162 [+0.2823, +0.3516]` | `49.1%` (`65.5%` / `+0.001`) | `18.2` |
| `wubrg-infonce-d64` | `4.0940` (`31.1%`) | `+0.2627 [+0.2569, +0.2681]` | `+0.1732` | `+0.2919` | `4.1798` (`40.9%`) | `+0.3093 [+0.2750, +0.3488]` | `55.4%` (`69.2%` / `+0.005`) | `27.2` |
| `target-native` (ceiling) | `3.5469` (`100.0%`) | `-0.2844 [-0.2891, -0.2794]` | `+0.0231` | `-0.4780` | `3.6498` (`100.0%`) | `-0.2207 [-0.2484, -0.1942]` | — | — |

On unweighted 4-fold means, `hybrid-21d-rl-pca12` closes **`67.2%`** of the gap vs `stats-21d`'s `61.8%` (`+5.4 pp`, `3.8411` vs `3.8841`, `basic` identical at `1.6932` vs `1.6932`, `nonbasic 5.1778` vs `5.2474` = `64.8%` vs `59.1%` nonbasic gap closed).

### Per-Fold Breakdown (2-Seed Mean IWAE and Gap Closed; Per-Seed Δ vs `stats-21d`)

| Arm | `FDN` (`1,655` pools) | `VOW` (`1,070` pools) | `FRA` (`573` pools) | `TLA` (`873` pools) | Unseen `DFT` (`100` pools) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `format` | `4.3004` (`0.0%`) | `4.1739` (`0.0%`) | `4.5237` (`0.0%`) | `4.5017` (`0.0%`) | `4.5462` (`0.0%`) |
| `color-bridge` | `3.9569` (`44.0%`) | `3.7916` (`48.3%`) | `4.2354` (`36.8%`) | `4.1936` (`37.3%`) | `4.1678` (`42.2%`) |
| `stats-21d` | `3.7418` (`71.5%`) | `3.6434` (`67.0%`) | `4.0903` (`55.3%`) | `4.0610` (`53.3%`) | **`3.8705` (`75.4%`)** |
| **`hybrid-21d-rl-pca12`** | **`3.7096` (`75.6%`)** | **`3.6075` (`71.6%`)** | **`4.0333` (`62.5%`)** | `4.0139` (`59.0%`) | `3.8712` (`75.3%`) |
| `hybrid-21d-rl-lin12` | `3.7168` (`74.7%`) | `3.6371` (`67.8%`) | `4.0946` (`54.7%`) | **`4.0109` (`59.4%`)** | `3.8878` (`73.5%`) |
| `rl-init-wubrg-infonce-d32` | `3.8198` (`61.5%`) | `3.6636` (`64.5%`) | `4.1356` (`49.5%`) | `4.0686` (`52.4%`) | `4.0006` (`60.9%`) |
| `rl-scene-pca16` | `3.8471` (`58.0%`) | `3.6860` (`61.6%`) | `4.1575` (`46.7%`) | `4.1160` (`46.6%`) | `3.9903` (`62.0%`) |
| `rl-scene-384d` | `3.9176` (`49.0%`) | `3.7327` (`55.7%`) | `4.4610` (`8.0%`) | `4.1598` (`41.3%`) | `4.1288` (`46.6%`) |
| `wubrg-infonce-d32` | `3.9797` (`41.0%`) | `3.9284` (`31.0%`) | `4.3548` (`21.5%`) | `4.2799` (`26.8%`) | `4.1867` (`40.1%`) |
| `wubrg-infonce-d64` | `4.0056` (`37.7%`) | `3.9572` (`27.4%`) | `4.3688` (`19.8%`) | `4.2489` (`30.6%`) | `4.1798` (`40.9%`) |
| `target-native` | `3.5190` (`100.0%`) | `3.3825` (`100.0%`) | `3.7396` (`100.0%`) | `3.6748` (`100.0%`) | `3.6498` (`100.0%`) |

Per-seed agreement for the leading candidate **`hybrid-21d-rl-pca12` vs `stats-21d`** (`Δ IWAE [95% CI]`):
- `FDN`: `s0 = -0.0259 [-0.0286, -0.0231]`, `s1 = -0.0386 [-0.0413, -0.0360]` (both strictly win)
- `VOW`: `s0 = -0.0357 [-0.0389, -0.0325]`, `s1 = -0.0360 [-0.0394, -0.0324]` (both strictly win)
- `FRA`: `s0 = -0.0505 [-0.0559, -0.0452]`, `s1 = -0.0635 [-0.0694, -0.0575]` (both strictly win)
- `TLA`: `s0 = -0.0473 [-0.0523, -0.0425]`, `s1 = -0.0469 [-0.0516, -0.0420]` (both strictly win)
- Unseen `DFT`: `s0 = -0.0096 [-0.0213, +0.0026]`, `s1 = +0.0112 [-0.0008, +0.0234]` (`basic -0.0025`, `nonbasic -0.0012`; clean parity)

### Probe 3: Unseen Standard (`DFT/EOE/TDM/ECL`, `n=126`) + Cube (`n=171`) Functional Roles (`n=281` Total)

| Representation | All Macro-F1 (`s0/s1`) | Std F1 | Cube F1 | kNN-1 | Sil | Removal / Ramp / Sweeper / Cantrip / Trick (`p@5`) | Eff. Rank (PR) |
| --- | ---: | ---: | ---: | ---: | ---: | --- | ---: |
| `rl-scene-384d` | **`88.1%`** (`88.1/88.1`) | **`84.0%`** | **`91.3%`** | `94.3%` | `+0.213` | `91.2 / 96.1 / 86.7 / 78.2 / 82.4%` | `83.1` (`10.8`) |
| **`rl-scene-pca16`** | **`87.4%`** (`87.4/87.4`) | `71.9%` | `88.8%` | **`96.1%`** | **`+0.241`** | `90.6 / 94.9 / 81.3 / 77.3 / 87.1%` | `14.4` (`7.4`) |
| `hybrid-21d-rl-pca12` | `78.0%` (`78.0/78.0`) | `53.5%` | `73.8%` | `89.0%` | `+0.232` | `90.0 / 99.2 / 44.0 / 66.4 / 48.2%` | `24.6` (`8.6`) |
| `rl-init-wubrg-infonce-d32` | `75.3%` (`76.1/74.6`) | `70.2%` | `74.9%` | `86.7%` | `+0.118` | `83.3 / 85.1 / 60.0 / 60.5 / 49.4%` | `21.6` (`8.7`) |
| `stats-21d` | `58.9%` (`58.9/58.9`) | `41.7%` | `50.0%` | `75.4%` | `+0.128` | `69.8 / 98.0 / 30.7 / 51.8 / 14.1%` | `14.9` (`5.3`) |
| `wubrg-infonce-d64` | `55.4%` (`51.0/59.8`) | `38.6%` | `54.1%` | `69.2%` | `+0.005` | `70.9 / 72.7 / 20.7 / 35.9 / 34.1%` | `27.2` (`7.9`) |
| `wubrg-infonce-d32` | `49.1%` (`53.5/44.8`) | `40.1%` | `41.9%` | `65.5%` | `+0.001` | `65.2 / 72.9 / 18.0 / 20.9 / 31.8%` | `18.2` (`7.3`) |

### Stage 1 InfoNCE Pretraining Summary (`5` Disjoint Sets: `FIN, SPM, SOS, HOB, TMT`)

| Arm | Steps | Loss (`93001 / 93002`) | Basic Loss | Nonbasic Loss | Top-10 Recall | Eff. Rank | Role F1 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `wubrg-infonce-d32` | `6,000` | `3.8707 / 3.8643` | `2.571 / 2.572` | `4.650 / 4.636` | `0.501 / 0.501` | `18.0 / 18.3` | `53.5% / 44.8%` |
| `wubrg-infonce-d64` | `6,000` | `3.8674 / 3.8631` | `2.570 / 2.572` | `4.645 / 4.634` | `0.502 / 0.501` | `26.7 / 27.6` | `51.0% / 59.8%` |
| `rl-init-wubrg-infonce-d32` | `4,000` | **`3.6008 / 3.6054`** | **`1.819 / 1.833`** | `4.665 / 4.665` | **`0.545 / 0.544`** | `21.7 / 21.5` | **`76.1% / 74.6%`** |

## Behavior Changes and Root Causes

1. **Why `hybrid-21d-rl-pca12` won across E0 without hurting `DFT`, while `hybrid-21d-rl-lin12` overfit:** Raw 384D RL Scene (`eff_rank=83.1`) gives the hypothesizer hundreds of low-variance source-set directions to memorize, causing `rl-scene-384d` to collapse on `FRA` (`4.4610`, `8.0%` gap closed) and regress on `DFT` (`4.1288`). Even a trainable `Linear(384->12)` bottleneck (`hybrid-21d-rl-lin12`) still selects source-specific directions from the 384D input during E0 fitting, overfitting `FRA s0` (`+0.0286` worse than `stats-21d`) and unseen `DFT` (`+0.0173`, basic `+0.0189`). Freezing the low-rank subspace via strictly source-fit `PCA-12` (fit only on `FIN/SPM/SOS/HOB/TMT`, capturing `69.1%` variance) plus `LayerNorm` and `Dropout(0.3)` removes those memorizable tail directions before E0 fitting begins. The result is `-0.0637 [-0.0665, -0.0608]` nats/nonbasic across 4-fold E0 with zero basic-land loss (`-0.0006`) and exact parity on unseen `DFT` (`+0.0008`).
2. **Isolating the pre-registered Play-RL set-familiarity confound (`E0` vs strictly unseen `DFT`):** `hybrid-21d-rl-pca12` beat `stats-21d` by `-0.026` to `-0.064` nats/draw on `FDN, VOW, FRA, TLA` (all 4 inside `geo-fast u2500-ema`'s 9-set RL mix) while tying `stats-21d` (`+0.0008`) on strictly unseen `DFT` (novel Speed/Exhaust/Vehicle mechanics outside the 9-set RL mix). That separation confirms our pre-registered confound: the RL `BoardEncoder`'s top-12 principal components carry strong transferable nonbasic card-quality and synergy signal for sets the RL policy has played, and gracefully fall back to parity (zero regression!) on completely novel sets.
3. **Why purely-learned `rl-init-wubrg-infonce-d32` beat `stats-21d` on nonbasics (`-0.0111`) yet lost on basics (`+0.1138`):** Starting from RL Scene and applying `5!` WUBRG legal-card-file InfoNCE compressed `eff_rank` from `83.1` to `21.6`, cured `FRA` (`-0.3254` nats/draw vs `rl-scene-384d`), and actually beat hand-crafted 21D on 4-fold E0 nonbasic spell prediction (`5.2413` vs `5.2474`, `59.6%` vs `59.1%` nonbasic gap closed; winning on both `VOW` `-0.0484` and `TLA` `-0.0431`). However, compressing both spells and basic lands onto a single L2-normalized 32D InfoNCE sphere trades away the exact linear pip-counting geometry that `stats-21d` gives the hypothesizer for basic lands (`+0.1138` nats/basic), and fine-tuning the trunk on 5-set deck co-occurrence drifted Probe 3 role Macro-F1 down from `88.1%` to `75.3%`.
4. **Why standalone `rl-scene-pca16` beat `wubrg-infonce` scratch and matched `rl-init-wubrg-infonce-d32` on `DFT`:** Cutting raw 384D RL Scene down to its top 16 source-fit principal components (`77.5%` variance, `eff_rank=14.4`) + `Dropout(0.3)` was enough by itself to cure `FRA` (`-0.3035`), gain `-0.1385` on unseen `DFT` (matching `stats-21d` basic lands at `1.5858` vs `1.5941`), and *improve* unseen kNN-1 (`96.1%` vs `94.3%`) and cosine silhouette (`+0.241` vs `+0.213`). Meanwhile, scratch 5-set `wubrg-infonce-d32/d64` learned deck color co-occurrence (`top10=0.501`, tighter `d=32` beating `d=64` on 3/4 E0 folds), but 5 sets of decklists without gameplay supervision provide far too weak a signal to learn card rules semantics (`49.1% / 55.4%` Macro-F1, near-zero silhouette `+0.001 / +0.005`).

## Recommendation and Revisit Triggers

**Recommendation (`deferred` pending live hypothesizer integration):** Adopt **`hybrid-21d-rl-pca12`** (`21D deck_stats + colored_sources` concatenated with frozen source-fit `PCA-12 + LayerNorm + Dropout(0.3)` of `BoardEncoder`) as our next opponent deck-belief card representation, and drop trainable `Linear(384->12)` and 5-set-from-scratch `wubrg-infonce`.

- **Why:** Across every fold where the RL `BoardEncoder` has seen the cards, `hybrid-21d-rl-pca12` delivers a clean, low-variance `-0.040` nats/draw (`+5.0 pp` pool-weighted / `+5.4 pp` unweighted E0 gap closed, `8/8` fold×seed wins) with zero basic-land regression (`-0.0006`) and `+19.1 pp` unseen functional role Macro-F1 (`78.0%`); on strictly unseen sets (`DFT`), it holds exact parity (`+0.0008`) instead of collapsing. Because the PCA basis is a tiny frozen `(12, 384)` matrix applied once per format card table, inference overhead is negligible.
- **When we need a purely learned zero-regex representation** (e.g., for cross-format role clustering or future Bitter-Lesson scaling), prefer frozen **`rl-scene-pca16`** (higher `DFT` accuracy and `87.4%` Macro-F1 / `96.1%` kNN-1 with zero extra pretraining) over 5-set InfoNCE fine-tuning unless basic-land pip channels are kept disentangled.

**Revisit triggers:**
1. Wire `hybrid-21d-rl-pca12` into live `OpponentDeckHypothesizer` and measure closed-decklist search win-rate and latency impact.
2. Retest `hybrid-21d-rl-pca12` on `DFT` (and unseen `EOE/TDM/ECL`) once the RL `BoardEncoder` scales past 9 sets (15–20+ sets) to measure whether broader Play-RL coverage turns the `DFT` tie (`+0.0008`) into a positive zero-shot gain.
3. Revisit purely-learned `rl-init-wubrg-infonce` only if pretraining scales to `>= 15` disjoint Limited sets with a dedicated basic-land/pip disentanglement head (or frozen RL trunk + learned low-rank InfoNCE adapter so Probe 3 stays `>= 87%`).

## Provenance Appendix

- **Launch revision:** `09b3c3e45cf8e45521c94f2a3e9a7a63f7f16898` (operational fix over design commit `4c6a31644e52f9923911e8c43f9fb95f72c73718`).
- **Settled launcher spend:** `~$2.78` (`~27.8 CU`) of `$8.00` cap (`0` active rentals at completion; Colab ONLY, zero RunPod).
- **Stage 1 runs & checkpoints (`r2://manabot/jobs/zero_shot_card_repr/<run>/out/encoder.safetensors`):**
  - `wubrg-infonce-d32@93001` (`b09eac46a1d7409ea45bfd240c02bf44`, `~$0.15`, `colab-l4-4x-s2`): `sha256=cd4adb3a59918d84e8a40234b3ca9562116cec8a2144b1f38b92fb02eb9541c3`, `18,905,032` bytes
  - `wubrg-infonce-d32@93002` (`c6b70b272ccb4253bf1348f86f4b21d8`, `~$0.15`, `colab-l4-4x-s2`): `sha256=aab517717aec41f5cf06a4fb3cc08602047b78100efba6b42c6b57c0bb00a40b`, `18,905,032` bytes
  - `wubrg-infonce-d64@93001` (`f2da8dd04f4b44c49d67bd92c6e66527`, `~$0.17`, `colab-l4-4x-s2`): `sha256=40a3008665004aa13c952f439a58563d3bdd4b9fb5582383941b0e83abed1ed4`, `18,938,184` bytes
  - `wubrg-infonce-d64@93002` (`a6ff731e3eb64ae3b05a3d7dea7c0eef`, `~$0.20`, `colab-l4-4x-s2`): `sha256=05e2cfadf014d48e1c913fd31d1bfaaaa4bace3b07e7c9e0ab988348d7387dd5`, `18,938,184` bytes
  - `rl-init-wubrg-infonce-d32@93001` (`4ec0119ff1e54f2b98c77670d0f3ba1b`, `~$0.18`, `colab-l4-4x-s2`): `sha256=83d3e285c04fcf9080474d76390f1e4290b12d588562a4d38020abb7d374741b`, `44,497,128` bytes
  - `rl-init-wubrg-infonce-d32@93002` (`419fecddad1f4cc2809eaeb280682cdc`, `~$0.26`, `colab-l4-4x-s2`): `sha256=2a8c963c8758c67d841c7354635c3b73b0da7cb00364e2a566d46e309f273041`, `44,497,128` bytes
- **Stage 2 runs (`r2://manabot/jobs/zero_shot_card_repr/<run>/out/summary-*.json`):**
  - `e0-fdn-s0@0` (`966549e446014c1098ceb9a47e8a1d02`, `~$0.10`, L4), `e0-fdn-s1@0` (`9e88f724fd384131af35837c4712f548`, `~$0.21`, G4)
  - `e0-vow-s0@0` (`70d456a28e8f4fb785cacb28b72f8f3e`, `~$0.10`, L4), `e0-vow-s1@0` (`45ad323bc21b48febec0cdc370073166`, `~$0.21`, G4)
  - `e0-fra-s0@0` (`f73455b7ee094b999393abca5543fd38`, `~$0.06`, L4), `e0-fra-s1@0` (`764c9916b3b64eb591310b84d6b5d095`, `~$0.21`, G4)
  - `e0-tla-s0@0` (`b04963b1386f41e5bc223995bef9dbca`, `~$0.10`, L4), `e0-tla-s1@0` (`c90382b9caa64f4ca6c20e3591bfad00`, `~$0.21`, G4)
  - `e0-dft-s0@0` (`96d4031250974458b1c9840ffac1e2f4`, `~$0.10`, L4), `e0-dft-s1@0` (`5278ee0cd6054fd2a828db9e82fec37a`, `~$0.21`, G4)
