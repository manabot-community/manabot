# Stage 2.4: True 84-Card 6-Pack Sealed Circular MDLM Ladder (Zero-Human ExIt + Multi-Mode `latent-z`)

Can a deckbuilder keep several viable builds in mind and choose the strongest one? On six Sealed pools, a four-mode latent plan assigned disjoint two-color builds to different modes in 6 of 6 pools for one seed and 5 of 6 for the other. That supports trying the plan on search winners. Playing strength remains unknown. No GPU training or full dual-referee evaluation has run, and spending is $0.00.

## Question & pre-run commitment

In [Stage 2.3](stage2_3_deckbuilder.md), a revisable 14D macro-profile (`mdlm-circular-profile`) beat the one-way 26-way waterfall control on 41-card Draft pools, while the 4-mode latent plan (`mdlm-circular-latent-z`) collapsed onto a single prior mode (`z_mode_entropy = 4.2e-5`) and encoded only WUBRG color share. True 84-card 6-pack Sealed pools support 5–6 viable archetypes per pool, giving a multi-mode latent plan real structural ambiguity to represent.

**Commitment:** Starting from 100% zero-human ExIt + JEPA training on authentic 84-card 6-pack Play Booster Sealed pools (`FIN, SPM, SOS, HOB, TMT`; zero 17Lands human corpora, zero `MSH`), we compare `sealed-circular-latent-z-multimode` against `sealed-circular-profile` and `sealed-circular-no-plan` (3 arms × 2 seeds `96001, 96002`, hard `$15.00` cap on `vast-4090-s2` or `colab-t4-s1`). We score every arm locally at `$0` on 96 strictly unseen held-out Sealed pools (`32 TLA`, `32 FDN`, `32 DFT`; extended diagnostics on `EOE, TDM`) against a deterministic 84-card Sealed Stage C v1 search oracle and in all-pairs head-to-head under both independent frozen referees (`geo-fast-u2500` and `tla-pure-rl-s91002`, 4 crossed play/draw legs per pool), across three compute-matched readouts (`greedy`, `best-of-4 (V_deck)`, and `oracle-of-4`). The strongest confound is that symmetric distinct-runner-up distillation (`distill_distinct_runnerup=True`) feeds bimodal targets on the same pool to all three arms, which may degrade the unimodal `profile` and `no-plan` controls.

We expect batch balance and a 20-cycle KL warmup to help the prior represent different builds from the same pool. After scoring, we will weigh paired effects under both referees, the gap to the search baseline, per-mode win rates, and confounds.

## Experimental design

All three arms reuse Stage 2.3's `CatalogTokens`-only backbone (`CatalogTokenConvAttn` + `geo-fast u2500` `CardRulesEncoder`, zero card IDs at inference) and strictly masked `Stage2BasicAllocator` (`stop@40 = 100%`), mapped onto the existing circular rungs (`mdlm-circular-profile`, `mdlm-circular-latent-z`, `mdlm-circular-no-plan`):

| Arm | Underlying rung | Plan & multi-mode mechanism | Gen 0 candidates / pool | Eval `K=4` candidates |
| --- | --- | --- | ---: | --- |
| `sealed-circular-profile` *(Control)* | `mdlm-circular-profile` | Revisable 14D macro-profile + 5 live mana tokens | 8 | 1 greedy + 3 samples (`temp=0.85`) |
| `sealed-circular-latent-z-multimode` | `mdlm-circular-latent-z` | 16D CVAE `z_deck` + 4-mode MoG prior (`balance=0.50`, `repulsion=0.50`, `margin=1.0`, `kl_warmup=20` cycles) + live mana | 8 (`argmax pi` + 3 other prior means) | 4 prior means (`argmax pi` first) |
| `sealed-circular-no-plan` | `mdlm-circular-no-plan` | No plan head; 4 early 1-by-1 unmasking steps + live mana | 8 | 1 greedy + 3 samples (`temp=0.85`) |

