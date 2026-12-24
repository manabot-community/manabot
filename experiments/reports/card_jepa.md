# Can Card-JEPA over `CatalogTokens` Beat Frozen RL Scene and `deck_stats` Across Sets?

*Pre-scoring study design — awaiting Stage 1–3 execution.*

Can a JEPA-trained card encoder (`f_theta(CatalogTokens) -> e_c`, with **zero card-ID embeddings at inference** so unseen cards work on day 0) close a meaningful share of the remaining **51.2%–64.5%** E0 zero-shot cross-set deck-belief gap (`experiments/reports/cross_set_deck_belief.md`) **without degrading basic-land prediction**, AND beat both `deck_stats + colored_sources` and frozen RL `BoardEncoder.encode_card_rules` on **held-out one-card-swap deck ranking** and **unseen Standard/Cube functional role coherence**?

## What We Are Testing

We compare four card representations on identical frozen splits, matching training budgets, two independent end-to-end seeds (`79201` / `79202` paired with E0 optimizer seeds `0` / `1`), and three downstream probes:

| Representation | Input & Training Signal | Dim | Seen Sets During Pretraining |
| --- | --- | ---: | --- |
| **`deck_stats + colored_sources`** *(cheap heuristic control)* | Track 6 13D `deck_stats.summarize` + explicit 6D WUBRGC mana sources + basic/fixing flags | 21 (card) / 20 (deck) | None (deterministic rules parser) |
| **`frozen-rl-scene`** *(RL-pretrained control)* | Frozen `BoardEncoder.encode_card_rules` from consolidated 9-set Scene champion (`big_scene_9set_jace_r2/jace-geometric-fast@40902` u2500-ema, `sha256=d108602d...`) | 384 | `FDN, VOW, FRA, TLA, FIN, TMT, MSH, HOB, SPM` |
| **`deck-jepa`** *(trial 1)* | Masked-deck JEPA over `CatalogTokens`: rotary QK-RMSNorm SwiGLU Transformer (`W256`, `4` heads, `P4`) encoding a masked deck subset + 2-layer Set Transformer context + slot-prompted predictor targeting stop-grad EMA card latents + VICReg variance/covariance | 256 | `FIN, SPM, SOS, HOB, TMT` *(38,250 train pools; strictly excludes all E0 & unseen sets)* |
| **`deck+dynamics-jepa`** *(trial 2)* | Adds Play-Dynamics JEPA: from 4,000 logged heuristic games on sealed auto-built decks (zero human decklists) over `FIN, SPM, SOS, HOB, TMT`, predicts stop-grad EMA post-resolution / end-of-turn board latent from `(z_t, e_c, action_kind)` | 256 | `FIN, SPM, SOS, HOB, TMT` *(zero E0 sets, zero unseen sets, zero MSH)* |

### Three Cross-Context Evaluation Probes

1. **Probe 1 — E0 Cross-Set Deck Belief (primary `MTG-792` benchmark):** Plug each frozen card representation into `OpponentDeckHypothesizer` with E0's `color-bridge` under both **dot-product** (`-dot`) and **lightweight revealed-cards → legal-card-file cross-attention** (`-xattn`) readouts on all four exact E0 zero-shot folds (`TLA`, `FDN`, `VOW`, `FRA`, `4,171` held-out pools, `REVEAL_COUNTS = (0, 4, 8, 12, 16, 20, 28)`, `perms = 8`, 2 optimizer seeds paired with the 2 JEPA pretraining seeds). Compare against scratch-GRU `format`, `color-bridge`, and `target-native` references on pooled IWAE, basic-land IWAE, nonbasic IWAE, and `% gap closed` with paired pool bootstrap 95% CIs.
2. **Probe 2 — Held-Out One-Card-Swap Deck Ranking:** Generate **72 legal paired one-card swaps** (`24` each from held-out `TLA`, `FDN`, `DFT` pools — 75% strict on-color swaps, 25% splash/off-color swaps, every build verified via `managym.format.Limited.build`). Score every swap's `(base, alt)` pair against 16 held-out opponent decks in both seats (`4,608` paired replay-verified games under the frozen 9-set champion at `$0` on M4 Max MLX `bf16`). Train permutation-invariant `CardSetModel(e_c)` (and 20D `DeckStatsScorer`) purely on 5-set (`FIN, SPM, SOS, HOB, TMT`) legal trophy-vs-sideboard swaps, and measure zero-shot real-game **swap sign accuracy** (overall, on-color-only, and clear-margin), Spearman $\rho$, and expected win-rate gain.
3. **Probe 3 — Unseen Standard / Cube Functional Role Coherence & Collapse Diagnostics:** On strictly unseen eligible cards from `DFT`, `EOE`, `TDM`, `ECL` and unseen Cube staples (excluding every card printed in either the 9-set RL or 5-set JEPA training sets), measure leave-one-out cosine k-NN clustering (`knn1`, `knn5`, `macro-F1`, `silhouette`) across `removal`, `ramp`, `sweeper`, `cantrip`, and `trick`, alongside effective rank, participation ratio, per-dim std, and dead-dim fraction.

## Strongest Confounds, Hardware Policy, and Cost Cap

- **Strongest confounds:**
  1. **`frozen-rl-scene` exposure asymmetry on E0 and `TLA`/`FDN` swaps:** The 9-set RL champion trained on `TLA`, `FDN`, `VOW`, and `FRA` during self-play, whereas `deck-jepa` and `deck+dynamics-jepa` hold out all four E0 sets completely. Conversely, **`DFT` swaps** (Probe 2) and **`DFT`/`EOE`/`TDM`/`ECL` + Cube** (Probe 3) are 100% unseen to both RL and JEPA — making `DFT` and Probe 3 the cleanest zero-shot test, while E0 tests whether zero-shot JEPA can match or beat an RL encoder that already played those sets.
  2. **Heuristic-play dynamics vs. neural-play dynamics:** Play-Dynamics JEPA collects zero-human-decklist trajectories using the native heuristic on sealed pools. Heuristic play captures core card-function transitions (removal clearing creatures, ramp adding mana, sweepers wiping boards, cantrips drawing cards) cheaply, but misses subtle neural-only lines (bluffing, complex stack wars).
  3. **Swap ground-truth noise:** One-card swaps move 40-card deck win rates by only a few percentage points; pairing `(base, alt)` against identical opponent decks and seeds (32 games per deck = 64 games/swap) reduces variance via common random numbers, and we report both all non-zero swaps and clear-margin swaps (`|Δw| >= 6.25 pp`).
- **Hardware & safety policy:** **Colab ONLY** (`colab-g4-s8` preferred, `colab-l4-4x-s2` fallback, zero RunPod; `max_hours=11.9` on every Colab G4 job). Local M4 Max MLX evals run sequentially (`ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx`, `$0`) after checking `pgrep -fl 'python.*(etude(\\.eval| eval)|run_value_lens)'`; `MSH` is excluded everywhere.
- **Cost cap:** Hard ceiling **`<= $15.00` (`150 CU`)** — declared caps total **`$14.95`** (`4 × $1.25` Stage 1 JEPA pretraining + `8 × $1.00` Stage 2a E0 folds + `2 × $0.75` Stage 2b rank/role probes + `$0.45` Stage 3 local MLX eval declarations at `$0` actual rental spend). All exploratory JEPA and `CardSetModel` modules remain strictly internal (off `PUBLIC_MODULES`).

## Results

*Pending Stage 1–3 runs (`experiment-run`).*
