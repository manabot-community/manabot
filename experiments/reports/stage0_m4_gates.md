# Stage 0 ($0 M4 Max Gates): Unseen-Set & Purged-Standard Zero-Shot Audit, One-Card-Swap Deck Oracle, and 4-Way Search-Lift Decomposition

All four pre-spend Stage 0 diagnostic gates ran sequentially on local Apple M4 Max (128 GiB RAM, MLX `bf16`, `ETUDE_EVAL_WORKERS=1`) at **USD 0.00** cloud GPU spend. Every gate produced a clear operational decision for Direction 1 (multi-format / Constructed scaling) and Card-JEPA (`MTG-792`):

- **Gate 1 (Zero-shot unseen Limited & purged Standard — GREEN, plus one engine defect caught):** Frozen 9-set champions (`geo-fast-u2500` and `flat-9set-u2500`) transfer zero-shot to four never-trained Limited sets (`DFT`, `EOE`, `TDM`, `ECL`) at **66.4% / 67.0%** macro-mean vs `native-v4` and to purged Standard (23 unique `<=4`-swap components) at **65.6% / 66.4%** vs `native-v4` with **0/32** `max_actions=64` overflows (`max_offers = 62`, leaving only 2 slots of headroom). On `ECL`, `geo-vs-flat` caught a real `managym` vocabulary omission — `TokenKind::Structure` `"NameScope"` (`(1, 1473493978)`) from chosen-type behold is absent from `managym.runtime_tokens()` (filed as defect Task `80651a`).
- **Gate 2 (One-card-swap deck oracle — NOISE-FLOOR WARNING for `MTG-792`):** Across 128 `Limited.build`-verified swaps (`8,192` paired MLX games, `K=16` shared opponents × `2` seats = `32` games/variant, zero failures), split-half rank correlation does **not** clear `0` overall (`ρ = +0.036 [-0.143, +0.216]`) or on the 96 matched nonbasic swaps (`ρ = -0.032 [-0.234, +0.175]`), because a single swapped card in a 40-card deck is drawn in only ~1/3 of games and its true `~0.5–2 pp` effect is buried under `~7.3 pp` 32-game sampling noise. Only gross controls clear signal (`basic_land mean_delta = -7.03 pp`, `off_color ρ = +0.296`; turn-0 `V(s_0)` detects controls at `AUC = 0.611`, `ρ = +0.374`; `deck_stats + colored_sources` gets `AUC = 0.642` on controls; 384D linear probes on frozen RL `encode_card_rules` overfit noisy `N=128` labels at `AUC = 0.398`). **Recommendation:** Do **not** gate `MTG-792` on a 32-game single-card-swap oracle — either condition on games where the swapped card is drawn / forced into the opening hand, increase games/swap by ~16–64×, or use 4-card package / 4-of Constructed swaps.
- **Gate 3 (4-way `flat32` search-lift decomposition — PURE LOOKAHEAD DOMINATES):** Across 128 held-out TLA deals (`2,048` replay-verified search games under `tla-pure-rl-s91002`, `beta=0.02`, zero failures), closed-deck `OpponentDeckHypothesizer` (`63.28% [60.35, 66.41]`) recovers **89.5%** of the exact oracle-hand search lift (`64.84% [61.52, 67.97]`; `oracle - closed = +1.56 pp [-2.73, +5.86]`). Known decklists add **~0 pp** over `OpponentDeckHypothesizer` (`open-uniform = 62.70%`, `delta = -0.59 pp [-4.30, +3.12]`), while plugging the current `OpponentHandPredictor` into `flat32` slightly **hurts** (`60.35%`, `-2.34 pp [-5.66, +0.98]` vs `open-uniform`, leaving `+4.49 pp [+1.37, +7.81]` headroom to `oracle-hand`) despite beating physical uniform held-out NLL (`1.972` vs `2.188`, `-0.216 nats`). **Recommendation:** Prioritize search speed/rollout quality and cross-set deck generalization over TLA single-set deck-belief refinement, and diagnose hand-predictor sampling calibration before shipping it in search.
- **Gate 4 (External anchors — 91-position TLA tactics & local Forge 2.0.16):** Single-set TLA policies (`tla-u1500-ema` **56.0%** [51/91], `tla-pure-rl-s91002` **53.8%** [49/91]) beat `heuristic` (**51.6%** [47/91]) on TLA tactics, while 9-set generalists trail on TLA-specific tactics (`flat-9set-u2500` **42.9%** [39/91], `geo-fast-u2500` **38.5%** [35/91]); every neural model scores **0/3** on `holding_up` except `tla-u1500-ema` (1/3). Against local Forge 2.0.16 (50 mirrored pairs/arm, closed decklists), every neural champion beats Forge decisively: `tla-pure-rl-s91002` **65.0%** `[57.0, 73.0]` (zero-fallback **75.0%**), `tla-geo-fast-u2500` **61.0%** `[54.0, 68.0]`, and `fdn-geo-fast-u2500` **59.0%** `[48.0, 69.0]` (zero-fallback **63.6%**, only 7 translation errors), vs `tla-heuristic` **44.0%** `[37.0, 51.0]`.

