# Warm-start Learning-Progress curriculum and exploration reset over Set x Color x Archetype

**Exploratory, single seed. Keep uniform 9-set sampling.** Steering continuation games toward "where the model is learning" did not help a consolidated 9-set Scene checkpoint, and neither did shaking its heads loose first. After 600 more updates (9.83M decisions) from `flat-9set` `u2500` EMA, the uniform control scored **78.15% `[76.52, 79.73]`** against `native-v4` across all nine sets. The three Learning-Progress (LP) arms scored **0.76–0.98 pp lower**. Every interval includes zero, and the LP arms trailed the control by **−0.88 pp `[−2.16, +0.42]`** on average. All six direct head-to-head pairings fell between **49.2% and 50.7%**. The run cost **~$3.12**.

The larger finding is that the control barely moved either. Uniform continuation scored **50.65% `[49.18, 52.13]`** against its own starting weights. With this much continuation, the checkpoint had no learning progress left for an allocator to find.

## What we asked

Starting from the warm 9-set `W384L12_P6` Scene checkpoint, we asked two questions:

- **Does closed-loop deck allocation beat uniform sampling?** The allocator sends more self-play to the `(set, guild, fast/slow)` cells where the model is improving. The 168 cells split each guild at median mana value once it has at least 150 decks. Seat 1 always draws an opponent from the same set. We tested two LP signals. `warm-lp-loss` uses the change in each cell's online value loss. `warm-lp-probe` uses each cell's score against the model's own weights from 100 updates earlier.
- **Is a consolidated checkpoint stuck in narrow habits?** `warm-lp-explore` adds an exploration reset to `warm-lp-loss`. It shrinks and perturbs the policy and value heads, resets the EMA, and runs a 150-update entropy pulse with softer KL damping.

All four arms ran exactly 600 updates on one shared Colab G4 with the same seed and warm parent. A warm learning-rate schedule raised the rate over 25 updates to `5e-5`, held it, and decayed it to `1e-5` after `u400`. The comparison used **64 held-out deals per set** (2,304 games per arm or pair) on all nine sets.

## Results

Win rates use whole-deal bootstrap intervals. Each interval resamples deals within each set and weights the nine sets equally. The 576 deals are paired across arms by common random numbers. All 40,320 evaluation games are counted, with no invalid or missing games.

| `u600` arm | vs `native-v4` | Δ vs `warm-uniform` (paired) | vs `u0` weights | Δ vs `warm-uniform` (paired) |
| --- | ---: | ---: | ---: | ---: |
| `warm-uniform` (control) | **78.15%** `[76.52, 79.73]` | — | **50.65%** `[49.18, 52.13]` | — |
| `warm-lp-probe` | 77.39% `[75.78, 78.95]` | −0.76 pp `[−2.28, +0.76]` | 50.22% `[48.83, 51.65]` | −0.43 pp `[−2.34, +1.43]` |
| `warm-lp-loss` | 77.26% `[75.65, 78.82]` | −0.89 pp `[−2.52, +0.74]` | 49.26% `[47.87, 50.61]` | −1.39 pp `[−3.30, +0.56]` |
| `warm-lp-explore` | 77.17% `[75.61, 78.73]` | −0.98 pp `[−2.54, +0.61]` | 48.91% `[47.44, 50.48]` | −1.74 pp `[−3.69, +0.17]` |

The direct `u600` head-to-head results below give the left arm's score over 2,304 games per pair. No pairing clears its interval.

| Pair | Left-arm score |
| --- | ---: |
| `warm-uniform` vs `warm-lp-probe` | 50.69% `[49.26, 52.13]` |
| `warm-uniform` vs `warm-lp-loss` | 49.70% `[48.26, 51.13]` |
| `warm-uniform` vs `warm-lp-explore` | 49.74% `[48.22, 51.26]` |
| `warm-lp-loss` vs `warm-lp-explore` | 50.35% `[48.87, 51.82]` |
| `warm-lp-loss` vs `warm-lp-probe` | 49.22% `[47.74, 50.74]` |
| `warm-lp-probe` vs `warm-lp-explore` | 49.52% `[47.96, 51.00]` |

Per-set scores against `native-v4` (64 deals per set) move by 3–6 pp from set to set without a consistent pattern. The largest gaps are `warm-lp-explore` on FDN at 68.8% against the control's 75.4%, and `warm-lp-probe` on MSH at 71.1% against 77.3%. All three LP arms scored higher than the control on FRA, and some LP arms scored higher on TMT and VOW. At 64 deals per set, one set's standard error is about 2.5 pp, so these gaps are within noise. The per-set curves below show the full ladder.

### What the allocator did

<!-- etude:lp_allocation -->

