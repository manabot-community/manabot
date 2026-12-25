# Stage 2 Test 1: Sequential vs. Closed-Loop Build<->Play vs. Cold Global Loop

*Status: designed and frozen before scoring (`experiment-design`); Colab G4 training and `$0` M4 Max MLX independent referee scoring pending `experiment-run`.*

## Question and Design

Does closing the `Build <-> Play` loop on a purely learned shared `CatalogTokens` card encoder beat a frozen-pilot Sequential deckbuilder — and how does a Cold `u0` Global Loop compare — when building complete 40-card Limited decks from held-out pools against 7-win human builds?

We test **three matched-compute primary arms** (two independent seeds each: `92001`, `92002`) plus one **21D diagnostic yardstick** (`yardstick-21d`, seed `92001`), all building complete legal 40-card Limited decks strictly via `managym.format.Limited.available` and `can_stop` (no 1-card swaps, no `MSH` until `4aa838` merges):

| Arm | Initialization | Pilot | Card Encoder (`CatalogTokens`) | Self-Play Mix | Active Clock | Seeds |
| --- | --- | --- | --- | --- | ---: | --- |
| `sequential` *(control)* | `geo-fast u2500-ema` | Frozen (`W384L12_P6`) | Builder-owned copy trained on Build RL + masked-deck aux (`5!` WUBRG) | None (frozen pilot) | 4.0 h | `92001`, `92002` |
| `closed-loop-warm` *(trial 1)* | `geo-fast u2500-ema` | Co-trained (`3.0e-5` plateau) | **Shared** live `BoardEncoder` trained jointly by Play RL + Build RL + masked-deck aux (`5!` WUBRG) | `BuiltDecks` `eps=0.25` | 4.0 h | `92001`, `92002` |
| `cold-global-loop` *(trial 2)* | Random (`u0`) | Co-trained (`tla-v4` schedule) | **Shared** live `BoardEncoder` from `u0` (Play RL + Build RL + masked-deck aux, `5!` WUBRG) | `BuiltDecks` `eps=0.25` | 4.0 h | `92001`, `92002` |
| `yardstick-21d` *(diagnostic control)* | `geo-fast u2500-ema` | Frozen (`W384L12_P6`) | 21D `deck_stats + colored_sources` (never fed into Arms 1–3) | None | 2.0 h | `92001` |

- **Training pools:** 8 non-`MSH` Limited sets (`FDN, VOW, FRA, TLA, FIN, TMT, HOB, SPM`), sampled equally per set (`1/8` each).
- **Matching clock:** **4.0 active GPU hours (`14,400 s`)** per primary run, packed simultaneously on one shared **`colab-g4-s8`** (`max_hours=11.9`, `colab-l4-4x-s2` fallback; zero RunPod). Total declared cap is **`$14.40 <= $15.00`** (`150 CU` hard ceiling); expected packed spend is `~$6.50–$8.00`.
- **Independent referees & anti-Goodhart evaluation (Local M4 Max MLX `bf16`, `ETUDE_EVAL_WORKERS=1`, `$0`):**
  1. **Self-pilot vs. 7-win human build** from identical held-out pools (`32` pools/set across `TLA`, `FDN`, and strictly unseen `DFT`, 4 paired legs/pool = 128 games/set/seed).
  2. **Independent external referees** — frozen `geo-fast u2500`, `tla-pure-rl-s91002`, and local Forge 2.0.16 AI when available — piloting each arm's built deck vs. the same pool's 7-win human build so Goodharting against a co-trained pilot is directly exposed.
  3. **Full-system cross-play** — `(Arm 2 builder + Arm 2 pilot)` vs. `(Arm 1 builder + Arm 1 pilot)` vs. `(Arm 3 builder + Arm 3 pilot)` on held-out `TLA`, `FDN` and strictly unseen `DFT`, `EOE`, `TDM`, `ECL`.
  4. **Representation check (Bitter-Lesson test)** — re-score each arm's `CatalogTokens` encoder on E0 zero-shot cross-set deck belief (against the `64.3%` 21D bar from `MTG-792` and `39.7%` `frozen-rl-scene`) and unseen `DFT/EOE/TDM/ECL` + Cube functional role clustering (against `frozen-rl-scene`'s `88.2%` Macro-F1).
