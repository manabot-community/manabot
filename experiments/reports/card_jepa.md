# Card Representations for Opponent Deck Belief: Frozen RL Scene, Card-JEPA, and `deck_stats`

**A frozen RL Scene card encoder does not help `OpponentDeckHypothesizer` on the E0 zero-shot benchmark, card-file cross-attention adds nothing over dot product, and offline Card-JEPA pretraining loses everywhere.** The representation that did help was the cheapest one: 21 hand-built numbers per card (`deck_stats` plus colored mana sources). It closed `64.3%` of the E0 zero-shot gap against `44.7%` for the scratch `color-bridge` encoder, and it was better on all four held-out sets in both seeds. The frozen RL Scene encoder still knows the most about what cards *do*: on 270 never-seen Standard and Cube cards it groups removal, ramp, sweepers, cantrips and tricks at `88.2%` Macro-F1, against `60–68%` for everything else. Neither strength carries over to the other task. The whole study cost about `$4.24` of a `$15` cap.

| E0 four-fold mean, 2 seeds | Gap closed (`format` = 0%, in-set `target-native` = 100%) |
| --- | ---: |
| `deck_stats + colored_sources` (21D, no training) | **64.3%** |
| scratch `color-bridge` (E0 baseline) | 44.7% |
| frozen RL Scene `encode_card_rules` (384D) | 39.7% |
| Deck-JEPA / Deck+Dynamics-JEPA (256D) | 28.0% / 26.3% |

## Question

MTG-792 asked whether `OpponentDeckHypothesizer` should drop two things: its from-scratch `SemanticCardEncoder`, which E0 trains on only ~850 cards from three sets, and its hand-made deck features. The proposed replacements were card embeddings learned elsewhere, plus a cross-attention readout from revealed cards onto the format's legal card file. The bet was a low-inductive-bias one, that general card knowledge transfers zero-shot better than hand-made features. We tested two sources of pretrained card knowledge. One was the frozen card encoder of the consolidated 9-set RL Scene champion. The other was an offline Card-JEPA trained on five other Limited sets, which saw none of the E0 or unseen sets. Hand-built `deck_stats` served as the cheap control. Every representation is zero-card-ID: cards enter only through their rules tokens or derived features.

## Arms

We compared four zero-card-ID card representations on identical frozen splits, two end-to-end seeds (`79201` / `79202` paired with E0 optimizer seeds `0` / `1`), and three cross-context probes:

| Representation | Input & Training Signal | Dim | Seen Sets During Pretraining |
| --- | --- | ---: | --- |
| **`deck_stats + colored_sources`** *(cheap heuristic control)* | Track 6 13D `deck_stats.summarize` + explicit 6D WUBRGC mana sources + basic/fixing flags | 21 (card) / 20 (deck) | None (deterministic rules parser) |
| **`frozen-rl-scene`** *(RL-pretrained control)* | Frozen `BoardEncoder.encode_card_rules` from consolidated 9-set Scene champion (`big_scene_9set_jace_r2/jace-geometric-fast@40902` u2500-ema) | 384 | `FDN, VOW, FRA, TLA, FIN, TMT, MSH, HOB, SPM` |
| **`deck-jepa`** *(trial 1)* | Masked-deck JEPA over `CatalogTokens`: rotary QK-RMSNorm SwiGLU Transformer (`W256`, `4` heads, `P4`) + 2-layer Set Transformer context + slot-prompted EMA target predictor + VICReg | 256 | `FIN, SPM, SOS, HOB, TMT` *(38,250 train pools; strictly disjoint from all E0 & unseen sets)* |
| **`deck+dynamics-jepa`** *(trial 2)* | Adds Play-Dynamics JEPA over ~133k transitions from 4,000 sealed heuristic games (`FIN, SPM, SOS, HOB, TMT`, zero human decklists) predicting post-resolution/EOT board latents | 256 | `FIN, SPM, SOS, HOB, TMT` *(zero E0 sets, zero unseen sets, zero MSH)* |

## Results

### Probe 1: E0 cross-set deck belief (`4,171` held-out pools, 4 folds × 2 seeds)

Each frozen representation replaced the scratch `SemanticCardEncoder` behind a trainable projection. Each one was tested with the default dot-product readout (`-dot`) and with cross-attention from revealed cards onto the legal card file (`-xattn`), at `REVEAL_COUNTS = (0, 4, 8, 12, 16, 20, 28)` with 8 permutations. Lower IWAE (nats/draw) is better. The paired CIs come from a bootstrap over pools.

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

