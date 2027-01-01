# Stage 2.4: True 84-Card 6-Pack Sealed Circular MDLM Ladder (Zero-Human ExIt + Multi-Mode `latent-z`)

Can a deckbuilder keep several viable builds in mind and choose the strongest one? With the frozen geo-fast encoder, the four-mode plan assigned disjoint two-color builds to different modes on all six test pools. All four modes received targets. On a separate pool after one CPU search cycle, the four modes produced only three distinct decks. I recommend running the two-seed comparison to see whether search supplies enough alternatives and whether the critic picks stronger decks. The local checks passed at $0. Playing strength remains unknown.

## Experimental design

In [Stage 2.3](stage2_3_deckbuilder.md), a revisable 14D profile beat the one-way color plan on 41-card Draft pools. The latent plan mostly encoded color share and collapsed to one mode. A six-pack Sealed pool can support several two-color builds. We expect batch balance and a 20-cycle KL warmup to help the prior represent more than one build per pool.

All three arms train with ExIt and JEPA without human decklists. They share Stage 2.3’s token-only card encoder (`CatalogTokenConvAttn` and the geo-fast u2500 program encoder) and masked `Stage2BasicAllocator`. We will compare them on 96 held-out pools under both frozen referees, `geo-fast-u2500` and `tla-pure-rl-s91002`. Training on two targets per pool may hurt the profile and no-plan controls, so we will also compare each arm’s gap to its search winner.

| Arm | Underlying rung | Plan & multi-mode mechanism | Gen 0 candidates / pool | Eval `K=4` candidates |
| --- | --- | --- | ---: | --- |
| `sealed-circular-profile` *(Control)* | `mdlm-circular-profile` | Revisable 14D macro-profile + 5 live mana tokens | 8 | 1 greedy + 3 samples (`temp=0.85`) |
| `sealed-circular-latent-z-multimode` | `mdlm-circular-latent-z` | 16D CVAE `z_deck` + 4-mode MoG prior (`balance=0.50`, `repulsion=0.50`, `margin=1.0`, `kl_warmup=20` cycles) + live mana | 8 (`argmax pi` + 3 other prior means) | 4 prior means (`argmax pi` first) |
| `sealed-circular-no-plan` | `mdlm-circular-no-plan` | 4 early single-card unmasking steps + live mana | 8 | 1 greedy + 3 samples (`temp=0.85`) |

- **Sealed pools.** Deal six paper Play Boosters with `BoosterCollation` and validate all 84 cards with `Limited.of_boosters` before moving basics to the unlimited station. Training uses 100 pools per set from FIN, SPM, SOS, HOB and TMT (seeds 97000–97099). Primary scoring uses 32 each from TLA, FDN and DFT (98000–98031). EOE and TDM provide extra diagnostics. MSH stays out until PR #1267 lands.
- **Equal search compute and multimodal targets.** Each arm plays eight Gen 0 candidates per pool. Four policy builds join two remasks and two core builds. The controls sample at 0.75, 1.0 and 1.25 after the greedy build. Exploration draws from up to six viable two-color cores. With a seeded elite opponent, each pool gets 24, 18 and 12 games across the three generations, including duplicate builds.
- **Distillation.** Every arm also trains on the highest-scoring alternative with nonbasic Jaccard distance above 0.35 from the winner and mean payoff within 0.15 of the winner on the `[-1, 1]` scale. Each target gets its own margin weight. Only the winner enters the elite buffer.
- **Three readouts from four builds.** Candidate 0 is greedy. Each builder’s own `V_deck` picks `best-of-4` without games. Under each referee, `oracle-of-4` picks the best performer against Stage C on two selection deals with seats swapped. Ties go to the earliest candidate. Every reported matchup gets two fresh deals with seats swapped. Identical deck matchups reuse scores. Selection is noisy, so even the game-selected build can lose to greedy on the scoring deals.
- **Paired comparisons.** For each seed and referee, average the four scoring legs within a pool. Resample whole pools 2,000 times for 95% intervals on rates and within-pool differences. Compare each readout against Stage C and against the matching readout of each other arm. Because selection uses four games per candidate with ties to candidate 0, `oracle-of-4` minus greedy is a lower bound on the benefit of a broader choice; report the share of pools where the selected slot differs from candidate 0 alongside it. The difference from `best-of-4` tests how well the critic ranks those choices.
- **Stage C v1.** Frozen geo-fast plays 12 builds spanning up to eight two-color cores and splashes supported by mana fixing. Successive halving keeps 6, then 3, then 2 builds. Two refinement rounds try one- and two-card swaps and 16, 17 or 18 lands before the finalist playoff. Four shared deals with seats swapped give each entrant 16 games per halving round and each neighbor 8 per refinement round.
- **Budget and packing.** Each arm gets two seeds (96001 and 96002), four active hours per seed, a six-hour limit and $2.50 per run ($15 total). Each job requests 10 GiB VRAM, 12 GiB RAM and 4 vCPUs. Batch sizes are 12 for distillation, 32 for the critic and 64 for JEPA. Peak CUDA memory on Sealed pools remains unmeasured. Verify it on the first cycles before relying on two jobs per `vast-4090-s2`. The `colab-t4-s1` fallback runs one job with fp16, gradient scaling and checkpointing.