- **Strongest confounds:**
  1. *Warm-anchor exposure asymmetry:* `geo-fast u2500` already trained on `TLA` and `FDN`, so strictly unseen `DFT/EOE/TDM/ECL` is the clean out-of-distribution test of zero-card-ID deckbuilding and transfer.
  2. *Compute split inside the 4h clock:* `sequential` spends 100% of its 4.0h on building & scoring decks (~3× more builder cycles), whereas `closed-loop-warm` and `cold-global-loop` split the same 4.0h across Build RL (~35%) and Play RL (~65%).
  3. *Two-seed variance & external referee scope:* 2 independent seeds per primary arm bound cross-seed spread; local Forge AI fallback rate (if JDK 17 + Forge are available) is reported alongside headline win rate.
- **Decision rule:** No pre-set switch bar. After all four evaluation checks finish, we will recommend the winning architecture/loop from the full evidence across external-referee build strength, full-system cross-play, unseen-set generalization, and E0/role representation quality.

## Results

*Pending `experiment-run`.*

### Referee 1 & 2: Built 40-Card Decks vs. 7-Win Human Builds (`TLA`, `FDN`, Unseen `DFT`)

| Arm (2-Seed Mean) | Self-Pilot (`TLA / FDN / DFT`) | Ref `geo-fast u2500` (`TLA / FDN / DFT`) | Ref `tla-pure-rl-s91002` (`TLA / FDN / DFT`) | Mean Lands / Stop@40 |
| --- | --- | --- | --- | --- |
| `sequential` | *pending* | *pending* | *pending* | *pending* |
| `closed-loop-warm` | *pending* | *pending* | *pending* | *pending* |
| `cold-global-loop` | *pending* | *pending* | *pending* | *pending* |
| `yardstick-21d` *(diagnostic)* | *pending* | *pending* | *pending* | *pending* |

### Referee 3: Full-System Cross-Play (`TLA`, `FDN`, Unseen `DFT`, `EOE`, `TDM`, `ECL`)

*Pending `experiment-run`.*

### Referee 4: Representation Check (E0 Cross-Set Deck Belief & Unseen Role Clustering)

| Representation | E0 4-Fold Gap Closed (vs. `64.3%` 21D bar) | Unseen Standard + Cube Role Macro-F1 (vs. `88.2%` RL bar) | Effective Rank |
| --- | ---: | ---: | ---: |
| `frozen-rl-scene` *(MTG-792 baseline)* | `39.7%` | `88.2%` | — |
| `deck_stats + colored_sources` *(21D bar)* | `64.3%` | `60–68%` | — |
| `sequential` `CatalogTokens` encoder | *pending* | *pending* | *pending* |
| `closed-loop-warm` shared `CatalogTokens` encoder | *pending* | *pending* | *pending* |
| `cold-global-loop` shared `CatalogTokens` encoder | *pending* | *pending* | *pending* |

## Provenance

- **Queue item:** `q_f5f1d53bea` (`c6186e`).
- **Pinned warm anchor:** `big_scene_9set_jace_r2/jace-geometric-fast@40902` (`out/policies/00002500-ema.safetensors`, `sha256=d108602d94f5f6b9b2a5a1763571e0a9b9e3a51d80c555762d178e8cdcfda9ca`).
- **Pinned external referee:** `post_plateau_exit/s91002-u1500-pure-rl@91002` (`out/policies/00003556-ema.safetensors`, `sha256=64adcc142c40acb48761df16b735be4737696fc2676eac5e497f4aaa2553fe67`).
- **Experiment module:** `experiments/stage2_closed_loop_build_play.py`.
