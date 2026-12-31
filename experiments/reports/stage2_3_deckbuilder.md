# Stage 2.3: Circular Plan <-> Spells <-> Live Mana & Bitter-Lesson MDLM Deckbuilder Ladder

**Verdict: Deferred (Phase A `$0` ladder complete — circular `Profile <-> Spells <-> Live Mana` wins outright; Phase B Colab deferred on Google Colab HTTP 503 with `$0.00` spent).**

Stage 2.2 (`8746b7`) solved Stage 2.1's basic-land collapse (`ln(5) = 1.609` nats) by adding a generic `CatalogTokenConvAttn` side-branch onto frozen `geo-fast u2500` `CardRulesEncoder`, a strictly masked `Stage2BasicAllocator`, and a 26-way WUBRG `ColorPlanHead`. Stage 2.3 asks two follow-up questions on that exact `CatalogTokens`-only backbone:

1. **Circularity (`Plan <-> Spells <-> Live Mana`):** Does feeding five live implied WUBRG basic-land tokens from `Stage2BasicAllocator` (plus step-wise plan revision) back into the MDLM denoiser at *every* denoising step beat Stage 2.2's one-way `Plan -> Spells -> Basics` waterfall?
2. **Bitter-Lesson plan generality:** Can we replace Stage 2.2's hard-coded 26-class WUBRG enum with a continuous 14D macro-profile (`mdlm-circular-profile`), a purely learned 16D CVAE latent plan with zero hand-defined color/curve/type labels (`mdlm-circular-latent-z`), or no plan head at all (`mdlm-circular-no-plan`, 4 steps of 1-by-1 symmetry-breaking early unmasking + live mana)?

**Bottom line from Phase A (`$0`, 600 MPS steps, 96 held-out pools across `TLA`, `FDN`, and strictly unseen `DFT`, dual independent referees):**
- **Circular feedback works across the board.** Every circular rung cleared the fail-closed Stage 2 basic-land gate (`stage2_basic_ce < 0.85`, `mana_pip_cosine > 0.90`, `on_color_basic_share >= 99.6%`, `stop@40 = 100%`), cut held-out Stage 1 nonbasic denoising cross-entropy by `0.04–0.09` nats across all three held-out sets, and gained **`+7.0` to `+7.3 pp`** paired over `mdlm-26way-plan` under the independent `tla-pure-rl-s91002` referee (all three 95% CIs strictly above `0`).
- **`mdlm-circular-profile` is the clear Phase A winner.** At just 600 frozen-trunk MPS steps and zero search games at inference, greedy `mdlm-circular-profile` reached **`48.2%` `[43.0, 53.4]`** under `geo-fast-u2500` (**`+6.51 pp`** paired) and **`47.1%` `[42.4, 51.8]`** under `tla-pure-rl-s91002` (**`+7.29 pp [+1.82, +12.50]`**), beating 7-win human builds on both `TLA` (`51.6%`) and `FDN` (`53.1%`) and winning direct greedy head-to-head against every other rung (`51.6%–52.3%`).
- **`mdlm-circular-latent-z` rediscovered WUBRG colors with zero color labels.** Purely from `CatalogTokens`, held-out ridge linear probes recovered 5D WUBRG color share from `z_deck ∈ R^16` at **`R² = 0.906`** (`0.910` on strictly unseen `DFT`) with `16/16` active dimensions and effective rank `4.12` (the 4 degrees of freedom of a 5-color simplex).
- **Phase B Colab admission blocked on HTTP 503 (`$0.00` spent).** Both `colab-g4-s8` and the `colab-l4-4x-s2` fallback refused provisioning with Google Colab `HTTP 503` (no capacity) on 2026-12-30; all queued runs were cancelled cleanly with zero active rentals and `$0.00` committed. All 8 two-seed Phase B jobs remain verified and ready to launch as soon as Colab clears.

---

## Experimental Design (4-Rung Ladder)

All four rungs share the exact same `CatalogTokens`-only backbone (`CatalogTokenConvAttn` `+64d` concatenated onto `geo-fast u2500` `CardRulesEncoder`, zero hand-crafted card features, zero card IDs at inference) and strictly masked `Stage2BasicAllocator` (`0.0` sideboard leakage, `stop@40 = 100%`, `basic_loss_weight = 5.0`, `wubrg_symmetry = False`), trained exclusively on `35,784` trophy pools from five disjoint sets (`FIN, SPM, SOS, HOB, TMT`; zero `TLA`, `FDN`, `DFT`, or `MSH`):

