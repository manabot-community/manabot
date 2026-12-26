# Stage 2.1 Deckbuilder Sprint: Two-Stage ExIt + Matchup-Conditioned Deck-to-Board JEPA vs. BC Control

Can a purely learned two-stage `CatalogTokens` deckbuilder break Stage 2 Test 1's ~20% win-rate ceiling against 7-win human Limited builds — and does matchup-conditioned self-supervised **Deck-to-Board JEPA** (`predictor(z_deck_A, z_deck_B, turn_t) -> stop_grad(EMA_BoardEncoder(game_state_t))` at `T4, T6, T8`) lift `V_deck` accuracy, 2-color discipline, and unseen-set (`DFT`) deckbuilding over win-rate-only Expert Iteration (ExIt) and toward a disjoint 5-set human behavioral-cloning (`BC -> ExIt`) control?

*Status: Pre-committed design (pending execution and scoring).*

## Question, Control, and Protocol

Stage 2 Test 1 (`c6186e`) established warm `Play -> Build <-> Play` ordering and isolated the two exact defects holding every learned deckbuilder near ~20% against 7-win human builds: (1) putting unlimited basic lands into the same softmax as singleton pool spells flooded greedy argmax builds with 29–40 lands, and (2) 40-step pure win-rate RL from scratch never escaped 4.1–4.2 spell colors (`V_deck` correlation 0.06–0.15). Here we hold the pilot frozen at our 9-set RL champion (`big_scene_9set_jace_r2/jace-geometric-fast@40902` `u2500-ema`, `sha256=d108602d...`), fix the action space across every arm, and run a matched-compute three-arm finding on strictly disjoint training sets (`FIN, SPM, SOS, HOB, TMT` — zero `TLA`, `FDN`, `DFT`, `EOE`, `TDM`, `ECL`, or `MSH`).

### Two-Stage Action Space (All Arms)

Every arm trains the same `TwoStageCardSetModel` over purely learned `CatalogTokens` (`CardRulesEncoder` copied from `geo-fast u2500`, exact `5! = 120` WUBRG color-permutation symmetry, zero hand-crafted `deck_stats` features):
- **Stage 1 (Nonbasic selection):** Selects `N_nb` nonbasics from the pool (`20 <= N_nb <= 32`, covering p1–p99 of real 7-win builds including nonbasic-land-heavy FIN/SOS decks) via a pool-nonbasic softmax and a factored Bernoulli `STOP_NONBASICS` gate. Basic lands never enter Stage 1, eliminating greedy argmax flooding.
- **Stage 2 (WUBRG basic-land allocation):** Attends the 5 `CatalogTokens` basic-land embeddings (`Plains..Forest`) to the selected nonbasics in one Set Transformer pass to output WUBRG basic proportions, converted to exact integer counts summing to `K_basics = 40 - N_nb` via largest-remainder apportionment (`greedy=True`) or `Multinomial` (`T=1.0`). Every deck passes `managym.format.Limited.available` / `can_stop` (`stop@40 = 100%`), `Limited.legal`, and `managym.check_decks`.

### Matched-Compute Arms

All three arms run `2` independent training seeds (`93001`, `93002`) for a matched `4.0` active GPU hours (`14,400 s`) each, packed together onto one shared Colab G4 (`colab-g4-s8`, `max_hours=11.9`, `6 x 8 GiB VRAM = 48 GiB <= 80 GiB`; `colab-l4-4x-s2` fallback; zero RunPod) under a hard cost ceiling of **`<= $12.00` (`120 CU`)** (`$1.90` cap per run = `$11.40` declared):