Both online LP arms settled at **~93–95 effective cells of 168** (weight-entropy ratio 0.94). The per-cell cap of 2.38% was binding at every update. The three LP arms gave sets similar mean shares from `u10` on. TMT got the least (8.4–9.2%), and FIN or FRA got the most (12.7–13.1%). The archetype mix stayed near 46% fast, 46% slow and 7–9% unsplit. The allocator neither starved small guilds nor found one region of the game to concentrate on. The archetype and set shares moved from update to update instead of building up anywhere.

The lagged probe explains why. `warm-lp-probe` scored itself against its weights from 100 updates earlier:

| Update | Score vs `u − 100` | Update | Score vs `u − 100` |
| ---: | ---: | ---: | ---: |
| 50 | 49.4% | 350 | 51.2% |
| 100 | 47.6% | 400 | 50.7% |
| 150 | 46.1% | 450 | 49.3% |
| 200 | 49.1% | 500 | 51.5% |
| 250 | 49.4% | 550 | 49.1% |
| 300 | 51.9% | 600 | 50.0% |

The probe's own mean stayed within about 2 pp of parity, apart from a dip during the learning-rate re-warm (`u100–150`, 46–48%). One probe deal per cell gives four games per cell, so each cell's `|winrate − 0.5|` was almost all sampling noise. The online value-loss signal rests on one update's rows per cell, about 100 decisions on average, so its per-cell EMA gaps are probably noise too. The allocator telemetry shows no stable preference that would argue otherwise. Both allocators were most likely steering by noise.

### Exploration reset

The shrink-and-perturb step did what it was built to do. Entropy at `u0` rose from 0.24 to 0.53, and `warm-lp-explore` `u0` dropped to **62.33%** against `native-v4`. That is **−14.24 pp `[−18.23, −10.24]`** paired against the untouched `u0`. The arm recovered fully by `u150` (75.5%, −0.52 pp `[−3.99, +2.78]` against `warm-uniform` `u150`). The entropy pulse faded back to the baseline of about 0.24 by `u150`. The arm then followed the other arms and ended 1 pp below the control. Its late entropy stayed slightly higher (0.257 against 0.231 for uniform from `u400` on). The reset gave the policy a chance to leave its habits, and training led it back to about the same policy.

### Gameplay

At `u600` against `native-v4`, all four arms play almost identically. Cast rates are 91.8–92.6%, block rates 56–58%, chump blocks 22.6–24.1% of blocks, and mean game length 19.4–19.6 turns. The only visible differences are small. `warm-lp-loss` declares more of its offered attackers (62.4% against 58.1–58.7%). Both online-loss LP arms miss slightly more land drops (lands played on 96.8–97.5% of turns that had one available, against 98.5–98.6%). Neither difference turned into score.

## Why it failed (best guess)

- **There was little learning progress to allocate.** At this budget the control gained only +1.82 pp `[−1.13, +4.60]` against `native-v4` on the 16-deal ladder, and it was even with its own `u0` weights in head-to-head play. In the TLA post-plateau study, pure-RL continuation needed 58M decisions to gain +4.14 pp from a mature checkpoint ([post_plateau_exit](post_plateau_exit.md)). This study used 9.8M, plus a learning-rate re-warm that briefly made the model worse. An allocator can only move progress that exists.
- **The cells were too fine for their signals.** 168 cells against 16k decisions per update and 4 probe games per cell leaves too little data per cell to tell progress from noise. The allocator behaved like a uniform sampler with extra noise, pinned against its 4x cap.
- **The consolidated checkpoint does not look trapped.** The reset raised entropy sharply, and training brought the policy straight back to the same strength. The checkpoint's narrow habits appear to be what the reward favors, not a local trap.

## Recommendation

- **Keep uniform 9-set sampling as the continuation default.** Leave `LpAllocatorConfig` and `ExplorationReset` opt-in with no recipe changes. Uniform sampling is cheaper, simpler, and at least as strong at its point estimate.
- **Keep the new seams.** Same-set cross-archetype pairing (`same_family_prob`), adaptive `(set, guild, archetype)` cells, and per-cell cohort telemetry are cheap. They give future curricula and slice readouts their vocabulary. The per-cell loss and score telemetry also showed that the signal was noise, which is worth checking first on any future curriculum.
- **Do not spend more seeds on this design.** The three LP arms all point slightly negative and no mechanism suggests a hidden win. Another seed would cost more than it could teach.

## Revisit when

