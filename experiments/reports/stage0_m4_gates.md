# Stage 0: zero-shot transfer, a one-card-swap deck oracle, and where search lift comes from

Before spending GPU money on multi-format scaling (Direction 1) and Card-JEPA (`MTG-792`), we asked four cheap questions on the local M4 Max, at USD 0:

1. **Do the 9-set champions play sets and formats they never trained on?** Yes. Against `native-v4` they score 62–76% on four unseen Limited sets and about 66% on a deduplicated Standard sample, with no retraining.
2. **Can paired games rank one-card deck swaps well enough to grade Card-JEPA?** Not at 32 games per swap. Two halves of the opponents do not agree on the ranking (split-half ρ = +0.04 [−0.14, +0.22]). Only the obvious controls, such as cutting a basic land, show up.
3. **How much of the ~61% `flat32` search lift comes from hidden information?** Very little. Closed-deck search with the learned deck hypothesizer wins 63.3% against the raw policy. Oracle knowledge of the opponent's hand reaches 64.8%, so perfect information adds +1.6 pp [−2.7, +5.9]. The learned hand predictor makes search slightly worse.
4. **How do the champions score against anchors other than `native-v4`?** All three neural arms beat local Forge 2.0.16 (59–65%), while the heuristic does not (44%). On the 91 TLA tactics positions, the 9-set generalists score below the heuristic (38–43% vs 52%). Two of the three TLA specialists score above it (54–56%); `tla-pure-rl-s91001` sits just below at 49%.

| Question | Headline number | What to change |
| --- | --- | --- |
| Zero-shot transfer | 66.4% / 67.0% macro-mean on DFT, EOE, TDM, ECL; 65.6% / 66.4% on Standard | Start Constructed work from the 9-set checkpoint. Fix the `NameScope` token gap first (`80651a`). |
| Swap oracle | split-half ρ +0.04; matched swaps −0.03 | Do not gate `MTG-792` on single-card swaps at this game count. |
| Search decomposition | closed-hypothesizer 63.3%, oracle-hand 64.8% | Spend search effort on speed and rollouts, not on TLA belief refinement. Keep the hand predictor out of search. |
| External anchors | Forge 59–65% (neural) vs 44% (heuristic) | The 9-set generalists are weaker tacticians on TLA than the TLA specialists. |

This study is **exploratory**. It has one seed per checkpoint, 32 deals per Gate 1 cell, and one pilot for the swap oracle. Read the numbers as directions, not as settled effect sizes.

---

## 1. Zero-shot transfer to unseen Limited and to Standard

We scored the two frozen 9-set checkpoints (`geo-fast-u2500` = geometric-expansion-fast at u2500 EMA, and `flat-9set-u2500`) against `native-v4` on four playable Limited sets absent from training. `MSH` was skipped because of defect `4aa838`. We also scored them on a Standard tournament sample. Each cell has 32 disjoint deals, which is 128 games with seats averaged.

| Population | `geo-fast` vs `native-v4` | `flat-9set` vs `native-v4` | `geo-fast` vs `flat-9set` |
| --- | --- | --- | --- |
| DFT | 66.4% [57.8, 74.2] | 65.6% [57.0, 73.4] | 43.0% [35.2, 50.8] |
| EOE | 62.5% [54.7, 70.3] | 66.4% [59.4, 73.4] | 46.9% [41.4, 52.3] |
| TDM | 65.6% [57.0, 74.2] | 60.2% [52.3, 67.2] | 50.0% [41.4, 58.6] |
| ECL | 71.1% [64.1, 78.1] | 75.8% [69.5, 82.0] | 51.9% [40.4, 61.5] (13/32 deals) |
| Unseen Limited, macro-mean | **66.4%** | **67.0%** | 48.0% |
| Standard (23 deduplicated components) | **65.6%** [57.8, 73.4] | **66.4%** [58.6, 74.2] | 54.7% [47.7, 60.9] |

