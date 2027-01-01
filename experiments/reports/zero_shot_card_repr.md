# Zero-shot card representations for deck belief: learned InfoNCE bottlenecks vs. 21D stats plus low-rank RL Scene

**Answer.** Adding a frozen 12-dimensional slice of the RL Scene encoder to the hand-crafted 21D deck statistics (`hybrid-21d-rl-pca12`) is the best card representation we have for predicting an opponent's deck. On the four E0 sets it closes **69.2%** of the gap to an in-set model versus **64.2%** for the 21D incumbent (`-0.040 [-0.041, -0.038]` nats per hidden card, all 8 fold × seed pairs), with no loss on basic lands. On `DFT`, a set the RL encoder never played, it ties (`+0.001 [-0.010, +0.012]`). So the gain comes from the encoder knowing the cards, not from transfer to new sets. It never does worse, and the PCA slice costs almost nothing at inference.

The bitter-lesson arm lost. No encoder trained only on card text (`CatalogTokens`, zero hand-written regexes) matched 21D. Trained from scratch on five disjoint sets, InfoNCE with `5!` WUBRG color permutations closes only 31–33% of the E0 gap and does not learn card roles (49–55% role Macro-F1). Initialized from the RL encoder, it beats 21D on E0 nonbasic spells, but only on sets the RL encoder had played. It loses badly on basic lands and on unseen `DFT`, and its role F1 (75.3%) falls below the 80% bar.

| Arm | What it is | E0 gap closed | E0 Δ vs 21D (nats/draw) | Unseen `DFT` Δ vs 21D | Unseen role Macro-F1 |
| --- | --- | ---: | ---: | ---: | ---: |
| `stats-21d` | incumbent: 21D `deck_stats + colored_sources` | 64.2% | ref | ref | 58.9% |
| **`hybrid-21d-rl-pca12`** | 21D + frozen source-fit PCA-12 of RL Scene | **69.2%** | **`-0.040`** | `+0.001` (tie) | 78.0% |
| `rl-init-wubrg-infonce-d32` | RL Scene fine-tuned with WUBRG InfoNCE, `d=32` | 58.6% | `+0.044` | `+0.130` | 75.3% |
| `rl-scene-pca16` | frozen source-fit PCA-16 of RL Scene | 54.9% | `+0.073` | `+0.120` | **87.4%** |
| `wubrg-infonce-d32` | from-scratch WUBRG InfoNCE, `d=32` | 32.7% | `+0.250` | `+0.316` | 49.1% |

*E0 = zero-shot deck completion on `FDN, VOW, FRA, TLA` (4,171 held-out pools, pool-weighted, 2 seeds). Unseen `DFT` = 100 held-out pools from a set no arm or RL encoder ever saw. Role Macro-F1 = kNN-5 functional-role clustering over 281 unseen Standard + Cube cards. Lower nats is better.*

## Question