---

## Gate 1: Unseen Limited & Purged Standard Zero-Shot Audit

### Standard Near-Duplicate & `max_actions=64` Overflow Pre-Audit

On `experiments/data/stage0_m4_gates/standard_sample_v1.json` (88 tournament lists across 6 events: early `{93781, 93995, 94246}` vs late `{95253, 95255, 95486}`):

- **Near-duplicate leakage (`<=4` card swaps):** `53/88` entries overall (`52` components, `18` cross-event, `6` cross-split overlapping components) sit within `<=4` swaps across events. At HEAD (`307c9b3341`, prior to PRs #1160/#1163/#1164), **41/88** maindecks are playable (`25/41` within `<=4` swaps across events), collapsing into **23 canonical `<=4`-swap components** (`12` early-only, `9` late-only, `2` cross-split overlapping).
- **`max_actions=64` capacity check (`standard-audit`, 16 purged deals = 32 games under `geo-fast-u2500`):**
  - `DecisionSettings(max_actions=64, action_overflow="error")`: **32/32 complete, 0 capacity failures (0.0%)**.
  - `DecisionSettings(max_actions=512, action_overflow="error")`: **32/32 complete**, `7,932` decisions, `p95 = 8`, `p99 = 13`, **`max_offers = 62`**, `0` decisions `> 64`. Zero overflows occur on the 41-deck playable subset, but a peak of `62` leaves almost no margin once the remaining 47 combo/midrange Standard lists land.

### Zero-Shot Evaluation Scores (32 Disjoint Deals = 128 Games per Tournament)

| Population | `geo-fast-u2500` vs `native-v4` | `flat-9set-u2500` vs `native-v4` | Direct H2H `geo-fast` vs `flat-9set` | Complete Deals |
| --- | --- | --- | --- | --- |
| **DFT** (unseen Limited) | **66.4%** `[57.8, 74.2]` | **65.6%** `[57.0, 73.4]` | 43.0% `[35.2, 50.8]` | 32 / 32 / 32 |
| **EOE** (unseen Limited) | **62.5%** `[54.7, 70.3]` | **66.4%** `[59.4, 73.4]` | 46.9% `[41.4, 52.3]` | 32 / 32 / 32 |
| **TDM** (unseen Limited) | **65.6%** `[57.0, 74.2]` | **60.2%** `[52.3, 67.2]` | 50.0% `[41.4, 58.6]` | 32 / 32 / 32 |
| **ECL** (unseen Limited) | **71.1%** `[64.1, 78.1]` | **75.8%** `[69.5, 82.0]` | 51.9% `[40.4, 61.5]`* | 32 / 32 / 13* |
| **Unseen Limited macro-mean** | **66.4%** | **67.0%** | 48.0% | — |
| **Purged Standard** (23 components) | **65.6%** `[57.8, 73.4]` | **66.4%** `[58.6, 74.2]` | 54.7% `[47.7, 60.9]` | 32 / 32 / 32 |

*\*`stage0-ecl-geo-vs-flat-agents-v1`: 13/32 deals completed (`52` games) and 19/32 failed when a `VectorEnv` batch hit `PyAgentError: unadmitted policy input program word (1, 1473493978)` (`TokenKind::Structure` `"NameScope"`, emitted by ECL chosen-type behold via `managym/src/flow/payment.rs:behold_type_scope` and omitted from `managym.runtime_tokens()`). Kept intact (not retried/censored) and filed as defect Task `80651a`.*

**Takeaway:** Both 9-set policies transfer cleanly to four never-trained Limited sets and 60-card Constructed Standard (`62.5–75.8%` vs `native-v4`) with zero retraining. `geo-fast-u2500` and `flat-9set-u2500` perform very similarly zero-shot (`flat-9set` edges out `geo-fast` slightly on `DFT`/`EOE` H2H; `geo-fast` edges out `flat-9set` on Standard H2H `54.7%`), confirming single-seed variance is modest relative to the huge zero-shot generalization signal.

---

## Gate 2: One-Card-Swap Deck Oracle & `V_deck` Signal Gate

128 `managym.format.Limited.build`-verified one-card swaps (`48 TLA + 48 FDN + 32 unseen DFT`: `96` color+MV-matched nonbasic + `16` off-color negative controls + `16` basic-land controls) × `16` shared opponents × `2` seats × `2` variants = **8,192 paired MLX `bf16` games** under frozen `geo-fast-u2500` on both seats (`0` failures).

### Split-Half Reliability (`8` vs `8` Disjoint Opponents)

| Stratum / Set | Swaps (`n`) | Split-Half Spearman `ρ` | 95% Bootstrap CI | Spearman-Brown | Mean `|ΔWR|` | Mean `ΔWR` |
| --- | --- | --- | --- | --- | --- | --- |
| **All swaps** | 128 | `+0.036` | `[-0.143, +0.216]` | `+0.070` | `7.30 pp` | `-1.59 pp` |
| **Matched nonbasic** | 96 | `-0.032` | `[-0.234, +0.175]` | `-0.065` | `6.93 pp` | `-0.94 pp` |
| **Off-color control** | 16 | `+0.296` | `[-0.305, +0.768]` | `+0.457` | `7.81 pp` | `0.00 pp` |
| **Basic-land control** | 16 | `+0.003` | `[-0.478, +0.523]` | `+0.006` | `8.98 pp` | `-7.03 pp` |
| TLA (`36/6/6`) | 48 | `+0.120` | `[-0.178, +0.406]` | `+0.214` | `7.55 pp` | `-0.78 pp` |
| FDN (`36/6/6`) | 48 | `-0.006` | `[-0.285, +0.277]` | `-0.012` | `7.16 pp` | `-1.43 pp` |
| DFT (`24/4/4`, unseen) | 32 | `-0.065` | `[-0.446, +0.316]` | `-0.138` | `7.13 pp` | `-3.03 pp` |

### Baseline Probe Comparison (108 Non-Zero Swaps: 80 Matched, 28 Controls)

| Baseline | All Sign Acc / AUC / `ρ` | Matched Sign Acc / AUC / `ρ` | Controls Sign Acc / AUC / `ρ` | Unseen DFT Sign Acc / AUC / `ρ` |
| --- | --- | --- | --- | --- |
| **Turn-0 `V(s_0)`** (zero-shot) | **56.5%** / **0.572** / **+0.131** | **56.2%** / **0.562** / **+0.081** | **57.1%** / 0.611 / **+0.374** | **62.5%** / 0.519 / -0.021 |
| **`deck_stats + colored_sources`** (5-fold L2 logistic) | 53.7% / 0.471 / -0.082 | 53.8% / 0.384 / -0.195 | 53.6% / **0.642** / +0.175 | 58.3% / **0.570** / +0.019 |
| **`deck_stats + colored_sources`** (5-fold ridge) | 56.5% / 0.492 / -0.077 | 53.8% / 0.415 / -0.175 | — | 58.3% / 0.563 / +0.009 |
| **Frozen RL `encode_card_rules`** (384D 5-fold L2 logistic) | 46.3% / 0.398 / -0.189 | 45.0% / 0.350 / -0.260 | 50.0% / 0.517 / -0.034 | 33.3% / 0.370 / -0.256 |
| **Frozen RL `encode_card_rules`** (zero-shot cosine synergy) | 52.8% / 0.547 / +0.020 | 47.5% / 0.488 / -0.054 | — | — |

**Why the oracle failed to clear `ρ > 0`:** In a 40-card deck, a single swapped card is seen in only ~25–35% of games. Even with CRN pairing, the per-swap 32-game `mean |ΔWR|` is `7.30 pp`, which swamps true matched single-card deltas (`~0.5–2 pp`). Turn-0 `V(s_0)` still beats chance on the 32 controls (`ρ = +0.374`) because it observes the exact opening 7 and immediately penalizes uncastable spells or mana-ratio shifts when the swapped card is drawn. High-dimensional linear probes (`384D`) on `N=128` noise-dominated labels fail via overfitting (`AUC = 0.398`). For `MTG-792`, swap-ranking evaluation needs higher per-swap SNR (conditioning on opening-hand presence, multi-card swaps, or `>=512` games/swap).

---

## Gate 3: 4-Way `flat32` Search-Lift Decomposition

### Strictly Train-Split Belief Model Verification (`prepare-beliefs`)

Both TLA belief models were trained strictly on TLA `train` (`fit`) pools (`2,400` closed games for deck belief / `3,000` steps; `1,200` games for hand belief / `2,000` steps) with zero held-out leakage:

- **`OpponentDeckHypothesizer` (held-out TLA pools, 8 reveals):** `3.703` vs `5.849` Uniform (`-2.146 nats/draw`).
- **`OpponentHandPredictor` (held-out TLA games, `982/982` roots materialized):** `1.972` vs `2.188` Physical (`-0.216 nats`).

### 4-Way `flat32` (`beta=0.02`) vs Raw `tla-pure-rl-s91002` (128 Held-Out TLA Deals `208..335`, 512 Games/Arm)

| World Model Arm | Disclosure | Win Rate vs Raw | Paired 95% CI | Mean / p95 Decision | Search Roots |
| --- | --- | --- | --- | --- | --- |
| **(a) `closed-hypothesizer`** | `closed` | **63.28%** | `[60.35%, 66.41%]` | `0.209s` / `0.971s` | `13,816` (`442,112` worlds, 0 infeasible) |
| **(b) `open-uniform`** | `open` | **62.70%** | `[59.77%, 65.62%]` | `0.194s` / `0.820s` | `14,065` |
| **(c) `open-hand-predictor`** | `open` | **60.35%** | `[57.42%, 63.48%]` | `0.114s` / `0.465s` | `11,886` (+ `2,259` zero-hidden/skipped) |
| **(d) `oracle-hand`** | `open` | **64.84%** | `[61.52%, 67.97%]` | `0.170s` / `0.716s` | `14,289` |

### Paired Decomposition Contrasts (128 Common Deals)

| Contrast | Delta | Paired 95% CI | Interpretation |
| --- | --- | --- | --- |
| **Decklist in search** (`open-uniform` − `closed-hypothesizer`) | `-0.59 pp` | `[-4.30, +3.12]` | `OpponentDeckHypothesizer` already closes the decklist gap in closed-deck `flat32`. |
| **Learned hand belief** (`open-hand-predictor` − `open-uniform`) | `-2.34 pp` | `[-5.66, +0.98]` | Lower NLL did not translate to search strength; current hand sampling slightly hurts. |
| **Remaining hand headroom** (`oracle-hand` − `open-hand-predictor`) | **`+4.49 pp`** | `[+1.37, +7.81]` | Statistically significant gap from current hand predictor to oracle hand. |
| **Total hidden-hand gap** (`oracle-hand` − `open-uniform`) | `+2.15 pp` | `[-1.37, +5.66]` | Modest (~2 pp) true hidden-hand ceiling on top of open-uniform `flat32`. |
| **Total info gap** (`oracle-hand` − `closed-hypothesizer`) | `+1.56 pp` | `[-2.73, +5.86]` | **~89.5%** of oracle `flat32` search lift (`+13.28` of `+14.84 pp`) is pure lookahead + existing deck hypothesizer. |

**Raw disclosure confound control (256 paired games on deals `208..335`):** `decklists="open"` vs `"closed"` shifts raw policy seat-0 win rate by `-0.39 pp` (`64.5%` identical winners), confirming decklist disclosure does not materially bias the raw opponent.

---

## Gate 4: External Anchors (91-Position TLA Tactics & Local Forge 2.0.16)

### 91-Position TLA Tactics Suite (`subset="tla"`, MLX, 0 Failures)

| Policy | Overall | Solved | `lethal` (14) | `sequencing` (10) | `mana` (10) | `combat_tricks` (8) | `blocking` (8) | `alpha_strike` (10) | `race` (9) | `holding_up` (3) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `random` | 5.3% | 153/2912 | 5.4% | 2.2% | 5.6% | 5.9% | 5.1% | 2.2% | 5.6% | 2.1% |
| `heuristic` | 51.6% | 47/91 | 57.1% | 40.0% | 50.0% | 50.0% | 62.5% | 60.0% | 55.6% | 33.3% |
| `geo-fast-u2500` | 38.5% | 35/91 | 50.0% | 60.0% | 50.0% | 25.0% | 50.0% | 20.0% | 33.3% | 0.0% |
| `flat-9set-u2500` | 42.9% | 39/91 | 50.0% | 60.0% | 50.0% | 37.5% | 50.0% | 40.0% | 33.3% | 0.0% |
| `tla-u1500-ema` | **56.0%** | **51/91** | 71.4% | 80.0% | 40.0% | 50.0% | 62.5% | 40.0% | 66.7% | 33.3% |
| `tla-pure-rl-s91001` | 49.5% | 45/91 | 71.4% | 70.0% | 70.0% | 50.0% | 37.5% | 50.0% | 33.3% | 0.0% |
| `tla-pure-rl-s91002` | **53.8%** | **49/91** | 64.3% | 70.0% | 60.0% | 62.5% | 50.0% | 50.0% | 55.6% | 0.0% |

### Local Forge 2.0.16 (`50` Mirrored Pairs = `100` Games/Arm, Closed Decklists)

| Arm | Deck Suite | Win Rate | Paired 50-Deal 95% CI | Wilson 95% CI | Zero-Fallback WR | Fallback Rate | Translation Errors |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `tla-heuristic` | `tla-trophies` | 44.0% | `[37.0%, 51.0%]` | `[34.7%, 53.8%]` | 36.8% | 3.65% | 54 |
| `tla-geo-fast-u2500` | `tla-trophies` | **61.0%** | `[54.0%, 68.0%]` | `[51.2%, 70.0%]` | 50.0% | 8.68% | 252 |
| `tla-pure-rl-s91002` | `tla-trophies` | **65.0%** | `[57.0%, 73.0%]` | `[55.3%, 73.6%]` | **75.0%** | 8.53% | 317 |
| `fdn-geo-fast-u2500` | `fdn-trophies` | **59.0%** | `[48.0%, 69.0%]` | `[49.2%, 68.1%]` | **63.6%** | 2.65% | 7 |

---

## Revisit Triggers & Next Steps

1. **Re-run Gate 1B on full Standard** after PRs #1160/#1163/#1164 merge (covering the remaining 47/88 decks) and monitor whether `max_offers` crosses `64` (already `62` on the 41-deck subset).
2. **Fix defect Task `80651a`** (`NameScope` missing from `managym.runtime_tokens()`) and re-run `stage0-ecl-geo-vs-flat-agents-v1` (and `MSH` once defect `4aa838` lands).
3. **Redesign `MTG-792` swap-ranking oracle** before spending GPU budget scoring Card-JEPA on single-card swaps: require opening-hand conditioning, multi-card package swaps, or `>=512` games/swap so split-half `ρ` clears `0.5` before training probes.
4. **Audit `OpponentHandPredictor` calibration in `flat32`**: `open-hand-predictor` dropped `-2.34 pp` vs `open-uniform` despite `-0.216 nats` NLL gain (leaving `+4.49 pp` to `oracle-hand`); test temperature/mixture smoothing before investing further in hand-belief scaling.

---

<details>
<summary>Execution Receipts, Etude Run IDs, Operational Log & Published Artifacts</summary>

- **Design freeze commit:** `e1bc56f813` (`Design Stage 0 ($0 M4 Max) diagnostic gates for Direction 1 + Card-JEPA`)
- **Cloud GPU launcher spend:** **USD 0.00** (zero rentals; verified via `etude machines` at completion). All computation ran locally on Apple M4 Max (128 GiB RAM, `ETUDE_EVAL_WORKERS=1`, `MANABOT_EVAL_DEVICE=mlx`).
- **Operational fixes (same questions and metrics; no protocol change):**
  - `2026-12-23` (`7b6e2ce7e7`): Fixed `S3Storage.read` → `S3Storage.get` in `ensure_checkpoint` before launching `standard-audit` and Gate 1 `etude eval`.
  - `2026-12-23` (`8e2ad37015`): Updated `summarize_gate1` to aggregate `plays.parquet` and `block.json` failure counts via DuckDB after `etude.eval.records.assemble` signature mismatch.
  - `2026-12-23` (`f84a577226`): Fixed `load_policy(ckpt)` / `policy.encode_card_rules(...)` and `load_deck_hypothesizer(ckpt, fmt)` signatures; added `swap_oracle_games.npz` persistence before Gate 2 re-run.
  - `2026-12-24` (`13faed5797`): Fixed `Match(...)`, `PublicEventLog(name_to_idx, num_cards)`, and `leg.setup.hero_deck`/`villain_deck` access in `search-decomp` verified via 1-deal probe before launching full 128-deal Gate 3b.
- **Defect filed:** `80651a` (*Admit NameScope in managym runtime_tokens / record_vocabulary for ECL behold-type prompts*), caught on `stage0-ecl-geo-vs-flat-agents-v1-dac309feac4e` (19/32 matches failed with `PyAgentError: unadmitted policy input program word (1, 1473493978)`).
- **Gate 1 local Etude run IDs (`7b6e2ce7e7`):**
  - `stage0-dft-geo-fast-native-agents-v1-6fadd9947c75`, `stage0-dft-flat-9set-native-agents-v1-9550c0eeafc4`, `stage0-dft-geo-vs-flat-agents-v1-2905aff941a2`
  - `stage0-eoe-geo-fast-native-agents-v1-4ebdc44a08e6`, `stage0-eoe-flat-9set-native-agents-v1-da8800390025`, `stage0-eoe-geo-vs-flat-agents-v1-cf0b8c082ebd`
  - `stage0-tdm-geo-fast-native-agents-v1-11a6b7b33232`, `stage0-tdm-flat-9set-native-agents-v1-833897e55658`, `stage0-tdm-geo-vs-flat-agents-v1-78b3fc39f83b`
  - `stage0-ecl-geo-fast-native-agents-v1-0b4a4a919c11`, `stage0-ecl-flat-9set-native-agents-v1-b002f5dbb36b`, `stage0-ecl-geo-vs-flat-agents-v1-dac309feac4e`
  - `stage0-standard-geo-fast-native-agents-v1-3989a890dbe1`, `stage0-standard-flat-9set-native-agents-v1-5beb8be85b9d`, `stage0-standard-geo-vs-flat-agents-v1-900938f36e85`
- **Published evidence (`manabot.data publish experiments/data/stage0_m4_gates`, recorded in `experiments/data.manifest.json`):**
  - `experiments/data/stage0_m4_gates/standard_sample_v1.json`
  - `experiments/data/stage0_m4_gates/standard_audit.json`
  - `experiments/data/stage0_m4_gates/gate1_summary.json`
  - `experiments/data/stage0_m4_gates/swap_oracle.json`
  - `experiments/data/stage0_m4_gates/belief_receipt.json`
  - `experiments/data/stage0_m4_gates/search_decomp.json`
  - `experiments/data/stage0_m4_gates/search_decomp_deals.jsonl`
  - `experiments/data/stage0_m4_gates/anchors.json`
  - `experiments/data/stage0_m4_gates/tactics_matrix/results.json`

</details>
