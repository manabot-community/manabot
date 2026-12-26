# Stage 2 Test 1: Sequential vs. Closed-Loop Build<->Play vs. Cold Global Loop

**Short answer: closing the loop helped a little and did no harm, but every learned builder still loses about four games in five to a 7-win human build from the same pool.** With the pool sampled the way it was during training (`T=1.0`), warm `closed-loop-warm` decks won `20.2%` against human builds under the two external pilots, against `16.5%` for frozen-pilot `sequential` (`+3.7 pp`, approx. 95% CI `[-0.5, +7.9]`) and `13.5%` for the 21D yardstick. Its own pilot scored `19.1%` with them, so there is no sign of a builder fooling its pilot. Co-training kept pilot strength flat (`72.4%` vs `72.9%` vs `native-v4`). The cold `u0` loop built nominally the best decks (`21.7%` external) but its pilot only reached `37%` vs `native-v4`, so as a whole system it lost cross-play about two games in three. Two builder defects explain most of the gap to human builds: greedy decoding floods decks with unlimited basics (`24–40` lands), and no arm learned to stay in two colors (`~4.1–4.2` spell colors everywhere).

**Best guess:** use warm `Play -> Build <-> Play` on the shared `CatalogTokens` encoder for Stage 2.1, but only after fixing the builder's action structure: a separate land-count / basic-land decision and a behavioral-cloning warm start from human builds. Keep the current `CardSetModel` internal and off defaults. Nothing here gets promoted to defaults yet. The warm-vs-sequential edge is small and the two seeds disagree in cross-play (`57.2%` / `47.5%`), so the case for the closed loop rests on a small, consistent edge across referees at no cost to pilot strength, not on a decisive deck-quality win. Its shared encoder did not beat `sequential`'s builder-owned copy on unseen role clustering (`80.7%` vs `85.0%`).

Cost: `~$8.20` of the `$15.00` Colab cap (7 runs on one G4, no failed seeds) plus `28,032` local MLX games at `$0`. Uncertainty: the intervals here are unpaired normal approximations over per-cell 95% CIs (2 seeds × 3 sets, 32 pools × 4 legs per cell). The two referees share decks, so the larger referee SE is used.

## Question and Design

Does closing the `Build <-> Play` loop on a purely learned shared `CatalogTokens` card encoder beat a frozen-pilot Sequential deckbuilder — and how does a Cold `u0` Global Loop compare — when building complete 40-card Limited decks from held-out pools against 7-win human builds?

We tested **three matched-compute primary arms** (`seeds=(92001, 92002)`, `4.0h` active GPU time = `14,400 s` each) plus one **21D diagnostic yardstick** (`yardstick-21d`, seed `92001`, `2.0h` active), all packed onto one shared Colab G4 (`colab-g4-s8-380dbca2f849`, zero RunPod, zero `MSH`) and constructing complete legal Limited decks strictly via `managym.format.Limited.available` and `can_stop`:

| Arm | Initialization | Pilot | Card Encoder (`CatalogTokens`) | Self-Play Mix | Active Clock | Completed Cycles |
| --- | --- | --- | --- | --- | ---: | ---: |
| `sequential` *(control)* | `geo-fast u2500-ema` | Frozen (`W384L12_P6`) | Builder-owned copy (Build RL + masked-deck aux, `5!` WUBRG) | None | `14,401–14,421 s` | `414`, `424` |
| `closed-loop-warm` *(trial 1)* | `geo-fast u2500-ema` | Co-trained (`3.0e-5` plateau) | **Shared** live `BoardEncoder` (Play RL + Build RL + masked-deck aux, `5!` WUBRG) | `BuiltDecks` `eps=0.25` | `14,407–14,423 s` | `438`, `465` |
| `cold-global-loop` *(trial 2)* | Random (`u0`) | Co-trained (`tla-v4` schedule) | **Shared** live `BoardEncoder` from `u0` (Play RL + Build RL + masked-deck aux, `5!` WUBRG) | `BuiltDecks` `eps=0.25` | `14,411–14,416 s` | `572`, `617` |
| `yardstick-21d` *(diagnostic)* | `geo-fast u2500-ema` | Frozen (`W384L12_P6`) | 21D `deck_stats + colored_sources` (never fed into Arms 1–3) | None | `7,219 s` | `218` |