| Arm | Human Decklists | Search & Learning Objective | Matched Clock | Seeds |
| --- | --- | --- | ---: | --- |
| `exit-winrate` *(Arm 1)* | **None (0)** | 3-gen in-pool evolutionary/local-swap search (`216` CRN games/cycle vs pool siblings + self-play `EliteDeckBuffer`) -> Rao-Blackwellized two-stage distillation + `V_deck` (MSE + within-pool pairwise ranking), `5!` WUBRG | `14,400 s` | `93001, 93002` |
| `exit-jepa` *(Arm 2)* | **None (0)** | Exact same loop as Arm 1, PLUS matchup-conditioned Deck-to-Board JEPA (`T4, T6, T8`, `perm_id=0`, `jepa_weight=0.50`) predicting `stop_grad(EMA_BoardEncoder(game_state_t))` (pooled board + viewer state) | `14,400 s` | `93001, 93002` |
| `bc-exit` *(Arm 3, control)* | Disjoint 5 sets (`FIN, SPM, SOS, HOB, TMT`) | Phase 1: `4,000` steps of `5!` WUBRG BC on disjoint 5-set human builds (`bc-kickstart` checkpoint saved). Phase 2: identical self-play ExIt refinement for the rest of the `14,400 s` clock | `14,400 s` | `93001, 93002` |

### Evaluation Plan (Local M4 Max MLX `bf16`, `$0`)

Scored on identical held-out pools (`32` pools/set across `TLA`, `FDN`, and strictly unseen `DFT`, `4` paired seat/play-draw legs per pool; zero `MSH`), testing both `greedy=True` and `T=1.0` decoding plus Arm 3's Phase-1 `bc-kickstart` checkpoint:
1. **Built decks vs. 7-win human builds** under two independent frozen pilots (`geo-fast u2500` and `tla-pure-rl-s91002`), alongside deck diagnostics (mean spell colors, mean lands, `stop@40`, mana-source-to-pip cosine/L1 alignment, 3-source pip coverage) and held-out `V_deck` correlation (Spearman & Pearson).
2. **Direct cross-arm head-to-head** on identical pools (`exit-jepa` vs `exit-winrate` vs `bc-exit`) and **`search-time` vs `policy-only`** builds (3-round `V_deck`-guided local-swap hill climbing vs raw greedy policy) across `TLA`, `FDN`, and unseen `DFT`.
3. **Zero-shot representation check:** Strictly unseen `DFT` E0 deck belief (`100` held-out `DFT` pools, fitted on `FDN/VOW/FRA/TLA`) and unseen Standard (`DFT/EOE/TDM/ECL`) + Cube functional role Macro-F1 comparing `exit-jepa`, `exit-winrate`, `bc-exit`, `frozen-rl-scene`, and `yardstick-21d`.

### Strongest Confound and Expectation

- **Strongest confound:** In `4.0` active hours, Arm 1 and Arm 2 must climb from random `CardSetModel` weights (`~4.1` spell colors) purely through black-box/JEPA in-pool tournaments (`~100k` CRN games over `~2,000` pools), whereas Arm 3 receives `~128,000` dense supervised human-build examples in its first ~6 minutes; conversely, Arm 3's human-BC prior could slightly underfit `geo-fast u2500`'s exact play style on unseen `DFT` or drift if Phase-2 ExIt games are noisy. Also, `geo-fast u2500` itself was trained on `TLA` and `FDN` (but never `DFT`), so unseen `DFT` is our sharpest generalization test.
- **Expectation:** Separating Stage 1 nonbasic selection from Stage 2 basic-land allocation will immediately eliminate greedy flooding (`stop@40 = 100%`, `15–18` lands) across all arms. We expect Arm 3 (`bc-exit`) to jump cleanly into the `40–55%` range vs 7-win human builds on `TLA/FDN/DFT`, and we expect Arm 2 (`exit-jepa`) to achieve higher held-out `V_deck` correlation, tighter 2-color mana alignment, stronger test-time search lift, and higher win rate than win-rate-only Arm 1 (`exit-winrate`) while closing a substantial share of the gap to Arm 3 with zero human decklists. No pre-set verdict bar is fixed; the recommendation will be made from the full multi-referee, cross-arm, search-lift, and representation evidence.

## Main Results

*Pending training and local M4 Max MLX evaluation.*