- **Authentic 84-card Sealed pools (zero human data):** 100 training pools per set (seeds 97000–97099) and 32 primary evaluation pools per set (98000–98031) dealt once via `managym.format.BoosterCollation.of_set(code, arena=False).open_sealed(seed, packs=6)` and validated by `Limited.of_boosters([code])` (exact 84 cards, `~78–83` nonbasics with basics stripped into the unlimited basic station, `0` unsupported cards). Disjoint splits: `FIN, SPM, SOS, HOB, TMT` for training; `TLA, FDN, DFT` for primary scoring (`32` pools/set = `96` pools); `EOE, TDM` for extended diagnostics. `MSH` is excluded until PR #1267 lands.
- **Equal search compute and multimodal targets.** Each arm plays eight Gen 0 candidates per pool. Four policy builds join two remasks and two core builds. The controls sample at 0.75, 1.0 and 1.25 after the greedy build. Exploration draws from up to six viable two-color cores. With a seeded elite opponent, each pool gets 24, 18 and 12 games across the three generations, including duplicate builds.
- **Distillation.** Every arm also trains on the highest-scoring alternative with nonbasic Jaccard distance above 0.35 from the winner and mean payoff within 0.15 of the winner on the `[-1, 1]` scale. Each target gets its own margin weight. Only the winner enters the elite buffer.
- **Three readouts from four builds.** Candidate 0 is greedy. Each builder’s own `V_deck` picks `best-of-4` without games. Under each referee, `oracle-of-4` picks the best performer against Stage C on two selection deals with seats swapped. Ties go to the earliest candidate. Every reported matchup gets two fresh deals with seats swapped. Identical deck matchups reuse scores. Selection is noisy, so even the game-selected build can lose to greedy on the scoring deals.
- **Paired comparisons.** For each seed and referee, average the four scoring legs within a pool. Resample whole pools 2,000 times for 95% intervals on rates and within-pool differences. Compare each readout against Stage C and against the matching readout of each other arm. The difference between `oracle-of-4` and greedy estimates the benefit of a broader choice. The difference from `best-of-4` tests how well the critic ranks those choices.
- **84-card Sealed Stage C v1 oracle:** Deterministic per-set search baseline built locally at `$0` under frozen `geo-fast u2500`: Stage B generates 12 builds spanning up to eight viable two-color cores plus fixing-supported splashes and runs a CRN successive-halving tournament (`12 -> 6 -> 3 -> top-2 elites`), followed by Stage C's 2 rounds of CRN local refinement (1–2 card swaps + 16/17/18 land adjustments) and a finalist playoff. Each halving or refinement matchup uses four shared deals with seats swapped. That gives each entrant 16 games per halving round and each neighbor 8 games per refinement round. We will compare the winner against the rank-0 two-color core on the same held-out panel with paired confidence intervals. If it fails to beat that core, we will call it a search baseline.
- **Budget & packing:** 6 runs (`3` arms × `2` seeds `96001, 96002`), `active_seconds=14_400` (`4.0h`), `max_hours=6.0`, `max_usd=$2.50` (`$15.00` hard cap). Declares `Resources(vram_gb=10, ram_gb=12, vcpus=4)` with bounded backward batches (`distill_batch_size=12`, `v_deck_batch_size=32`, `jepa_batch_size=64`) to stay under ~5 GiB peak VRAM and pack 2-wide on `vast-4090-s2` (or 1-wide fallback on `colab-t4-s1` with `fp16` + `GradScaler` + gradient checkpointing).

## CPU check on paired targets

Keep repulsion at 0.50 with a margin of 1.0 for the Sealed arm. Without it, seed 100 gave one mode only 1 of 12 targets. With it, both seeds met the usage and separation thresholds, though seed 100 separated one fewer pair. The median distance between same-pool posterior means, normalized by the square root of the latent dimension, was 1.57 and 1.67 with repulsion.

| Training seed | Repulsion weight | Assignments by mode at update 160 | Pools separated |
| --- | ---: | --- | ---: |
| 99 | 0 | 2, 2, 4, 4 | 6/6 |
| 99 | 0.50 | 3, 3, 2, 4 | 6/6 |
| 100 | 0 | 2, 1, 5, 4 | 6/6 |
| 100 | 0.50 | 3, 3, 2, 4 | 5/6 |

This small distillation check uses six SPM deals (99–104), each with a target from its deepest two-color core and another from a disjoint pair. Both settings use the log-space responsibility loss with balance weight 0.50. The width-64 builder and syntax branch trained for 160 updates with a frozen random width-32 program encoder. No search games were played. Whether modes yield stronger decks under ExIt remains open.

## Reading the local checks