- **Training pools:** 8 non-`MSH` Limited sets (`FDN, VOW, FRA, TLA, FIN, TMT, HOB, SPM`), sampled equally (`1/8` each).
- **Independent referees & anti-Goodhart evaluation (Local M4 Max MLX `bf16`, `ETUDE_EVAL_WORKERS=1`, `$0`):**
  1. **Referee 1 (Self-pilot vs. 7-win human build):** `32` held-out pools/set across `TLA`, `FDN`, and strictly unseen `DFT` (`4` paired legs/pool = `128` games/set/seed).
  2. **Referee 2 (Independent external referees vs. 7-win human build):** Frozen `geo-fast u2500` and `tla-pure-rl-s91002` piloting each arm's built deck vs. the same pool's 7-win human build. (Local JDK 17 / Forge AI was unavailable on the M4 Max host.)
  3. **Referee 3 (Full-system cross-play):** `(Arm i builder + Arm i pilot)` vs. `(Arm j builder + Arm j pilot)` across `TLA`, `FDN`, and strictly unseen `DFT`, `EOE`, `TDM`, `ECL` (`32` pools/set × `4` legs).
  4. **Pilot strength check (`etude eval`):** Every arm's final EMA pilot vs. `native-v4` heuristic on `TLA`, `FDN`, and unseen `DFT` (`32/32` deals = `128/128` valid legs across all `21` benchmarks).
  5. **Referee 4 (Representation check / Bitter-Lesson test):** Matched 4-fold E0 deck belief (`FDN, VOW, FRA, TLA`, `4,171` pools), a strictly unseen zero-shot `DFT` E0 control (`100` pools), and unseen Standard (`DFT/EOE/TDM/ECL`) + Cube functional role clustering (`199` unseen cards).

## Main Results

### 1. Referees 1 & 2: Built 40-Card Decks vs. 7-Win Human Builds (`TLA / FDN / Unseen DFT`)

**Pre-committed headline (`greedy=True` argmax decoding, `32` pools/set × `4` legs = `128` games/set/seed):** Every arm suffered severe basic-land flooding under greedy argmax (`24.3–39.8` lands out of `40–42` cards), collapsing `yardstick-21d` (`0.0%`) and `sequential` (`0.5%` external). `closed-loop-warm` resisted flooding better than `sequential` (`6.9%` vs `0.5%` external), while `cold-global-loop` had the flattest logits (`24.3` lands -> `14.2%` external).

| Arm (2-Seed Mean, `greedy=True`) | Self-Pilot (`TLA / FDN / DFT`) | Ref `geo-fast u2500` (`TLA / FDN / DFT`) | Ref `tla-pure-rl-s91002` (`TLA / FDN / DFT`) | Mean External | Mean Lands / Stop@40 / Colors |
| --- | --- | --- | --- | ---: | --- |
| `sequential` | `0.0 / 0.8 / 0.4%` (`0.4%`) | `0.8 / 0.4 / 1.2%` (`0.8%`) | `0.0 / 0.4 / 0.4%` (`0.3%`) | **`0.5%`** | `35.9` / `0.0%` / `2.64` |
| `closed-loop-warm` | `6.2 / 9.0 / 4.7%` (`6.6%`) | `6.6 / 7.4 / 5.9%` (`6.6%`) | `5.5 / 10.5 / 5.5%` (`7.2%`) | **`6.9%`** | `29.4` / `50.0%` / `3.46` |
| `cold-global-loop` | `27.7 / 21.1 / 23.4%` (`24.1%`) | `20.3 / 12.5 / 11.3%` (`14.7%`) | `12.9 / 18.4 / 9.8%` (`13.7%`) | **`14.2%`** | `24.3` / `0.0%` / `3.78` |
| `yardstick-21d` *(1 seed)* | `0.0 / 0.0 / 0.0%` (`0.0%`) | `0.0 / 0.0 / 0.0%` (`0.0%`) | `0.0 / 0.0 / 0.0%` (`0.0%`) | **`0.0%`** | `39.8` / `100.0%` / `0.16` |

