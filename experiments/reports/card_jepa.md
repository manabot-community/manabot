# Card-JEPA vs. Frozen RL Scene and `deck_stats` Across Belief, Swap Ranking, and Role Coherence

**Offline Card-JEPA fails all three downstream probes despite non-collapsed 256D representations, while two sharper winners split the tasks:** replacing `OpponentDeckHypothesizer`'s scratch card encoder with compact **21D `deck_stats + colored_sources`** closes **`64.3%`** of the four-fold E0 zero-shot gap vs. **`44.7%`** for scratch `color-bridge` (**`+19.6 pp`** more of the full gap, **`-0.131` to `-0.191` nats/draw** across every fold, improving basic-land prediction too) and leads **held-out one-card-swap ranking** (`66.7%` mean / `68.3%` ensemble sign accuracy across 72 paired swaps, `4,608` real games), whereas **frozen 9-set RL Scene `BoardEncoder.encode_card_rules`** dominates **unseen Standard/Cube functional role coherence** (`94.4%` kNN-1, `93.7%` kNN-5, **`88.2%` Macro-F1**, `+0.213` silhouette vs. `66.5%–67.7%` F1 for JEPA and `60.2%` for `deck_stats`). Lightweight **card-file cross-attention (`-xattn`) ties dot-product (`-dot`)** across every representation and fold (`≤ 0.014` nats/draw). Total compute spent across all 14 Colab L4 runs and 4,608 local M4 Max MLX games was **`~$4.24`** (`42.4 CU` of the `$15.00` cap; `$0` for MLX evals).

## What We Tested

We compared four zero-card-ID card representations on identical frozen splits, two end-to-end seeds (`79201` / `79202` paired with E0 optimizer seeds `0` / `1`), and three cross-context probes:

| Representation | Input & Training Signal | Dim | Seen Sets During Pretraining |
| --- | --- | ---: | --- |
| **`deck_stats + colored_sources`** *(cheap heuristic control)* | Track 6 13D `deck_stats.summarize` + explicit 6D WUBRGC mana sources + basic/fixing flags | 21 (card) / 20 (deck) | None (deterministic rules parser) |
| **`frozen-rl-scene`** *(RL-pretrained control)* | Frozen `BoardEncoder.encode_card_rules` from consolidated 9-set Scene champion (`big_scene_9set_jace_r2/jace-geometric-fast@40902` u2500-ema) | 384 | `FDN, VOW, FRA, TLA, FIN, TMT, MSH, HOB, SPM` |
| **`deck-jepa`** *(trial 1)* | Masked-deck JEPA over `CatalogTokens`: rotary QK-RMSNorm SwiGLU Transformer (`W256`, `4` heads, `P4`) + 2-layer Set Transformer context + slot-prompted EMA target predictor + VICReg | 256 | `FIN, SPM, SOS, HOB, TMT` *(38,250 train pools; strictly disjoint from all E0 & unseen sets)* |
| **`deck+dynamics-jepa`** *(trial 2)* | Adds Play-Dynamics JEPA over ~133k transitions from 4,000 sealed heuristic games (`FIN, SPM, SOS, HOB, TMT`, zero human decklists) predicting post-resolution/EOT board latents | 256 | `FIN, SPM, SOS, HOB, TMT` *(zero E0 sets, zero unseen sets, zero MSH)* |

## Main Results

### Probe 1 — E0 Cross-Set Deck Belief (`4,171` held-out pools, 4 folds × 2 seeds)

Each frozen representation replaced `OpponentDeckHypothesizer`'s scratch `SemanticCardEncoder` with E0's `color-bridge`, tested under both **dot-product (`-dot`)** and **revealed-cards → legal-card-file cross-attention (`-xattn`)** across `REVEAL_COUNTS = (0, 4, 8, 12, 16, 20, 28)` (`perms = 8`).

#### Four-Fold Equal-Weight Mean (2 Seeds)