The offline smoke uses a random width-32 CPU pilot, one ExIt cycle per arm, one TLA game pool, a shortened search and five FDN core builds for the probe. The MPS gate replays the six paired SPM targets above with the actual frozen geo-fast program encoder. It updates the syntax branch and full builder for 160 steps on the latent arm and four steps per control. It measures posterior assignments once at the final weights and decodes four candidates per pool. This tests whether the model can separate known alternatives. Search may yield less distinct targets.

`eval-sealed` reads the latest registered builder per arm and seed from Etude. `summary.json` records checkpoint digests and clocks, diversity, five-fold probes on held-out Stage C decks, and per-set and pooled intervals. Extra EOE and TDM rows stay outside the 96-pool primary estimate. Panels below 32 pools per primary set or checkpoints short of four hours are preliminary. Each referee, seed and set has a separate JSON file with candidate values, mode IDs, selected slots and pool scores. Treat Stage C as a search baseline wherever its interval against the rank-0 core includes 50% or falls below it.

## Planned readouts & pre-launch gates

Results tables will be populated after the local verification gates (`smoke`, `mps-sanity`), GPU training runs, and local `$0` dual-referee MLX evaluations complete:

1. **Pre-launch local gates (`$0`):** Offline test suite, `etude check`, full CPU `smoke`, and M4 Max `mps-sanity` (`stop@40 = 100%`, finite losses, and on `sealed-circular-latent-z-multimode`, at least 10% of posterior-mean assignments in each mode and different modes for the two targets in at least 60% of pools with two distinct distilled targets). Both entropy measures are diagnostic only. The first CPU probe assigned all 12 targets to one mode despite a marginal entropy of 1.273.
2. **Dual-referee win rates vs. Stage C v1 oracle & all-pairs H2H (`96` unseen pools × `2` seeds):** Paired pool-bootstrap 95% CIs across `greedy`, `best-of-4 (V_deck)`, and `oracle-of-4` under `geo-fast-u2500` and `tla-pure-rl-s91002` (reporting each referee explicitly alongside any disagreement).
3. **Mode quality, diversity, and latent `R²` probes:** Per-mode Gen 0 win rates (`exit/mode_score_{k}`), `exit/nonargmax_mode_win_share`, pairwise nonbasic Jaccard distance, unique-deck ratio, WUBRG TV spread, distinct primary color pairs, per-arm `greedy - search winner` gap, and held-out ridge `R²` on `z_deck` for WUBRG share, land count, MV curve, card types, and creature share (`r2_creatures`).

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

## Appendix: Pre-Launch & Scoring Commands

<details>
<summary>Exact verification, launch, oracle-build, and local MLX scoring commands</summary>

```sh
# 1. Offline tests, declaration check, and full CPU smoke
uv run python -m pytest \
  tests/test_stage2_4_sealed.py \
  tests/test_stage2_3_deckbuilder.py \
  tests/test_package_boundaries.py \
  tests/test_public_api_contract.py \
  tests/eval/test_experiment_files.py -q
uv run etude check experiments/stage2_4_sealed.py
uv run python -m experiments.stage2_4_sealed smoke

# 2. $0 local M4 Max MPS sanity gate (enforces >=1/8 free RAM & zero busy MLX/MPS processes)
doppler run -p loopflow -c prd -- uv run python -m experiments.stage2_4_sealed mps-sanity

# 3. Set the cap and quote the 6-run ladder (<= $15.00 hard cap; vast-4090-s2 or colab-t4-s1)
doppler run -p manabot -c prd -- uv run etude limit set stage2_4_sealed --max-usd 15
doppler run -p manabot -c prd -- uv run etude launch \
  experiments/stage2_4_sealed.py --rent vast-4090-s2 --quote
# Remove --quote only for an approved launch.

# Build the Stage C cache with the frozen geo-fast pilot
doppler run -p loopflow -c prd -- uv run python -m experiments.stage2_4_sealed oracle-build \
  --sets TLA,FDN,DFT --pools 32 --out .runs/stage2_4_sealed_oracle
doppler run -p loopflow -c prd -- uv run python -m experiments.stage2_4_sealed eval-sealed \
  --runs-root r2://manabot/jobs \
  --oracle-dir .runs/stage2_4_sealed_oracle \
  --out .runs/stage2_4_sealed_eval \
  --sets TLA,FDN,DFT --pools 32
```

</details>
