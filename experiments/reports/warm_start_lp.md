# Warm-start Learning-Progress curriculum and exploration reset over Set x Color x Archetype

**Exploratory.** Tests whether closed-loop Learning-Progress (LP) deck allocation over adaptive `(set, guild, macro-archetype)` cells — alone or paired with a targeted exploration reset — improves post-consolidation 9-set Limited playing strength over uniform continuation from a warm `W384L12_P6` Scene checkpoint (`big_scene_9set_jace_r2/flat-9set@40902` `u2500` EMA, 120.0M decisions).

## Design

- **Control:** `warm-uniform` continues from `flat-9set@40902` `u2500` EMA for `600` updates (`9.83M` exact-quota learner transitions) on the natural uniform 9-set mix (`1/9` per set, represented via the same 168 adaptive `(set, guild, macro-archetype)` cells with `proportional_weights`, `same_group_prob=0.0`, `same_family_prob=1.0`), using WSD LR re-warm (`25u` warmup to `5e-5`, plateau through `u400`, cosine decay `u401..600` to `1e-5`) and mature `tau = 0.00688` (`tau_power=0.0`).
- **Challengers (packed 4-wide on shared `colab-g4-s8`, seed `40902`, `$20.00` total cap <= `$25`):**
  1. `warm-lp-loss`: online per-cell `|EMA_fast(value_loss) - EMA_slow(value_loss)|` (`ema_fast=0.10`, `ema_slow=0.02`, `min_rows=32`, `warmup=10u`) mapped via z-scored softmax (`T=1.0`), `20%` equal-set/equal-cell exploration floor, and `4x` per-cell cap (`~2.38%`).
  2. `warm-lp-probe`: periodic `50u` lagged-self (`u - 100`) CRN micro-probe (`1` deal = `4` crossed within-set games per cell = `672` games/probe) weighting cells by `|winrate - 0.5|` (`probe_ema_alpha=0.50`, same floor and cap).
  3. `warm-lp-explore`: `warm-lp-loss` plus policy/value head shrink-and-perturb (`score.*`: `0.5/0.5`, doubling initial entropy `0.228 -> 0.464` at `96.7%` top-1 agreement; `value_node.*/value.*`: `0.7/0.3`, keeping `0.999` critic correlation and `0.202` value std), EMA anchor reset, and a `150u` cosine-faded `3.0x` `tau` pulse with `0.5x` `collection_kl`.
- **Matching clocks:** Exact `600` updates (`9.83M` decisions) across all four arms, with active wall/training seconds (including `time/lp_probe`) tracked to check whether `warm-lp-probe`'s probe overhead pays for itself.
- **Evaluation (`$0` local M4 Max MLX `bf16`, `ETUDE_EVAL_WORKERS=1`):** Held-out ladder (`16` deals/set) at `u0/u150/u300/u450`, plus `64` deals/set (`576` deals = `2,304` crossed games per endpoint and per pairwise H2H) at `u600` across all 9 sets (`FDN, VOW, FRA, TLA, FIN, TMT, MSH, HOB, SPM`) against `native-v4`, against the `u0` warm anchor, and across all six pairwise H2H matchups, plus per-archetype (`fast`/`slow`/`all` and guild) slice readouts. Note: `FIN`, `TMT`, and `HOB` have `100` playable held-out pools (`50` disjoint pairs), so deals `50..63` on those three sets use distinct shifted non-overlapping pairs `(2k, 2k+3)` with fresh deal seeds.
- **Strongest confounds:** Single training seed (`40902`) and single warm parent (`flat-9set@40902`); `warm-lp-explore` bundles head shrink-and-perturb, EMA reset, and temporary `tau`/`collection_kl` modulation together in one screen arm (an ablation splits them if `warm-lp-explore` wins).

<!-- etude:lp_allocation -->

## Results

All four arms completed `600` exact-quota updates (`9,830,400` learner transitions each) on attempt `1/8`, and all `288` local M4 Max MLX held-out evaluation runs (`10,080` deals = `40,320` games, `0` failed or invalid games) are complete and stored in `r2://manabot/jobs/warm_start_lp`. Full statistical analysis, per-set/per-archetype slices, and LP allocator diagnostics follow in `experiment-measure`.

Headline `u600` 9-set pooled scores (`64` deals/set = `2,304` games per arm/pair, `u0` ladder `16` deals/set = `576` games):