Earlier studies (`MTG-792`, PR #1276; `c6186e`, PR #1283) left a split. The hand-crafted 21D stats held the zero-shot deck-belief bar, and the frozen 384D RL Scene `BoardEncoder` held the unseen card-function bar (88% role F1), but RL Scene overfit on E0 and collapsed on `FRA`. Earlier learned encoders (256D VICReg `deck-jepa`, raw RL Scene, and 8-set `c6186e` aux) had effective rank 125–235. They either memorized training-set quirks or were trained on the E0 sets themselves.

This study asked two questions:

1. **Can a purely learned encoder match 21D?** We trained a tight `d=32` (and `d=64`) bottleneck from `CatalogTokens` with masked-deck InfoNCE over the format's legal card file (mask ~40% of a deck, score the missing cards against every legal card). Each deck was recolored by one of the `5! = 120` WUBRG permutations. The encoder was either trained from scratch (6,000 steps × 128 decks) or initialized from `geo-fast u2500-ema`'s `BoardEncoder` (4,000 steps, trunk LR `5e-5`, head `1e-3`). All pretraining used only `FIN, SPM, SOS, HOB, TMT`, with no E0 set, no `DFT/EOE/TDM/ECL` and no `MSH`.
2. **Does 21D plus a heavily regularized slice of RL Scene beat 21D?** We tried a frozen `PCA-12` fit on the five pretraining sets (69.1% of variance) and a trainable `Linear(384→12)`, each followed by `LayerNorm + Dropout(0.3)`.

Every E0 fold and the `DFT` fold also ran the `format`, `color-bridge`, raw `rl-scene-384d`, standalone `rl-scene-pca16` and `target-native` (in-set ceiling) controls in the same jobs, using two independent seeds and paired pool/reveal bootstrap intervals.

**Strongest confound.** `geo-fast u2500-ema` played nine Limited sets that include `FDN, VOW, FRA, TLA` but none of `DFT, EOE, TDM, ECL` or Cube. Every arm built on RL Scene has therefore seen the E0 cards in self-play, while the from-scratch InfoNCE arms have not. The `DFT` fold and the role probe are the only truly zero-shot tests for the RL-based arms. We report them separately for that reason.

## Results

### All arms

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

### Per fold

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

### Unseen card roles (Probe 3)

281 distinct cards: 126 from `DFT/EOE/TDM/ECL` Standard and 171 from Cube, with 16 cards in both. The frozen arms (`rl-scene-*`, `stats-21d`, `hybrid-*`) are deterministic, so their two seeds score identically. Only the InfoNCE arms vary by seed.

| Representation | All Macro-F1 (`s0/s1`) | Std F1 | Cube F1 | kNN-1 | Sil | Removal / Ramp / Sweeper / Cantrip / Trick (`p@5`) | Eff. Rank (PR) |
| --- | ---: | ---: | ---: | ---: | ---: | --- | ---: |
| `rl-scene-384d` | **`88.1%`** (`88.1/88.1`) | **`84.0%`** | **`91.3%`** | `94.3%` | `+0.213` | `91.2 / 96.1 / 86.7 / 78.2 / 82.4%` | `83.1` (`10.8`) |
| **`rl-scene-pca16`** | **`87.4%`** (`87.4/87.4`) | `71.9%` | `88.8%` | **`96.1%`** | **`+0.241`** | `90.6 / 94.9 / 81.3 / 77.3 / 87.1%` | `14.4` (`7.4`) |
| `hybrid-21d-rl-pca12` | `78.0%` (`78.0/78.0`) | `53.5%` | `73.8%` | `89.0%` | `+0.232` | `90.0 / 99.2 / 44.0 / 66.4 / 48.2%` | `24.6` (`8.6`) |
| `rl-init-wubrg-infonce-d32` | `75.3%` (`76.1/74.6`) | `70.2%` | `74.9%` | `86.7%` | `+0.118` | `83.3 / 85.1 / 60.0 / 60.5 / 49.4%` | `21.6` (`8.7`) |
| `stats-21d` | `58.9%` (`58.9/58.9`) | `41.7%` | `50.0%` | `75.4%` | `+0.128` | `69.8 / 98.0 / 30.7 / 51.8 / 14.1%` | `14.9` (`5.3`) |
| `wubrg-infonce-d64` | `55.4%` (`51.0/59.8`) | `38.6%` | `54.1%` | `69.2%` | `+0.005` | `70.9 / 72.7 / 20.7 / 35.9 / 34.1%` | `27.2` (`7.9`) |
| `wubrg-infonce-d32` | `49.1%` (`53.5/44.8`) | `40.1%` | `41.9%` | `65.5%` | `+0.001` | `65.2 / 72.9 / 18.0 / 20.9 / 31.8%` | `18.2` (`7.3`) |

### InfoNCE pretraining on `FIN, SPM, SOS, HOB, TMT`

| Arm | Steps | Loss (`93001 / 93002`) | Basic Loss | Nonbasic Loss | Top-10 Recall | Eff. Rank | Role F1 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `wubrg-infonce-d32` | `6,000` | `3.8707 / 3.8643` | `2.571 / 2.572` | `4.650 / 4.636` | `0.501 / 0.501` | `18.0 / 18.3` | `53.5% / 44.8%` |
| `wubrg-infonce-d64` | `6,000` | `3.8674 / 3.8631` | `2.570 / 2.572` | `4.645 / 4.634` | `0.502 / 0.501` | `26.7 / 27.6` | `51.0% / 59.8%` |
| `rl-init-wubrg-infonce-d32` | `4,000` | **`3.6008 / 3.6054`** | **`1.819 / 1.833`** | `4.665 / 4.665` | **`0.545 / 0.544`** | `21.7 / 21.5` | **`76.1% / 74.6%`** |

## What changed and why

1. **Frozen low rank keeps RL Scene's card knowledge without its overfitting.** Raw 384D RL Scene (effective rank 83) gives the deck hypothesizer hundreds of low-variance directions to memorize, and it collapses on `FRA` (8.0% gap closed). Projecting onto 12 or 16 principal components fit only on the pretraining sets removes those directions before E0 fitting starts. Standalone PCA-16 recovers `FRA` by `-0.30` nats and `DFT` by `-0.14`. A trainable `Linear(384→12)` reintroduces the problem, because it selects source-specific directions during E0 fitting. It overfits `FRA` on seed 0 (`+0.029` vs 21D) and trails on `DFT` (`+0.017`, mostly basic lands).
2. **The hybrid's gain tracks the cards the RL policy has played.** The hybrid beats 21D by `-0.026` to `-0.064` nats on each of the four E0 sets, all of which were in the RL training mix, and gains nothing on `DFT` (`s0 -0.010`, `s1 +0.011`). The 12 components carry nonbasic card quality and synergy for familiar cards. On new mechanics (Speed, Exhaust, Vehicles) they add no signal and do no harm, because the 21D half still carries the mana and curve geometry. With one unseen set and 100 pools, a small `DFT` gain (about ±0.01 nats) cannot be ruled out.
3. **InfoNCE on one sphere trades basic-land precision for spell co-occurrence.** Fine-tuning RL Scene with WUBRG InfoNCE compresses it to effective rank 21.6 and fixes `FRA`. It edges 21D on E0 nonbasics (`-0.011 [-0.018, -0.005]`, winning `VOW` and `TLA`), but those are RL-familiar sets. On `DFT` its nonbasic loss is `+0.145`. Mapping spells and basic lands onto one L2-normalized 32D sphere destroys the linear pip counts that 21D hands the hypothesizer directly, costing `+0.114` nats per basic on E0. Fine-tuning on five sets of decklists also pulls role F1 down from 88.1% to 75.3%.
4. **Five sets of decklists do not teach card semantics.** From-scratch InfoNCE learns color co-occurrence (top-10 recall 0.50) but no roles: silhouette is near zero (`+0.001`/`+0.005`). `d=32` beats `d=64` on three of four E0 folds, so the bottleneck was not what held it back. The data was.

## Recommendation

**Best guess: make `hybrid-21d-rl-pca12` the next deck-belief card representation (verdict `deferred`).** It never loses to 21D on any fold or seed, it adds 5 points of E0 gap closed where the RL policy knows the cards, and it ties where the policy does not. The policy trains on a set before we play it, so the familiar-card case is the one that matters in practice. The cost is one frozen `(12, 384)` matrix applied once per format card table. Switching the live `OpponentDeckHypothesizer` input is an architecture change, so this report stops short of making it the default. It needs approval and a closed-decklist search check first.

- Drop the trainable `Linear(384→12)` hybrid and from-scratch WUBRG InfoNCE.
- When a zero-regex representation is wanted (role clustering, cross-format work), use frozen `rl-scene-pca16` (87.4% role F1, 96.1% kNN-1, effective rank 14) rather than InfoNCE fine-tuning.

**Limits.** The truly zero-shot evidence is one set (`DFT`, 100 pools) and 281 role cards. The RL encoder is a single checkpoint (`geo-fast u2500-ema`), so a different policy could produce a different 12-dimensional subspace. In this rerun, the 21D `DFT` score was `3.8705`, below `c6186e`'s `3.919` bar, so compare `DFT` numbers only within this report. All scores are offline IWAE. None of this has been tested inside search or gameplay.

**Revisit when:**
1. The hybrid is wired into the live `OpponentDeckHypothesizer` and measured on closed-decklist search win rate and latency.
2. The RL `BoardEncoder` trains on 15 or more sets. Then retest `DFT/EOE/TDM/ECL` to see whether broader play coverage turns the tie into a zero-shot gain.
3. Learned InfoNCE pretraining reaches 15 or more disjoint sets with a separate basic-land/pip channel, or uses a frozen RL trunk with a low-rank adapter so role F1 stays at 87% or above.

<details>
<summary>Operations, cost and provenance</summary>

**Cost:** about `$2.78` (`~27.8 CU`) of the `$8.00` cap across 16 runs, all on Colab (no RunPod, no orphan rentals).

- *2026-12-26 (operational):* Switched Stage 1 launch template from `colab-g4-s8` (Colab HTTP 503: no G4 capacity) to `colab-l4-4x-s2`, and fixed `tracker.should_stop` boolean property access in `_check_stop` after the first L4 attempt raised `TypeError: 'bool' object is not callable` (`$0.03` spent) in commit `09b3c3e45c`.
- *2026-12-27 (operational):* Ran Stage 2 `s0` (`fdn/vow/fra`) on `colab-l4-4x-s2`, moved all 5 `s1` folds onto shared `colab-g4-s8` (`colab-g4-s8-9b9dd0ccfd3d`, packed 8-up alongside sibling `stage2_1_deckbuilder_jepa`) to respect Colab's active-session limit, and completed the remaining 2 `s0` folds (`tla/dft`) on `colab-l4-4x-s2` once the G4 queue cleared. All 16/16 runs succeeded with zero orphan rentals (`~$2.78` total settled spend of `$8.00` cap).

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

</details>