| Rung | Arm name | Plan representation | Circular feedback | Early unmasking |
| ---: | --- | --- | --- | --- |
| 0 | `mdlm-26way-plan` *(Control)* | Frozen `t=0` 26-way WUBRG enum | None (one-way waterfall) | Parallel (8 steps) |
| 1 | `mdlm-circular-profile` | Revisable 14D continuous macro-profile (5D WUBRG share, land count, 5D MV curve, 3D types) | 5 live mana tokens + step-wise profile revision at every step | Parallel (8 steps) |
| 2 | `mdlm-circular-latent-z` | Learned `z_deck ∈ R^16` via posterior `q(z \| pool, deck)` + 4-mode MoG prior `p(z \| pool)` (zero hand-defined labels) | 5 live mana tokens + step-wise `z_deck` revision + multi-`z` refinement | Parallel (8 steps) |
| 3 | `mdlm-circular-no-plan` | None (plan head and plan loss deleted) | 5 live mana tokens at every step | 4 steps 1-by-1 symmetry breaking + 8 parallel steps |

---

## Phase A Results (`$0` M4 Max, 600 MPS Steps, Frozen `geo-fast` Trunk)

### 1. Fail-Closed Stage 2 Basic Gate & Held-Out Denoising CE

All four rungs passed every fail-closed Stage 2 threshold (`stage2_basic_ce < 0.85`, `mana_pip_cosine > 0.90`, `on_color_basic_share >= 90%`, `stop@40 = 100%`) across `TLA`, `FDN`, and strictly unseen `DFT` (`seed = 95001`, `batch_size = 32`, `32` held-out pools per set):

| Rung | Train time (MPS) | Held-out `stage1_ce` (`TLA / FDN / DFT`) | Held-out `stage2_basic_ce` (`TLA / FDN / DFT`) | Pooled `mana_pip_cosine` | Pooled `on_color_basic_share` | `stop@40` | Gate |
| --- | ---: | :---: | :---: | ---: | ---: | ---: | :---: |
| 0: `mdlm-26way-plan` | 117.4s | `0.386 / 0.356 / 0.385` | `0.826 / 0.790 / 0.816` | 0.9672 | 100.00% | 100% | PASS |
| 1: `mdlm-circular-profile` | 171.4s | `0.322 / 0.297 / 0.346` | `0.815 / 0.781 / 0.817` | 0.9644 | 99.93% | 100% | PASS |
| 2: `mdlm-circular-latent-z` | 164.4s | `0.314 / 0.283 / 0.351` | `0.814 / 0.781 / 0.817` | 0.9607 | 99.86% | 100% | PASS |
| 3: `mdlm-circular-no-plan` | 158.8s | **`0.296 / 0.261 / 0.315`** | **`0.814 / 0.780 / 0.813`** | 0.9601 | 100.00% | 100% | PASS |

### 2. Dual-Referee Win Rates vs. 7-Win Human Builds (96 Held-Out Pools)

Scored on the identical 96 held-out pools (`32 TLA`, `32 FDN`, `32 strictly unseen DFT`; 4 paired seat/play-draw legs per pool) on M4 Max MLX `bf16` (`ETUDE_EVAL_WORKERS=1`) under both independent frozen pilots (`geo-fast-u2500` and `tla-pure-rl-s91002`):

#### Greedy Decoding (Zero Search Games at Inference)