**Root-cause diagnostic (`greedy=False, T=1.0`, matching the training build distribution, `12,672` paired games on the identical 32 pools/set):** Sampling at training temperature `T=1.0` immediately restored realistic Limited land counts (`15.8–19.9` lands) across every arm and jumped external-referee win rates by `+13–16 pp`. Under `T=1.0`, purely learned `CatalogTokens` (`closed-loop-warm` `20.2%`, `cold-global-loop` `21.7%`, `sequential` `16.5%`) beat the 21D `yardstick-21d` (`13.5%`), and `closed-loop-warm` led `sequential` by `+3.7 pp` under the external referees (`20.2%` vs `16.5%`, approx. 95% CI `[-0.5, +7.9]`). The self-pilot score (`19.1%`) matches the external one, so nothing suggests Goodharting. `cold-global-loop` decks were the strongest of all (`+1.6 pp [-3.0, +6.1]` over warm). It ran `25–30%` more build cycles in the same clock (`572–617` vs `438–465`), which confounds that edge with builder exposure.

| Arm (2-Seed Mean, Diagnostic `T=1.0`) | Self-Pilot (`TLA / FDN / DFT`) | Ref `geo-fast u2500` (`TLA / FDN / DFT`) | Ref `tla-pure-rl-s91002` (`TLA / FDN / DFT`) | Mean External | Mean Lands / Stop@40 / Colors |
| --- | --- | --- | --- | ---: | --- |
| `sequential` | `18.8 / 13.7 / 18.0%` (`16.8%`) | `18.0 / 14.1 / 18.0%` (`16.7%`) | `13.7 / 18.4 / 16.8%` (`16.3%`) | **`16.5%`** | `19.9` / `2.1%` / `4.10` |
| `closed-loop-warm` | `22.3 / 16.8 / 18.4%` (`19.1%`) | `25.0 / 19.5 / 18.0%` (`20.8%`) | `21.5 / 19.9 / 17.2%` (`19.5%`) | **`20.2%`** | `15.8` / `19.8%` / `4.24` |
| `cold-global-loop` | `30.9 / 24.6 / 28.9%` (`28.1%`) | `23.4 / 17.6 / 24.2%` (`21.7%`) | `22.7 / 23.0 / 19.5%` (`21.7%`) | **`21.7%`** | `18.2` / `0.0%` / `4.11` |
| `yardstick-21d` *(1 seed)* | `16.4 / 12.5 / 18.0%` (`15.6%`) | `17.2 / 11.7 / 13.3%` (`14.1%`) | `10.9 / 16.4 / 11.7%` (`13.0%`) | **`13.5%`** | `16.0` / `25.0%` / `4.24` |

### 2. Referee 3: Full-System Cross-Play (`TLA`, `FDN`, Unseen `DFT`, `EOE`, `TDM`, `ECL`)

`closed-loop-warm` beat `sequential` in both decoding modes (`75.33%` greedy across both seeds; `52.34%` overall and `53.81%` across the 4 strictly unseen sets at `T=1.0`, winning `5/6` sets on seed `92001` at `57.16%` while seed `92002` trailed slightly at `47.53%` due to lower land count `13.9` vs `17.7`). Under `T=1.0`, both warm-started systems crushed `cold-global-loop` (`67.51%` and `66.34%`) because `cold-global-loop`'s `u0` pilot remained `35 pp` weaker after 4 hours. (Under `greedy=True`, `cold-global-loop` won cross-play only because `sequential` and `closed-loop-warm@92002` flooded to `32–39` lands.)

