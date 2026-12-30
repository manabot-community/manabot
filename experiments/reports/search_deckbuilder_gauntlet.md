# Cross-Pool Zero-Human Field Gauntlet + Dual-Pilot Search Deckbuilder (`TLA`, `FDN`, Unseen `DFT`)

**Verdict: rejected.** We tried to stop search from optimizing for the wrong thing. Instead of scoring candidate decks against each other in same-pool mirrors, we scored them against a fixed field of 20 zero-human decks built from other pools of the same set. We also tried splitting the search games between two pilots. Neither helped. Under the held-out referee (`tla-pure-rl-s91002`), the plain same-pool search from Stage 2.1B (`v1-same-pool`) still beat 7-win human decks most often: **`43.9%`**, against **`39.8%`** for gauntlet search and **`38.3%`** for dual-pilot gauntlet search (paired `-4.0` and `-5.6 pp`; both intervals graze zero). Under `geo-fast`, which piloted the search, the gauntlet arms looked slightly *better* than v1. So gauntlet fitness opened a `+2 pp` Goodhart gap instead of closing it.

The diagnostic gate overturns Stage 2.2B's diagnosis: same-pool candidate play was never the broken part. It ranked candidates at least as well as either gauntlet objective in every set (`ρ = +0.294` vs `+0.239` / `+0.256`), and it spent half as many games doing it. **Keep Stage 2.1B search (`v1-same-pool`) as the zero-human deckbuilder baseline and ExIt teacher.**

| Arm (96 pools, 384 crossed legs/arm/referee) | `geo-fast-u2500` vs humans | `tla-pure-rl-s91002` vs humans | Paired vs `v1` (`tla`) | Gap (`geo - tla`) |
| --- | --- | --- | --- | --- |
| `v1-same-pool` (`354ce3` decks, re-scored) | `39.8% [35.7, 44.0]` | **`43.9% [39.1, 48.7]`** | — | `-4.0 pp [-9.1, +0.9]` |
| `gauntlet-single-pilot` (`geo-fast` only) | `41.9% [36.5, 47.4]` | `39.8% [34.6, 45.3]` | `-4.0 pp [-11.3, +3.3]` | `+2.1 pp [-3.6, +8.1]` |
| `gauntlet-dual-pilot` (`geo-fast` + `flat-9set`) | `40.9% [36.5, 45.3]` | `38.3% [32.8, 43.5]` | `-5.6 pp [-12.5, +1.3]` | `+2.6 pp [-3.1, +8.3]` |
| Direct H2H `gauntlet-single` vs `v1-same-pool` | `47.4% [42.4, 52.3]` | `49.0% [44.0, 53.9]` | — | — |
| Direct H2H `gauntlet-dual` vs `v1-same-pool` | `47.1% [42.2, 52.1]` | `49.7% [44.5, 54.9]` | — | — |
| Direct H2H `gauntlet-dual` vs `gauntlet-single` | `52.1% [47.4, 56.8]` | `52.9% [48.4, 57.3]` | — | — |

Brackets are 95% pool-block bootstrap intervals. All `4,608 / 4,608` replay-verified scoring legs finished with zero failures.

## What we tried to learn

