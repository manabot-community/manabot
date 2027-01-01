# Stage 2.1 Deckbuilder Sprint: Two-Stage ExIt + Deck-to-Board JEPA vs. BC Control

Stage 2.1 asked whether a deckbuilder can reach 50% against 7-win human Limited decks once it picks spells and basic lands separately, and whether a self-supervised Deck-to-Board JEPA beats win-rate-only search or a human-BC kickstart. **No.** The split fixed land flooding: every build stopped at exactly 40 cards, and human BC learned 17-land decks. But no arm cleared Stage 2 Test 1's ~20% ceiling. Final scores were `16.9–24.7%` against human builds, and two independent frozen pilots agreed.

The cause is a single head. Basic-land allocation never trained in any of the six runs: its loss sat at `ln(5) = 1.609` from first cycle to last (`1.608–1.612` at the start, `1.609–1.610` at the end; lead chart), so every deck split its basics evenly across all five colors. A two-color deck therefore ran 6–7 on-color basics and 10–11 dead ones. Win-rate search then adapted to the broken mana base. It pushed decks toward 20 lands and four colors, which is why ExIt made the BC kickstart worse (`24.7% -> 20.8%`).

**Verdict: inconclusive on JEPA, keep the two-stage action space.** Under a uniform mana base, JEPA vs. win-rate-only is noise (`16.9%` vs `17.8%`; direct head-to-head split `46.7%` / `57.0%` across seeds). JEPA did train cleanly (`cos_sim 0.903`) at almost no throughput cost, and its unseen-`DFT` deck-belief representation stayed closest to the frozen pilot's (`4.049` vs `4.039` nats), though the seed ranges overlap `exit-winrate`'s, so that edge is suggestive only. Stage 2.2 should first repair basic allocation: attend only to selected spells, drop the `5!` WUBRG permutation on the unpermuted pretrained encoder, and require `stage2_basic_ce < 0.85` in a cheap BC smoke before renting a GPU. It should also add an explicit color-pair commitment to Stage 1, then rerun the three arms.

## Main Results

All six training runs (`3` arms × `2` seeds, matched `4.0` active GPU hours each on Colab, strictly disjoint training sets `FIN, SPM, SOS, HOB, TMT`, zero `MSH`) completed cleanly for **`~$4.50` settled** against the `$12.00` cap, with zero active rentals remaining. Evaluation ran at `$0` on local M4 Max MLX `bf16` (`18/18` `etude eval` tournaments = `1,152` paired games, plus `~24,384` paired games in the dual-referee suite across `32` identical held-out pools per set on `TLA`, `FDN`, and strictly unseen `DFT`, `4` paired legs/pool, and `100` unseen `DFT` E0 pools + `199` unseen Standard/Cube role cards).

### 1. Built Decks vs. 7-Win Human Builds (Dual Independent Referees)

Pure Phase-1 disjoint-5-set behavioral cloning (`bc-kickstart`) was the strongest checkpoint under **both** independent frozen pilots (`geo-fast u2500` and `tla-pure-rl-s91002`), confirming zero pilot overfitting and showing that Phase-2 ExIt degraded `bc-kickstart` by `-3.9 pp` (`geo-fast`) / `-3.7 pp` (`tla-pure-rl`). Greedy decoding beat `T=1.0` across every ExIt arm (`+2.2` to `+4.5 pp`), reversing Stage 2 Test 1's greedy collapse.

| Arm / Checkpoint | Greedy (`geo-fast`) TLA / FDN / DFT | Greedy (`geo-fast`) Mean | Greedy (`tla-pure-rl`) TLA / FDN / DFT | Greedy (`tla-pure-rl`) Mean | `T=1.0` (`geo-fast` / `tla-rl`) | `search-time` (`geo-fast` / `tla-rl`) |
| --- | --- | ---: | --- | ---: | ---: | ---: |
| `bc-kickstart` *(Phase 1 only, 2 seeds)* | `24.6% / 25.8% / 23.8%` | **`24.7%`** | `24.6% / 26.2% / 22.7%` | **`24.5%`** | `21.9% / 22.0%` | `18.5% / 17.4%` |
| `bc-exit` *(Arm 3, 2 seeds)* | `25.0% / 16.0% / 21.5%` | **`20.8%`** | `20.3% / 18.8% / 23.4%` | **`20.8%`** | `16.7% / 18.3%` | `19.5% / 22.3%` |
| `exit-winrate` *(Arm 1, 2 seeds)* | `19.1% / 15.2% / 19.1%` | **`17.8%`** | `14.8% / 18.8% / 25.0%` | **`19.5%`** | `14.7% / 13.5%` | `16.8% / 18.5%` |
| `exit-jepa` *(Arm 2, 2 seeds)* | `18.0% / 15.2% / 17.6%` | **`16.9%`** | `18.0% / 19.5% / 15.2%` | **`17.6%`** | `13.8% / 13.1%` | `19.6% / 17.4%` |

