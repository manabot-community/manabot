# Zero-Human-Data Search Deckbuilder v2 (`TLA`, `FDN`, Unseen `DFT`)

**Verdict: rejected.** Search v2 builds decks that beat v1's decks head to head but lose more often to human 7-win decks. Against the independent referee, v2 scored `37.0%` against human 7-win builds, compared with `44.3%` for the v1 decks re-scored on the same engine. The paired gap is `-7.3 pp [-12.8, -1.6]`. Under `geo-fast`, which also pilots the search, the two arms were level: `39.8%` vs `40.9%` (`-1.0 pp [-6.8, +4.7]`). In direct play, v2 beat v1 `51.0%` (`geo-fast`) and `55.7%` (`tla-pure-rl`). More search against the pool's own candidates bought wins against those candidates, not against humans. Keep v1 Stage C as the zero-human deckbuilder and ExIt teacher.

| Arm (96 pools, 384 crossed legs/arm/referee) | `geo-fast-u2500` vs humans | `tla-pure-rl-s91002` vs humans | Gap (`geo - tla`) |
| --- | --- | --- | --- |
| `random-2color-core` (Stage A floor) | `33.6% [29.2, 38.0]` | `34.1% [29.2, 39.1]` | `-0.5 pp` |
| `stage-c-v1` (354ce3 decks, re-scored) | `40.9% [36.5, 45.6]` | **`44.3% [39.6, 49.2]`** | `-3.4 pp` |
| `core-search-v2` (Stage B-v2) | `41.4% [36.2, 46.6]` | `36.5% [32.3, 40.6]` | `+4.9 pp [-0.3, +9.9]` |
| `swap-search-v2` (Stage C-v2) | `39.8% [35.2, 44.5]` | `37.0% [32.0, 41.9]` | `+2.9 pp [-2.9, +8.6]` |
| Direct H2H `swap-search-v2` vs `stage-c-v1` | `51.0% [46.1, 56.0]` | `55.7% [50.8, 60.9]` | — |

Brackets are 95% pool-block bootstrap intervals. All `3,840` scoring legs finished, so the denominators have no missing games.

## What we tried to learn