Stage 2.2B (`3ac482`, PR #1334) showed that bundled v2 search (`188` same-pool games/pool, rank-1 core anchoring, `16`/`18`-land steps) beat v1 `55.7%` head to head under `tla-pure-rl-s91002` while losing `-7.3 pp` vs 7-win humans (`37.0%` vs `44.3%`). That pointed to two hypotheses: (1) scoring candidates against same-pool mirrors might be misaligned with beating external human decks, and (2) piloting search with `geo-fast u2500` alone might widen pilot-specific Goodharting.

Here we stripped out v2's rejected rank-1 core anchoring and `16`/`18`-land steps, kept v1's clean 17-land 2-color core + 1-card swap space plus `3ac482`'s mana-parser fix, and replaced same-pool mirrors with a fixed **20-deck Zero-Human Cross-Pool Field Gauntlet** per set (built from disjoint `train` pools covering all 10 color pairs and balanced `aggro16`/`low17`/`balanced17`/`value18` curves, touching zero human decklists and zero held-out pools). At a matched `~163–165` games/pool budget, we compared single-pilot (`geo-fast u2500`) and exact 50/50 dual-pilot (`geo-fast u2500` + `flat-9set u2500`) gauntlet search against re-scored `v1-same-pool` on the identical 96 held-out pools (`32 TLA`, `32 FDN`, `32` strictly unseen `DFT`, deal seeds `93100/93200/93300`), keeping `tla-pure-rl-s91002` strictly held out.

## Diagnostic gate: does the cross-pool gauntlet rank decks the way humans do?

On `18` held-out pools (`6` per set, `216` initial 17-land candidates), we scored every candidate for 12 games under each objective (`same_pool_geo`, `gauntlet_single_geo`, `gauntlet_dual`) and against the pool's 7-win human build under strictly held-out `tla-pure-rl-s91002` (`7,776` games, `0` failed).

| Objective (18 pools × 12 candidates, 12 games/cand) | Within-pool Spearman `ρ` | Pooled-centered `ρ` | Top-1 vs human | Top-1 regret | Top-3 overlap |
| --- | --- | --- | --- | --- | --- |
| `vs-human` split-half reliability (6g vs 6g, reference) | `+0.159 [+0.006, +0.305]` | `+0.137 [-0.009, +0.274]` | — | — | — |
| **`same_pool_geo`** (72 games/pool) | **`+0.294 [+0.179, +0.412]`** | **`+0.305 [+0.188, +0.421]`** | **`42.1% [34.7, 49.5]`** | **`13.0 pp [7.4, 19.0]`** | **`37.0% [25.9, 48.1]`** |
| `gauntlet_single_geo` (144 games/pool) | `+0.239 [+0.051, +0.405]` | `+0.234 [+0.058, +0.391]` | `41.2% [34.3, 48.1]` | `13.9 pp [7.4, 20.4]` | `33.3% [20.4, 46.3]` |
| `gauntlet_dual` (144 games/pool) | `+0.256 [+0.083, +0.420]` | `+0.265 [+0.093, +0.432]` | `38.4% [31.0, 45.8]` | `16.7 pp [9.3, 24.5]` | `33.3% [20.4, 48.1]` |

Two findings cut against the Stage 2.2B diagnosis. The per-objective paired differences are not individually significant, so read them as "same-pool is not worse" rather than "same-pool is clearly better":

1. **Same-pool candidate play is positively correlated with vs-human strength.** `same_pool_geo` achieved `ρ = +0.294 [+0.179, +0.412]`—well above the 6-game vs-human split-half reliability (`+0.159`), so the signal is not just noise—and had the highest `ρ` in every set (`TLA +0.249` vs `+0.138/+0.182`; `FDN +0.185` vs `+0.158/+0.144`; `DFT +0.449` vs `+0.420/+0.441`). Paired within-pool `ρ` deltas (gauntlet minus same-pool) are `-0.056 [-0.216, +0.100]` for `gauntlet_single_geo` and `-0.038 [-0.188, +0.107]` for `gauntlet_dual`. Top-1 picks are a tie overall (`42.1%` vs `41.2%` / `38.4%`), and on `FDN` the gauntlet's top-1 was better (`45.8%` vs `38.9%`).
2. **Gauntlet scoring suffers from 2× lower observation efficiency and a compressed variance floor.** Every same-pool game scores *two* candidates simultaneously (`72` games/pool for `12` games/candidate), whereas every gauntlet game spends half its seats on a frozen opponent (`144` games/pool for the same `12` games/candidate). Even after giving the gauntlet 2× the simulation games in the diagnostic gate, candidate score variance against 6 fixed unsearched gauntlet decks sat almost exactly on the binomial sampling-noise floor (`var = 0.0206` single / `0.0214` dual vs `p(1-p)/12 ≈ 0.0206`), whereas `same_pool_geo` produced **2.15× higher within-pool variance** (`var = 0.0443`, `std = 0.211` vs `0.143`), which separated strong and weak pool cores much more sharply. Part of that spread is structural: in a mirror, one candidate's win is another's loss.

## What changed in the decks and why gauntlet + dual-pilot lost

The gauntlet arms built clean 40-card decks (`stop@40 = 100%`, `17.00` lands) and actually matched the human's main color pair *more* often than `v1-same-pool` (`70.8%` for both gauntlet arms vs `61.5%` for `v1`), with nearly identical spell overlap (`16.5/23` shared spells with humans vs `16.4/23` for `v1`). Yet both lost to `v1` under `tla-pure-rl-s91002` across sets (`FDN 49.2 → 45.3/46.9`, `DFT 46.5 → 38.3/39.1`, `TLA 35.9 → 35.9/28.9`). Four post-hoc contributors are likely (subgroup splits below are exploratory, not separately tested):

- **Noisy Stage C swaps against external opponents (`-6.8` to `-10.0 pp`).** Splitting the 164-game budget against external opponents left only `8` games per neighbor in Stage C (4 gauntlet opponents × 2 legs) with no direct head-to-head comparison against the parent. On pools where Stage C kept the Stage B winner, `gauntlet-single-pilot` tied `v1` under `tla-pure-rl` (`42.9%`, `+0.0 pp`, `n=28`). On pools where Stage C accepted a 1-card swap, both arms collapsed vs humans under `tla-pure-rl`: `38.6%` (`-6.8 pp` vs `v1`, `n=33`) for single-pilot and `33.6%` (`-10.0 pp` vs `v1`, `n=35`) for dual-pilot. On pools where Stage C's finalist playoff flipped to Stage B's runner-up (`n=35`), `gauntlet-single-pilot` gained `+10.0 pp` under `geo-fast` (`49.3%`) while losing `-4.6 pp` under `tla-pure-rl` (`38.6%`).
- **Dual-pilot from the same 9-set family did not decorrelate from `geo-fast`.** `geo-fast u2500` and `flat-9set u2500` share the same `W384L12_P6` 9-set architecture, seed (`40902`), and card pool, differing only in curriculum. Splitting the fixed budget 50/50 halved each pilot's sample count per gauntlet opponent, increasing Top-1 selection regret (`16.7 pp` vs `13.9 pp`) without shrinking `geo - tla` (`+2.6 pp` dual vs `+2.1 pp` single). Notably, even on the `55–58` pools where gauntlet search chose the *exact same 2-color core* as `v1`, both arms scored `+3.2/+3.4 pp` better under `geo-fast` and `-4.3/-9.5 pp` worse under `tla-pure-rl`.
- **Unsearched (0-game) curve-sampled gauntlet decks are softer than 7-win human builds.** Candidates won `45.0–45.8%` on average against the gauntlet in the diagnostic gate versus `31.9%` against 7-win human decks (`24.2%` on `TLA`). Scoring against unsearched curve-sampled decks does not punish synergy gaps or bomb deficits the way tuned 7-win lists do.
- **TLA nonbasic lands dropped by half (`1.00 → 0.41–0.50` vs human `1.59`).** `3ac482`'s `unconditional_colors` filter correctly marked `Rumble Arena` (`{T}: Add {C}; {1}, {T}: Add any color`) and `White Lotus Hideout` (`{T}: Add {C}`, Lesson/Shrine-restricted or `{1}`-filtered colored mana) as zero unconditional colored sources, which excluded them entirely from `TLA` builds (`0` copies vs `14` in `v1` and `8` in humans). In `TLA` Limited, colorless utility/filter lands are playable mana sinks that `select_fixing_lands` currently discards.

**Strongest confounds.** (1) The 96-pool paired intervals under `tla-pure-rl` (`-4.0 pp [-11.3, +3.3]` single, `-5.6 pp [-12.5, +1.3]` dual) still straddle zero individually because 4 legs/pool carry `~±6–7 pp` paired width, though both gauntlet arms point negative under `tla-pure-rl`, positive under `geo-fast`, and trail `same_pool_geo` on `ρ` in every set of the diagnostic gate. Each arm is a single search run, so search-seed variance is folded into the arm effect rather than measured separately. (2) Re-scoring `v1-same-pool` on this newer engine checkout moved it slightly from `40.9% / 44.3%` in `3ac482` to `39.8% / 43.9%` here; all paired deltas compare decks scored on this exact checkout. (3) The diagnostic gate evaluated 12-game vs-human outcomes (`18` pools), which leaves wide per-set correlation bands; pooled over `216` candidates same-pool still sits clearly above the split-half reference.

## Recommendation

- **Keep `354ce3` Stage C (`v1-same-pool`) as the zero-human deckbuilder baseline and ExIt teacher.** Do not switch to 0-game cross-pool gauntlet fitness, and do not distill `.runs/search_deckbuilder_gauntlet/{gauntlet_single,gauntlet_dual,winning}_exit_dataset.json` as replacements (`96/96` legal 40-card decks, but `-4.0` to `-5.6 pp` weaker vs humans under `tla-pure-rl`).
- **Stop treating same-pool fitness as broken.** The diagnostic gate shows `same_pool_geo` correlates positively with vs-human strength (`ρ = +0.294`, above the `+0.159` 6-game split-half reliability), with `2×` the candidate separation and `2×` the observations per game of an external field. Our best guess is that Stage 2.2B failed because of its bundled core anchoring and 16-land mirror steps, not because of same-pool evaluation.
- **Next deckbuilder step if pushing past `44%`:** keep same-pool Stage B core tournaments (where observation efficiency and signal-to-noise are highest), cut noisy low-sample Stage C swaps (or require direct head-to-head CRN swaps with higher game counts), and if piloting with two policies to reduce Goodharting, pair genuinely distinct architectures/training families (e.g. a 9-set Scene policy plus an independent-family policy) rather than two curriculum variants of the same `big_scene_9set_jace_r2` run.

## What would make us revisit

- **Stronger, iteratively searched zero-human gauntlet decks** (e.g., Stage C v1 decks from disjoint `train` pools rather than 0-game random curve cuts), tested first on the 18-pool diagnostic gate to verify whether within-pool `ρ` clears `same_pool_geo`'s `+0.294`.
- **Two genuinely decoupled pilots** (different architecture, training set, or independent RL lineage rather than two `big_scene_9set_jace_r2@40902` curricula) with enough budget per pilot to avoid dilution.
- **Exposing `TLA` utility/filter lands (`Rumble Arena`, `White Lotus Hideout`) as explicit swap/seed candidates** without miscounting them as unconditional colored sources in `allocate_basics`.

## Appendix: run details

<details>
<summary>Receipts, coverage, and cost</summary>

- **Revision:** `12b6d4b7bebbf552cb0a6ef08eec290440f60e1b`. Run locally on M4 Max MLX `bf16` with `ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx /usr/bin/time -l uv run --no-sync python -m experiments.search_deckbuilder_gauntlet run`. `training_jobs() == []`.
- **Cost:** `$0.00` cloud GPU. Zero RunPod or Colab launches; zero orphan rentals.
- **Host:** `128.0 GiB` RAM with `74.05 GiB` (`57.85%`) available at launch and zero competing MLX jobs. Total wall time was `13,099.52s` (`3h 38m 20s`). Peak RSS was `1.50 GiB` (`1,613,070,336` bytes).
- **Gauntlets:** `20` disjoint `train` pools per set (`TLA`, `FDN`, `DFT`), zero overlap with `held_out`, `10/10` color pairs, balanced `5 aggro16 / 5 low17 / 5 balanced17 / 5 value18`, zero human decklists read.
- **Search:**
  - `v1-same-pool`: loaded from SHA-256 verified `354ce3` dataset (`fe5e01bce5638b2b…92d38aa3`) and re-scored on this checkout.
  - `gauntlet-single-pilot`: `15,640` games (`162.92` games/pool, `4,123.28s` = `42.95 s/pool`, `1` failed game in `DFT`, `0` truncated).
  - `gauntlet-dual-pilot`: `15,800` games (`164.58` games/pool, `4,052.79s` = `42.22 s/pool`, exact 50/50 split `7,900` `geo-fast` / `7,900` `flat-9set`, `1` failed game in `DFT`, `0` truncated).
- **Diagnostic gate:** `18` held-out pools (`6/set × 12` candidates = `216` candidates), `7,776` games (`2,592/set`, `0` failed), `2,831.77s` total.
- **Scoring:** `4,608 / 4,608` replay-verified crossed legs (`0` failed): `3` arms × `2` referees × `384` legs vs 7-win humans + `3` H2H pairs × `2` referees × `384` legs. Deal seeds `93100` (`TLA`), `93200` (`FDN`), `93300` (`DFT`).
- **Artifacts:** Stored in `.runs/search_deckbuilder_gauntlet/` (untracked). `summary.json` SHA-256: `212647a7…625c72e1`. `gauntlet_single_exit_dataset.json` (and `winning_exit_dataset.json`) SHA-256: `56713564…1254330`. `gauntlet_dual_exit_dataset.json` SHA-256: `59a07dd5…304af0b`.

</details>

<details>
<summary>Per-set scores vs 7-win humans and direct H2H</summary>

| Set | Referee | `v1-same-pool` | `gauntlet-single` | `gauntlet-dual` | H2H `single` vs `v1` | H2H `dual` vs `v1` | H2H `dual` vs `single` |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `TLA` | `geo-fast` | `36.7` | `37.5` | `38.3` | `52.3` | `41.4` | `51.6` |
| `TLA` | `tla-pure-rl` | `35.9` | `35.9` | `28.9` | `52.3` | `52.3` | `52.3` |
| `FDN` | `geo-fast` | `43.8` | `43.8` | `42.2` | `44.5` | `50.8` | `53.1` |
| `FDN` | `tla-pure-rl` | `49.2` | `45.3` | `46.9` | `43.8` | `51.6` | `57.0` |
| `DFT` | `geo-fast` | `39.1` | `44.5` | `42.2` | `45.3` | `49.2` | `51.6` |
| `DFT` | `tla-pure-rl` | `46.5` | `38.3` | `39.1` | `50.8` | `45.3` | `49.2` |

Each cell covers `32` pools and `128 / 128` replay-verified legs. Per-set 95% intervals are about `±8 pp`.

</details>

<details>
<summary>Per-set diagnostic gate (6 held-out pools × 12 candidates per set)</summary>

| Set | Split-half `ρ` (6g vs 6g) | `same_pool_geo` `ρ` (Top-1) | `gauntlet_single_geo` `ρ` (Top-1) | `gauntlet_dual` `ρ` (Top-1) |
| --- | --- | --- | --- | --- |
| `TLA` | `+0.171 [-0.206, +0.525]` | **`+0.249`** (`33.3%`) | `+0.138` (`27.8%`) | `+0.182` (`26.4%`) |
| `FDN` | `+0.127 [-0.018, +0.264]` | **`+0.185`** (`38.9%`) | `+0.158` (`45.8%`) | `+0.144` (`40.3%`) |
| `DFT` | `+0.181 [-0.057, +0.389]` | **`+0.449`** (`54.2%`) | `+0.420` (`50.0%`) | `+0.441` (`48.6%`) |
| **Pooled (18 pools)** | **`+0.159 [+0.006, +0.305]`** | **`+0.294 [+0.179, +0.412]`** (`42.1%`) | `+0.239 [+0.051, +0.405]` (`41.2%`) | `+0.256 [+0.083, +0.420]` (`38.4%`) |

</details>