**What it shows.** Card-text encoding carries both policies onto new cards, and onto 60-card Constructed, with no visible cliff. The two curricula are indistinguishable here: head-to-head they average 48% on unseen Limited and 55% on Standard, and every interval except DFT covers 50%. The ordering flips from set to set, which is what single-seed noise looks like.

**Leakage and truncation checks.**
- *Near-duplicates.* 53 of the 88 Standard lists sit within four card swaps of a list from another event. Only 41 of the 88 are playable at this commit. We collapsed those 41 into 23 components of lists within four swaps of each other and scored one deck per component. This keeps the score from counting near-copies of the same list.
- *Action capacity.* We replayed 32 Standard games under `action_overflow="error"`. None hit the `max_actions=64` limit, but the widest decision offered **62 actions**. The 47 combo and midrange lists still unplayable are the likeliest to cross 64.

**Engine defect caught.** Of the 32 ECL `geo-vs-flat` deals, 19 failed on `unadmitted policy input program word (1, 1473493978)`. That word is the `NameScope` structure token emitted by ECL's chosen-type behold, and it is missing from `managym.runtime_tokens()`. The failures stay in the denominator; nothing was censored or retried. The fix is filed as Task `80651a`. It only bit in the H2H cell, because both seats are neural there and both encoders must admit the token.

**Strongest confound.** `native-v4` is a heuristic whose strength also varies by set. "66% on unseen sets" does not show that the policy generalizes as well as it plays in distribution. It shows that the policy stays well above a fixed rules-based anchor. A held-out-set ceiling would need a policy trained on that set.

---

## 2. One-card-swap deck oracle

**Question.** Card-JEPA is supposed to judge cards. One way to grade it: build a real deck, swap one card for another, and check whether the model predicts which version wins more. That needs an oracle whose swap rankings repeat.

**Method.** We built 128 legal one-card swaps with `Limited.build`: 48 TLA, 48 FDN and 32 from unseen DFT. Of these, 96 were matched on color and mana value, 16 were off-color controls and 16 replaced a spell with a basic land. Each swap played 16 shared opponents × 2 seats × 2 variants with common random numbers under frozen `geo-fast-u2500` on both seats. That came to 8,192 games with zero failures. Reliability is the Spearman ρ between swap rankings from two disjoint halves of 8 opponents each.

| Stratum | n | Split-half ρ [95% CI] | Mean \|ΔWR\| | Mean ΔWR |
| --- | --- | --- | --- | --- |
| All swaps | 128 | +0.036 [−0.143, +0.216] | 7.3 pp | −1.6 pp |
| Matched nonbasic | 96 | −0.032 [−0.234, +0.175] | 6.9 pp | −0.9 pp |
| Off-color control | 16 | +0.296 [−0.305, +0.768] | 7.8 pp | 0.0 pp |
| Basic-land control | 16 | +0.003 [−0.478, +0.523] | 9.0 pp | **−7.0 pp** |

**Why it failed.** A single card in a 40-card deck is drawn in roughly a third of games. In the rest, both variants play the same game. The typical measured swap effect (|ΔWR| ≈ 7 pp) is about what 32-game binomial noise alone produces. Our guess, not a measurement, is that true matched-swap effects are 0.5–2 pp. If that is right, a stable ranking needs hundreds of games per swap, or games conditioned on the swapped card being drawn. The basic-land control does show a real −7 pp shift in the mean. Its ranking is still unreliable, because the size of that loss varies from swap to swap less than the noise does.

**Baselines on the noisy labels** (108 swaps with a nonzero delta):

| Predictor | AUC (all) | ρ (all) | AUC (controls) |
| --- | --- | --- | --- |
| Turn-0 value `V(s_0)`, zero-shot | **0.572** | **+0.131** | 0.611 |
| `deck_stats + colored_sources`, 5-fold logistic | 0.471 | −0.082 | **0.642** |
| Frozen RL `encode_card_rules`, 384-d 5-fold logistic | 0.398 | −0.189 | 0.517 |
| `encode_card_rules` cosine synergy, zero-shot | 0.547 | +0.020 | — |

