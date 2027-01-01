# Stage 2.2 Deckbuilder Sprint: Fixed Stage 2 Basics + Color-Plan + MDLM vs. Zero-Human ExIt+JEPA

**Status (2026-12-30 08:06 UTC): no deck-strength result yet.** The `$0` pre-GPU gate passed, and it is the only finding so far, labeled Exploratory below. None of the six matched Colab training runs has produced a checkpoint. Google Colab returned HTTP 503 on G4, L4 and A100 for about 6.7 hours. Four runs now hold L4 machines (both `plan-exit-jepa-zero-human` seeds on one, both `mdlm-bc-exit` seeds on another). The two `plan-bc-exit` seeds are still queued. Spend so far is `$0.00`.

The sprint asks whether repairing Stage 2.1's basic-land allocation and adding an explicit color-pair plan lets a purely learned `CatalogTokens` Limited deckbuilder clear Stage 2.1B's `43.0%` zero-human search bar against 7-win human builds on `TLA`, `FDN` and unseen `DFT`. It also asks which builder shape gets there best at matched compute:

- autoregressive BC+ExIt (`plan-bc-exit`)
- order-invariant masked-set diffusion BC+ExIt (`mdlm-bc-exit`)
- zero-human 2-color-core ExIt + Deck-to-Board JEPA (`plan-exit-jepa-zero-human`)

## What the `$0` gate taught (Exploratory)

**Why Stage 2.1 stalled.** Stage 2.1's basic allocator sat at the uniform 5-way solution (`ln(5) = 1.609` nats), which left 10–11 dead off-color basics in every two-color deck. Part of the cause sits in the frozen pilot encoder itself. A linear probe on mean-pooled `geo-fast u2500` `CardRulesEncoder` embeddings recovers `is_land` well (`R² = 0.85–0.94`) but barely recovers casting pips (`R² = 0.19` on `TLA` and `DFT`, `0.33` on `FDN`). The gameplay model gets mana costs through separate numeric columns, so its text encoder never had to learn them. Any head that reads only those embeddings has almost no color signal to allocate basics from.

**The fix reads color straight from the card text.** It adds no hand-crafted features and no card IDs:

1. A small `CatalogTokenConvAttn` side-branch inside `CardRulesEncoder`:
   - a 16-token prefix window
   - two dilated `Conv1d` layers
   - 8-query attention pooling over `CatalogTokens`

   Its output is concatenated (`+64d`) onto the pretrained 6-layer encoder.
2. A shared `CardColorSyntaxHead` reads only that clean slice. It feeds both:
   - the `Stage2BasicAllocator`, which masks attention strictly to selected nonbasics, uses a log-linear pip-demand/supply factorization, sets `basic_loss_weight = 5.0`, and drops the WUBRG permutation;
   - a 26-way `ColorPlanHead` (color pairs plus splash), which conditions Stage 1 for both the autoregressive and MDLM builders.

**After 400 BC steps the allocator lands close to human basic-land entropy** (about `0.75–0.80` nats). The gate trained on 35,784 decks from the disjoint training sets `FIN, SPM, SOS, HOB, TMT`, with a frozen encoder, batch 32, on MPS, taking about 85 s per arm. Builds come out two-color and 17-land on all three held-out sets, including `DFT`, which training never saw:

| Arm | Held-out set | Pools | `stage2_basic_ce` | `mana_pip_cosine` | On-color basics | `stop@40` | Spell colors | Lands | Plan acc |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `plan-bc-exit` (AR) | `TLA` | 28 | 0.825 | 0.970 | 100.0% | 100% | 2.41 | 17.09 | 75.0% |
| `plan-bc-exit` (AR) | `FDN` | 31 | 0.801 | 0.967 | 100.0% | 100% | 2.22 | 17.09 | 83.9% |
| `plan-bc-exit` (AR) | unseen `DFT` | 32 | 0.831 | 0.962 | 99.4% | 100% | 2.31 | 17.66 | 81.2% |
| `mdlm-bc-exit` (MDLM) | `TLA` | 28 | 0.829 | 0.977 | 100.0% | 100% | 2.44 | 17.41 | 75.0% |
| `mdlm-bc-exit` (MDLM) | `FDN` | 31 | 0.808 | 0.972 | 100.0% | 100% | 2.22 | 17.16 | 80.6% |
| `mdlm-bc-exit` (MDLM) | unseen `DFT` | 32 | 0.831 | 0.971 | 99.4% | 100% | 2.19 | 17.91 | 75.0% |

Gate targets: `stage2_basic_ce < 0.85`, `mana_pip_cosine > 0.90`, on-color basics `≥ 90%`, `stop@40 = 100%`, 2.0–2.5 spell colors, 16–18 lands. Every cell clears every target.

**What this does and does not show:**

- The basic-allocation failure behind Stage 2.1's 17–25% ceiling is solved as a supervised imitation problem, and the fix transfers to an unseen set.
- `TLA` scored 28 of 32 pools and `FDN` 31 of 32. The missing pools had no usable human comparison deck and are excluded from the denominators above.
- The gate ran one seed per arm. It played no games, so it says nothing yet about deck strength, about ExIt, or about AR vs. MDLM.
- `TLA` builds show 3.25–3.56 pip colors overall against about 2.4 spell colors. The extra colors probably come from off-color activation or hybrid costs on otherwise on-plan cards. Check this in the first built decklists.

