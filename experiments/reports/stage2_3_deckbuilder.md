# Stage 2.3: Circular Plan <-> Spells <-> Live Mana & Bitter-Lesson MDLM Deckbuilder Ladder

**Status: Designed & pre-committed; Phase A `$0` local ladder pending execution.**

Stage 2.2 (`8746b7`) solved Stage 2.1's basic-land collapse (`ln(5) = 1.609` nats) by adding a generic `CatalogTokenConvAttn` side-branch onto frozen `geo-fast u2500` `CardRulesEncoder`, a strictly masked `Stage2BasicAllocator`, and a 26-way WUBRG `ColorPlanHead`. In `$0` 400-step MPS referee evals on 96 held-out pools (`32 TLA`, `32 FDN`, `32 strictly unseen DFT`), Masked-Set Diffusion (`mdlm-bc-exit`) beat Autoregressive (`plan-bc-exit`) `53.6%` head-to-head (`57.8%` on strictly unseen `DFT`) and reached `43.2–46.1%` against 7-win human builds with zero search games at inference.

Stage 2.3 tests two architectural hypotheses on that exact `CatalogTokens`-only backbone:

1. **Circularity (`Plan <-> Spells <-> Live Mana`):** Does injecting 5 live implied WUBRG basic-land tokens computed by `Stage2BasicAllocator` on currently probable/unmasked nonbasics at *every* MDLM denoising step (plus step-wise plan revision) beat Stage 2.2's one-way waterfall (`Plan -> Spells -> Basics`)?
2. **Bitter-Lesson plan generality:** Does replacing Stage 2.2's hard-coded 26-way WUBRG color-bucket enum with a continuous 14D macro-profile (colors + land count + curve + types), a purely learned 16D CVAE latent plan `z_deck` (zero hand-defined plan labels), or no plan head at all (1-by-1 symmetry-breaking early unmasking + live mana) match or beat `mdlm-26way-plan` across `TLA`, `FDN`, and strictly unseen `DFT`?

## Experimental Design (4-Rung Ladder)

All four rungs share the exact same `CatalogTokens`-only backbone (`CatalogTokenConvAttn` `+64d` concatenated onto `geo-fast u2500` `CardRulesEncoder`, zero hand-crafted card features, zero card IDs at inference) and strictly masked `Stage2BasicAllocator` (`0.0` sideboard leakage, `stop@40 = 100%`, `basic_loss_weight = 5.0`, `wubrg_symmetry = False`), trained exclusively on five disjoint sets (`FIN, SPM, SOS, HOB, TMT`; zero `TLA`, `FDN`, `DFT`, or `MSH`):

| Rung | Arm name | Plan representation | Circular feedback | Early unmasking |
| ---: | --- | --- | --- | --- |
| 0 | `mdlm-26way-plan` *(Control)* | Frozen `t=0` 26-way WUBRG enum | None (one-way waterfall) | Parallel (8 steps) |
| 1 | `mdlm-circular-profile` | Revisable 14D continuous macro-profile (5D WUBRG share, land count, 5D MV curve, 3D types) | 5 live mana tokens + step-wise profile revision at every step | Parallel (8 steps) |
| 2 | `mdlm-circular-latent-z` | Learned `z_deck ∈ R^16` via posterior `q(z \| pool, deck)` + 4-mode MoG prior `p(z \| pool)` (zero hand-defined labels) | 5 live mana tokens + step-wise `z_deck` revision + multi-`z` refinement | Parallel (8 steps) |
| 3 | `mdlm-circular-no-plan` | None (plan head and plan loss deleted) | 5 live mana tokens at every step | 4 steps 1-by-1 symmetry breaking + 8 parallel steps |

## Two-Phase Execution & Measurement Plan

- **Phase A (`$0` Fast Local M4 Max Ladder Gate & Dual-Referee Eval — Exploratory screen):**
  - **Matched clock:** All 4 rungs trained for `600` MPS steps (`batch_size=32`, frozen `geo-fast u2500` base trunk, live `CatalogTokenConvAttn`, seed `95001`) on disjoint `FIN/SPM/SOS/HOB/TMT`.
  - **Fail-closed Stage 2 basic gate:** Every rung must clear `stage2_basic_ce < 0.85`, `mana_pip_cosine > 0.90`, `on_color_basic_share >= 90%`, and `stop@40 = 100%` across held-out `TLA`, `FDN`, and unseen `DFT`.
  - **Paired dual-referee scoring (`$0`, M4 Max MLX `bf16`, `ETUDE_EVAL_WORKERS=1`):** Identical `96` held-out pools (`32 TLA`, `32 FDN`, `32 strictly unseen DFT`; 4 paired seat/play-draw legs per pool) vs 7-win human builds under **both** independent frozen pilots (`geo-fast u2500` and `tla-pure-rl-s91002`), covering greedy decoding, denoiser-guided multi-card re-masking refinement (plus multi-`z` prior modes for Rung 2), and direct all-pairs cross-rung head-to-head.
  - **Mechanism diagnostics:** `mean_spell_colors`, `mean_land_count`, `mana_pip_cosine`, `on_color_basic_share`, Rung 2 `z_deck` posterior active dims & held-out cross-validated ridge linear-probe `R²` on colors/lands/curve/types, and `CatalogTokenConvAttn` zero-shot representation checks (`DFT` E0 & unseen role Macro-F1).