The value head notices the controls, an uncastable off-color card or a missing spell, from the opening hand alone. On matched swaps, nothing beats chance, and the 384-dimensional probe overfits its 128 noisy labels. **This is a statement about the oracle, not about the encoders.** The labels are too noisy to tell good card representations from bad.

**Recommendation.** Do not use a 32-game single-card swap as the Card-JEPA gate. Choose the cheapest of three fixes, in this order: (1) score only games where the swapped card was drawn, ideally forced into the opening hand; (2) swap 4-card packages or Constructed 4-ofs; (3) play 16–64× more games per swap. Before scoring any model, require split-half ρ ≥ 0.5 on the matched stratum.

---

## 3. Where `flat32` search lift comes from

**Question.** Earlier, `flat32` search (32 sampled worlds, β = 0.02) beat its raw policy about 61% of the time on TLA. Is that lift lookahead, or is it knowledge of hidden cards? We held the policy fixed (`tla-pure-rl-s91002`, the TLA pure-RL continuation champion at 79.5% vs `native-v4`) and changed only how search samples the opponent's hidden cards. Each arm played 128 held-out TLA deals, or 512 games, against the same raw policy.

| How search samples worlds | Win rate vs raw [paired 95% CI] | Mean / p95 decision time |
| --- | --- | --- |
| (a) Closed deck, `OpponentDeckHypothesizer` | 63.3% [60.4, 66.4] | 0.21 s / 0.97 s |
| (b) Open decklist, uniform hand | 62.7% [59.8, 65.6] | 0.19 s / 0.82 s |
| (c) Open decklist, `OpponentHandPredictor` | 60.4% [57.4, 63.5] | 0.11 s / 0.47 s |
| (d) Oracle hand (true opponent hand) | **64.8%** [61.5, 68.0] | 0.17 s / 0.72 s |

| Contrast (paired over 128 deals) | Δ [95% CI] |
| --- | --- |
| Knowing the decklist: (b) − (a) | −0.6 pp [−4.3, +3.1] |
| Learned hand belief: (c) − (b) | −2.3 pp [−5.7, +1.0] |
| Hand predictor vs truth: (d) − (c) | **+4.5 pp [+1.4, +7.8]** |
| Perfect hand information: (d) − (b) | +2.1 pp [−1.4, +5.7] |
| Everything hidden: (d) − (a) | +1.6 pp [−2.7, +5.9] |

**What it shows.** Of the oracle's 14.8-point lift over raw, 13.3 points survive with no hidden information beyond what the deck hypothesizer infers. Search here mostly wins by looking ahead. We did not run closed-deck search with *uniform* deck worlds, so the hypothesizer's own share inside that 13.3 is untested. Knowing the decklist adds nothing over the hypothesizer.

**The hand predictor.** It beats the physical prior on held-out NLL (1.972 vs 2.188 nats), yet search plays worse with it than with uniform hands, and clearly worse than with the truth. Better likelihood did not yield better worlds. The likeliest cause is overconfidence: sampled hands may concentrate on a few cards, which shrinks the world diversity that a 32-world average needs. On 2,259 of its 14,145 roots, the opponent had no hidden cards and the arm fell back to uniform worlds. So the deficit comes from the roots where the predictor actually sampled.

**Controls.** Both belief models were trained only on the TLA training split, and their receipts verify held-out NLL above. Opening the decklists to the raw opponent moves its seat-0 score by −0.4 pp over 256 paired games, so disclosure does not bias the baseline.

**Recommendation.** For test-time compute, the upside is in cheaper, deeper or better rollouts, and in deck belief that transfers across sets, rather than in sharper single-set TLA beliefs. Keep `OpponentHandPredictor` out of search until a calibration check, such as temperature or a mixture with the physical prior, closes part of the 4.5 pp gap to the oracle.

---

## 4. External anchors