## CPU check on paired targets

Keep repulsion at 0.50 with a margin of 1.0 for the Sealed arm. Without it, seed 100 gave one mode only 1 of 12 targets. With it, both seeds met the usage and separation thresholds, though seed 100 separated one fewer pair. The median distance between same-pool posterior means, normalized by the square root of the latent dimension, was 1.57 and 1.67 with repulsion.

| Training seed | Repulsion weight | Assignments by mode at update 160 | Pools separated |
| --- | ---: | --- | ---: |
| 99 | 0 | 2, 2, 4, 4 | 6/6 |
| 99 | 0.50 | 3, 3, 2, 4 | 6/6 |
| 100 | 0 | 2, 1, 5, 4 | 6/6 |
| 100 | 0.50 | 3, 3, 2, 4 | 5/6 |

This small distillation check uses six SPM deals (99–104), each with a target from its deepest two-color core and another from a disjoint pair. Both settings use the log-space responsibility loss with balance weight 0.50. The width-64 builder and syntax branch trained for 160 updates with a frozen random width-32 program encoder. No search games were played. Whether modes yield stronger decks under ExIt remains open.

## Exploratory local checks

The offline smoke used a random width-32 CPU pilot. All three arms finished one ExIt cycle and reopened their checkpoints. On one TLA pool, profile and no-plan each produced four distinct decks. Latent produced three, with mean pairwise nonbasic Jaccard distance 0.296. The critic chose a different deck slot from greedy in every arm. The five FDN core builds exercised the latent probe. This panel is too small to rank the arms.

On M4 Max, the full latent builder and syntax branch trained on two disjoint targets per SPM pool with the frozen geo-fast program encoder. At update 160, posterior means assigned **4, 2, 4 and 2** targets to modes 0–3. The least used mode received 16.7% (minimum 10%). The two targets landed in different modes in **6/6 pools** (minimum 60%). This establishes that the model can separate known alternatives. Search may supply fewer or more similar targets.

Assignments and decoded decks answer different questions. The first CPU probe assigned all 12 targets to one mode despite marginal entropy of 1.273. Track both assignment counts and distinct decks during training. Treat entropy as diagnostic only.

## Planned scoring

`eval-sealed` reads the latest registered builder per arm and seed from Etude. `summary.json` records checkpoint digests and clocks, diversity, five-fold probes on held-out Stage C decks, and per-set and pooled intervals. Extra EOE and TDM rows stay outside the 96-pool primary estimate. Panels below 32 pools per primary set or checkpoints short of four hours are preliminary. Each referee, seed and set has a separate JSON file with candidate values, mode IDs, selected slots and pool scores. Treat Stage C as a search baseline wherever its interval against the rank-0 core includes 50% or falls below it.

The 96-pool reporting test used synthetic scores. Hosted training and dual-referee MLX scoring remain pending.

1. **Playing strength.** Report paired pool-bootstrap 95% intervals against Stage C and between arms for all three readouts (96 pools per seed and referee give roughly ±5 pp half-width, so smaller cross-seed differences are inconclusive). Show both seeds and both referees separately, including any disagreement.
2. **Mode quality and diversity.** Compare Gen 0 win rates (`exit/mode_score_{k}`), `exit/nonargmax_mode_win_share`, pairwise nonbasic Jaccard distance, unique-deck ratio, WUBRG TV spread, distinct primary color pairs and each arm’s greedy minus search-winner gap. Report held-out ridge `R²` on `z_deck` for WUBRG share, land count, MV curve, card types and creature share (`r2_creatures`).

## Strongest confounds

1. **Symmetric runner-up distillation cuts against unimodal controls.** With `distill_distinct_runnerup=True` in all three arms, `sealed-circular-profile` regresses its initial profile toward the mean of two builds and `sealed-circular-no-plan` receives blended BCE targets on the same pool. That tests the intended hypothesis (multi-modal pools need a multi-mode plan), but if `latent-z` wins narrowly we cannot separate representation gain from control degradation without a single-winner control (`~$2.50`). The per-arm greedy minus search-winner gap is the negative of `build/search_lift` in the Etude training curves.
2. **Shared pilot between ExIt search and Stage C v1 oracle.** Both in-loop ExIt search and the Stage C v1 oracle evaluate decks under `geo-fast u2500`. Scoring every arm and the oracle under the independent second referee (`tla-pure-rl-s91002`) guards against Goodharting; the summary reports each referee separately. The second referee trained on TLA. Neither referee’s exposure to FDN or DFT cards has been established here. The held-out split applies to deckbuilder training.
3. **Small-batch marginal balance bias.** The loss combines `KL(mean pi || U)` with `KL(U || mean responsibility)`. Computing mean responsibilities in log space preserves gradients for distant modes. With only 12 targets per batch, balancing these two marginals can indirectly flatten `pi(pool)`. We log per-pool `z_mode_entropy` alongside `z_mode_marginal_entropy` to detect whether an EMA marginal is needed.
4. **Distinct-but-weak prior modes.** Mean repulsion could push prior means `mu_p` into regions the decoder rarely sees from the posterior. Gen 0 logs `exit/mode_score_{k}` by prior component ID, even when its probability rank changes. Identical builds share their game results. Read these win rates alongside Jaccard distance and `exit/nonargmax_mode_win_share`, the fraction of pools where another mode strictly outscored the greedy mode.

