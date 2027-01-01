# Stage 2.4: True 84-Card 6-Pack Sealed Circular MDLM Ladder (Zero-Human ExIt + Multi-Mode `latent-z`)

Can a deckbuilder keep several viable builds in mind and choose the strongest one? With the frozen geo-fast encoder, the four-mode plan assigned disjoint two-color builds to different modes on all six test pools. All four modes received targets. On a separate pool after one CPU search cycle, the four modes produced only three distinct decks. I recommend running the two-seed comparison to see whether search supplies enough alternatives and whether the critic picks stronger decks. The local checks passed at $0. Playing strength remains unknown.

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

## Exploratory local checks

The offline smoke used a random width-32 CPU pilot. All three arms finished one ExIt cycle and reopened their checkpoints. On one TLA pool, profile and no-plan each produced four distinct decks. Latent produced three, with mean pairwise nonbasic Jaccard distance 0.296. The critic chose a different deck slot from greedy in every arm. The five FDN core builds exercised the latent probe. This panel is too small to rank the arms.

On M4 Max, the full latent builder and syntax branch trained on two disjoint targets per SPM pool with the frozen geo-fast program encoder. At update 160, posterior means assigned **4, 2, 4 and 2** targets to modes 0–3. The least used mode received 16.7% (minimum 10%). The two targets landed in different modes in **6/6 pools** (minimum 60%). This establishes that the model can separate known alternatives. Search may supply fewer or more similar targets.

Assignments and decoded decks answer different questions. The first CPU probe assigned all 12 targets to one mode despite marginal entropy of 1.273. Track both assignment counts and distinct decks during training. Treat entropy as diagnostic only.

## Planned scoring

`eval-sealed` reads the latest registered builder per arm and seed from Etude. `summary.json` records checkpoint digests and clocks, diversity, five-fold probes on held-out Stage C decks, and per-set and pooled intervals. Extra EOE and TDM rows stay outside the 96-pool primary estimate. Panels below 32 pools per primary set or checkpoints short of four hours are preliminary. Each referee, seed and set has a separate JSON file with candidate values, mode IDs, selected slots and pool scores. Treat Stage C as a search baseline wherever its interval against the rank-0 core includes 50% or falls below it.

The 96-pool reporting test used synthetic scores. Hosted training and dual-referee MLX scoring remain pending.

1. **Playing strength.** Report paired pool-bootstrap 95% intervals against Stage C and between arms for all three readouts. Show both seeds and both referees separately, including any disagreement.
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

At `3bcdeb98ac`, 214 tests passed across the five files below. The public API matched its snapshot and Ruff passed on the Sealed experiment and tests. `etude check` declared six runs at $2.50 each. The only training input was the frozen geo-fast pilot. No rental or hosted job was started. Local spend was $0.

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

## Appendix — Pre-launch and scoring commands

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