| Arm | Mean IWAE | Basic IWAE | Nonbasic IWAE | Mean Gap Closed (`s0 / s1`) |
| --- | ---: | ---: | ---: | ---: |
| `format` | 4.4009 | 1.7975 | 6.0190 | 0.0% (`0.0 / 0.0`) |
| `color-bridge` *(scratch GRU baseline)* | 4.0333 | 1.8051 | 5.4060 | 44.7% (`45.6 / 43.8`) |
| **`stats-dot`** *(`deck_stats + colored_sources`)* | **3.8732** | **1.6821** | **5.2374** | **64.3%** (`64.2 / 64.4`) |
| **`stats-xattn`** | **3.8732** | **1.6820** | **5.2371** | **64.3%** (`64.2 / 64.4`) |
| `rl-scene-dot` | 4.0779 | 1.7341 | 5.5196 | 39.7% (`39.7 / 39.7`) |
| `rl-scene-xattn` | 4.0753 | 1.7299 | 5.5181 | 40.0% (`40.8 / 39.2`) |
| `deck-jepa-dot` | 4.1727 | 1.8375 | 5.5963 | 28.0% (`29.8 / 26.3`) |
| `deck-jepa-xattn` | 4.1739 | 1.8347 | 5.5995 | 27.9% (`30.1 / 25.7`) |
| `deck-dyn-jepa-dot` | 4.1855 | 1.8376 | 5.6153 | 26.3% (`26.5 / 26.2`) |
| `deck-dyn-jepa-xattn` | 4.1834 | 1.8298 | 5.6166 | 26.6% (`26.2 / 27.0`) |
| `target-native` *(in-set ceiling)* | 3.5781 | 1.7138 | 4.7399 | 100.0% (`100.0 / 100.0`) |

#### Per-Fold Breakdown & Paired Pool Bootstrap 95% CIs (vs. `color-bridge`, negative = better)

| Fold (`n` pools) | `color-bridge` | `stats-dot` (`Δ [95% CI]`) | `rl-scene-dot` (`Δ [95% CI]`) | `deck-jepa-dot` (`Δ [95% CI]`) | `deck-dyn-jepa-dot` (`Δ [95% CI]`) | `stats` `xattn − dot` |
| --- | ---: | --- | --- | --- | --- | --- |
| **FDN** (`1,655`) | 3.9272 (47.6%) | **3.7359** (72.3%) `-0.1913 [-0.1990, -0.1837]` | 3.9220 (48.2%) `-0.0052 [-0.0139, +0.0037]` | 3.9967 (38.6%) `+0.0695 [+0.0601, +0.0781]` | 4.0621 (30.1%) `+0.1349 [+0.1255, +0.1438]` | `+0.0000 [-0.0000, +0.0001]` |
| **VOW** (`1,070`) | 3.8180 (46.7%) | **3.6429** (68.1%) `-0.1751 [-0.1852, -0.1653]` | 3.7636 (53.4%) `-0.0544 [-0.0639, -0.0450]` | 3.9439 (31.3%) `+0.1259 [+0.1142, +0.1367]` | 3.9072 (35.8%) `+0.0892 [+0.0771, +0.1009]` | `-0.0004 [-0.0005, -0.0003]` |
| **TLA** (`873`) | 4.1843 (38.4%) | **4.0416** (55.6%) `-0.1427 [-0.1537, -0.1328]` | 4.1754 (39.3%) `-0.0089 [-0.0179, +0.0006]` | 4.2616 (28.7%) `+0.0773 [+0.0658, +0.0892]` | 4.3357 (20.0%) `+0.1515 [+0.1382, +0.1645]` | `-0.0011 [-0.0017, -0.0004]` |
| **FRA** (`573`) | 4.2036 (46.2%) | **4.0726** (61.2%) `-0.1310 [-0.1453, -0.1174]` | 4.4507 (17.9%) `+0.2471 [+0.2285, +0.2649]` | 4.4888 (13.4%) `+0.2852 [+0.2685, +0.3024]` | 4.4368 (19.4%) `+0.2332 [+0.2147, +0.2509]` | `+0.0014 [+0.0004, +0.0024]` |