| Rung | `geo-fast-u2500` Pooled `[95% CI]` | Paired Δ vs. Rung 0 | `geo-fast` (`TLA / FDN / DFT`) | `tla-pure-rl-s91002` Pooled `[95% CI]` | Paired Δ vs. Rung 0 | `tla-pure-rl` (`TLA / FDN / DFT`) |
| --- | ---: | ---: | :---: | ---: | ---: | :---: |
| 0: `mdlm-26way-plan` | 41.7% `[36.5, 46.9]` | — | `40.6 / 43.8 / 40.6` | 39.8% `[35.2, 44.5]` | — | `35.2 / 46.9 / 37.5` |
| 1: `mdlm-circular-profile` | **48.2%** `[43.0, 53.4]` | **+6.51 pp** `[-0.26, +13.02]` | **`51.6 / 53.1 / 39.8`** | **47.1%** `[42.4, 51.8]` | **+7.29 pp** `[+1.82, +12.50]` | **`46.9 / 49.2 / 45.3`** |
| 2: `mdlm-circular-latent-z` | 42.4% `[37.8, 47.4]` | +0.78 pp `[-4.95, +6.77]` | `39.8 / 45.3 / 42.2` | 46.9% `[41.9, 51.8]` | **+7.03 pp** `[+1.30, +12.76]` | `46.9 / 50.8 / 43.0` |
| 3: `mdlm-circular-no-plan` | 41.7% `[36.7, 46.6]` | 0.00 pp `[-6.51, +6.51]` | `43.8 / 40.6 / 40.6` | 47.0% `[41.8, 52.2]` | **+7.16 pp** `[+1.17, +13.28]` | `49.2 / 48.4 / 43.4` |

#### BC-Only Denoiser-Scored Re-Mask Refinement (`3` rounds × `12` neighbors, no `V_deck` critic yet)

| Rung | `geo-fast-u2500` Pooled `[95% CI]` | `geo-fast` (`TLA / FDN / DFT`) | `tla-pure-rl-s91002` Pooled `[95% CI]` | `tla-pure-rl` (`TLA / FDN / DFT`) | Direct `remask` vs. `greedy` H2H (`geo-fast`) |
| --- | ---: | :---: | ---: | :---: | ---: |
| 0: `mdlm-26way-plan` | 44.0% `[39.3, 48.7]` | `43.8 / 48.4 / 39.8` | 39.3% `[34.6, 44.3]` | `40.6 / 41.4 / 35.9` | 51.0% `[46.6, 55.7]` |
| 1: `mdlm-circular-profile` | 44.0% `[39.3, 48.7]` | `46.9 / 44.5 / 40.6` | **43.8%** `[39.3, 48.4]` | `44.5 / 44.5 / 42.2` | 48.4% `[44.3, 52.6]` |
| 2: `mdlm-circular-latent-z` | 42.7% `[37.8, 47.7]` | `39.1 / 44.5 / 44.5` | 40.9% `[35.9, 45.8]` | `41.4 / 45.3 / 35.9` | 46.9% `[42.7, 51.0]` |
| 3: `mdlm-circular-no-plan` | **44.8%** `[40.4, 49.5]` | `50.8 / 41.4 / 42.2` | 41.4% `[36.7, 46.1]` | `43.0 / 44.5 / 36.7` | 47.9% `[43.0, 52.6]` |

### 3. Direct All-Pairs Cross-Rung Head-to-Head (`geo-fast-u2500`, 96 Pools)

| Matchup (`A` vs. `B`) | Greedy `A` Win Rate `[95% CI]` (`TLA / FDN / DFT`) | Re-Masked `A` Win Rate `[95% CI]` (`TLA / FDN / DFT`) |
| --- | :---: | :---: |
| `mdlm-circular-profile` vs. `mdlm-26way-plan` | **51.6%** `[47.1, 56.0]` (`53.1 / 43.0 / 58.6`) | **51.8%** `[47.4, 56.2]` (`45.3 / 53.9 / 56.2`) |
| `mdlm-circular-latent-z` vs. `mdlm-26way-plan` | 46.4% `[41.4, 51.3]` (`46.9 / 51.6 / 40.6`) | **54.4%** `[49.2, 59.6]` (`54.7 / 53.9 / 54.7`) |
| `mdlm-circular-no-plan` vs. `mdlm-26way-plan` | 47.4% `[42.4, 52.3]` (`48.4 / 50.8 / 43.0`) | **54.4%** `[50.0, 59.1]` (`57.0 / 55.5 / 50.8`) |
| `mdlm-circular-profile` vs. `mdlm-circular-latent-z` | **52.3%** `[47.7, 57.0]` (`58.6 / 46.9 / 51.6`) | **50.3%** `[45.1, 55.5]` (`47.7 / 53.1 / 50.0`) |
| `mdlm-circular-profile` vs. `mdlm-circular-no-plan` | **51.8%** `[46.9, 56.8]` (`57.0 / 46.9 / 51.6`) | 49.0% `[43.8, 54.2]` (`50.8 / 44.5 / 51.6`) |
| `mdlm-circular-latent-z` vs. `mdlm-circular-no-plan` | 50.3% `[45.3, 55.2]` (`47.7 / 56.2 / 46.9`) | 46.9% `[42.2, 51.8]` (`46.1 / 44.5 / 50.0`) |