- A continuation budget makes the uniform control clearly beat its own `u0` (≥ 53% head-to-head). Only then is there progress to allocate. The 6-hour TLA continuation reached that bar.
- An LP signal has enough data per cell to beat its noise. Examples are coarser cells (9 sets or about 30 guilds), at least 64 probe games per cell, or an allocator that pools evidence over several hundred updates.
- The curriculum runs before consolidation, during card-pool expansion when progress is large. [big_scene_9set_geometric_expansion](big_scene_9set_geometric_expansion.md) showed open-loop expansion moving strength there.

## Limits

- One training seed (`40902`) and one warm parent (`flat-9set@40902` `u2500` EMA). The negative point estimates for the LP arms could flip on another seed. A gain larger than about +0.7 pp against `native-v4` is unlikely.
- `native-v4` is close to saturation at 77–78%. Head-to-head and against-`u0` scores are the sensitive measures, and they agree.
- `warm-lp-explore` bundles head perturbation, EMA reset and the entropy/KL pulse, so this run does not separate the three.
- The four arms shared one G4, so their wall times reflect co-tenancy. `warm-lp-probe` took about 5% longer in wall time (1.43 h against 1.36 h) because of its 672-game probes.

<details>
<summary>Design details, run log and receipts</summary>

**Design.** The warm parent is `big_scene_9set_jace_r2/flat-9set@40902` `u2500` EMA (`sha256=6071541f…`, 120.0M decisions), loaded with fresh Adam. The control `warm-uniform` used proportional cell weights, `(1/9)·|cell|/|set|`, which is identical to flat 9-set sampling. The schedule was WSD: a 25-update warmup to `5e-5`, a plateau through `u400`, and cosine decay to `1e-5`, with `tau = 0.00688` (`tau_power=0`).

- **LP arms:** a 20% equal-set/equal-cell exploration floor, a 4x per-cell cap, and a z-scored softmax at `T=1`.
- **`warm-lp-loss`:** `|EMA_0.10 − EMA_0.02|` of per-cell `value_loss`, with `min_rows=32` and a 10-update warmup.
- **`warm-lp-probe`:** 1 crossed within-set deal per cell (672 games) every 50 updates against the `u − 100` EMA, with `probe_ema_alpha=0.5`.
- **`warm-lp-explore`:**
  - `score.*` heads: shrink 0.5, perturb 0.5.
  - `value_node.*` and `value.*` heads: shrink 0.7, perturb 0.3.
  - Other settings: EMA reset, a 3x `tau` pulse and 0.5x `collection_kl` over 150 updates with cosine fade.

**Evaluation.** Evaluation ran locally on an M4 Max with MLX `bf16` and `ETUDE_EVAL_WORKERS=1`. It used the held-out ladder at `u0/150/300/450` (16 deals per set) and 64 deals per set at `u600`. Those 64 deals were played against `native-v4`, against `warm-uniform` `u0`, and in all six head-to-head pairs. FIN, TMT and HOB have only 100 held-out pools. Their deals `50..63` use shifted non-overlapping pairs `(2k, 2k+3)` with fresh seeds.

**Run log.**
- 2026-12-15 (`da59b0c26c`): Before launch, `vs-u0` seating was fixed to target `warm-uniform@40902` `u0`.
- 2026-12-16 (`53c5c18149`): The launch failed with `server_request_refused`. Fixed by export-ignoring `website/**` and `.lf/wave/coverage/research/**`, which cut the source archive from 38.09 MiB to 24.96 MiB.
- 2026-12-16: All four runs succeeded on attempt 1/8 at exactly 600 updates (9,830,400 learner transitions), packed on `colab-g4-s8-e070d67e31a5`. The rental has ended. The launcher cost was **~31.19 CU (~$3.12)**, against a $20 cap. Evaluation cost $0.

| Run | Etude run ID | Active train | Wall hours | Launcher cost |
| --- | --- | ---: | ---: | ---: |
| `warm-uniform@40902` | `33f3f7790901464eab490a0fd20acd43` | 4,707.7 s | 1.359 h | ~$0.95 |
| `warm-lp-loss@40902` | `2e757981f5be4034b108f3c7380a1b81` | 4,751.8 s | 1.371 h | ~$0.95 |
| `warm-lp-probe@40902` | `0441e20c88d44328b72cbe33a50196fd` | 4,339.8 s | 1.432 h | ~$0.62 |
| `warm-lp-explore@40902` | `c3b524949bd941179c22f65bda718978` | 4,389.0 s | 1.267 h | ~$0.60 |

**Coverage.** `r2://manabot/jobs/warm_start_lp` holds 20/20 checkpoints and 288/288 eval runs. Those runs cover 10,080 deals and 40,320 games, with 0 failed or invalid. They break down as follows:
- `native-v4` ladder: 2,592 deals.
- `native-v4` endpoint extension: 1,728 deals.
- Against `u0`: 2,304 deals.
- Head-to-head: 3,456 deals.

</details>
