# Stage 2.3: Circular Plan <-> Spells <-> Live Mana MDLM Deckbuilder Ladder

**Exploratory (Phase A, one seed, `$0`).** At 600 frozen-trunk BC steps, a revisable continuous deck profile plus live mana feedback is the only rung that beats Stage 2.2's 26-way WUBRG plan under both referees. The learned latent plan and the no-plan rung tie the control under one referee and beat it under the other. The two-seed Colab run (Phase B) is ready to go but was refused with Google Colab HTTP 503, so `$0.00` was spent.

| Rung (greedy, zero search) | Both referees, averaged | `geo-fast-u2500` | `tla-pure-rl-s91002` |
| --- | ---: | ---: | ---: |
| `mdlm-circular-profile` | **+6.90 pp `[+2.47, +11.46]`** | +6.51 `[0.00, +13.02]` | +7.29 `[+1.82, +12.50]` |
| `mdlm-circular-latent-z` | +3.91 `[-0.39, +8.20]` | +0.78 `[-4.95, +6.77]` | +7.03 `[+1.30, +12.76]` |
| `mdlm-circular-no-plan` | +3.58 `[-1.30, +8.33]` | 0.00 `[-6.51, +6.26]` | +7.16 `[+1.04, +13.41]` |

*Paired win-rate change against the `mdlm-26way-plan` control. Both arms play 7-win human builds on the same 96 held-out pools (32 `TLA`, 32 `FDN`, 32 strictly unseen `DFT`; 4 seat/play-draw legs per pool). Brackets are 95% pool-bootstrap intervals. There is one training seed per rung and no missing games.*

## What we tried to learn

Stage 2.2 builds a deck as a one-way waterfall: it picks one of 26 WUBRG color plans at `t=0`, then fills in nonbasics, then basics. Spells never see the mana base they will end up with, and the plan cannot change mid-build. Stage 2.3 asks two questions on the same `CatalogTokens`-only backbone, which uses no card IDs:

1. **Circularity.** At every denoising step, the model gets five tokens describing the WUBRG basic-land split that `Stage2BasicAllocator` would currently choose. Does that feedback help compared with the waterfall?
2. **How much plan do we need?** We compare three replacements for the 26-class WUBRG enum, ordered from most to least hand-designed:
   - a revisable 14D macro-profile: color share, land count, mana-value curve and card-type mix;
   - a learned 16D CVAE latent `z_deck` with no hand-defined labels;
   - no plan head at all, using four 1-by-1 early unmasking steps to break the symmetry between colors.

## Main results

- **Profile is the one rung both referees agree on.** Greedy `mdlm-circular-profile` scores 48.2% `[43.0, 53.4]` against human builds under `geo-fast` and 47.1% `[42.4, 51.8]` under `tla-pure-rl`. The control scores 41.7% and 39.8%. That matches Stage 2.2's best autoregressive builder (`plan-bc-exit`, 47.4% under `geo-fast`), with no search at inference.
- **The two purer rungs split by referee.** Under `tla-pure-rl`, all three circular rungs gain about +7 pp. Under `geo-fast`, latent-z and no-plan gain nothing. Averaged over both referees, their intervals touch zero, so this run cannot separate "live mana helps" from "this referee likes these decks."
- **On strictly unseen `DFT`, the gain mostly disappears.** Under `geo-fast`, profile scores 39.8% against the control's 40.6% on `DFT`, and its whole lift comes from `TLA` and `FDN`. Under `tla-pure-rl`, profile does better on `DFT` (45.3% against 37.5%). With 32 pools per set, these per-set splits are noisy.
- **Circular rungs model held-out decks better.** All three circular rungs lower held-out nonbasic denoising cross-entropy by 0.04–0.09 nats on all three sets. No-plan is lowest. All four rungs pass the fail-closed basic-land gate (`stage2_basic_ce < 0.85`, `stop@40 = 100%`, at least 99.8% on-color basics). Lower cross-entropy did not turn into more wins: no-plan models decks best and plays no better than profile.
- **Re-mask refinement wipes out the gains.** Swapping cards by BC denoiser likelihood (3 rounds × 12 neighbors) brings every circular rung back to within 0–4 pp of the control. Under `tla-pure-rl`, it lowers profile from 47.1% to 43.8%.
- **The latent plan learns color and nothing else.** With no color labels, a ridge probe recovers WUBRG share from `z_deck` at pooled R² = 0.906. Within single sets the probe is uneven (`TLA` 0.835, `FDN` 0.569, `DFT` 0.910), so part of the pooled number reflects color differences between sets. Probes for land count, curve and type mix score R² ≈ 0. The 4-mode prior collapsed onto a single mode (mixture entropy 4.2e-5).
- **Learned encoders do not yet beat hand-crafted features on deck likelihood.** On 100 unseen `DFT` pools, the 21D hand-crafted yardstick still has the best E0 likelihood (3.905 against 3.984–4.008 nats). All `CatalogTokenConvAttn` variants classify unseen card roles much better (macro-F1 0.80–0.83 against 0.52).