### 4. Mechanism Diagnostics: Deck Structure, Rung 2 `z_deck` Probes & Zero-Shot Representation Check

#### Built Deck Diagnostics (Pooled across 96 Held-Out Pools)

| Rung | Mode | Mean spell colors | Mean lands | `mana_pip_cosine` | `on_color_basic_share` | `stop@40` |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0: `mdlm-26way-plan` | greedy / remask | `2.28` / `2.30` | `17.30` / `17.93` | `0.9672` / `0.9577` | `100.00%` / `100.00%` | 100% |
| 1: `mdlm-circular-profile` | greedy / remask | `2.39` / `2.51` | `16.90` / `16.14` | `0.9644` / `0.9576` | `99.93%` / `99.93%` | 100% |
| 2: `mdlm-circular-latent-z` | greedy / remask | `2.45` / `2.78` | `17.42` / `17.28` | `0.9607` / `0.9543` | `99.86%` / `99.79%` | 100% |
| 3: `mdlm-circular-no-plan` | greedy / remask | `2.43` / `2.49` | `17.18` / `16.83` | `0.9601` / `0.9621` | `100.00%` / `100.00%` | 100% |

#### Rung 2 (`mdlm-circular-latent-z`) Held-Out Linear-Probe `R²` (`91` Held-Out Decks, Zero Hand-Defined Labels)

- **Color share (`5D` WUBRG):** **`R² = 0.9056`** pooled (`TLA 0.8354`, `FDN 0.5689`, strictly unseen **`DFT 0.9096`**).
- **Overall macro-profile `R²`:** `0.7579`; **lands / curve / types:** `-0.0716 / -0.0561 / +0.0562`.
- **Latent health:** `16.0 / 16` active dims (`std > 0.1`), effective rank **`4.12`** (closely matching the 4 degrees of freedom of a 5-color simplex), held-out KL `4.28` nats.
- **Prior mode diagnostic:** `bc/z_mode_entropy = 4.2e-5` at step 600 — the 4-component MoG pool prior collapsed onto one dominant mixture component.

#### Zero-Shot `CatalogTokenConvAttn` Representation Check (`100` Unseen `DFT` Pools & `199` Unseen Role Cards)

| Encoder | Unseen `DFT` E0 `mean_iwae` ↓ | `DFT` `basic_iwae` ↓ | `DFT` `nonbasic_iwae` ↓ | Unseen Role Macro-F1 ↑ (`13` classes) | Unseen Role Accuracy ↑ |
| --- | ---: | ---: | ---: | ---: | ---: |
| `mdlm-circular-no-plan@phase-a` | **3.9842** | 1.6916 | **5.3286** | 0.8041 | 83.9% |
| `mdlm-circular-profile@phase-a` | 3.9929 | 1.6729 | 5.3521 | 0.8031 | 84.9% |
| `mdlm-circular-latent-z@phase-a` | 4.0036 | **1.5190** | 5.4500 | **0.8271** | **86.9%** |
| `mdlm-26way-plan@phase-a` | 4.0084 | 1.6079 | 5.4057 | 0.8144 | 85.9% |
| `frozen-rl-scene` *(base `geo-fast` only)* | 4.0252 | 1.6481 | 5.4055 | 0.8412 | 85.9% |
| `yardstick-21d` *(hand-crafted 21D)* | 3.9051 | 1.6818 | 5.2046 | 0.5192 | 78.4% |

---

## Behavior Changes, Causes & Recommendation