Per-seed greedy `geo-fast u2500` scores with paired 95% bootstrap intervals (`128` paired games/set/seed; `etude eval` 64-game greedy scores agreed closely: `bc-exit` `28.9% / 14.8% / 21.9%`, `exit-winrate` `14.8% / 17.2% / 18.8%`, `exit-jepa` `12.5% / 15.6% / 22.7%`):

| Checkpoint | TLA (`geo-fast`) | FDN (`geo-fast`) | Unseen DFT (`geo-fast`) | 3-Set Mean | TLA / FDN / DFT (`tla-pure-rl`) |
| --- | ---: | ---: | ---: | ---: | --- |
| `bc-exit@93001-bc-kickstart` | `25.8% [18.0, 33.6]` | `29.7% [22.7, 37.5]` | `22.7% [14.1, 32.0]` | `26.0%` | `21.9% / 23.4% / 21.1%` (`22.1%`) |
| `bc-exit@93002-bc-kickstart` | `23.4% [15.6, 32.0]` | `21.9% [14.8, 28.9]` | `25.0% [16.4, 33.6]` | `23.4%` | `27.3% / 28.9% / 24.2%` (`26.8%`) |
| `bc-exit@93001` | `28.9% [21.9, 36.7]` | `10.9% [5.5, 17.2]` | `18.8% [11.7, 26.6]` | `19.5%` | `24.2% / 20.3% / 24.2%` (`22.9%`) |
| `bc-exit@93002` | `21.1% [14.1, 28.9]` | `21.1% [14.8, 27.3]` | `24.2% [16.4, 32.8]` | `22.1%` | `16.4% / 17.2% / 22.7%` (`18.8%`) |
| `exit-winrate@93001` | `18.0% [10.9, 25.8]` | `18.0% [11.7, 24.2]` | `18.0% [11.7, 24.2]` | `18.0%` | `17.2% / 21.9% / 24.2%` (`21.1%`) |
| `exit-winrate@93002` | `20.3% [11.7, 29.7]` | `12.5% [6.2, 19.5]` | `20.3% [13.3, 27.3]` | `17.7%` | `12.5% / 15.6% / 25.8%` (`18.0%`) |
| `exit-jepa@93001` | `15.6% [8.6, 23.4]` | `17.2% [10.2, 25.0]` | `16.4% [9.4, 24.2]` | `16.4%` | `17.2% / 19.5% / 12.5%` (`16.4%`) |
| `exit-jepa@93002` | `20.3% [14.1, 27.3]` | `13.3% [7.8, 19.5]` | `18.8% [11.7, 26.6]` | `17.4%` | `18.8% / 19.5% / 18.0%` (`18.8%`) |

### 2. Direct Cross-Arm H2H, Search-Time Lift, and Held-Out `V_deck` Correlation

Direct head-to-head play on identical pools under `geo-fast u2500` showed noisy parity across the three ExIt arms, with `exit-jepa` vs `exit-winrate` splitting across the two seeds (`46.7%` vs `57.0%`). Three-round `V_deck`-guided local-swap search (`search-time` vs greedy `policy-only`) stayed near `50%` for all ExIt arms (`46.4–51.0%`), lifting `exit-jepa` modestly against humans on unseen `DFT` (`17.6% -> 23.8%` under `geo-fast`) while degrading `bc-exit@93002-bc-kickstart` (`34.1%` vs policy-only) because its `V_deck` head was untrained after Phase 1.

