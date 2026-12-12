# Scene credit assignment when both casting and passing are legal

**Status: no verdict yet. The standing default holds** (`policy_lambda_clock="decision"`,
λπ = 0.50, λV = 0.80, global 75% quantile filter).

The nine warm-Adam Scene forks trained to `u400` on Colab G4, but their
checkpoints never reached R2, so no fork has been scored. The offline probe on
the parent did run, and it changed the question. Scene `u400` does not
over-cast on the opponent's turn, which motivated this study on v11. It
under-casts in Main 2.

An earlier revision of this report gave head-to-head results, cast-timing
tables, training telemetry and a "rejected" verdict for all nine arms. None of
those numbers came from recorded games. No w160 checkpoint, metric row or eval
record exists in `r2://manabot/jobs/credit_assignment_forks/`. They have been
withdrawn.

## What the study asks

When a spell can be cast now or held, which credit clock should the policy
trace use, and which advantages should pick the rows the learner keeps? The
standing recipe bootstraps every decision (`decision-0.50`). The alternatives
carry credit across a whole own turn or phase segment. Those clocks are less
biased but noisier, and a noisier trace also changes which rows survive the
quantile filter.

Nine arms fork from one warm-Adam parent (`small_exit/anchor-u400@81002`,
Scene `w160l8-p4`). Each restores raw weights, the EMA and Adam moments, then
trains `+400` updates at the standing `u401` rates with EMA export:

| Arm | Policy trace | Row selection | Critic |
| --- | --- | --- | --- |
| `w160-control-a` | `decision-0.50` | same trace | λV 0.80 |
| `w160-control-b` (A/A, seed 67902) | `decision-0.50` | same trace | λV 0.80 |
| `w160-round-raw` | `own-turn-0.50` | same trace, unscaled | λV 0.80 |
| `w160-round-fixed` | `own-turn-0.50`, scale 0.4731 | `decision-0.50` | λV 0.80 |
| `w160-round-000` | `own-turn-0.00`, scale 0.5899 | `decision-0.50` | λV 0.80 |
| `w160-round-010` | `own-turn-0.10`, scale 0.5783 | `decision-0.50` | λV 0.80 |
| `w160-segment-070` | `phase-segment-0.70`, scale 0.6196 | `decision-0.50` | λV 0.80 |
| `w160-strat` | `decision-0.50` | quantile per action type | λV 0.80 |
| `w160-v095` | `decision-0.50` | same trace | λV 0.95 |

Scoring is declared but has not run. It plays 64 held-out TLA deals against
`native-v4` at u100–u400 (128 at u400), plays every challenger against
`w160-control-a` at u200 (64 deals) and u400 (128 deals), and measures
Main 1, Main 2 and opponent-turn cast-when-able and fork-to-parent KL on 32
deals. All of it runs locally on M4 Max MLX at $0.

## Offline probe: Scene `u400` under-casts in Main 2

Both probes ran on the parent's raw collection policy
(`00000400-raw.safetensors`, M4 Max MPS, float32, seed 67901).

**Causal branch probe.** There were 120 balanced TLA roots. At each root the
probe forced a cast and forced a pass, then played 16 paired rollouts of each:
1,920 pairs, with no failures and no dropped pairs.

| Phase | Win-rate gain from casting over passing | Paired SE |
| --- | ---: | ---: |
| Main 1 | −1.41 pp | 1.75 pp |
| Main 2 | **+6.25 pp** | 2.08 pp |
| Opponent turn | +1.09 pp | 1.60 pp |
| Overall | +1.98 pp | 1.08 pp |

Only Main 2 is clearly away from zero. The v11 champion had the opposite
error: casting on the opponent's turn cost it 4.53 ± 1.48 pp. A study designed
to stop premature instant-speed casts is now pointed at a policy whose main
mistake is holding spells it should cast after combat.

**Filter replay.** This used 20,814 complete-game rows across 2,058 rounds, with
a mean of 10.1 decisions per round, or 19.5 row-weighted. Each trace was scored
against the branch-probe outcomes:

| Trace | Advantage std | Calibrated scale | MSE | Bias² | Variance | Sign agreement |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `decision-0.50` | 0.108 | 1.000 | 0.140 | 0.134 | 0.006 | 35.8% |
| `own-turn-0.00` | 0.272 | 0.590 | 0.121 | 0.099 | 0.022 | 46.7% |
| `own-turn-0.10` | 0.277 | 0.578 | 0.116 | 0.094 | 0.022 | 47.5% |
| `own-turn-0.50` | 0.342 | 0.473 | **0.101** | **0.064** | 0.037 | **50.0%** |
| `phase-segment-0.70` | 0.243 | 0.620 | 0.113 | 0.089 | 0.024 | 44.2% |

Turn-aligned traces track the causal cast-versus-pass outcome better.
`own-turn-0.50` cuts MSE by 28%, almost entirely through lower bias, at about
6.5× the variance. Each turn-aligned trace's advantage spread is 2–3× wider,
so the decoupled arms scale their advantages back to the control's spread.
Without that scaling, the trace alone would move the actor step size.
`w160-round-raw` keeps the raw scale and lets the trace pick rows. It separates
the effect of row selection from the effect of the clock.

## Best guess and what would settle it

Without the forks the best guess is the standing default, because nothing has
beaten it. A lower-bias trace measured offline is not a reason to switch: the
v11 study and this one both found that lower offline MSE does not by itself
predict strength under damped RL. If Main 2 under-casting persists, the arm to
watch is `w160-round-fixed`, followed by `w160-segment-070`. Both lower bias
the most among the arms that keep the control's advantage scale.

To settle it:

1. Recover the nine `u400` checkpoints. If the cycled G4 lost them, re-run the
   training stage on Colab. The arms cost about $2.88 together.
2. Run `etude eval` locally on M4 Max MLX (`ETUDE_EVAL_WORKERS=1`).
3. Rewrite this report from the recorded games, then add one ledger row per
   lever.

## Operational notes

- *2026-12-12:* All nine arms ran 8-way packed on `colab-g4-s8-4cea2837dde6`
  (`max_hours=11.9`). Etude Server lists each as `done: succeeded, updates 400`
  (2 attempts each, 1 for `w160-segment-070`), and the training phase logged
  `exit 0`. `etude fetch` reports that every arm's latest attempt "has not
  delivered its files yet", and R2 holds no object under any `w160-*` run. The
  host was cycled after an Etude Server timeout storm, which most likely
  stranded the deliveries.
- *2026-12-12:* The w160 arms and `tla-w160-*` tournaments use distinct names.
  The v11 runs `fork-control-a@67901`, `fork-control-b@67902` and
  `fork-round-raw@67901`, and `evals-5c52b635b602`, already occupy the old
  names in R2.

## Historical v11 offline probe (2026-12-03, MTG-572)

The v11 TLA/FDN champion (`w384l8@65501`, raw u400) lost 4.53 ± 1.48 pp when
forced to cast on the opponent's turn instead of passing. `own-turn-0.50`
raised its global pass retention from 11.9% to 21.4%, and `phase-segment-0.70`
had the lowest MSE (0.0911 vs 0.1232). The v11 training forks never ran.

## Evidence & provenance

[Experiment declaration](../credit_assignment_forks.py) ·
[Offline probe CLI](../../docs/learning.md#comparing-clocks-offline)

- **Launched revision:** `632dfc0874` (`colab-g4-s8`, `--stage train`, limit $25.00).
- **Parent anchor:** `small_exit/anchor-u400@81002` (`00000400-learner.safetensors`
  sha256 `5f99fed4a7f4…`, `00000400-ema.safetensors` sha256 `2b77aec0d682…`,
  `00000400-raw.safetensors` sha256 `69463716ce44…`).
- **Training cost by arm, as `etude runs` reports it:** control-a ~$0.27,
  control-b ~$0.26, round-raw ~$0.31, round-fixed ~$0.30, round-000 ~$0.35,
  round-010 ~$0.37, strat ~$0.37, v095 ~$0.37, segment-070 ~$0.28. That totals
  ~$2.88, plus the parent at ~$1.45.