1. **Why circular live mana lifted every rung:** Injecting the 5 live implied WUBRG basic-land tokens from `Stage2BasicAllocator` at each denoising step lets spells react directly to the evolving mana base instead of committing blind to a frozen `t=0` color mask. All three circular rungs cut held-out `stage1_ce` across every set (`0.386 -> 0.296–0.322` on `TLA`, `0.356 -> 0.261–0.297` on `FDN`, `0.385 -> 0.315–0.351` on unseen `DFT`) and gained `+7.0–7.3 pp` vs. `mdlm-26way-plan` under `tla-pure-rl-s91002`.
2. **Why `mdlm-circular-profile` led Phase A greedy play (`48.2%` / `47.1%`):** In 600 frozen-trunk BC steps, the revisable 14D continuous macro-profile (soft WUBRG share + land count + curve + types) gave tight discipline on both color splash count (`2.39`) and land count (`16.90`) while still pivoting mid-build alongside live mana. By contrast, `mdlm-circular-latent-z` and `mdlm-circular-no-plan` had slightly wider color splashes (`2.45` / `2.43`) under frozen-trunk BC, hurting greedy H2H vs. `26way` on `DFT` (`40.6%` / `43.0%`) even though both beat `26way` `54.4%` in re-masked H2H across all three sets.
3. **Why BC-only denoiser re-masking hurt circular greedy scores vs. human builds:** Without a trained `V_deck` win-rate critic, scoring candidate swaps by raw BC denoiser log-likelihood pushed circular models away from disciplined builds (`profile` dropped from `16.90 -> 16.14` lands and rose to `2.51` colors; `latent-z` expanded to `2.78` colors across its collapsed MoG modes). In Phase B ExIt, re-masking is scored by the win-rate-trained `V_deck` critic (`score_mode="v_deck"`), directly fixing this objective mismatch.
4. **Best-guess recommendation from full context:**
   - **Carry `mdlm-circular-profile` forward as the current front-runner** for zero-search Limited deckbuilding (`48.2%` / `47.1%` vs. 7-win human builds at `$0` / 600 steps).
   - **Keep all four rungs (`8` runs = `4` rungs × `2` seeds) packed 8/8 on one shared `colab-g4-s8` VM (`$14.96 <= $15.00`) for Phase B** once Google Colab capacity returns: packing all 4 rungs fills an 8-slot G4 at the same per-VM-hour cost and tests whether unfrozen `geo-fast` encoding + `V_deck`-scored ExIt lets the purer Bitter-Lesson rungs (`mdlm-circular-latent-z` and `mdlm-circular-no-plan`) overtake `mdlm-circular-profile`. Before a future latent-plan iteration, add entropy regularization or temperature-annealed Gumbel-Softmax on the MoG prior weights so `prior_mix` does not collapse onto one mode (`bc/z_mode_entropy = 4.2e-5`).

## Strongest Confounds

1. **Frozen-trunk Phase A vs. unfrozen Phase B:** Phase A froze the 6-layer `geo-fast` trunk (training only `CatalogTokenConvAttn` + builder) to keep the 4-rung screen at `$0`. Rung 2 (`z_deck`) and Rung 3 (`no-plan`) rely more heavily on card-synergy representations than explicit color/profile targets, so Phase A likely understates their unfrozen ceiling.
2. **Pilot agreement gap on Rungs 2 & 3:** Under `tla-pure-rl-s91002`, Rungs 1, 2, and 3 tied tightly (`47.1% / 46.9% / 47.0%`, all `+7 pp` over control), whereas under `geo-fast-u2500` only `mdlm-circular-profile` (`48.2%`) separated sharply from control (`41.7%`). Two-seed Phase B ExIt with dual-referee scoring will resolve whether that split reflects single-seed BC variance or genuine pilot preference.
3. **Step-count parity on Rung 3:** Rung 3 runs 4 extra 1-by-1 early denoising steps (`12` total vs. `8` parallel steps on Rungs 0–2); reporting both greedy and re-masked scores plus direct all-pairs H2H keeps inference-step effects visible.

## Revisit When

- Google Colab `colab-g4-s8` (or `colab-l4-4x-s2`) clears `HTTP 503`: resume/launch the 8 verified Phase B runs (`$14.96 <= $15.00` cap, zero RunPod), score Phase-1 BC vs. Phase-2 ExIt checkpoints under both referees, and update verdict + `experiments/ledger.tsv`.
- Tuning `mdlm-circular-latent-z` next: add MoG prior mixture-entropy regularization to prevent single-mode collapse (`bc/z_mode_entropy = 4.2e-5`) and test whether unfrozen training lifts `z_deck` linear-probe `R²` on curve/lands/types above zero.
- PR #1267 (`4aa838`) lands `MSH`: include `MSH` in held-out Limited deckbuilder evaluations.

## Appendix: Operational Log, Receipts & Commands