## Revisit when

- The 6 training runs finish on `vast-4090-s2` (or `colab-t4-s1`) and local `$0` dual-referee MLX scoring completes — populate results tables, verdict, recommendation, and `experiments/ledger.tsv`.
- `sealed-circular-latent-z-multimode` beats `no-plan` or `profile` closely under symmetric runner-up distillation — run a `$2.50` single-winner `no-plan` control to separate multi-mode lift from bimodal-target degradation.
- Per-pool `z_mode_entropy` drifts near `ln 4` under `distill_batch_size=12` — switch the marginal balance target from per-batch mean to an EMA across steps.
- PR #1267 (`4aa838`) lands `MSH` — add `MSH` to the held-out Sealed evaluation sets.

---

## Appendix — Local verification on 2026-12-31

At `3bcdeb98ac`, 214 tests passed across the Sealed, Draft, package boundary, public API and experiment inventory checks. The public API matched its snapshot and Ruff passed on the Sealed experiment and tests. `etude check` declared six runs at $2.50 each. The only training input was the frozen geo-fast pilot. No rental or hosted job was started. Local spend was $0.

### Offline CPU smoke

Seed 96001 completed one ExIt cycle per arm. Each arm finished 54 games with zero caps or errors and 100% stop@40. The latent arm and no-plan each found one qualifying runner-up. Profile found none.

| Arm | Decisions | Search (s) | Learn (s) | Distillation loss | Critic MSE | JEPA loss |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Profile | 12,518 | 20.79 | 0.55 | 25.125 | 0.0228 | 1.520 |
| Latent | 13,929 | 23.05 | 0.54 | 27.338 | 0.1292 | 1.651 |
| No plan | 11,524 | 18.94 | 0.55 | 14.826 | 0.1286 | 1.420 |

The shortened Stage C search took 64 games (75.33 s). The smoke reopened all three registered builders and played 96 selection and scoring games (55.89 s) on one TLA pool. It produced all 19 comparisons across the three readouts, including Stage C against the top core. The latent probe returned finite results on five FDN builds. The Etude report step passed. Total wall time was 210.01 s with 5.04 GiB peak RSS.

<details>
<summary>SHA-256 of the CPU pilot and cycle-one builders</summary>

| Checkpoint | SHA-256 |
| --- | --- |
| Random pilot | `7eb872d7a7d1ea77e0406351714c89e5ae3370fef1c719da99e335488bf04be6` |
| Profile | `6d9898abf6a19bc0c0e1e5ee8a65dbbbc9de778032ee15596eafc3543cc6ed23` |
| Latent | `eacd5de9dcd6204e9fd384d8528c4c88710b36be5cf4797861c1d6034250476d` |
| No plan | `effb7cfed70f8c149cc5b77aec35a173ab6fdc1fa8c517930506698fcb4bc54d` |

</details>

### M4 Max sanity check

Seed 96001 ran with one worker and the host guard enabled. The Mac had 61 GiB available out of 128 GiB, leaving 49 GiB after the 12 GiB allowance against a 16 GiB reserve. No competing neural job was detected. The check took 19.61 s and recorded 1.58 GiB process peak RSS. The frozen geo-fast u2500 checkpoint matched SHA-256 `d108602d94f5f6b9b2a5a1763571e0a9b9e3a51d80c555762d178e8cdcfda9ca`.

| Arm | Updates | Seconds | Final distillation loss | Decks at 40 |
| --- | ---: | ---: | ---: | ---: |
| Profile | 4 | 2.96 | 20.653 | 24/24 |
| Latent | 160 | 12.38 | 9.576 | 24/24 |
| No plan | 4 | 1.05 | 11.551 | 24/24 |

All losses stayed finite. The unequal update counts make the losses unsuitable for comparing arms. Final latent balance loss was 0.098, repulsion was zero and minimum prior separation was 1.104 against a margin of 1.0. Per-pool entropy averaged 0.843 and marginal entropy was 1.347.

## Reproduction

Run the focused checks below, then follow the [Sealed commands](../README.md#zero-human-84-card-sealed-circular-mdlm-ladder) for the local gates, launch quote, oracle cache and scoring.

```sh
uv run python -m pytest \
  tests/training/test_stage2_4_sealed.py \
  tests/training/test_stage2_3_deckbuilder.py \
  tests/test_package_boundaries.py \
  tests/test_public_api_contract.py \
  tests/eval/test_experiment_files.py -q
```
