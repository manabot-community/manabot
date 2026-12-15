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

Pending `experiment-run` execution and local M4 Max MLX evaluation.