| Arm | `u0` vs `native-v4` | `u600` vs `native-v4` | `u600` vs `u0` anchor |
| --- | ---: | ---: | ---: |
| `warm-uniform` | `76.56%` | `78.15%` | `50.65%` |
| `warm-lp-probe` | — | `77.39%` | `50.22%` |
| `warm-lp-loss` | — | `77.26%` | `49.26%` |
| `warm-lp-explore` | `62.33%` | `77.17%` | `48.91%` |

Pairwise `u600` H2H (`64` deals/set = `2,304` games/pair, left-arm win rate):
- `warm-uniform` vs `warm-lp-probe`: `50.69%`
- `warm-uniform` vs `warm-lp-loss`: `49.70%`
- `warm-uniform` vs `warm-lp-explore`: `49.74%`
- `warm-lp-loss` vs `warm-lp-explore`: `50.35%`
- `warm-lp-loss` vs `warm-lp-probe`: `49.22%`
- `warm-lp-probe` vs `warm-lp-explore`: `49.52%`

## Run log & receipts

- **2026-12-15 (commit `da59b0c26c`):** Operational fix before launch — changed `vs-u0` evaluation seating in `experiments/warm_start_lp.py` from `Aligned` to `checkpoint_player(u0_checkpoint.ref)` so `u600` arms play against `warm-uniform@40902` `u0` instead of `u600`.
- **2026-12-16 (commit `53c5c18149`):** Operational fix for `server_request_refused` on launch — added `website/**` and `.lf/wave/coverage/research/**` to `.gitattributes` `export-ignore`, reducing `source_archive` from `38.09 MiB` to `24.96 MiB` base64.
- **2026-12-16 (commit `53c5c181491bd60e0348b27cea8d0a255fb29b2c`):** All four training runs ran packed on shared `colab-g4-s8-e070d67e31a5` (now ended; no orphan rentals), each succeeding on attempt `1/8` at exact `updates=600` (`9,830,400` learner transitions). Total settled launcher cost: **`~31.19 CU (~$3.12)`** (budget cap `$20.00` <= `$25.00`), plus **`$0.00`** for local M4 Max MLX evaluation.

| Run | Etude run ID | Status | Updates | Active train | Wall hours | Launcher cost |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| `warm_start_lp/warm-uniform@40902` | `33f3f7790901464eab490a0fd20acd43` | `done: succeeded` (`1/8`) | `600` | `4,707.7s` | `1.359h` | `~9.49 CU (~$0.95)` |
| `warm_start_lp/warm-lp-loss@40902` | `2e757981f5be4034b108f3c7380a1b81` | `done: succeeded` (`1/8`) | `600` | `4,751.8s` | `1.371h` | `~9.49 CU (~$0.95)` |
| `warm_start_lp/warm-lp-probe@40902` | `0441e20c88d44328b72cbe33a50196fd` | `done: succeeded` (`1/8`) | `600` | `4,339.8s` | `1.432h` | `~6.20 CU (~$0.62)` |
| `warm_start_lp/warm-lp-explore@40902` | `c3b524949bd941179c22f65bda718978` | `done: succeeded` (`1/8`) | `600` | `4,389.0s` | `1.267h` | `~6.01 CU (~$0.60)` |

- **Checkpoint & evaluation coverage (`r2://manabot/jobs/warm_start_lp`):**
  - Checkpoints: `20/20` policy checkpoints stored (`u0, u150, u300, u450, u600` across all 4 arms).
  - Evaluations (`ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx`, `bf16`, `$0.00` rental): `288/288` eval runs finished (`0` pending, `0` failed), `10,080/10,080` deals (`40,320` valid games, `80,640` seat plays, `0` errors/invalid games):
    - `native-v4` ladder (`16` deals/set): `162` runs, `2,592` deals (`10,368` games)
    - `native-v4` endpoint extra (`48` deals/set): `36` runs, `1,728` deals (`6,912` games)
    - `u600` vs `u0` anchor (`64` deals/set): `36` runs, `2,304` deals (`9,216` games)
    - `u600` pairwise H2H (`64` deals/set, all 6 pairs): `54` runs, `3,456` deals (`13,824` games)
  - `etude report experiments/warm_start_lp.py --source r2://manabot/jobs` verified clean ingestion and report build.