| Cross-Arm Greedy H2H (`geo-fast u2500`) | Seed `93001` (TLA / FDN / DFT) | Seed `93002` (TLA / FDN / DFT) | 2-Seed Mean |
| --- | --- | --- | ---: |
| `exit-jepa` vs `exit-winrate` | `48.4% / 48.8% / 43.0%` (`46.7%`) | `49.2% / 63.3% / 58.6%` (`57.0%`) | `51.9%` |
| `exit-jepa` vs `bc-exit` | `37.5% / 53.1% / 36.7%` (`42.4%`) | `53.1% / 51.6% / 47.7%` (`50.8%`) | `46.6%` |
| `exit-winrate` vs `bc-exit` | `43.8% / 46.1% / 53.1%` (`47.7%`) | `53.9% / 42.2% / 43.8%` (`46.6%`) | `47.1%` |

Held-out `V_deck` correlation (scored against realized win rates of `96` diverse probe decks per set vs 7-win human builds) varied widely across seeds and showed **no transfer gain from Deck-to-Board JEPA**, even though in-training `jepa/cos_sim` reached `0.903` (`jepa/loss = 0.187`) and in-training `v_deck/pair_acc` reached `0.62–0.70`:

| Checkpoint | Held-Out `V_deck` Pearson `r` (TLA / FDN / DFT) | Mean `r` | Mean Spearman `ρ` | Search vs. Policy H2H (3-Set Mean) |
| --- | --- | ---: | ---: | ---: |
| `bc-exit@93001` / `@93002` | `+0.187 / -0.106 / +0.000` · `+0.295 / +0.369 / +0.190` | `+0.156` | `+0.125` | `46.4%` / `49.7%` |
| `exit-winrate@93001` / `@93002` | `+0.210 / +0.203 / +0.240` · `-0.058 / +0.062 / -0.211` | `+0.074` | `+0.036` | `50.5%` / `46.4%` |
| `exit-jepa@93001` / `@93002` | `+0.170 / -0.008 / -0.074` · `-0.012 / -0.132 / -0.241` | `-0.050` | `-0.032` | `51.0%` / `49.5%` |
| `bc-kickstart` (`93001` / `93002`) | `+0.032 / +0.084 / +0.021` · `+0.167 / +0.121 / +0.075` | `+0.083` | `+0.040` | `48.4%` / `34.1%` |

### 3. Strictly Zero-Shot Representation Check (`DFT` E0 & Unseen Role Clustering)

None of the trained deckbuilders beat `frozen-rl-scene` (`geo-fast u2500`) on unseen `DFT` E0 deck belief or unseen Standard/Cube functional role clustering, though `exit-jepa` preserved `frozen-rl-scene`'s E0 representation most closely (`+0.010` nats vs `+0.034` for `exit-winrate` and `+0.073` for `bc-exit`; the `exit-jepa` and `exit-winrate` seed ranges overlap). All learned `CatalogTokens` encoders continued to beat `yardstick-21d` by `+29–32 pp` on unseen functional role Macro-F1 while `yardstick-21d` still led strictly unseen `DFT` E0 IWAE (`3.911` vs `4.039`).

| Representation | Unseen `DFT` E0 Mean IWAE (↓) | Basic / Nonbasic IWAE | Unseen Role Macro-F1 (↑) | Role Accuracy | Effective Rank |
| --- | ---: | ---: | ---: | ---: | ---: |
| `yardstick-21d` | **`3.911`** | `1.648 / 5.231` | `0.519` | `78.4%` | `8.4` |
| `frozen-rl-scene` (`geo-fast u2500`) | `4.039` | `1.753 / 5.368` | **`0.841`** | `85.9%` | `24.5` |
| `exit-jepa` *(2-seed mean)* | `4.049` (`4.056 / 4.041`) | `1.705 / 5.409` | `0.807` (`0.828 / 0.785`) | `84.2%` | `27.2` |
| `exit-winrate` *(2-seed mean)* | `4.073` (`4.050 / 4.095`) | `1.712 / 5.442` | `0.832` (`0.818 / 0.847`) | `84.2%` | `27.0` |
| `bc-exit` *(2-seed mean)* | `4.112` (`4.095 / 4.130`) | `1.628 / 5.555` | `0.812` (`0.794 / 0.830`) | `83.9%` | `29.8` |

## Behavior Changes and Root Cause

