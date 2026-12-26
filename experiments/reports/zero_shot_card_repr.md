# Zero-shot cross-set card representations for deck belief: `5!` WUBRG InfoNCE bottleneck vs. hybrid 21D + low-rank RL Scene

*Status: designed and committed prior to scoring. Results and recommendation will be filled in after Stage 1 and Stage 2 Colab runs complete.*

## Question and Design

`MTG-792` (PR #1276) and `c6186e` (PR #1283) left a sharp representation split: hand-crafted 21D `deck_stats + colored_sources` holds the zero-shot deck-belief bar (`64.3%` 4-fold E0 gap closed; `3.919` IWAE on strictly unseen `DFT`), while the 384D frozen RL Scene `BoardEncoder` holds the unseen card-function bar (`88.2%` Macro-F1 on never-seen Standard and Cube cards) but overfits source-set quirks on E0 (`39.7%` gap closed, collapsing on `FRA` at `+0.247` nats/draw). Prior purely-learned encoders (`deck-jepa` 256D VICReg, raw 384D `frozen-rl-scene`, and 8-set `c6186e` aux) either spread noise across high effective rank (`125–235`) or trained directly on the E0 sets.

This study asks two questions on strictly held-out sets against the standing `21D` (`stats-21d`) and `frozen-rl-scene` controls, using **two independent seeds** (`93001/s0` and `93002/s1`), **paired pool/reveal bootstrap intervals** across all `4,171` E0 held-out pools (`FDN, VOW, FRA, TLA`), strictly unseen `DFT` held-out pools (reporting both the full `DFT` split and the deterministic first-100 slice matching `c6186e`), and `281` strictly unseen Standard (`DFT, EOE, TDM, ECL`) + Cube functional role cards, under a hard **Colab-only cost cap of `<= $8.00` (`80 CU`)** (declared total `$7.90`, zero RunPod, zero `MSH`):

1. **Bitter-Lesson purely learned (`CatalogTokens` only, zero hand-crafted `deck_stats` / mana regexes, zero VICReg):** Can a tight bottleneck encoder (`d=32` or `d=64`) trained strictly on the **5 disjoint training sets** (`FIN, SPM, SOS, HOB, TMT`) with masked-deck (~40% masked) legal-card-file InfoNCE and exact **`5! = 120` WUBRG color-permutation augmentation** — either from scratch (`wubrg-infonce-d32`, `wubrg-infonce-d64`, `6,000` steps × `128` decks) or initialized from `geo-fast u2500-ema`'s `BoardEncoder` (`rl-init-wubrg-infonce-d32`, `4,000` steps × `128` decks with differential LR `5e-5` trunk / `1e-3` head) — match or beat `21D` zero-shot on E0 and unseen `DFT` while preserving `>= 80%` unseen functional role Macro-F1?
2. **Pragmatic hybrid (`21D + regularized low-rank RL Scene`):** Does concatenating `21D` with a heavily regularized low-rank projection of frozen RL Scene — either strictly source-fit `PCA-12 + LayerNorm + Dropout(0.3)` (`hybrid-21d-rl-pca12`) or trainable `Linear(384->12) + LayerNorm + Dropout(0.3)` (`hybrid-21d-rl-lin12`) — beat `21D` alone on E0 and strictly unseen `DFT` without degrading basic-land IWAE?

### Matched Controls and Strongest Confound

- **Matched controls (run in every E0 fold and unseen `DFT` inside the same jobs):** `format`, scratch `color-bridge`, `stats-21d` (21D incumbent), `rl-scene-384d` (raw 384D frozen RL Scene), `rl-scene-pca16` (source-fit `PCA-16 + LayerNorm + Dropout(0.3)` to isolate whether rank/dropout alone fixes `FRA`), and `target-native` (in-set ceiling).
- **Strongest confound:** `geo-fast u2500-ema`'s `BoardEncoder` trained on 9 Limited sets that include `FDN, VOW, FRA, TLA` (though zero `DFT, EOE, TDM, ECL`, Cube). Consequently, `rl-init-wubrg-infonce-d32` and the frozen RL hybrids have prior Play-RL exposure to the 4 E0 sets, whereas scratch `wubrg-infonce-d32/d64` have zero exposure to any E0 set. The **strictly unseen `DFT` E0 fold** and **281-card unseen Standard + Cube role benchmark** (zero Play-RL and zero InfoNCE exposure for every arm) isolate true zero-shot cross-set transfer from Play-RL set familiarity. Furthermore, PCA bases for `rl-scene-pca16` and `hybrid-21d-rl-pca12` are fit strictly on the 5 disjoint `PRETRAIN_SETS` (`FIN, SPM, SOS, HOB, TMT`) with zero target-set peeking.

### Declared Budget and Matching Clock (`<= $8.00` Colab-Only Cap)

| Stage | Jobs | Seeds | Matching Clock | Hardware (`max_hours=11.9`) | Cap / Run | Stage Cap |
| --- | --- | --- | --- | --- | ---: | ---: |
| Stage 1 (InfoNCE) | `wubrg-infonce-d32`, `wubrg-infonce-d64` | `93001, 93002` | `6,000` steps (`128` decks/step, `5!` WUBRG) | Colab `colab-g4-s8` / `colab-l4-4x-s2` | `$0.60` | `$2.40` |
| Stage 1 (RL-init) | `rl-init-wubrg-infonce-d32` | `93001, 93002` | `4,000` steps (`128` decks/step, `5!` WUBRG) | Colab `colab-g4-s8` / `colab-l4-4x-s2` | `$0.75` | `$1.50` |
| Stage 2 (E0 + DFT + Probe 3) | `e0-{fdn,vow,fra,tla,dft}-s{0,1}` (10 jobs, 11 arms each) | `s0 / s1` paired with `93001 / 93002` | `3,000` steps/arm, `1k/2k/3k` dev selection, `8` IWAE perms | Colab `colab-g4-s8` / `colab-l4-4x-s2` | `$0.40` | `$4.00` |
| **Total** | **16 jobs** | **2 seeds** | — | **Colab ONLY (zero RunPod)** | — | **`$7.90`** |

## Results

- *2026-12-26 (operational):* Switched launch template from `colab-g4-s8` (Colab HTTP 503: no G4 capacity) to `colab-l4-4x-s2`, and fixed `tracker.should_stop` boolean property access in `_check_stop` after the first L4 attempt raised `TypeError: 'bool' object is not callable` (`$0.03` spent).

*Pending Stage 1 and Stage 2 execution in `experiment-run`.*

## Behavior Changes and Root Causes

*Pending execution.*

## Recommendation and Revisit Triggers

*Pending execution.*