### 91-position TLA tactics suite

| Policy | Solved | lethal (14) | sequencing (10) | mana (10) | tricks (8) | blocking (8) | alpha (10) | race (9) | holding up (3) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| random | 5.3% | 5.4% | 2.2% | 5.6% | 5.9% | 5.1% | 2.2% | 5.6% | 2.1% |
| heuristic | 47/91 | 57% | 40% | 50% | 50% | 62% | 60% | 56% | 33% |
| `geo-fast-u2500` (9-set) | 35/91 | 50% | 60% | 50% | 25% | 50% | 20% | 33% | 0% |
| `flat-9set-u2500` (9-set) | 39/91 | 50% | 60% | 50% | 38% | 50% | 40% | 33% | 0% |
| `tla-u1500-ema` | **51/91** | 71% | 80% | 40% | 50% | 62% | 40% | 67% | 33% |
| `tla-pure-rl-s91001` | 45/91 | 71% | 70% | 70% | 50% | 38% | 50% | 33% | 0% |
| `tla-pure-rl-s91002` | 49/91 | 64% | 70% | 60% | 62% | 50% | 50% | 56% | 0% |

All neural policies sequence better than the heuristic. The 9-set generalists give the most back on alpha strikes, races and combat tricks, which are the TLA-specific aggressive spots. Only one neural policy solves even one "hold up" position. Seven-to-fourteen positions per category means each cell moves 7–14 points per puzzle, so read rows, not cells.

### Local Forge 2.0.16 (50 mirrored pairs = 100 games per arm, closed decklists)

| Arm | Suite | Win rate [Wilson 95%] | Decisions on fallback | Win rate in games with no fallback |
| --- | --- | --- | --- | --- |
| heuristic | TLA trophies | 44.0% [34.7, 53.8] | 3.6% | 36.8% |
| `geo-fast-u2500` | TLA trophies | **61.0%** [51.2, 70.0] | 8.7% | 50.0% |
| `tla-pure-rl-s91002` | TLA trophies | **65.0%** [55.3, 73.6] | 8.5% | 75.0% |
| `geo-fast-u2500` | FDN trophies | **59.0%** [49.2, 68.1] | 2.6% | 63.6% |

Forge sits between the heuristic and our policies. **Confound:** on TLA, 8.5–8.7% of neural decisions could not be translated into managym actions and fell back to a default play. That is two to three times the heuristic's rate (252–317 translation errors vs 54). The no-fallback column covers only the games that had no fallback, a small subset, so it is suggestive at best. FDN translates cleanly (7 errors), so FDN is the cleaner Forge anchor until the TLA translation gaps are fixed.

---

## What to change

