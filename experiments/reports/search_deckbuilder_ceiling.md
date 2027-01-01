# Zero-Human-Data Search-Based Deckbuilder Ceiling (`TLA`, `FDN`, Unseen `DFT`)

Zero-human deck search gets to about 43% against 7-win human decks built from the same pools. That falls short of the 45–50% we hoped for. Most of the gain comes from one step that plays no games: build from the pool's deepest two colors instead of four-color soup. The search on top adds roughly 3 pp, and we can't separate that from noise.

| Stage C vs. 7-win humans | `geo-fast u2500` (search pilot) | `tla-pure-rl-s91002` (independent referee) |
| --- | ---: | ---: |
| Pooled, 96 pools | 42.7% [38.0, 47.4] | 43.0% [38.3, 47.4] |
| FDN | 46.9% | 52.3% |
| DFT (unseen) | 46.9% | 39.1% |
| TLA | 34.4% | 37.5% |

## Question

Pure 40-step RL deckbuilding stalled at about 20% against 7-win human builds in Stage 2 Test 1 (PR #1283), mostly by drafting four-color decks. We asked whether deck search with no human data could get past that and reach 45–50% against the 7-win human deck from the exact same pool. The search builds a deck in three steps: list the candidate color cores, run common-random-number (CRN) successive-halving tournaments between them, then refine with local card swaps and land counts. It plays every game under the frozen 9-set champion (`geo-fast u2500`). We tested it on `TLA` and `FDN`, plus `DFT`, which the champion never trained on.

## Main Results

- **Escaping four-color soup does most of the work.** Stage A picks the deepest legal 2-color core with no card-power signal and plays zero games. It scores 39.6% / 39.3% under the two pilots. The ~20% baseline comes from a different experiment (PR #1283, not on this branch). Treat the roughly 20 pp jump as approximate, not as a paired effect.
- **Search adds a little, and only clearly on FDN.** Stage C beats Stage A by +3.1 pp [-2.6, +8.9] under `geo-fast` and +3.7 pp [-2.6, +9.6] under the referee, pooled over 96 pools. Neither interval excludes zero. FDN accounts for most of the gain: +15.6 pp [+4.7, +26.6] under the referee. On DFT, Stage C scores below Stage A.
- **No detectable Goodharting at this precision.** Stage C scores about the same under the search pilot and the independent referee (gap -0.26 pp [-6.0, +5.5]). A gap of a few points would still fit inside that interval.
- **Early-horizon value pruning fails.** Stage D ranks candidates by the step-24 value estimate `V(s)` instead of full games. Those rankings barely track full-game results (Spearman 0.08–0.14). Stage D loses to Stage C by -6.5 pp [-12.2, -0.8] under the referee.

Coverage: 96 pools (32 per set, no `MSH`). Each stage was scored in 4 seat/play-draw legs per pool under each of the 2 pilots, for 3,072 games, all replay-verified, with 0 failed legs and `stop@40 = 100%`. Total cost was $0.00: everything ran locally on an M4 Max with MLX `bf16` in about 1.5 hours. Intervals are paired whole-pool 95% CIs. There is one deal seed per set, so pool-to-pool variance is the only uncertainty the intervals capture.

### Pooled Win Rate vs. Exact-Same-Pool 7-Win Human Builds (`96` pools, `384` legs/stage/referee)

| Stage | Search Mechanism | `geo-fast u2500` `[95% CI]` | `tla-pure-rl-s91002` `[95% CI]` | Goodhart Gap (`geo - tla`) | Wall / Pool (Cum.) | Games / Pool |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| **A** | `random-2color-core` (0-game floor) | `39.58%` `[34.64, 44.79]` | `39.32%` `[34.11, 44.53]` | `+0.26 pp` `[-5.21, +5.48]` | `0.0 s` (`0.0 s`) | `0` |
| **B** | `tournament-color-core` | `41.41%` `[36.72, 46.09]` | `40.36%` `[34.90, 45.84]` | `+1.04 pp` `[-4.95, +6.77]` | `17.0 s` (`17.0 s`) | `60` full |
| **C** | `core-plus-swap-search` | **`42.71%`** `[38.02, 47.40]` | **`42.97%`** `[38.28, 47.40]` | **`-0.26 pp`** `[-5.99, +5.47]` | `24.6 s` (`41.5 s`) | `89` full (`149` cum.) |
| **D** | `value-guided-core-search` (`max_steps=24`) | `40.36%` `[35.16, 45.57]` | `36.46%` `[32.03, 40.89]` | `+3.91 pp` `[-1.30, +9.11]` | `6.7 s` (`6.7 s`) | `91` trunc + `24` full |

Paired whole-pool stage lifts (`96` pools):
- **`C - A`:** `+3.12 pp` `[-2.60, +8.85]` (`geo-fast`), `+3.65 pp` `[-2.60, +9.64]` (`tla-pure-rl`).
- **`B - A`:** `+1.82 pp` `[-3.39, +6.77]` (`geo-fast`), `+1.04 pp` `[-5.47, +7.55]` (`tla-pure-rl`).
- **`C - B`:** `+1.30 pp` `[-3.91, +6.25]` (`geo-fast`), `+2.60 pp` `[-3.12, +8.33]` (`tla-pure-rl`).
- **`D - C`:** `-2.34 pp` `[-8.33, +3.65]` (`geo-fast`), **`-6.51 pp` `[-12.24, -0.78]`** (`tla-pure-rl`).

### Per-Set Breakdown (`32` pools/set, `128` legs/stage/referee)

| Set | Stage | `geo-fast u2500` `[95% CI]` | `tla-pure-rl-s91002` `[95% CI]` | Wall / Pool (Cum.) | Lands | Spell Colors (`req` / `all-pip`) | `<=2` / `3–4` / `5+` MV | Nonbasic Lands |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **TLA** | *Human 7-win* | — | — | — | `16.66` | `2.59` / `3.47` | `11.81 / 8.78 / 2.94` | `1.59` |
| **TLA** | A `random-2color-core` | `30.5%` `[22.7, 39.1]` | `37.5%` `[30.5, 44.5]` | `0.0 s` | `17.00` | `2.00` / `3.44` | `10.41 / 9.03 / 3.56` | `0.88` |
| **TLA** | B `tournament-color-core` | `36.7%` `[28.9, 45.3]` | `34.4%` `[26.6, 43.0]` | `21.5 s` | `17.00` | `2.19` / `3.53` | `10.25 / 8.75 / 4.00` | `0.97` |
| **TLA** | C `core-plus-swap-search` | `34.4%` `[27.3, 41.4]` | `37.5%` `[31.2, 43.8]` | `28.8 s` (`50.3 s`) | `16.94` | `2.28` / `3.56` | `10.25 / 8.94 / 3.88` | `1.00` |
| **TLA** | D `value-guided-core-search` | `35.2%` `[27.3, 43.0]` | `35.2%` `[27.3, 42.2]` | `8.3 s` | `17.00` | `2.28` / `3.50` | `9.91 / 9.59 / 3.50` | `0.84` |
| **FDN** | *Human 7-win* | — | — | — | `16.72` | `2.31` / `2.34` | `10.38 / 9.38 / 3.56` | `1.75` |
| **FDN** | A `random-2color-core` | `38.3%` `[28.9, 47.7]` | `36.7%` `[27.3, 46.1]` | `0.0 s` | `17.00` | `2.00` / `2.00` | `10.56 / 9.09 / 3.34` | `1.38` |
| **FDN** | B `tournament-color-core` | `42.2%` `[34.4, 50.0]` | `47.7%` `[36.7, 58.6]` | `12.7 s` | `17.00` | `2.19` / `2.19` | `9.88 / 9.78 / 3.34` | `1.25` |
| **FDN** | C `core-plus-swap-search` | **`46.9%`** `[39.8, 53.1]` | **`52.3%`** `[43.8, 60.9]` | `18.1 s` (`30.7 s`) | `17.03` | `2.12` / `2.12` | `10.03 / 9.72 / 3.22` | `1.34` |
| **FDN** | D `value-guided-core-search` | `40.6%` `[31.2, 50.0]` | `35.9%` `[28.1, 43.8]` | `5.4 s` | `17.06` | `2.38` / `2.38` | `9.69 / 9.91 / 3.34` | `1.62` |
| **DFT** | *Human 7-win* | — | — | — | `16.81` | `2.41` / `2.41` | `10.03 / 9.59 / 3.56` | `2.06` |
| **DFT** | A `random-2color-core` | **`50.0%`** `[42.2, 57.8]` | **`43.8%`** `[34.4, 53.1]` | `0.0 s` | `17.00` | `2.09` / `2.09` | `9.59 / 9.78 / 3.62` | `0.75` |
| **DFT** | B `tournament-color-core` | `45.3%` `[37.5, 53.1]` | `39.1%` `[29.7, 49.2]` | `16.8 s` | `17.00` | `2.31` / `2.31` | `9.53 / 9.88 / 3.59` | `0.88` |
| **DFT** | C `core-plus-swap-search` | `46.9%` `[37.5, 55.5]` | `39.1%` `[31.2, 46.9]` | `26.9 s` (`43.6 s`) | `17.03` | `2.31` / `2.31` | `9.22 / 9.94 / 3.81` | `1.03` |
| **DFT** | D `value-guided-core-search` | `45.3%` `[36.7, 53.9]` | `38.3%` `[31.2, 45.3]` | `6.3 s` | `17.00` | `2.38` / `2.38` | `9.50 / 9.84 / 3.66` | `0.97` |

*(Note: `all-pip` spell colors matches Stage 2 Test 1's pip-count definition, where hybrid cards like `{W/U}` contribute `0.5` pips to both colors—explaining why 2-color `TLA` decks show `2.00` required colors but `3.44` all-pip colors, matching humans at `3.47`.)*

## Behavior Changes and Causes

1. **Why escaping 4-color soup (`Stage A`) alone is worth roughly `+20 pp` (`~20% -> 39.5%`, unpaired across experiments).** Because 17Lands trophy pools (`~40.6` cards) were drafted by humans already leaning into two primary colors, the deepest 2-color core averages `30.3–32.2` castable spells and matches the 7-win human deck's exact 2-color pair on `89/96` pools (`32/32` `TLA`, `29/32` `FDN`, `28/32` `DFT`). Picking 23 random castable spells in that deepest pair plus 17 pip-aligned lands already shares `16.5/23` (`71.9%`) of the human nonlands and hits `0.97–0.98` mana-pip cosine. This points to Stage 2 Test 1's `~20%` stall being mostly a 4-color exploration trap rather than a ceiling on zero-human play evaluation; a paired rerun of the RL builder on these pools would confirm it.
2. **Why `FDN` surged to `46.9% / 52.3%` while unseen `DFT` dipped `-3.1 / -4.7 pp` from Stage A.** *(Post-hoc split; the subsets hold 10–22 pools, so read them as mechanism hints, not effects.)* Splitting pools by whether Stage C kept or switched away from the rank-1 (deepest) 2-color core isolates the exact mechanism:
   - **On `FDN` (in-distribution, combat-centric Limited):** Stage C gained on *both* subsets—`39.8% -> 45.5%` (`geo-fast`) / `39.8% -> 50.0%` (`tla-pure-rl`) when keeping the rank-1 core (`22/32` pools), and **`35.0% -> 50.0%` (`geo-fast`) / `30.0% -> 57.5%` (`tla-pure-rl`)** when switching cores (`10/32` pools). Paired `C - A` on `FDN` reached `+8.6 pp` `[-1.6, +18.8]` (`geo-fast`) and **`+15.6 pp` `[+4.7, +26.6]`** (`tla-pure-rl`), lifting creature count (`14.59 -> 14.97`, matching human `15.06`) and accepting `87` local swaps.
   - **On unseen `DFT` (zero-shot for `geo-fast`):** When Stage C kept the rank-1 core (`22/32` pools), it *improved* on both referees (`47.7% -> 48.9%` `geo-fast`, `39.8% -> 40.9%` `tla-pure-rl`). **The entire `DFT` drop came from the `10/32` pools where Stage B switched off the rank-1 core**, dropping from `55.0% -> 42.5%` (`geo-fast`) and `52.5% -> 35.0%` (`tla-pure-rl`). With only `4` games per candidate in Stage B Round 1 (`2` opponents × `2` legs) under a zero-shot pilot, binomial noise let shallow secondary cores and splashes (`4/32` Stage B splashes scored `31.2%` vs `47.3%` for 2-color) knock out the deepest core.
3. **Why `TLA` stayed at `34.4% / 37.5%`.** Two structural constraints in our candidate generator directly handicap `TLA` builds compared to 7-win humans:
   - **Mana curve:** 7-win `TLA` humans play a much lower, faster curve (`11.81` spells at `<=2` MV, only `2.94` at `5+` MV, `16.66` lands). Our curve-stratified seed targets `35% / 45% / 20%` (`8 / 10 / 5`), leaving Stage B/C stuck at `10.25` low-MV spells and **`3.88–4.00` clunky `5+` drops** (a full `+1` extra expensive card and `-1.6` early drops).
   - **Nonbasic utility/mono lands:** `_select_on_color_fixing_lands` only pulls dual/fixing lands (`>=2` active colors), so search builds play `0.88–1.03` nonbasic lands on `TLA`/`DFT` vs `1.59` (`TLA`) and `2.06` (`DFT`) for 7-win humans, leaving mono-color utility, cycling, and colorless nonbasic lands in the sideboard.
4. **Why early-horizon `V(s)` pre-filtering (`Stage D`, `max_steps=24`) failed.** Measuring within-pool rank correlation between Stage D's `max_steps=24` `V(s)` scores and Stage B's full-game tournament scores across all `12` shared candidates shows near-random ranking on every set:
   - `TLA`: `Spearman = 0.143`, `Pearson = 0.157`, `top1 = 25.0%`, `top3 overlap = 33.3%`.
   - `FDN`: `Spearman = 0.094`, `Pearson = 0.090`, `top1 = 3.1%`, `top3 overlap = 24.0%`.
   - `DFT`: `Spearman = 0.078`, `Pearson = 0.109`, `top1 = 12.5%`, `top3 overlap = 29.2%` *(chance `top3` overlap is `25.0%`)*.
   - At step `24` (~turn 2–3), `geo-fast`'s critic has almost no signal about full-game deck quality and rewards quirks of `geo-fast`'s early-game value head (e.g. selecting `7/32` splashes on `FDN` vs `1/32` in Stages B/C). It shows the largest search-pilot-minus-referee gap of any stage (`+3.91 pp` `[-1.30, +9.11]`, `40.36%` `geo-fast` vs `36.46%` `tla-pure-rl`; the interval includes zero) and dropping `-16.4 pp` `[-25.8, -7.0]` below Stage C on `FDN` under the external referee.

## Recommendation

1. **Keep `manabot.eval.deck_search` Stage C (`core-plus-swap-search`) and Stage A (`random-2color-core`) as internal zero-human baselines and ExIt teachers (`verdict="kept"`).** Zero-human search is roughly at parity with 7-win humans on in-distribution `FDN` (`46.9% / 52.3%`), shows no detectable Goodhart gap (`-0.26 pp` pooled), costs only `41.5 s`/pool, and produces a `96`-deck verified `stop@40 = 100%` Stage C ExIt dataset (`.runs/search_deckbuilder_ceiling/stage_c_exit_dataset.json`, `sha256=fe5e01bc...`) for Stage 2.x distillation at `$0.00` GPU cost.
2. **Reject `max_steps=24` early-horizon `V(s)` pre-filtering (`Stage D`, `verdict="rejected"`).** Full-game CRN outcomes are required until a calibrated midgame critic replaces `geo-fast`'s step-24 `V(s)`.
3. **Next fixes before scaling Stage C as an ExIt teacher.** Our best guess, not a measurement, is that together they push pooled Stage C toward 47–50%:
   - **Anchor the deepest 2-color core + raise Round-1 CRN budget:** Guarantee at least one deepest-core candidate survives Round 1 (or raise Round 1 from `4` to `8–12` games/candidate and restrict core-switching unless a rival core wins by a clear margin), eliminating the `-12.5 / -17.5 pp` unseen-`DFT` core-drift regressions.
   - **Expose nonbasic utility lands to search:** Let local-swap search swap nonbasic utility/cycling/mono lands from the pool into the land base instead of filtering only `>=2`-color fixing lands.
   - **Remove the rigid `35/45/20` high-MV quota in candidate seeding:** Include low-curve (`<=2` MV heavy, `16`-land) initial candidates alongside balanced cuts so fast formats like `TLA` do not start handicapped by `+1` extra 5+ drop.

## Revisit Triggers

- Re-run this exact 96-pool benchmark after adding (a) rank-1 core anchoring + deeper Round-1 CRN games, (b) nonbasic utility land swaps, and (c) low-curve `16`-land initial seeds.
- Re-test Stage D (`value-guided-core-search`) only with a calibrated midgame critic (e.g., `scene_value_calibration` HL-Gauss/WDL critic at `max_steps >= 64–96`) rather than `geo-fast` at `max_steps=24`.
- Compare Stage 2.1 neural builders (`1f4df5`) directly on these identical `96` pools and deal seeds (`93100/93200/93300`), and test distilling Stage C zero-human decks as a zero-human ExIt teacher.

## Appendix: Reproducibility, Run Receipts, and Operational Notes

- **Scored revision:** `317f33b769cdb416e7d867ed56afcb9e45824a00` (clean committed tree; zero code drift during execution).
- **Cost & hardware:** **`$0.00` GPU spend** (zero Etude cloud launches or rentals; `training_jobs() == []`). Ran locally on Apple M4 Max (`128 GiB` RAM, `78.5 GiB` available at start, peak RSS `1.89 GiB` / `2,025,897,984` bytes, `1h 30m 36s` wall clock, `MANABOT_EVAL_DEVICE=mlx`, `ETUDE_EVAL_WORKERS=1`, `bf16`).
- **Pinned checkpoints:**
  - Search pilot & Referee 1: `big_scene_9set_jace_r2/jace-geometric-fast@40902` `00002500-ema.safetensors` (`sha256=d108602d94f5f6b9b2a5a1763571e0a9b9e3a51d80c555762d178e8cdcfda9ca`).
  - Independent Referee 2: `post_plateau_exit/s91002-u1500-pure-rl@91002` `00003556-ema.safetensors` (`sha256=64adcc142c40acb48761df16b735be4737696fc2676eac5e497f4aaa2553fe67`).
- **Coverage:** `96/96` pools searched (`TLA=32`, `FDN=32`, `DFT=32`), `16,584` full + `8,692` truncated search games (`0` failed), `3,072/3,072` replay-verified evaluation legs (`384/384` per stage × `4` stages × `2` referees, `0` failed legs).
- **Saved local outputs (`.runs/search_deckbuilder_ceiling/`):**
  - `summary.json` (`sha256=7eb17d6cc4176ff528919dc03ab5edc170bdf2725db45b4d4d72695336ccb28b`).
  - `stage_c_exit_dataset.json` (`96` verified 40-card zero-human decks, `sha256=fe5e01bce5638b2b2b98f59f804c65d534922a07a92631114a40310c92d38aa3`).
- **Commands:**
  - Smoke (`2` TLA pools, `49.6s`, peak RSS `1.41 GiB`): `ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx /usr/bin/time -l uv run --no-sync python -m experiments.search_deckbuilder_ceiling smoke`
  - Full sprint (`96` pools, `1h 30m 36s`): `ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx /usr/bin/time -l uv run --no-sync python -m experiments.search_deckbuilder_ceiling run --allow-busy`
- **Operational notes:**
  - **2026-12-26:** Passed `--allow-busy` strictly because `check_mlx_host_safety()`'s `pgrep -fl` matched an idle `agy` CLI process whose prompt text contained `"python"` and `"etude eval"`; confirmed zero concurrent Python MLX/eval processes via `ps aux` and `78.5 GiB` free RAM before launch. Tightened the `pgrep` filter and updated `eval_jobs()` `max_usd` (`0.00 -> 0.01`, required by `etude check`) post-run without re-running scoring.