### What Worked: Stage 1 Eliminated Basic-Land Flooding
Separating Stage 1 nonbasic selection from Stage 2 basic-land allocation worked as designed on deck size and stopping:
- **`stop@40 = 100%`** across every checkpoint, mode, and set (zero illegal decks, zero 29–40-land greedy flooding).
- **Stage 1 BC learned realistic deck sizes cleanly:** `bc/stop_bce` dropped from `0.69` to `0.030` (`93001`) / `0.084` (`93002`), and `bc/stage1_ce` dropped from `3.20` to `2.48` / `2.64`. On held-out sets, `bc-kickstart` built exact **`17.0–17.2` lands** on `TLA`, `FDN`, and strictly unseen `DFT`.

### What Broke: Stage 2 Trapped at the `ln(5) = 1.609` Uniform Saddle Point
Training telemetry and direct checkpoint inspection revealed why every arm stayed near `17–25%`:

| Arm (2-Seed Mean) | Cycles / Arena Games | `distill/stage1_ce` | `distill/stop_bce` | **`distill/stage2_basic_ce`** | Greedy Lands (TLA/FDN/DFT) | Greedy Basics (TLA/FDN/DFT) | Greedy Spell Colors (TLA/FDN/DFT) |
| --- | --- | ---: | ---: | ---: | --- | --- | --- |
| `bc-kickstart` *(Phase 1)* | `4,000` BC steps | `2.56` | `0.057` | **`1.609`** | `17.1 / 17.1 / 17.1` | `16.0 / 15.6 / 15.9` | `3.86 / 3.11 / 3.48` |
| `bc-exit` *(Arm 3)* | `60` cyc / `12.9k` g | `2.63` | `0.326` | **`1.609`** | `20.2 / 20.3 / 20.3` | `19.2 / 19.1 / 19.1` | `4.08 / 3.38 / 3.52` |
| `exit-winrate` *(Arm 1)* | `108` cyc / `23.2k` g | `2.86` | `0.328` | **`1.610`** | `20.5 / 20.8 / 21.3` | `20.0 / 20.0 / 20.0` | `4.11 / 3.67 / 3.53` |
| `exit-jepa` *(Arm 2)* | `97` cyc / `20.9k` g | `2.88` | `0.345` | **`1.610`** | `20.2 / 20.7 / 20.7` | `20.0 / 20.0 / 20.0` | `4.11 / 3.80 / 3.61` |