## Best guess before the games

Stage 2.1B lifted win rate from about 20% to 39.5% just by committing to a random two-color core with sane basics. That suggests the fixed allocator plus color plan carries most of the gain on its own. Our guesses:

- **`plan-bc-exit`** should land in the low-to-mid 40s against 7-win humans before any search.
- **`mdlm-bc-exit`** should roughly tie it greedy and gain more from multi-card re-masking at inference.
- **`plan-exit-jepa-zero-human`** is the least certain arm, and the one whose result matters most for the zero-human direction.

Until the games land, keep the repaired allocator and color-plan head as the internal builder's mana base for every arm. Leave everything off `PUBLIC_MODULES`.

## What the matched runs will decide

- **Arms and seeds.** Three arms × two seeds (`94001`, `94002`), each at 4.0 active GPU hours on Colab `colab-l4-4x-s2`, the pre-declared fallback after G4 was unavailable. No RunPod. Hard cap `$12.00`, with `$11.40` declared. All share the gate's allocator. The game pilot stays frozen at `geo-fast u2500-ema` (`big_scene_9set_jace_r2/jace-geometric-fast@40902`).
- **Scoring (`$0`, local M4 Max MLX `bf16`, `ETUDE_EVAL_WORKERS=1`).**
  - Pools: 32 identical held-out pools per set (`TLA`, `FDN`, unseen `DFT`; no `MSH`), four paired seat/play-draw legs per pool.
  - Opponents: 7-win human builds under two independent frozen pilots, `geo-fast u2500` and `tla-pure-rl-s91002`.
  - Decoding: greedy, `T = 1.0`, and AR local-swap / MDLM re-masking refinement.
  - Also: direct cross-arm H2H, Phase-1 `bc-kickstart` vs. Phase-2 ExIt paired deltas, and held-out `V_deck` correlation.
- **Strongest confound.** ExIt optimizes win rate under `geo-fast`, so it can learn to exploit that pilot's habits instead of building stronger decks. Three checks separate the two:
  - the independent `tla-pure-rl` referee
  - transfer to unseen `DFT`
  - the BC-vs-ExIt paired delta
- **The zero-human arm's search is seeded with 2-color cores.** Any gain it shows over Stage 2.1's `exit-jepa` mixes the repaired heads with better search candidates. The trained builder itself still reads only `CatalogTokens`.

## Revisit when

- All six runs finish and the dual-referee evals are scored. Fill in results, set the verdict, and add one ledger row per arm.
- PR #1267 (`4aa838`) lands `MSH`. Add `MSH` to the held-out pools.

## Appendix: runs and operational log

<details>
<summary>Run IDs, commands and dated operational changes</summary>

- **Gate command:** `uv run --extra artifacts python -m experiments.stage2_2_deckbuilder bc-gate --steps 400 --batch-size 32 --eval-pools 32 --device mps --freeze-encoder`. Summary in `.runs/stage2_2_bc_gate/bc_gate_summary.json` (local).
- **2026-12-29 (`6365a648c0b8`):** offline CPU smoke, `etude check` and `tests/test_stage2_2_deckbuilder.py` (7/7) passed. `etude limit set stage2_2_deckbuilder --max-usd 12`. Admitted on Etude Server:
  - `plan-bc-exit@94001`: `47cbf81bc16e4eebb81779dc674f134f`
  - `plan-bc-exit@94002`: `b97f9e08c3b2471880fa6f69920865f7`
  - `mdlm-bc-exit@94001`: `b9fd439f490042d9abb87fc1a3b07d27`
  - `mdlm-bc-exit@94002`: `3b1182ccae6546ad8ff8fc2ffe2f6506`
  - `plan-exit-jepa-zero-human@94001`: `21bda463d60e4fa2af091db6eb9b8a3f`
  - `plan-exit-jepa-zero-human@94002`: `b98efb8cce754f40a35381dada4492f0`
- **2026-12-29 (capacity):** `colab-g4-s8` returned HTTP 503, so all six runs moved to the pre-declared `colab-l4-4x-s2` fallback. A one-run `colab-a100-s4` probe also returned 503 and was moved back to L4 to keep hardware matched.
- **2026-12-30 00:59–07:40 UTC (capacity):** continuous HTTP 503 across G4, L4 and A100, with a 1104.70 CU balance and no active runtimes. `$0.00` spent.
- **2026-12-30 07:41 UTC (capacity):** both `plan-exit-jepa-zero-human` seeds acquired a shared `colab-l4-4x-s2` machine and are renting. The four BC+ExIt runs are still queued on L4 HTTP 503.
- **2026-12-30 08:05 UTC (capacity):** both `mdlm-bc-exit` seeds acquired a second shared `colab-l4-4x-s2` machine. Both `plan-bc-exit` seeds remain queued on L4 HTTP 503. Etude reports `CU rate unobserved: max_usd not enforced`, so the `$12.00` cap has to be watched by hand until a CU rate is observed.

</details>