| Matchup (2-Seed Mean, 6 Sets) | Decode | 6-Set Mean (`s92001 / s92002`) | 4 Unseen Sets Mean | `TLA` | `FDN` | `DFT` | `EOE` | `TDM` | `ECL` |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `closed-loop-warm` vs `sequential` | `greedy` | **`75.33%`** (`92.2 / 58.5%`) | **`71.00%`** | `80.1%` | `87.9%` | `74.2%` | `69.9%` | `75.0%` | `64.8%` |
| `closed-loop-warm` vs `cold-global-loop` | `greedy` | `34.96%` (`49.9 / 20.1%`) | `31.93%` | `39.5%` | `42.6%` | `43.0%` | `27.7%` | `28.1%` | `28.9%` |
| `sequential` vs `cold-global-loop` | `greedy` | `11.26%` (`7.7 / 14.8%`) | `13.28%` | `9.4%` | `5.1%` | `19.1%` | `11.3%` | `9.8%` | `12.9%` |
| `closed-loop-warm` vs `sequential` | `T=1.0` | **`52.34%`** (`57.2 / 47.5%`) | **`53.81%`** | `44.9%` | `53.9%` | `54.3%` | `52.3%` | `51.6%` | `57.0%` |
| `closed-loop-warm` vs `cold-global-loop` | `T=1.0` | **`67.51%`** (`72.4 / 62.6%`) | **`65.62%`** | `71.9%` | `70.7%` | `64.8%` | `64.8%` | `64.1%` | `68.8%` |
| `sequential` vs `cold-global-loop` | `T=1.0` | **`66.34%`** (`65.1 / 67.6%`) | **`63.38%`** | `77.0%` | `67.6%` | `65.6%` | `66.4%` | `60.9%` | `60.5%` |

### 3. Pilot Strength Preservation (`etude eval` vs. `native-v4`, `32/32` Deals Each)