1. **An even five-way basic split on every deck** (`(3, 3, 4, 4, 3)` at 17 basics, `(4, 4, 4, 4, 4)` at 20): `ln(5) = 1.6094`. Across all 6 runs — including 4,000 steps of human BC where true human builds are `[8, 0, 9, 0, 0]` — `stage2_basic_ce` never left `1.607–1.610`. On `bc-exit@93001-bc-kickstart`, `basic_logit` weights stayed at `std = 0.0026` (`8×` smaller than `card_logit`'s `0.0195`), emitting `basic_probs ≈ [0.199, 0.201, 0.201, 0.200, 0.200]` on every held-out `FDN` pool. Every 2-color or 3-color spell base was forced to play **6–7 on-color basics and 10–11 dead off-color basics**.
2. **Mechanism of the Stage 2 saddle point:** Three design choices interacted to lock `basic_logit` at zero:
   - **`5!` WUBRG permutation on an unpermuted pretrained encoder:** Under uniform `5! = 120` WUBRG permutations, every basic slot's marginal target probability is exact `1/5`, so first-order gradients on `basic_logit(basic_vec)` cancel to zero. Breaking symmetry requires 2nd-order cross-attention between permuted basic `AddMana` tokens and permuted nonbasic `ManaCost` tokens inside `CardRulesEncoder` (initialized from unpermuted `geo-fast u2500` and trained at `10×` lower `encoder_lr = 3e-5`). In a 30-step local diagnostic from `bc-kickstart` on 8 `FDN` decks, disabling WUBRG permutation (`use_perm=False`) reduced `stage2_basic_ce` **10× faster** (`1.6103 -> 1.5716` vs `1.6101 -> 1.6059` with `use_perm=True`).
   - **Unmasked full-pool attention in `forward_stage2_basics`:** Stage 2 passed `all_valid = cat(b_valid, nb_valid)` — attending each basic token over all `~45` pool cards (maindeck *and* sideboard together, whose aggregate color mix is nearly uniform!) rather than masking attention strictly to `in_deck_nb > 0`.
   - **`gain=0.01` init + `5:1` Stage 1 row imbalance:** Stage 1 produced `5` prefix rows per deck (`160` rows/batch) while Stage 2 produced `1` row (`32` rows/batch) with `basic_loss_weight = 1.0` and `AdamW(weight_decay=1e-2)` pulling tiny `0.01`-init `basic_logit` weights back toward zero.
3. **Why Phase-2 ExIt drifted to `20.0` basics and `3.5–4.2` colors:** Because every policy rollout received an even five-way basic split, 2-color 17-land builds suffered chronic color screw while 4-color 20-land builds cast more spells off a 5-color land base. Evolutionary selection therefore pushed `bc-exit` *up* from `17.1` lands / `3.1` colors (`bc-kickstart`) to `20.3` lands / `3.7` colors, and pinned `exit-winrate` and `exit-jepa` at `min_nonbasics = 20` (`20.0` basics on 100% of pools).
4. **Secondary Stage 1 bottleneck:** Even before ExIt drift, `bc-kickstart` averaged `3.11` spell colors on `FDN`, `3.48` on unseen `DFT`, and `3.86` on `TLA` (vs `~2.1–2.3` for 7-win human builds). Sequential card-by-card nonbasic selection without an explicit color-pair plan still drafts high-power off-color spells on unfamiliar sets.

## Recommendation and Next Steps (Stage 2.2)

- **Keep** the two-stage separation of nonbasic selection from basic-land allocation (`stop@40 = 100%`, zero flooding) as the base Limited builder architecture, still strictly internal (off `PUBLIC_MODULES`).
- **Keep Deck-to-Board JEPA off defaults (inconclusive):** Stage 2.1 did not give JEPA a fair test on deck strength because Stage 2's uniform basic-land saddle point capped every arm near `~17–25%`. Notably, `jepa/cos_sim` trained cleanly to `0.903` with almost zero throughput overhead (`47` vs `50` cycles/hr on G4) and preserved `frozen-rl-scene`'s unseen `DFT` E0 representation better than `exit-winrate` or `bc-exit`.
- **Stage 2.2 changes before spending another training dollar:**
  1. **Fix Stage 2 basic allocation and unit-test it:** Mask `forward_stage2_basics` attention strictly to selected nonbasics (`in_deck_nb > 0`), score each basic via explicit cross-attention / bilinear matching against selected nonbasics with standard `1.0` head init and `basic_loss_weight >= 5.0`, disable `5!` WUBRG permutation when fine-tuning from unpermuted `geo-fast` `CardRulesEncoder`, and add a fast 200-step BC unit/smoke gate requiring `stage2_basic_ce < 0.85` (well below `ln(5) = 1.609`) and `mana_pip_cosine > 0.90` on held-out pools before launching GPU runs.
  2. **Add Stage 1 color-pair commitment:** Condition Stage 1 nonbasic selection on an explicit learned color-subset / 2-color plan token so greedy builds commit to `2.0–2.4` spell colors instead of `3.1–3.9`.
  3. **Re-run the clean 3-arm A/B (`exit-winrate` vs `exit-jepa` vs `bc-exit`)** once Stage 2 breaks `stage2_basic_ce < 0.85` and `bc-kickstart` clears `>= 40%` vs 7-win humans.

## Revisit Triggers

- Stage 2.2 breaks `stage2_basic_ce < 0.85` and pushes `bc-kickstart` past `40%` vs 7-win humans -> re-test zero-human `exit-jepa` vs `exit-winrate` on the repaired action space to settle whether `T4/T6/T8` Deck-to-Board JEPA lifts `V_deck` and unseen `DFT` win rate.
- `CardRulesEncoder` is pretrained with `5!` WUBRG symmetry from scratch -> revisit `5!` WUBRG augmentation during deckbuilder training.
- PR #1267 (`4aa838`) lands `MSH` -> include `MSH` in held-out Limited deckbuilder evaluations.

---

## Appendix: Protocol, Operational Notes, and Receipts

### Pre-Committed Protocol
Frozen prior to launch at commit `31d5e31fed17`: hold the game pilot frozen at 9-set RL champion `big_scene_9set_jace_r2/jace-geometric-fast@40902` (`u2500-ema`, `sha256=d108602d...`), train `TwoStageCardSetModel` + `CardRulesEncoder` on strictly disjoint sets `FIN, SPM, SOS, HOB, TMT` (zero `TLA, FDN, DFT, EOE, TDM, ECL, MSH`) across 3 matched-compute arms (`exit-winrate`, `exit-jepa`, `bc-exit`) × 2 seeds (`93001`, `93002`) for `14,400 s` (`4.0` active GPU hours) each on Colab under a hard `$12.00` cap, and evaluate at `$0` on local M4 Max MLX `bf16` across `32` held-out pools/set (`TLA`, `FDN`, unseen `DFT`) under `geo-fast u2500` and `tla-pure-rl-s91002` plus zero-shot unseen `DFT` E0 and unseen Standard/Cube role clustering.

### Operational Notes
- **2026-12-27 (Colab capacity fallback):** Google Colab returned persistent HTTP 503 on `colab-g4-s8` and `colab-a100-s4` after an initial `~1.35h` G4 window (`colab-g4-s8-9b9dd0ccfd3d`, which ran `exit-winrate@93001/2` and `exit-jepa@93001` at `~47–50` cycles/hr). All 6 runs completed their matched `14,400 s` active clocks on the documented `colab-l4-4x-s2` fallback (`~18–24` cycles/hr, zero RunPod), saving and resuming cleanly via `resume_state.pt`.
- **2026-12-28 (`etude eval` receipt fix & `v2` tournament bump):** `BuilderEvalDeal` initially omitted `builder_size_bytes` (hardcoding `size_bytes=0`), failing R2 SHA/size verification on match 0 (`0` matches delivered). Committed `5b1947126e` (passing `ckpt.artifact.size_bytes`) and `d530b4d434` (bumping tournament names to `stage2-1-v2-*` / `stage2-1-builder-*-v2`), after which all `18/18` tournaments (`576/576` matches, `1,152` paired games) passed with `0` failures.

### Commit, Run ID, and Cost Receipts
- **Training revision:** `31d5e31fed17c2c7820a4868b982cb056aec2df3` (`eval_jobs` receipt fix: `d530b4d434`)
- **Total settled launcher cost (`etude limits`):** **`~$4.50` of `$12.00` committed** (`0` active rentals confirmed via `etude machines`)
- **Local M4 Max MLX evaluations (`etude eval` + `referees` + `rep-check`):** `$0.00` (`ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx`)

| Run Address | Etude Run ID | Status | Final Cycle | Active Time | Arena Games | Launcher Cost |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| `stage2_1_deckbuilder_jepa/exit-winrate@93001` | `f7d4612bd8b24e2998c31b6b25906aaf` | `succeeded` | `99` | `14,514 s` | `21,294` | `~$0.83` (`8.28 CU`) |
| `stage2_1_deckbuilder_jepa/exit-winrate@93002` | `1151ad0c90a24889b25d305bdb8428f0` | `succeeded` | `117` | `14,506 s` | `25,182` | `~$0.45` (`4.52 CU`) |
| `stage2_1_deckbuilder_jepa/exit-jepa@93001` | `6b8526638fdf447abef9bc414f25957a` | `succeeded` | `114` | `14,618 s` | `24,534` | `~$0.45` (`4.48 CU`) |
| `stage2_1_deckbuilder_jepa/exit-jepa@93002` | `2495d9be71e74e14800690bf09ecbf9d` | `succeeded` | `80` | `14,409 s` | `17,190` | `~$0.81` (`8.06 CU`) |
| `stage2_1_deckbuilder_jepa/bc-exit@93001` | `b80435ff718c483397055097f09f7c7d` | `succeeded` | `61` *(+4k BC)* | `14,532 s` | `13,176` | `~$0.81` (`8.06 CU`) |
| `stage2_1_deckbuilder_jepa/bc-exit@93002` | `57207b24d54243b980aa6fb88537b119` | `succeeded` | `58` *(+4k BC)* | `14,471 s` | `12,528` | `~$1.12` (`11.25 CU`) |