- **`deck_stats + colored_sources` wins on every fold in both seeds.** Paired CIs exclude zero by a wide margin (`-0.13` to `-0.19` nats/draw), and seeds agree to `0.2 pp`. It closes `35%` of the gap still left between `color-bridge` and in-set training. It also predicts basic lands better than `target-native` (`1.682` vs `1.714`). Explicit color sources are the likely reason: pooling three sets gives the mana-base head three times as many examples.
- **Frozen RL Scene ties `color-bridge` on FDN and TLA, helps slightly on VOW (`-0.054`), and collapses on FRA (`+0.247`).** Lack of exposure does not explain this, since the RL champion trained on FRA and TLA. The 384D vector plus projection seems to give E0 enough capacity to fit quirks of the three source sets, and that fit breaks on the one fold whose card pool is furthest from the rest. This is our best guess; we did not isolate it.
- **Both JEPA variants are worse than `color-bridge` on all four folds** (`+0.07` to `+0.29` nats/draw) and slightly worse on basic lands.
- **Cross-attention ties dot product everywhere**: within `0.0014` nats/draw on `deck_stats`, and at most `0.014` on the neural representations, with no consistent sign. On E0, the readout is not the bottleneck. The card features are.

### Probe 2: held-out one-card-swap ranking (`72` swaps, `4,608` games)

This probe asks whether a representation can tell which of two near-identical decks wins more. We built 72 legal one-card swaps of human trophy decks, 24 each from TLA, FDN and the never-seen DFT. Each swap replaces one card with an unused sideboard card; 54 swaps are on-color and 18 off-color. The frozen 9-set champion piloted every base and swapped deck against 16 held-out opponents in both seats: 32 games per variant and 4,608 games in total, run locally on MLX with 0 failures. On average a swap cost `5.4 pp` of win rate (std `9.3 pp`). Of the 60 swaps whose win rate moved, the human list won 44.

`CardSetModel(e_c)` rankers, plus a deck-level 20D `deck_stats` MLP, were trained only on trophy-vs-swap pairs from five other sets and scored zero-shot. Sign accuracy is computed over the 60 swaps that moved. "Exp. win gain" is the mean win-rate change from making exactly the swaps the model prefers.

| Model (`CardSetModel` unless noted) | Sign Acc, 60 moved `mean (s0/s1)` | Ensemble Acc | Clear Margin `mean (ens)` | Spearman `ρ` `mean (ens)` | On-Color Acc `mean (ens)` | Unseen `DFT` Acc `mean (ens)` | Exp. Win Gain (ens) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `deck-stats+sources-mlp` *(20D deck MLP)* | 61.7% (`65.0 / 58.3`) | 61.7% | 65.2% (`65.2%`) | **+0.221** (`+0.215`) | 55.6% (`55.6%`) | 55.9% (`58.8%`) | -1.17 pp |
| **`deck-stats+sources`** *(21D per-card set)* | **66.7%** (`65.0 / 68.3`) | **68.3%** | **70.7%** (`69.6%`) | +0.208 (`+0.207`) | **62.2%** (`64.4%`) | **70.6%** (`70.6%`) | **-0.69 pp** |
| `frozen-rl-scene` *(384D)* | 60.8% (`63.3 / 58.3`) | 63.3% | 63.0% (`65.2%`) | +0.103 (`+0.139`) | 58.9% (`64.4%`) | 58.8% (`47.1%`) | -1.39 pp |
| `deck-jepa` *(256D)* | 58.3% (`60.0 / 56.7`) | 51.7% | 55.4% (`43.5%`) | -0.033 (`-0.085`) | 61.1% (`53.3%`) | 61.8% (`52.9%`) | -2.95 pp |
| `deck+dynamics-jepa` *(256D)* | 53.3% (`50.0 / 56.7`) | 63.3% | 51.1% (`65.2%`) | -0.062 (`-0.053`) | 51.1% (`60.0%`) | 55.9% (`58.8%`) | -1.35 pp |

- **`deck_stats` per-card sets rank best, but the probe is small.** With 60 informative swaps, `66.7%` has a 95% interval of about `[54%, 77%]`, and frozen RL Scene's `60.8%` is about `[48%, 72%]`. Only the JEPA arms are clearly bad. Their Spearman `ρ` is at or below zero, and their seeds disagree.
- **No ranker beats keeping the human deck.** Always preferring the trophy list scores `73.3%` sign accuracy (44/60), and every model's exp. win gain is negative. That makes Probe 2 a relative comparison between representations. None of them is a usable deckbuilding signal yet.
- The per-card `deck_stats` set model beats the same features averaged into one deck vector (`+5.0 pp` overall, `+14.7 pp` on unseen DFT), a hint that per-card attention helps even over simple features.

### Probe 3: functional roles on unseen Standard (`DFT`/`EOE`/`TDM`/`ECL`) and Cube cards (`n = 270`)