- **Phase B (Full Colab GPU Finding — conditional on Colab capacity, `<= $15.00` cap, ZERO RunPod):**
  - Promote the strongest circular Bitter-Lesson rung(s) alongside `mdlm-26way-plan` to full Colab GPU training (`3,000` unfrozen BC steps + `4.0` active GPU hours of ExIt self-play refinement, `2` independent seeds `95001` and `95002`, on shared `colab-g4-s8` with `max_hours=11.9` or `colab-l4-4x-s2` fallback; hard ceiling `<= $15.00`, zero RunPod). Optionally test zero-human multi-`z` ExIt + `BoardEncoder` midgame-latent alignment on Rung 2 if capacity allows.
  - If Google Colab returns `HTTP 503` at Phase B admission time, deliver the complete Phase A 4-rung `$0` ladder report cleanly and leave Phase B jobs verified and ready to launch.

## Strongest Confounds

1. **Frozen-trunk Phase A vs. unfrozen Phase B:** Phase A freezes the 6-layer `geo-fast` trunk (training only `CatalogTokenConvAttn` + the builder) to keep all 4 rungs fast at `$0`. Rung 2 (`z_deck`) and Rung 3 (`no-plan`) may rely more heavily on rich card-synergy representations than Rung 0's WUBRG color buckets, so Phase A could slightly understate their unfrozen ceiling; Phase B tests them with unfrozen encoders and ExIt.
2. **Pilot overfitting in Phase B ExIt:** ExIt optimizes win rate under frozen `geo-fast u2500` (which played `TLA`/`FDN` during RL training, never `DFT`). Scoring under the independent `tla-pure-rl-s91002` referee, measuring zero-shot transfer to strictly unseen `DFT`, and comparing Phase-1 BC vs Phase-2 ExIt paired deltas separate pilot exploitation from genuine deckbuilding gains.
3. **Self-conditioning & re-masking budget parity:** Rung 3 runs `4` extra 1-by-1 early denoising steps (`12` total vs `8` parallel steps on Rungs 0–2) and Rung 2 evaluates `K=4` prior modes during refinement; we report both greedy and re-masked scores plus direct cross-rung H2H so any gain from extra inference steps is separated cleanly from architectural merit.

## Revisit When

- Phase A (`$0` 4-rung ladder gate + 96-pool dual-referee eval) finishes: fill in all tables, `z_deck` linear-probe `R²`, and select Phase B Colab arms.
- Phase B Colab GPU runs finish: record final two-seed finding, update verdict and `experiments/ledger.tsv`.
- PR #1267 (`4aa838`) lands `MSH`: add `MSH` to held-out evaluations.

## Appendix: Verification & Commands

<details>
<summary>Phase A & Phase B commands (pre-committed)</summary>

```sh
# Offline unit tests & Etude declaration check
uv run --no-sync python -m pytest tests/test_stage2_3_deckbuilder.py tests/test_package_boundaries.py -q
uv run --no-sync etude check experiments/stage2_3_deckbuilder.py
uv run --no-sync python -m experiments.stage2_3_deckbuilder smoke

# Phase A ($0 local M4 Max, single MLX/MPS process at a time)
uv run --no-sync python -m experiments.stage2_3_deckbuilder ladder-gate \
    --steps 600 --batch-size 32 --eval-pools 32 --device mps --seed 95001
ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx \
    uv run --no-sync python -m experiments.stage2_3_deckbuilder ladder-eval \
    --gate-dir .runs/stage2_3_ladder_gate --out .runs/stage2_3_ladder_eval \
    --pools 32 --device mlx --precision bf16 --seed 95001

# Phase B (Colab ONLY, <= $15.00 cap, ZERO RunPod)
doppler run -p manabot -c prd -- uv run --no-sync etude limit set stage2_3_deckbuilder --max-usd 15
doppler run -p manabot -c prd -- uv run --no-sync etude launch \
    experiments/stage2_3_deckbuilder.py --revision COMMIT \
    --rent colab-g4-s8 --source r2://manabot/jobs --quote
```

</details>