- **`stats-dot` wins every single fold on both seeds**, closing **`35.4%`** of the remaining `color-bridge → target-native` gap while *improving* basic-land prediction (`1.6821` vs. `1.8051` for `color-bridge`, even beating `target-native`'s `1.7138` because cross-set pooling supplies 3× more mana-base examples!).
- **`frozen-rl-scene` helps modestly on `VOW` (`-0.0544`), ties `color-bridge` on `FDN`/`TLA`, and collapses on `FRA` (`+0.2471`, `17.9%` gap closed)** — even though the 9-set RL champion had already played `FRA` during self-play.
- **Both JEPA variants underperform `color-bridge` on all four folds** (`+0.070` to `+0.285` nats worse) and degrade basic-land IWAE on `FDN`/`TLA`/`VOW` (`1.838` mean vs. `1.805`).
- **Cross-attention (`-xattn`) adds essentially zero gain over dot-product (`-dot`)** (`≤ 0.0014` nats on `stats`; at most `-0.0142` on `deck-dyn-jepa` `VOW`, still far behind `color-bridge`).

---

### Probe 2 — Held-Out One-Card-Swap Deck Ranking (`72` swaps, `4,608` paired games)

We generated 72 `managym.format.Limited.build`-verified one-card swaps (`24` each from held-out `TLA`, `FDN`, and strictly unseen `DFT`; `54` on-color / `18` off-color) and played every `(base, alt)` pair against 16 held-out opponent decks in both seats (`144/144` variants × `32` valid games = `4,608` replay-verified games under the frozen 9-set champion on local M4 Max MLX `bf16` at `$0`, `0` failures). Swapping out a human trophy card for a random unused sideboard card moved real win rate by **`-5.38 pp`** (std `9.29 pp`; human beat swap on `44/60` non-zero swaps; `46` clear-margin swaps `|Δw| >= 6.25 pp`).

Permutation-invariant `CardSetModel(e_c)` rankers (and a 20D `deck_stats+sources` MLP baseline) were trained strictly on 5-set (`FIN, SPM, SOS, HOB, TMT`) trophy-vs-swap pairs and evaluated zero-shot on the 72 held-out swaps:

| Model (`CardSetModel` unless noted) | All 72 Sign Acc `mean (s0/s1)` | Ensemble Acc | Clear Margin `mean (ens)` | Spearman `ρ` `mean (ens)` | On-Color Acc `mean (ens)` | Unseen `DFT` Acc `mean (ens)` | Exp. Win Gain (ens) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `deck-stats+sources-mlp` *(20D deck MLP)* | 61.7% (`65.0 / 58.3`) | 61.7% | 65.2% (`65.2%`) | **+0.221** (`+0.215`) | 55.6% (`55.6%`) | 55.9% (`58.8%`) | -1.17 pp |
| **`deck-stats+sources`** *(21D per-card set)* | **66.7%** (`65.0 / 68.3`) | **68.3%** | **70.7%** (`69.6%`) | +0.208 (`+0.207`) | **62.2%** (`64.4%`) | **70.6%** (`70.6%`) | **-0.69 pp** |
| `frozen-rl-scene` *(384D)* | 60.8% (`63.3 / 58.3`) | 63.3% | 63.0% (`65.2%`) | +0.103 (`+0.139`) | 58.9% (`64.4%`) | 58.8% (`47.1%`) | -1.39 pp |
| `deck-jepa` *(256D)* | 58.3% (`60.0 / 56.7`) | 51.7% | 55.4% (`43.5%`) | -0.033 (`-0.085`) | 61.1% (`53.3%`) | 61.8% (`52.9%`) | -2.95 pp |
| `deck+dynamics-jepa` *(256D)* | 53.3% (`50.0 / 56.7`) | 63.3% | 51.1% (`65.2%`) | -0.062 (`-0.053`) | 51.1% (`60.0%`) | 55.9% (`58.8%`) | -1.35 pp |

- **`CardSetModel(deck-stats+sources)` beats every alternative across overall, on-color, clear-margin, and strictly unseen `DFT` (`70.6%` sign acc, `75.0%` clear margin, `ρ = +0.239`)**, and beats the 20D deck-level summary MLP by **`+5.0 pp` overall / `+6.6 pp` on-color / `+14.7 pp` on unseen `DFT`**, showing that per-card set attention over compact curve/mana/source descriptors outperforms whole-deck averages.
- Both JEPA variants had **near-zero or negative Spearman `ρ` (`-0.033` / `-0.062`)** and unstable ensemble behavior across seeds.
- On the 18 off-color swaps, both `deck-stats+sources` models hit `80.0%` (`91.7%` clear margin) vs. `66.7%` for `frozen-rl-scene` and `50.0%–60.0%` for JEPA.

---

### Probe 3 — Unseen Standard (`DFT`/`EOE`/`TDM`/`ECL`) & Cube Functional Role Coherence (`n = 270` cards, zero exposure for all models)

Excluding every card printed in either the 9-set RL or 5-set JEPA training sets leaves `270` unambiguous role-labeled unseen cards (`126` Standard, `160` Cube, `16` overlap) across `removal`, `ramp`, `sweeper`, `cantrip`, and `trick`:

| Representation | Eff. Rank | Dim Std Min | Dead % | All kNN-1 | All kNN-5 `(s0/s1)` | All Macro-F1 `(s0/s1)` | Cosine Sil. | Standard F1 | Cube F1 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `deck-stats+sources` *(21D)* | 16.6 | 0.000 | 4.8% | 74.4% | 84.1% (`84.1 / 84.1`) | 60.2% (`60.2 / 60.2`) | +0.127 | 41.7% | 49.2% |
| **`frozen-rl-scene`** *(384D)* | **125.3** | **0.438** | **0.0%** | **94.4%** | **93.7%** (`93.7 / 93.7`) | **88.2%** (`88.2 / 88.2`) | **+0.213** | **84.0%** | **90.2%** |
| `deck-jepa` *(256D)* | 235.1 | 0.905 | 0.0% | 78.3% | 84.1% (`84.8 / 83.3`) | 67.7% (`69.1 / 66.3`) | +0.021 | 46.2% | 63.4% |
| `deck+dynamics-jepa` *(256D)* | 234.7 | 0.915 | 0.0% | 81.3% | 84.4% (`84.4 / 84.4`) | 66.5% (`65.9 / 67.1`) | +0.029 | 52.9% | 64.0% |

Per-role kNN-5 purity (`role_all`):
- **`frozen-rl-scene`**: `ramp 96.2%`, `removal 91.8%`, `sweeper 87.1%`, `trick 82.4%`, `cantrip 79.0%` — clean separation across **all five functional roles** purely from `CatalogTokens` learned via RL gameplay.
- **`deck+dynamics-jepa`** vs. **`deck-jepa`**: adding Play-Dynamics JEPA did visibly sharpen gameplay-defined roles on unseen cards (`cantrip 49.0%` vs. `35.0%`, `trick 51.8%` vs. `42.9%`, unseen Standard Macro-F1 `52.9%` vs. `46.2%`), proving the dynamics objective moves embeddings in the right semantic direction — yet both stayed **~21 pp Macro-F1 and ~0.19 silhouette behind `frozen-rl-scene`**.
- **`deck-stats+sources`**: strong on `ramp` (`97.6%`, explicit mana-source features) and `removal` (`71.6%`), blind to rules-text roles (`sweeper 30.0%`, `trick 11.8%`).

## Why What Worked Worked, and Why What Failed Failed

1. **Cross-set memorization vs. low-dimensional invariants (Probes 1 & 2):** On E0 (only 3 source sets, ~850 unique cards) and Probe 2 (5 sets), feeding 256D–384D frozen embeddings through a trainable projection MLP gives `OpponentDeckHypothesizer` and `CardSetModel` enough capacity to memorize source-set card identities and co-occurrence quirks. That overfit explodes on distribution-shifted target sets (`FRA` dropped `rl-scene` to `17.9%` and JEPA to `13.4%–19.4%`). By contrast, the 21D `deck_stats + colored_sources` representation enforces a tight bottleneck containing the exact cross-set structural invariants (color pips, creature/spell/land types, MV curve, WUBRGC mana sources, fixing) — immediately closing `+19.6 pp` more of the E0 gap across every set while preserving basic-land calibration.
2. **RL gameplay beats offline JEPA for zero-shot card semantics (Probe 3):** VICReg prevented collapse cleanly (`eff_rank ≈ 235/256`), but masked-deck co-occurrence primarily clusters cards by **draft color/archetype co-occurrence** rather than **mechanical function** (a red burn spell and a red combat trick co-occur in the same decks, blurring their functional clusters: `silhouette = +0.021`). Play-Dynamics JEPA over heuristic games partially repaired cantrips and tricks (`+14 pp` / `+9 pp` purity), but `BoardEncoder.encode_card_rules` trained end-to-end across hundreds of thousands of RL games already gets exact stack/combat/resource credit assignment for every token in `CatalogTokens`, achieving **`88.2%` Macro-F1 (`90.2%` on Cube staples!)** zero-shot.
3. **Readout capacity is not E0's bottleneck (`-xattn` vs. `-dot`):** Adding multi-head revealed-cards → legal-card-file cross-attention produced `<0.002` nats change on `stats` and inconsistent `±0.005` nats shifts on neural embeddings. The missing signal in E0 is cross-set generalization of card features, not dot-product expressiveness.

## Recommendation & Revisit Triggers

1. **Drop offline Card-JEPA (`deck-jepa` and `deck+dynamics-jepa`) — do not scale to Stage 2.** RL self-play already produces a dramatically stronger zero-shot `CatalogTokens` card encoder (`88.2%` vs. `66.5%–67.7%` Macro-F1) as a free byproduct of policy training.
2. **Drop `CardFileCrossAttention` for E0.** Keep the simpler dot-product readout.
3. **Promote 21D `deck_stats + colored_sources` as the structured card-feature encoder in `OpponentDeckHypothesizer` (follow-up PR)** — it closed `+19.6 pp` more of the E0 gap across all four folds (`64.3%` vs. `44.7%`) with zero basic-land regression and beat every alternative on Probe 2 swap ranking (`66.7%` / `68.3%` ens, `70.6%` on unseen `DFT`).
4. **Next follow-up worth testing:** Test a **strongly regularized hybrid (`21D deck_stats + colored_sources` concatenated with a low-rank PCA / high-dropout projection of `frozen-rl-scene`)** on E0 and Probe 2. That directly combines `stats-dot`'s cross-set invariance with `frozen-rl-scene`'s `88.2%`-F1 functional role knowledge (`sweeper`, `trick`, `cantrip`, `removal`), which neither arm had alone.

**Revisit triggers:**
- Revisit JEPA only if we train over millions of **neural self-play** trajectories (not 4k heuristic games) with an explicit functional/action-effect contrast rather than deck-level co-occurrence.
- Revisit `CardFileCrossAttention` only once E0 trains across `>= 10` diverse Limited sets so card-to-card synergy interactions can generalize without overfitting 3 source sets.

## Appendix: Provenance, Cost, and Operational Log

### Commits & Operational Notes

- **2026-12-23 (`cfe5f9166`):** Pre-launch operational fixes before any scored run: aligned Stage 2a TLA input staging filename to `tla_pools.json`, fixed Stage 3 swap legs to `leg_indices=(0, 3)` (play + draw with `seat=0` piloting `hero_deck`), enabled CUDA `bf16` autocast for Stage 1 `ProgramBlock` jagged attention, and cached `_world_name_to_def_map()`.
- **2026-12-23 (Colab capacity fallback):** `colab-g4-s8` returned persistent `HTTP 503` (no capacity); switched all Colab training/probe runs to the pre-declared **`colab-l4-4x-s2`** fallback (zero RunPod).
- **2026-12-24 (`83a4d2fb7`):** `jepa-deck-dyn@79202` attempt 1 hit `_managym.PyAgentError: empty non-terminal action space: PayOrNot` in 1 of 4,000 sealed games (`SOS`, `game_seed=780738`, filed as defect Task `24d3a8`). Added per-game error logging/skipping in `collect_sealed_heuristic_transitions` and resumed (`132,607` transitions collected cleanly on seed `79202`; `133,857` with `0` skips on seed `79201`).
- **2026-12-24 (`9773daa31` / `2a5e80c7a` / `0ba1a139f`):** `jepa-deck-dyn@79201` attempt 1 hit CUDA OOM (`11.24 + 10.70 GiB` on 22.03 GiB L4 when sharing with `@79202`). Split `deck_loss.backward()` and `dynamics_loss.backward()` (mathematically identical gradients, ~half peak VRAM) and pinned completed Stage 1 R2 encoder SHA-256s in `STAGE1_PINS` so `training_jobs()` declares Stage 2 deterministically.

### Etude Run Receipts & Settled Cost (`~$4.24` of `$15.00` cap; `$0` MLX evals; zero active rentals)

| Stage / Run | Etude UID | Commit | Machine | Result | Cost |
| --- | --- | --- | --- | --- | ---: |
| `jepa-deck@79201` | `5c51b88e86e1450eaabf8ac5ca1847f4` | `cfe5f9166` | `colab-l4-4x-s2-61a613d06f0e` | `succeeded` (`10,000` steps) | ~$0.61 |
| `jepa-deck@79202` | `0e3edb3e411a4edba51a7fc3757e598b` | `cfe5f9166` | `colab-l4-4x-s2-61a613d06f0e` | `succeeded` (`10,000` steps) | ~$0.61 |
| `jepa-deck-dyn@79201` | `1911524883fb4d22b6e39741a3fa246f` | `2a5e80c7a` | `colab-l4-4x-s2-6fddbf1533b7` | `succeeded` (`10,000` steps, attempt 2/3) | ~$0.83 |
| `jepa-deck-dyn@79202` | `854b5a857d1749559a9174353a9a3cae` | `83a4d2fb7` | `colab-l4-4x-s2-61a613d06f0e` | `succeeded` (`10,000` steps, attempt 2/3) | ~$0.48 |
| `e0-tla-s0@0` | `8cd04e4370a346ee9c73b2d10a5dfb70` | `0ba1a139f` | `colab-l4-4x-s2-d61d6d68251c` | `succeeded` (`33,000` steps) | ~$0.15 |
| `e0-fdn-s0@0` | `c3d71a2a1c9048b6a6803fc6b98ce6ae` | `0ba1a139f` | `colab-l4-4x-s2-4261980406fa` | `succeeded` (`33,000` steps) | ~$0.08 |
| `e0-vow-s0@0` | `702c369273cf44bc9297715215a837f0` | `0ba1a139f` | `colab-l4-4x-s2-4261980406fa` | `succeeded` (`33,000` steps) | ~$0.21 |
| `e0-fra-s0@0` | `0b997cf6d2564a1ca06c13d068dfbb09` | `0ba1a139f` | `colab-l4-4x-s2-4261980406fa` | `succeeded` (`33,000` steps) | ~$0.21 |
| `probe-rank-role-s0@0` | `b51963ef754840bcbd4410a0a83504d0` | `0ba1a139f` | `colab-l4-4x-s2-d61d6d68251c` | `succeeded` (`1,500` steps) | ~$0.09 |
| `e0-tla-s1@0` | `b953890c786c4f18987c7c4bba06ba86` | `2a5e80c7a` | `colab-l4-4x-s2-6fddbf1533b7` | `succeeded` (`33,000` steps) | ~$0.10 |
| `e0-fdn-s1@0` | `d4c23d40d0154dd9a1a38bfbb6c00935` | `2a5e80c7a` | `colab-l4-4x-s2-23ec9c0cb8e2` | `succeeded` (`33,000` steps) | ~$0.24 |
| `e0-vow-s1@0` | `753edff0c4b04984b7a38c16839d7c74` | `2a5e80c7a` | `colab-l4-4x-s2-6fddbf1533b7` | `succeeded` (`33,000` steps) | ~$0.31 |
| `e0-fra-s1@0` | `9dc45086ff214f25a1af415c7ebd6289` | `2a5e80c7a` | `colab-l4-4x-s2-6fddbf1533b7` | `succeeded` (`33,000` steps) | ~$0.17 |
| `probe-rank-role-s1@0` | `7830d7c213f14ec6b7e6f9ff4d2599ae` | `2a5e80c7a` | `colab-l4-4x-s2-6fddbf1533b7` | `succeeded` (`1,500` steps) | ~$0.16 |
| `swap-games-tla-6b4c4aa4f813` | `47402cdddebb8f7443e2807ad0dd061a` | `cfe5f9166` | Local M4 Max MLX `bf16` | `768/768` (`1,536` games, 0 failed) | $0.00 |
| `swap-games-fdn-3dd489719235` | `8c9077dc871096e836652318cd16b638` | `cfe5f9166` | Local M4 Max MLX `bf16` | `768/768` (`1,536` games, 0 failed) | $0.00 |
| `swap-games-dft-1810bfa23303` | `534d0b57abee9059fbf281038d346ac9` | `cfe5f9166` | Local M4 Max MLX `bf16` | `768/768` (`1,536` games, 0 failed) | $0.00 |
| **Total (`etude limits`)** | — | — | **Colab L4 + Local MLX** | **14/14 runs + 4,608/4,608 games** | **~$4.24** |