Co-training the shared `CatalogTokens` encoder with `BuiltDecks` (`eps=0.25`) + Build RL + masked-deck aux did **not** degrade overall pilot strength (`72.40%` vs `72.92%` frozen `geo-fast u2500`), and improved `TLA` in both seeds (`+3.90 pp`), with mild drift on `FDN` (`-4.30 pp`) and parity on unseen `DFT` (`-1.17 pp`). Starting from `u0`, `cold-global-loop` only reached `37.11%` after 4 hours (`~4.7–5.1M` transitions vs. `geo-fast u2500`'s `~160M`).

| Arm (Final EMA Pilot) | `TLA` (`s92001 / s92002`) | `FDN` (`s92001 / s92002`) | Unseen `DFT` (`s92001 / s92002`) | 3-Set Mean |
| --- | ---: | ---: | ---: | ---: |
| `sequential` *(frozen `geo-fast u2500`)* | `71.88%` (`71.9 / 71.9%`) | `77.34%` (`77.3 / 77.3%`) | `69.53%` (`70.3 / 68.8%`) | **`72.92%`** |
| `closed-loop-warm` *(co-trained)* | **`75.78%`** (`75.0 / 76.6%`) | `73.05%` (`70.3 / 75.8%`) | `68.36%` (`66.4 / 70.3%`) | **`72.40%`** |
| `cold-global-loop` *(from `u0`)* | `39.84%` (`36.7 / 43.0%`) | `34.38%` (`33.6 / 35.2%`) | `37.11%` (`39.8 / 34.4%`) | `37.11%` |
| `yardstick-21d` *(frozen `geo-fast u2500`)* | `72.66%` | `78.12%` | `69.53%` | `73.44%` |

### 4. Referee 4: Representation Check (E0 Cross-Set Belief, Strictly Unseen `DFT` Control & Role Clustering)

Running matched baselines (`frozen-rl-scene` and `yardstick-21d`) on the exact same `ExternalEmbeddingDeckHypothesizer` (`1,500` steps, `color-bridge`) **plus a strictly unseen `DFT` zero-shot control** revealed a critical confound:

- On the **4-fold E0 sets (`FDN, VOW, FRA, TLA`)**, which were **inside** Stage 2's 8-set `masked_deck_aux_loss`, `sequential` (`82.7%` gap closed) and `closed-loop-warm` (`82.5%`) appeared to jump `+31 pp` above `frozen-rl-scene` (`51.3%`) and `+21 pp` above `yardstick-21d` (`61.0%`).
- On **strictly unseen `DFT` (`100` held-out pools, zero exposure in Play RL, Build RL, or masked-deck aux)**, that gain did **not** transfer out-of-set: `yardstick-21d` remained best (`3.9193` IWAE, `5.2559` nonbasic), followed by `frozen-rl-scene` (`4.0493`, `5.4490`), `closed-loop-warm` (`4.1173`, `5.4510` — matching `frozen-rl-scene` on nonbasics while losing `0.18` nats on basics), `sequential` (`4.1446`, `5.5614`), and `cold-global-loop` (`4.2881`, `5.8008`).
- On **unseen Standard (`DFT/EOE/TDM/ECL`) + Cube functional role clustering (`199` strictly unseen cards)**, all `CatalogTokens` encoders crushed `yardstick-21d` (`51.9%` Macro-F1): `sequential` reached `85.0%` (`87.4 / 82.5%`, eff. rank `29.6`), slightly above `frozen-rl-scene` (`84.1%`, eff. rank `24.5`), `closed-loop-warm` stayed strong at `80.7%` (`80.1 / 81.2%`, eff. rank `28.6`), and `cold-global-loop` reached `74.7%` (`74.6 / 74.8%`, eff. rank `9.5`) from random weights in 4 hours.

| Representation *(matched harness)* | E0 4-Fold IWAE *(seen in aux)* | E0 4-Fold Gap Closed | Strictly Unseen `DFT` IWAE (`nonbasic`) | Unseen Role Macro-F1 (`199` cards) | Eff. Rank |
| --- | ---: | ---: | ---: | ---: | ---: |
| `frozen-rl-scene` (`geo-fast u2500`) | `3.9881` | `51.3%` | `4.0493` (`5.4490`) | `84.1%` | `24.5` |
| `yardstick-21d` (`deck_stats + sources`) | `3.9083` | `61.0%` | **`3.9193`** (`5.2559`) | `51.9%` | `8.4` |
| `sequential` *(2-seed mean)* | `3.7253` | `82.7%` | `4.1446` (`5.5614`) | **`85.0%`** | `29.6` |
| `closed-loop-warm` *(2-seed mean)* | `3.7269` | `82.5%` | `4.1173` (`5.4510`) | `80.7%` | `28.6` |
| `cold-global-loop` *(2-seed mean)* | `3.8883` | `63.4%` | `4.2881` (`5.8008`) | `74.7%` | `9.5` |

## Behavior Changes and Root Causes

1. **Why every arm flooded lands under `greedy=True` argmax:** In `LimitedBuildBatch`, the 5 basic lands have unlimited remaining copies (`rem_bucket=6`), whereas pool spells are singletons (`count=1`). Under `T=1.0` training sampling, basic lands must hold `~+2.0` higher logits than individual spells so that `5` basics vs. `~40` spells draw `~16–18` lands (`~42%` total mass). At `greedy=True` argmax, taking `argmax(logits)` repeatedly selects unlimited basics until `29–40` lands fill the deck. `yardstick-21d` (which sees `is_basic=1` directly) collapsed completely to `39.8/40` lands (`0.0%` win rate); `sequential` collapsed to `35.9/42`; `closed-loop-warm` had less collapse (`29.4`) and beat `sequential` on both seeds.
2. **Why `closed-loop-warm` actually completed MORE cycles than `sequential` inside the 4.0h active clock:** Contrary to our initial confound estimate (~65% Play RL / ~35% Build RL), `self_play_step` took only `3.8–4.0 s` per cycle (`~11%` of cycle time), while `build_arena` dropped from `32–35 s` (`sequential`) to `23–25 s` (`closed-loop-warm`). As a result, `closed-loop-warm` completed `438–465` cycles vs. `sequential`'s `414–424` cycles in the same `14,400 s` active clock and trained its pilot for `3.59–3.81M` transitions at almost zero wall-clock penalty.
3. **Why all arms plateaued near `~20–22%` vs. 7-win human builds at `T=1.0`:** Across all arms, `mean_spell_colors` stayed at `4.10–4.24` out of `5` colors (`build/v_deck_corr = 0.06–0.15`). Pure game-outcome RL over `~13–19k` built decks (~430–600 cycles) easily discovered the 1D land-count signal (`12 -> 16–18` lands, jumping win rate from `~12–15% -> ~20–23%`), but did not yet solve the high-variance combinatorial 2-color selection problem without either (a) supervised behavioral-cloning warm start from human builds (`human_build` imitation before RL) or (b) factorized land-count / color-pair action structure.
4. **Why `cold-global-loop` built `21.7%` `T=1.0` decks despite a `37.1%` pilot:** At `4.1` spell colors, deck win rate against 7-win human builds is dominated by hitting `~17–18` lands rather than fine-grained synergy. `cold-global-loop` ran `572–617` build cycles and landed squarely on `18.2` lands at `T=1.0` (versus `19.9` for `sequential` and `13.0–14.9` for `closed-loop-warm@92002`). However, in full-system cross-play its weak `u0` pilot lost `67.5%` to `closed-loop-warm` and `66.3%` to `sequential`, confirming that warm-start `Play -> Build <-> Play` bootstrapping is essential under matched compute.
5. **Why `masked_deck_aux_loss` boosted seen-set E0 (`82.5%`) without yet transferring to unseen `DFT` (`4.1173`):** Because `masked_deck_aux_loss` trained directly on `FDN/VOW/FRA/TLA` decks, the shared `CatalogTokens` encoder memorized within-set co-occurrence patterns for those 8 sets. On strictly unseen `DFT`, it held nonbasic parity with `frozen-rl-scene` (`5.4510` vs `5.4490`) while slightly worsening basic-land likelihood (`1.8188` vs `1.6393`). True zero-shot deck-belief transfer will likely require regularizing/anchoring the encoder or training masked-deck prediction across far more sets with held-out-set validation.

## Recommendation and Revisit Triggers

- **Use** warm-start `closed-loop-warm` (`Play -> Build <-> Play` on shared `CatalogTokens`, `BuiltDecks` `eps=0.25`) as the Stage 2.1 base loop; **do not promote** the current v1 `CardSetModel` to default or Stage 3A yet.
- **Drop** cold `u0` end-to-end co-learning (`cold-global-loop`) as a whole system under matched compute. Its builder is worth keeping in mind: it built the best decks, but it also ran the most build cycles. Warm-starting from the multi-set RL champion wins full-system cross-play by `+17.5 pp` (`67.5%`) while giving stronger unseen-set representations (`80.7%` vs `74.7%` role Macro-F1, `4.117` vs `4.288` unseen `DFT` E0).
- **Next concrete fix (Stage 2.1 before Stage 3A):**
  1. Separate basic-land allocation from nonbasic spell selection (e.g., two-stage `[spell vs. basic]` gate or explicit land-budget head / `T=1.0` nucleus decoding) so greedy decoding never floods basic lands.
  2. Warm-start `CardSetModel` with `5!` WUBRG-augmented behavioral cloning on training `human_build` pools (fixing the 4-color pile cold start to 2-color Limited decks immediately) before closed-loop Build RL + Play RL refinement.
  3. Always evaluate E0 transfer on a **strictly held-out set (`DFT` / `EOE`)** never touched by `masked_deck_aux_loss`.
- **Revisit if:**
  - a builder with a separate land decision and a BC warm start still shows warm closed-loop within `±2 pp` of `sequential` under external referees. Then the shared encoder is not paying for itself, so prefer the simpler frozen-pilot `sequential`.
  - a cold-loop builder given the warm pilot (a build-cycle-matched rerun) beats warm closed-loop decks. Then the deck gain comes from builder exposure, not from co-training.
  - masked-deck aux trained with held-out-set validation beats `frozen-rl-scene` on unseen `DFT` E0.

<details>
<summary>Appendix: provenance, run receipts and operational log</summary>

## Provenance and Operational Log

- **Queue item / Task:** `q_f5f1d53bea` (`c6186e`).
- **Settled Colab G4 spend:** **`~$8.20` of `$15.00` cap** (`~82 CU` total on one shared `colab-g4-s8-380dbca2f849`; zero RunPod; zero orphan rentals confirmed via `etude machines`).
- **Published raw artifacts (`experiments/data.manifest.json`):** `experiments/data/stage2_closed_loop_build_play/{training_summary,pilot_eval_summary,referees_summary,referees_t1_summary,representation_check,baselines_check,unseen_dft_e0}.json`.
- **Pinned anchors:** `big_scene_9set_jace_r2/jace-geometric-fast@40902` (`00002500-ema.safetensors`, `sha256=d108602d94f5f6b9b2a5a1763571e0a9b9e3a51d80c555762d178e8cdcfda9ca`); external referee `post_plateau_exit/s91002-u1500-pure-rl@91002` (`00003556-ema.safetensors`, `sha256=64adcc142c40acb48761df16b735be4737696fc2676eac5e497f4aaa2553fe67`).

| Run | Etude Run ID | Final Commit | Attempts | Final Cycle | Active Time | Launcher Cost |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| `sequential@92001` | `3ad973b5bc0946f5bae5877ff6c74212` | `af29e12e5057` | `3/12` | `u424` | `14,420.5 s` | `~7.62 CU (~$0.76)` |
| `sequential@92002` | `ce8399cc62bb4b348179d310a03c46a2` | `a551ad96bc56` | `1/12` | `u414` | `14,400.8 s` | `~6.62 CU (~$0.66)` |
| `closed-loop-warm@92001` | `158372214b8c4f78b8156f957a66b67a` | `29678cfc6d62` | `5/12` | `u465` | `14,422.6 s` | `~11.57 CU (~$1.16)` |
| `closed-loop-warm@92002` | `ce110620418b45b88f6eceb801a6c00c` | `29678cfc6d62` | `5/12` | `u438` | `14,406.7 s` | `~11.58 CU (~$1.16)` |
| `cold-global-loop@92001` | `3d5218b2fb144036b5adc4084f76da63` | `29678cfc6d62` | `6/12` | `u572` | `14,411.5 s` | `~15.20 CU (~$1.52)` |
| `cold-global-loop@92002` | `b7344ea4dd344e56aaad2b41ee505db1` | `29678cfc6d62` | `7/12` | `u617` | `14,416.4 s` | `~15.53 CU (~$1.55)` |
| `yardstick-21d@92001` | `f5c09b504464435b871af948bf9222b0` | `a551ad96bc56` | `1/12` | `u218` | `7,218.9 s` | `~3.32 CU (~$0.33)` |

### Operational Log

- **2026-12-25 (`a551ad96bc56`):** Adjusted `ARM_RESOURCES` to `78 GiB <= 80 GiB` usable `colab-g4-s8` VRAM (fitting all 7 runs onto one G4 instead of renting a solo second G4 for `yardstick-21d`), raised `max_attempts` to `12`, and added 15-min + `should_stop` `resume_state.pt` persistence before launching.
- **2026-12-25 (`29678cfc6d62`):** `cold-global-loop@92002` hit CUDA OOM at `u11` when another closed-loop process hoarded `26.97 GiB` of fragmented CUDA cache. Added `PYTORCH_CUDA_ALLOC_CONF=expandable_segments:True` + `torch.cuda.empty_cache()` between Build and Play phases (zero math change) and resumed all 4 closed-loop runs onto the same `colab-g4-s8-380dbca2f849`.
- **2026-12-25 (`af29e12e5057`):** `sequential@92001` hit `_managym.PyAgentError: cannot read a poisoned slot` at `u178` on a rare isolated game error in `_play_paired_arena`. Updated `_play_paired_arena` to inspect `vec.get_last_info()[s].get("game_error")` and refill errored slots cleanly, then resumed `sequential@92001` from its 15-min resume checkpoint.
- **2026-12-25–26 (`$0` M4 Max scoring):** Completed all 4 checks (`28,032` MLX `bf16` games + 21/21 Etude pilot benchmarks + matched E0 & strictly-unseen `DFT` zero-shot E0 checks + 199-card unseen role clustering) with zero failed matches; added diagnostic `T=1.0` referee pass and strictly unseen `DFT` E0 control to isolate the greedy-argmax basic-land flooding defect and seen-set aux overlap.

</details>