## How the decks changed

The circular rungs play slightly more colors than the control: 2.39–2.45 spell colors against 2.28. Profile plays a little under 17 lands (16.90). Re-masking pushes all the circular rungs wider: latent-z goes to 2.78 colors, and profile goes to 16.14 lands. That is the likely reason re-masking hurts. The BC likelihood objective rewards adding plausible cards, not keeping a castable two-color deck, so refinement drifts toward greedy splashes. Profile's explicit color-share and land-count targets keep greedy decoding disciplined. The purer rungs have to infer that discipline from live mana tokens alone, which 600 steps on a frozen trunk may not be enough to teach.

## Recommendation (best guess)

- **Make `mdlm-circular-profile` the front-runner** for zero-search Limited deckbuilding. It is the only rung with a positive effect under both referees, it costs about 1.46× the control's training wall time (171 s against 117 s for 600 steps), and it stays internal and off `PUBLIC_MODULES`. Nothing is promoted to defaults until Phase B confirms the result on a second seed with an unfrozen trunk.
- **Keep latent-z and no-plan in Phase B.** All four rungs × 2 seeds fill an 8-slot `colab-g4-s8` at the same VM-hour cost (`$14.96` ≤ `$15.00`). Both purer rungs lean harder on card representations that the frozen trunk could not adapt, and both beat the control 54.4% in re-masked head-to-head. Of the three, they are the most likely to improve with unfrozen training.
- **Score re-masking with the `V_deck` win-rate critic, not BC likelihood**, and add entropy regularization to latent-z's mixture prior before its next iteration.

## Strongest confounds

1. **One seed, one referee disagreement.** Two of the three circular effects depend on which referee scores them. Phase B adds a second seed under both referees to resolve this.
2. **Frozen trunk.** Phase A trained only `CatalogTokenConvAttn` and the builder. This probably handicaps the rungs that have no explicit plan target.
3. **Weak control.** This run's `mdlm-26way-plan` (41.7% under `geo-fast`) scores below Stage 2.2's 400-step MDLM (43.2%). Part of the gap is the control's run-to-run variance, not circularity.
4. **Compute.** Rungs are matched on steps, not wall time. Circular rungs train 35–46% slower, and no-plan runs 12 denoising steps at inference against 8 for the others.

## Revisit when

- Colab `colab-g4-s8` (or `colab-l4-4x-s2`) clears HTTP 503. Then launch the 8 verified Phase B runs, score BC and ExIt checkpoints under both referees, and update the verdict and ledger row.
- Latent-z gets a non-collapsing prior, or a probe shows `z_deck` encoding curve and land count above zero.
- PR #1267 (`4aa838`) lands `MSH`. Then add `MSH` to the held-out pools.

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
| 1: `mdlm-circular-profile` | **48.2%** `[43.0, 53.4]` | **+6.51 pp** `[0.00, +13.02]` | **`51.6 / 53.1 / 39.8`** | **47.1%** `[42.4, 51.8]` | **+7.29 pp** `[+1.82, +12.50]` | **`46.9 / 49.2 / 45.3`** |
| 2: `mdlm-circular-latent-z` | 42.4% `[37.8, 47.4]` | +0.78 pp `[-4.95, +6.77]` | `39.8 / 45.3 / 42.2` | 46.9% `[41.9, 51.8]` | **+7.03 pp** `[+1.30, +12.76]` | `46.9 / 50.8 / 43.0` |
| 3: `mdlm-circular-no-plan` | 41.7% `[36.7, 46.6]` | 0.00 pp `[-6.51, +6.26]` | `43.8 / 40.6 / 40.6` | 47.0% `[41.8, 52.2]` | **+7.16 pp** `[+1.04, +13.41]` | `49.2 / 48.4 / 43.4` |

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

## Appendix: Operational Log, Receipts & Commands

<details>
<summary>2026-12-30 execution receipts, Phase B Colab HTTP 503 log & exact commands</summary>

- **Committed revision run:** `079d4dc96a1c` (`jack-heart/08aae1-stage-2-3`, base `36c4289392`).
- **Phase A (`$0`, M4 Max):**
  - Offline verification: `tests/training/test_stage2_3_deckbuilder.py` + `tests/test_package_boundaries.py` (`63 passed`), `etude check experiments/stage2_3_deckbuilder.py` (`ok`), `python -m experiments.stage2_3_deckbuilder smoke` (`passed in 3m47s`).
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
uv run --no-sync python -m pytest tests/training/test_stage2_3_deckbuilder.py tests/test_package_boundaries.py tests/eval/test_experiment_files.py -q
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