- **Direction 1 (multi-format):** go ahead from the 9-set checkpoint, with either curriculum. Before Constructed training, land `80651a` (`NameScope`) and the Standard coverage PRs (#1160, #1163, #1164), and raise `max_actions` or log overflow, since there are only two slots of headroom.
- **Card-JEPA (`MTG-792`):** redesign the swap oracle as above before it becomes a gate. Turn-0 `V(s_0)`, with AUC 0.57, is the baseline to report next to any Card-JEPA probe.
- **Search:** fund speed and rollout quality. Hold off on hand-belief scaling until calibration is fixed.
- **Anchors:** use FDN Forge as a second external anchor, and add the tactics suite to generalist evals. The suite shows specialist-vs-generalist differences that `native-v4` win rate hides.

## When to revisit

- When Standard coverage passes about 80 of 88 lists: rerun Gate 1B and check whether any decision exceeds 64 actions.
- After `80651a` and `4aa838` land: rerun ECL head-to-head and add MSH.
- When a swap oracle reaches split-half ρ ≥ 0.5: score `V(s_0)`, `encode_card_rules` and Card-JEPA on it.
- If a calibrated hand predictor appears: rerun arm (c). If deck belief goes cross-set: rerun arm (a) on a non-TLA set.

---

<details>
<summary>Appendix: receipts, run IDs, operational log, artifacts</summary>

- **Design commit:** `e1bc56f813`. **Cloud spend:** USD 0.00. Everything ran on an Apple M4 Max (128 GiB, MLX bf16, `ETUDE_EVAL_WORKERS=1`), one process at a time.
- **Assumptions (reversible):** we used `tla-pure-rl-s91002` for Gate 3 because the 61% lift was measured on its parent and it runs about 2× faster than `geo-fast`. Gate 2 used `geo-fast-u2500` on both seats rather than `native-v4`, to avoid exploiting the heuristic. The belief models were trained locally because no compatible checkpoints existed. The Standard corpus is the 88-list `eded45` sample.
- **Belief receipts:** `OpponentDeckHypothesizer` scored 3.703 vs 5.849 nats/draw for uniform (8 reveals, held-out TLA pools; 2,400 games, 3,000 steps). `OpponentHandPredictor` scored 1.972 vs 2.188 for physical (982/982 held-out roots; 1,200 games, 2,000 steps).
- **Gate 3 search volume:** 13,816 closed-hypothesizer roots (442,112 worlds, 0 infeasible), 14,065 open-uniform, 11,886 + 2,259 hand-predictor, and 14,289 oracle-hand.
- **Gate 2 extra baselines:** `deck_stats` ridge AUC 0.492. On unseen DFT, `V(s_0)` reached AUC 0.519, `deck_stats` logistic 0.570 and `encode_card_rules` 0.370.
- **Operational fixes. These changed no question or metric:**
  - 2026-12-23 `7b6e2ce7e7`: called `S3Storage.get` in the checkpoint downloader.
  - 2026-12-23 `8e2ad37015`: Gate 1 summary now reads `plays.parquet` and block failures through DuckDB.
  - 2026-12-23 `f84a577226`: fixed the `load_policy`, `encode_card_rules` and `load_deck_hypothesizer` signatures, and cached the swap-oracle grid.
  - 2026-12-24 `13faed5797`: fixed access to `Match`, `PublicEventLog` and the hero/villain decks in search-decomp, checked on a one-deal probe before the full run.
- **Gate 1 Etude run IDs:**
  - `stage0-dft-geo-fast-native-agents-v1-6fadd9947c75`, `stage0-dft-flat-9set-native-agents-v1-9550c0eeafc4`, `stage0-dft-geo-vs-flat-agents-v1-2905aff941a2`
  - `stage0-eoe-geo-fast-native-agents-v1-4ebdc44a08e6`, `stage0-eoe-flat-9set-native-agents-v1-da8800390025`, `stage0-eoe-geo-vs-flat-agents-v1-cf0b8c082ebd`
  - `stage0-tdm-geo-fast-native-agents-v1-11a6b7b33232`, `stage0-tdm-flat-9set-native-agents-v1-833897e55658`, `stage0-tdm-geo-vs-flat-agents-v1-78b3fc39f83b`
  - `stage0-ecl-geo-fast-native-agents-v1-0b4a4a919c11`, `stage0-ecl-flat-9set-native-agents-v1-b002f5dbb36b`, `stage0-ecl-geo-vs-flat-agents-v1-dac309feac4e`
  - `stage0-standard-geo-fast-native-agents-v1-3989a890dbe1`, `stage0-standard-flat-9set-native-agents-v1-5beb8be85b9d`, `stage0-standard-geo-vs-flat-agents-v1-900938f36e85`
- **Published evidence** (`manabot.data publish experiments/data/stage0_m4_gates`, recorded in `experiments/data.manifest.json`): `standard_sample_v1.json`, `standard_audit.json`, `gate1_summary.json`, `swap_oracle.json`, `belief_receipt.json`, `search_decomp.json`, `search_decomp_deals.jsonl`, `anchors.json`, `tactics_matrix/results.json`.
- **Forge CIs:** `anchors.json` records no paired-deal CI, so the table uses Wilson intervals over 100 games.

</details>