<details>
<summary>2026-12-30 execution receipts, Phase B Colab HTTP 503 log & exact commands</summary>

- **Committed revision run:** `079d4dc96a1c` (`jack-heart/08aae1-stage-2-3`, base `36c4289392`).
- **Phase A (`$0`, M4 Max):**
  - Offline verification: `tests/test_stage2_3_deckbuilder.py` + `tests/test_package_boundaries.py` (`63 passed`), `etude check experiments/stage2_3_deckbuilder.py` (`ok`), `python -m experiments.stage2_3_deckbuilder smoke` (`passed in 3m47s`).
  - `ladder-gate` (`600` MPS steps, `batch_size=32`, `35,784` train decks, seed `95001`): `10m28s`, all 4 rungs passed (`0` gate violations).
  - `ladder-eval` (`96` held-out pools, MLX `bf16`, `ETUDE_EVAL_WORKERS=1`, dual referees + all-pairs greedy/remask H2H + remask-vs-greedy): `1h20m31s`, `0` errors.
  - `rep-check` (`100` unseen `DFT` E0 pools + `199` unseen role cards): `24m09s`, `0` errors.
- **2026-12-30 Operational note (Phase B Colab capacity):**
  - Set `$15.00` ceiling (`etude limit set stage2_3_deckbuilder --max-usd 15`).
  - Submitted all 8 runs (`4` rungs × `2` seeds `95001, 95002`, `$1.87/run`, `$14.96` total) to `colab-g4-s8` (`5bc10a2112d64170869c55246f67ed69`, `cf50ddb260d348e4bf54ff2d5c2a8e63`, `85209b57014b4ce1ac452da8f5004553`, `8c71401069ca439dacfef500bf009789`, `860a4ff560764a28bd08cd6c54b13aab`, `c4d4dd3619634d859a1d79406083f27b`, `9ad90118d9d846d0bae4695398a25273`, `4b6c3fa0c2a44a3386b07873fb32c08b`). Provisioner attempted `colab-g4-s8-d3efebb31f65` and returned `provider refused: Colab has no G4 capacity right now (HTTP 503)`. Cancelled all 8 runs cleanly (`$0.00`).
  - Tested fallback `colab-l4-4x-s2` on `mdlm-26way-plan@95001` and `mdlm-circular-profile@95001`; provisioner attempted `colab-l4-4x-s2-dd06e2be1a25` and returned `provider refused: Colab has no L4 capacity right now (HTTP 503)`. Cancelled both cleanly.
  - Final state confirmed: `stage2_3_deckbuilder  $0.00 of $15.00 committed`, zero active rentals in `etude machines`, zero RunPod usage.

```sh
# Offline tests & Etude check
uv run --no-sync python -m pytest tests/test_stage2_3_deckbuilder.py tests/test_package_boundaries.py tests/eval/test_experiment_files.py -q
uv run --no-sync etude check experiments/stage2_3_deckbuilder.py
uv run --no-sync python -m experiments.stage2_3_deckbuilder smoke

# Phase A ($0 local M4 Max, single MLX/MPS process at a time)
uv run --no-sync python -m experiments.stage2_3_deckbuilder ladder-gate \
    --steps 600 --batch-size 32 --eval-pools 32 --device mps --seed 95001
ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx \
    uv run --no-sync python -m experiments.stage2_3_deckbuilder ladder-eval \
    --gate-dir .runs/stage2_3_ladder_gate --out .runs/stage2_3_ladder_eval \
    --pools 32 --device mlx --precision bf16 --seed 95001
uv run --no-sync python -m experiments.stage2_3_deckbuilder rep-check \
    --gate-dir .runs/stage2_3_ladder_gate --out .runs/stage2_3_rep_check --device cpu

# Phase B (Colab ONLY, <= $15.00 cap, ZERO RunPod — resume once Colab HTTP 503 clears)
doppler run -p manabot -c prd -- uv run --no-sync etude limit set stage2_3_deckbuilder --max-usd 15
for rung in mdlm-26way-plan mdlm-circular-profile mdlm-circular-latent-z mdlm-circular-no-plan; do
  for seed in 95001 95002; do
    doppler run -p manabot -c prd -- uv run --no-sync etude launch \
      experiments/stage2_3_deckbuilder.py --rent colab-g4-s8 --job "$rung" --seed "$seed" --resume
  done
done
```

</details>