This probe asks whether nearest neighbours in embedding space share a gameplay role. It uses only cards printed in none of the RL or JEPA training sets. The roles are `removal`, `ramp`, `sweeper`, `cantrip` and `trick`.

| Representation | Eff. Rank | Dim Std Min | Dead % | All kNN-1 | All kNN-5 `(s0/s1)` | All Macro-F1 `(s0/s1)` | Cosine Sil. | Standard F1 | Cube F1 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `deck-stats+sources` *(21D)* | 16.6 | 0.000 | 4.8% | 74.4% | 84.1% (`84.1 / 84.1`) | 60.2% (`60.2 / 60.2`) | +0.127 | 41.7% | 49.2% |
| **`frozen-rl-scene`** *(384D)* | **125.3** | **0.438** | **0.0%** | **94.4%** | **93.7%** (`93.7 / 93.7`) | **88.2%** (`88.2 / 88.2`) | **+0.213** | **84.0%** | **90.2%** |
| `deck-jepa` *(256D)* | 235.1 | 0.905 | 0.0% | 78.3% | 84.1% (`84.8 / 83.3`) | 67.7% (`69.1 / 66.3`) | +0.021 | 46.2% | 63.4% |
| `deck+dynamics-jepa` *(256D)* | 234.7 | 0.915 | 0.0% | 81.3% | 84.4% (`84.4 / 84.4`) | 66.5% (`65.9 / 67.1`) | +0.029 | 52.9% | 64.0% |

- **Frozen RL Scene separates all five roles** (kNN-5 purity: ramp `96%`, removal `92%`, sweeper `87%`, trick `82%`, cantrip `79%`) on cards it never saw. RL self-play gives it a strong functional card encoder as a byproduct. It reaches that rank with `125` effective dimensions; JEPA uses `235`, which mostly spreads out noise.
- **JEPA did not collapse (VICReg worked), but it learned the wrong neighbourhoods.** Masked-deck co-occurrence groups cards by color and archetype: a red burn spell sits next to a red combat trick (silhouette `+0.02`). The dynamics objective moved it the right way (cantrip `49%` vs `35%`, trick `52%` vs `43%`, Standard F1 `52.9%` vs `46.2%`), but it stays about 21 F1 points behind RL Scene.
- **`deck_stats` sees mana, not rules text**: ramp `97.6%`, sweeper `30%`, trick `12%`.
- Role labels come from regexes over rules text, so an encoder that reads rules tokens has a head start. That favors RL Scene and JEPA over `deck_stats`, but it does not explain RL Scene's margin over JEPA, since both read the same tokens.

## Why

The two winners split along what each task rewards. E0 belief and swap ranking reward set-invariant structure — colors, types, curve, mana sources — learned from only three to five sets. A 21-number bottleneck carries exactly that structure and leaves no room to overfit. Wide neural embeddings behind a trainable projection carry far more, and with this little training data the extra capacity goes into fitting the source sets (FRA is the visible casualty). Role coherence rewards knowing what a card does. Only RL training, with credit assigned through real stack, combat and resource outcomes, learned that well. Co-occurrence JEPA learns which cards get drafted together, a different and weaker signal for function.

The original bet was that pretrained, low-bias card knowledge would replace hand-made features. That holds for card *function* (Probe 3). It does not yet hold for deck *belief* at E0's data scale. That tension is real and unresolved. The evidence says the next step is to combine the two, not to choose one.

## Recommendation

1. **Promote `deck_stats + colored_sources` as `OpponentDeckHypothesizer`'s card features (deferred to its own PR).** It is the clear E0 winner: all folds, both seeds, tight CIs, and better basic lands. Promotion changes the hypothesizer's serialized `card_encoder.*` checkpoint keys and its callers. That is a checkpoint-format change, so it does not belong in a report PR.
2. **Keep the dot-product readout; do not adopt card-file cross-attention.**
3. **Drop offline Card-JEPA.** RL Scene already gives a much better functional encoder as a byproduct of training.
4. **Best-guess next test: `deck_stats` concatenated with a low-rank, heavily regularized projection of frozen RL Scene** (for example a PCA to 8–16 dimensions with dropout), on E0 and Probe 2. That keeps the bottleneck that made `deck_stats` transfer and adds the role knowledge it lacks: sweepers, tricks, cantrips.

**Revisit**
- Cross-attention, once E0 trains on 10 or more Limited sets, when card-to-card synergy has enough data to generalize.
- JEPA only with millions of neural self-play trajectories and an action-effect objective, not deck co-occurrence over 4k heuristic games.
- Frozen RL Scene alone in the hypothesizer, if a bottlenecked projection removes the FRA collapse.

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
