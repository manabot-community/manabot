# Stage 0 ($0 M4 Max Gates): Unseen-Set & Purged-Standard Zero-Shot Audit, One-Card-Swap Deck Oracle, and 4-Way Search-Lift Decomposition

*Status: designed and frozen before scoring; results pending execution in `experiment-run` (all four gates run sequentially on local M4 Max MLX at USD 0.00 GPU spend).*

## What This Suite Answers

Before spending Colab GPU budget on Direction 1 (multi-format / Constructed scaling) and Card-JEPA (`MTG-792`), Stage 0 establishes four empirical ground-truth gates on our standing checkpoints using strictly **$0** local M4 Max compute (`ETUDE_EVAL_WORKERS=1`, `MANABOT_EVAL_DEVICE=mlx`, single process at a time, peak RSS leaving >= 1/8 of 128 GiB RAM free):

1. **Zero-shot generalization to unseen Limited sets & purged Standard (Gate 1):** How well does our 9-set champion (`big_scene_9set_jace_r2/jace-geometric-fast@40902` `u2500-ema`, cross-checked against `flat-9set@40902` `u2500-ema`) transfer zero-shot against `native-v4` (and in direct paired head-to-head) on four never-trained playable Limited populations (`DFT`, `EOE`, `TDM`, `ECL`, 32 disjoint deals/set = 128 games/set/pairing; skipping `MSH` due to defect `4aa838`) and on the purged playable Standard sample (32 cross-component deals over the 23 unique `<=4`-swap components of the 41 playable decks in `standard_sample_v1.json`)? And how often does Standard hit `max_actions=64` capacity overflow under `DecisionSettings(action_overflow="error")`?
2. **One-card-swap deck oracle & `V_deck` baseline bar for Card-JEPA (Gate 2):** On 128 `managym.format.Limited.build`-verified one-card swaps (`48 TLA + 48 FDN + 32 unseen DFT`, stratified into 96 color+MV-matched nonbasic swaps + 16 off-color negative controls + 16 basic-land controls) scored by paired games under frozen `geo-fast-u2500` (`16` shared opponents × `2` seats = `32` games per variant), does split-half rank correlation cleanly clear `0`? And what exact swap-ranking accuracy, AUC, and Spearman `ρ` do turn-0 `V(s_0)`, `deck_stats + colored mana sources` logistic, and frozen RL `BoardEncoder.encode_card_rules` achieve (establishing the exact baseline `MTG-792` Card-JEPA must beat)?
3. **4-way search-lift decomposition (Gate 3):** On 128 held-out TLA deals (`208..335`, 4 crossed legs/deal = 512 games/arm), comparing raw TLA champion (`post_plateau_exit/s91002-u1500-pure-rl@91002` `00003556-ema`) against `flat32` (`beta=0.02`, `alpha=0.02`, `prior_floor=0.01`, `depth=12`, `gate="no_mana_payment"`, `rollout_mana_payment="auto"`) across four world models — (a) closed-deck `OpponentDeckHypothesizer`, (b) open-deck uniform hands, (c) open-deck `OpponentHandPredictor`, (d) oracle opponent hand (true hand, shuffled unseen libraries) — how much of the standing ~61% search lift comes from pure lookahead vs. known decklists vs. hidden-hand belief?
4. **Non-`native-v4` external anchors (Gate 4):** How do our 9-set `u2500` champions (`geo-fast-u2500`, `flat-9set-u2500`) and TLA `post_plateau_exit` pure-RL champions (`s91001`, `s91002`, plus `u1500-ema`) score on the 91-position TLA tactics suite (`subset="tla"`) and against local Forge 2.0.16 (`50` mirrored pairs = `100` games/arm, closed decklists)?

## Committed Controls, Confounds, and Cost Cap

- **Controls & pairing:** Every strength comparison uses paired whole-deal outcomes (4 crossed legs/deal for Limited, Standard, and search decomposition; 2 mirrored seats/pair for Forge; identical opponent/seed/seat CRN pairs for swap oracle) with 10,000-draw whole-deal (or swap) bootstrap 95% confidence intervals. Missing or capacity-failed games remain in the denominator.
- **Strongest confounds:**
  1. *Standard sample scope:* At HEAD (`307c9b3341`, prior to PRs #1160/#1163/#1164 landing), 41/88 decks in `standard_sample_v1.json` are playable (23 `<=4`-swap components), skewing toward Selesnya/Mono-Green/Azorius/Control lists; full-metagame Standard awaits those staple PRs.
  2. *Single training seed on 9-set champions:* `geo-fast-u2500` and `flat-9set-u2500` are single-seed (`40902`) runs; intervals reflect held-out deal variance, not training-seed variance.
  3. *Pilot-dependent swap oracle:* Gate 2 measures deck strength under fixed frozen `geo-fast-u2500` (`K=16` opponents, `32` games/variant), so subtle single-card deltas below `~2 pp` can be pilot-specific or below finite-game resolution — which is why split-half rank correlation and matched-vs-control stratification are gated explicitly.
  4. *Closed-vs-open raw observation in Gate 3:* Arm `(a)` plays live `decklists="closed"` while `(b)–(d)` play `decklists="open"`; we isolate raw policy sensitivity to decklist disclosure and fit both TLA belief models strictly on TLA `train` (`fit`) pools with zero held-out pool leakage.
  5. *Forge reconstruction coverage:* Local Forge 2.0.16 falls back to Forge AI on unsupported prompts; we report fallback rate, translation errors, and zero-fallback win rate alongside headline win rate.
- **Cost cap:** **USD 0.00** cloud GPU spend (local Apple M4 Max 128 GiB RAM, MLX `bf16`, `ETUDE_EVAL_WORKERS=1`, sequential execution). No pre-set verdict bar; recommendations for Direction 1 + Card-JEPA will be drawn from the full evidence once all four gates finish.

## Results

*Pending `experiment-run`.*

### Gate 1: Unseen Limited & Purged Standard Zero-Shot Audit

- Standard near-duplicate audit (verified pre-run on `standard_sample_v1.json`): `53/88` all-sample entries (`25/41` playable at HEAD) sit within `<=4` swaps across events; the 41 playable decks collapse into **23 canonical `<=4`-swap components** across 6 events.
- `max_actions=64` overflow audit (`standard-audit`): *pending.*
- Unseen Limited (`DFT`, `EOE`, `TDM`, `ECL`, 32 deals/set) & Purged Standard (32 deals) scores: *pending.*

### Gate 2: One-Card-Swap Deck Oracle & `V_deck` Signal Gate

- Split-half rank correlation (`128` swaps = `96` matched + `16` off-color + `16` basic-land): *pending.*
- `V(s_0)` vs `deck_stats + colored_sources` vs frozen RL `encode_card_rules`: *pending.*

### Gate 3: 4-Way Search-Lift Decomposition (`flat32`, `beta=0.02`)

- `(a)` closed-hypothesizer, `(b)` open-uniform, `(c)` open-hand-predictor, `(d)` oracle-hand on 128 TLA deals (`208..335`): *pending.*

### Gate 4: External Anchors (91-Position Tactics & Local Forge AI)

- 91-position TLA tactics heat matrix: *pending.*
- Local Forge 2.0.16 (`tla-trophies` & `fdn-trophies`, 50 mirrored pairs/arm): *pending.*