Stage 2.1B ([PR #1294](https://github.com/manabot-community/manabot/pull/1294), `354ce3`) built 40-card Limited decks with zero human decklists. It enumerated 2-color cores, ran CRN successive-halving tournaments among candidates from the same pool, and then ran 1-card local swaps. Every game was piloted by `geo-fast u2500`. That reached about `43%` against 7-win human builds on 96 held-out pools (`32 TLA`, `32 FDN`, `32` strictly unseen `DFT`). Its diagnostics named three defects, and v2 bundles a fix for each:

1. **Core stability.** The run raised Round-1 budgets from 4 to 12 games per candidate. It anchored rank-1 deepest-core candidates through Rounds 1–2, required at least two fixers for a splash, and needed a `+8 pp` margin to switch off the deepest core.
2. **Nonbasic lands.** The run fixed mana parsing for chosen-color, filter, and MDFC lands. It exposed mono, cycling, and utility lands to seeding and swaps, and counted them in the basic allocation.
3. **Curve and land count.** The run replaced the fixed `35/45/20`, 17-land quota with `aggro16`, `low17`, `balanced17`, and `value18` seeds. A second swap pass added `±1` land steps, curve shaves, and nonbasic toggles.

We expected v2 to remove `DFT` core drift, lift `TLA`, and move pooled play toward `47–50%` with a referee gap under 2 pp. None of that happened.

## What changed in the decks

The fixes did what they were built to do mechanically:

- **Core switching fell.** v2 left the deepest core on `3–25%` of pools by set, against `34–44%` for v1. Splashes almost disappeared, from 13 in v1 to 1 in v2.
- **More nonbasic lands.** `DFT` decks ran `1.56` nonbasic lands per deck, up from `1.03` in v1. Humans ran `2.06`. Mono and utility lands now appear in `TLA` and `DFT`.
- **Wider land counts and lower curves.** The v2 histogram moved from v1's `5/24/3` (16/17/18 lands, `TLA`) to `6/19/7`. In `FDN` it moved from `4/23/5` to `13/12/7`. Five-plus drops fell by `0.75–0.94` per deck in `TLA` and `DFT`. Across sets, `92` land-step swaps were accepted, about one per pool.

None of these changes moved v2 toward the humans' scores. Per set under `tla-pure-rl`, v1 beat v2 on every set: `TLA 40.6 → 31.2`, `FDN 47.7 → 40.6`, and `DFT 44.5 → 39.1`. Under `geo-fast`, v2 gained on `DFT` (`37.5 → 43.0`), roughly tied on `FDN` (`46.1 → 44.5`), and lost on `TLA` (`39.1 → 32.0`). `TLA` was the set the curve fix targeted, and it got worse under both referees.

## Why it failed

**The search objective is non-transitive with the goal.** Search scores a candidate by its record against other candidates from the same pool. Those are mostly 2-color, basic-heavy decks from the same card pool, piloted by the same network. v2 spent about 188 games per pool on that objective, against about 149 for v1, and it won that contest: `53.4% [49.5, 57.4]` head to head, averaged over both referees. Across pools, the head-to-head edge has almost no correlation with the vs-human change: `r = 0.20` under `geo-fast` and `-0.01` under `tla-pure-rl`. Beating v1 is simply a different skill from beating humans.

**The core-drift diagnosis was wrong.** On the 38 pools where v1 had switched off the deepest core, v2 usually stayed on it. Those pools did not improve vs humans: `36.8 → 34.9` (`geo`) and `43.4 → 38.8` (`tla`). v2 still won those pools head to head (`57–60%`). So v1's core switches were not noise that cost games against humans. The deepest core by card count is not the best core against a human deck.

**The land-step moves were mostly overfit.** The 28 v2 decks that ended at 16 lands came from pools where v1 scored well (`44.6% / 49.1%`). Those v2 decks fell to `37.5% / 36.6%`. Each one-land step was accepted on about a dozen games against mirror-like opponents, which is too few to separate a real gain from noise. Lean mana bases also pay off more against slow, clunky opponents, which the candidate mirrors are, than against tuned human decks.

**The pilot Goodhart got worse.** v1 sat at `-3.4 pp` (`geo - tla`), and v2 moved to `+2.9 pp` (Stage C) and `+4.9 pp` (Stage B). Under the pilot, v2 roughly ties v1. Under the independent referee, it trails. The extra search budget mostly bought decks that suit `geo-fast`'s play.

**Strongest confounds.** (1) The three fixes are bundled, so this run cannot clear any single one. The parser fix in Fix 2 is a correctness fix and is unlikely to be the cause. The anchoring margin and the land-step search are the likeliest. (2) Four legs per pool are noisy. The two referees' per-pool scores correlate only `0.30–0.34`, so per-set splits are suggestive. The pooled `tla-pure-rl` gap holds up to that noise, and so does the direction under both referees. (3) v1's own score moved between checkouts, from `42.7 / 43.0` in 354ce3 to `40.9 / 44.3` here. That is within noise and does not change the paired comparison, because both arms ran on this engine.

## Recommendation

- **Keep `354ce3` Stage C (v1) as the zero-human deckbuilder baseline and ExIt teacher.** Do not distill `.runs/search_deckbuilder_v2/stage_c_v2_exit_dataset.json`. It is a valid deck set (`96/96`, `stop@40 = 100%`), but it is weaker against humans under the independent referee.
- **Keep the mana-parsing fixes for chosen-color, filter, and MDFC lands** if v1 search is promoted to shared code. They are correctness fixes. The tests in `tests/test_deck_search_v2.py` cover them.
- **Change the objective before adding budget.** The next deckbuilder should score candidates against a fixed outside gauntlet: frozen decks from other pools of the same set, built without human input, plus a few archetype probes. It should also pilot with both referees or rotate pilots. Adding games against same-pool candidates will keep optimizing the wrong target.

## What would make us revisit

- A gauntlet-based or mixed-pilot fitness whose candidate ranking correlates with vs-human score on a held-out slice. That is the missing test: does the search objective rank decks the way humans do?
- A per-fix ablation, especially land steps off and anchoring off, if one fix is needed later on its own.
- A pilot that plays lean mana bases differently, for example a stronger or curve-aware policy. Revisit 16-land seeds with that pilot.

## Appendix: run details

<details>
<summary>Receipts, coverage, and cost</summary>

- **Revision:** `571c89de3354667110e2b08017e86d5f5396c76e`. Run locally on M4 Max MLX `bf16` with `ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx /usr/bin/time -l uv run --no-sync python -m experiments.search_deckbuilder_v2 run`. `training_jobs() == []`.
- **Cost:** `$0.00` cloud GPU. No RunPod or Colab launches.
- **Host:** `128.0 GiB` RAM with `77.19 GiB` available at launch and no concurrent MLX jobs. Wall time was `4986.14s` (`1h23m`). Peak RSS was `1.75 GiB`.
- **Search:** Stage B-v2 ran `9,408` games (`20.49 s/pool`; one failed game in `DFT`, none truncated). Stage C-v2 ran `8,028` games (`20.6 s/pool` incremental, `41.09 s/pool` cumulative; none failed).
- **Reference:** The `stage-c-v1` decks were loaded from the SHA-256 verified 354ce3 dataset (`fe5e01bc…38aa3`) and re-scored on this checkout.
- **Scoring:** `3,840 / 3,840` replay-verified legs. That is 4 arms × 2 referees × 384 legs vs humans, plus 2 referees × 384 head-to-head legs. Deal seeds were `93100` (`TLA`), `93200` (`FDN`), and `93300` (`DFT`).
- **Artifacts:** Stored in `.runs/search_deckbuilder_v2/`, untracked. `summary.json` SHA-256 is `9018e124…e2deb6`. `stage_c_v2_exit_dataset.json` SHA-256 is `042756a4…f45f`.

</details>

<details>
<summary>Per-set scores vs 7-win humans</summary>

| Set | Referee | Stage A | v1 | Stage B-v2 | Stage C-v2 | H2H v2 vs v1 |
| --- | --- | --- | --- | --- | --- | --- |
| `TLA` | `geo-fast` | `29.7` | `39.1` | `35.9` | `32.0` | `47.7` |
| `TLA` | `tla-pure-rl` | `28.9` | `40.6` | `35.2` | `31.2` | `52.3` |
| `FDN` | `geo-fast` | `35.2` | `46.1` | `43.8` | `44.5` | `53.9` |
| `FDN` | `tla-pure-rl` | `36.7` | `47.7` | `40.6` | `40.6` | `56.2` |
| `DFT` | `geo-fast` | `35.9` | `37.5` | `44.5` | `43.0` | `51.6` |
| `DFT` | `tla-pure-rl` | `36.7` | `44.5` | `33.6` | `39.1` | `58.6` |

Each cell covers 32 pools and 128 legs. Per-set 95% intervals are about `±8 pp`.

</details>
