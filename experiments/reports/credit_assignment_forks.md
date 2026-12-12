# Scene credit assignment when both casting and passing are legal

**Keep the standing default.** We asked whether the Scene learner would get
stronger if its policy advantages were traced over a whole turn or phase
instead of decision by decision, if row selection were stratified by action
type, or if the critic used a longer trace (value lambda 0.95 instead of 0.80).
Nine forks of the same 400-update Scene parent trained 400 more updates each.
None beat the unchanged control. The two best alternatives, phase-segment
tracing and action-type stratification, tied it head-to-head at exactly 50%.
Turn-length tracing that was also allowed to pick which rows to train on was
clearly worse (45% head-to-head): the model nearly stopped casting in its
second main phase. The longer critic trace doubled value loss and gradient norm
and also lost ground. The screen cost about $2.94 of Colab training; scoring
ran locally for free.

## Main results

Each arm played 128 held-out TLA deals (512 games) at the u400 endpoint, both
against the scripted `native-v4` opponent and head-to-head against
`w160-control-a`. No match failed. `w160-control-b` is a second, unchanged
control with a different seed; its distance from `control-a` is the noise
floor.

| Arm | What changed | vs `native-v4` | H2H vs `control-a` | H2H 95% CI |
| --- | --- | ---: | ---: | :---: |
| **`control-a`** | nothing (decision clock, policy lambda 0.50, value lambda 0.80) | **67.2%** | — | — |
| `control-b` (A/A) | nothing, second seed | 64.8% | 48.2% | [45.2, 51.3] |
| `segment-070` | phase-segment trace 0.70, selection on decision clock | 65.6% | 50.0% | [46.9, 53.1] |
| `strat` | quantile filter stratified by action type | 64.6% | 50.0% | [46.9, 53.1] |
| `round-010` | own-turn trace 0.10, selection on decision clock | 64.1% | 49.8% | [46.4, 53.2] |
| `round-000` | own-turn trace 0.00, selection on decision clock | 60.4% | 49.6% | [46.0, 53.2] |
| `round-fixed` | own-turn trace 0.50, selection on decision clock | 61.9% | 47.9% | [44.6, 51.1] |
| `v095` | value lambda 0.95 | 62.1% | 46.9% | [43.6, 50.1] |
| **`round-raw`** | own-turn trace 0.50 also drives row selection | **57.8%** | **45.1%** | **[41.6, 48.6]** |

Arm names drop the `w160-` prefix used in run names. Per-arm standard errors
against `native-v4` are about ±1.9 pp; the u200 midpoint (64 deals) and
per-arm cost (~$0.26–0.37) are in the appendix table below.

What the table says:

- **The controls lead.** The two unchanged seeds scored 67.2% and 64.8%
  against `native-v4`, and the A/A head-to-head landed at 48.2%: anything
  within about ±3 pp of 50% is noise at this sample size.
- **Phase-segment tracing and stratification tie.** Both scored exactly 50.0%
  head-to-head and sat just under the control mean against `native-v4`. Each
  adds a knob (a separate selection clock with an offline-calibrated advantage
  scale, or per-type quantiles) without buying strength.
- **Every own-turn variant trails,** and the one that also let the long trace
  choose training rows (`round-raw`) is the only arm whose interval sits wholly
  below 50%.
- **The longer critic trace regresses** by about 4 pp against `native-v4`
  relative to the control mean.

## How play changed

Before training, a causal probe on the parent (force a cast vs force a pass
from the same position, then play both out) found it **under-cast in its second
main phase**: casting there was worth +6.3 ± 2.1 pp of win rate, while Main 1
and the opponent's turn were near even. Over the next 400 updates the controls
and every decoupled or stratified fork fixed that on their own. `round-raw` went
the other way:

| Arm (u400) | Cast when able: Main 1 | Main 2 | Opp. turn | Chump attacks | Chump blocks |
| --- | ---: | ---: | ---: | ---: | ---: |
| `control-a` | 51.3% | 43.3% | 10.5% | 5.0% | 22.0% |
| `control-b` | 49.5% | 57.2% | 11.6% | 5.9% | 26.7% |
| `segment-070` | 50.0% | 47.4% | 10.0% | 6.0% | 23.5% |
| `strat` | 50.4% | 55.5% | 11.9% | 5.5% | 23.2% |
| `round-010` | 49.9% | 58.7% | 13.4% | 5.3% | 25.3% |
| `round-000` | 49.0% | 53.2% | 11.1% | 5.9% | 28.4% |
| `round-fixed` | 50.7% | 58.8% | 11.2% | 6.1% | 25.6% |
| `v095` | 51.3% | 51.9% | 12.6% | 6.0% | 24.7% |
| **`round-raw`** | **55.8%** | **11.2%** | 11.2% | **7.7%** | **30.3%** |

`round-raw` dumped spells into Main 1, almost never held a spell for Main 2,
and chump-attacked and chump-blocked more than any other arm. On fixed parent
positions its Main 2 cast probability barely moved (+0.1 pp) while every other
arm's rose 3–9 pp. `control-a` had the cleanest combat of the nine. Per-phase
fork-to-parent KL and cast-probability deltas are in the report's charts.

## Why

Training telemetry over the last 50 updates (u351–u400):

| Arm | Value loss | Mean abs. actor advantage | Median grad norm | Main 1 pass rows kept |
| --- | ---: | ---: | ---: | ---: |
| `control-a` | 0.071 | 0.149 | 1.63 | 19.4% |
| `control-b` | 0.076 | 0.161 | 1.58 | 16.6% |
| `segment-070` | 0.061 | 0.163 | 1.83 | 18.2% |
| `strat` | 0.072 | 0.152 | 1.95 | 23.8% |
| `round-010` | 0.061 | 0.156 | 1.35 | 20.7% |
| `round-000` | 0.057 | 0.157 | 1.61 | 21.6% |
| `round-fixed` | 0.071 | 0.166 | 1.76 | 19.8% |
| **`v095`** | **0.147** | 0.164 | **3.14** | 17.0% |
| **`round-raw`** | 0.049 | **0.500** | 1.92 | **27.3%** |

1. **Letting a long trace pick training rows breaks the filter.** The
   decoupled arms rescale their advantages to match the control's spread, and
   their mean absolute advantage lands with the controls (0.15–0.17).
   `round-raw` skips that step: its advantages run 3× larger, its quantile
   filter keeps more Main 1 passes (27% vs ~19%, with positive mean advantage),
   and it starves the learner of the Main 2 casts it needed. Same trace,
   selection changed: −2.7 pp head-to-head and −4.1 pp against `native-v4`
   relative to `round-fixed`.
2. **Lower offline error did not mean stronger play.** On the frozen parent,
   own-turn 0.50 cut trace error against the branch-probe ground truth by 28%
   and agreed on sign more often (50% vs 36%). Online it carries 6.5× the
   variance over rounds averaging ~20 decisions, and as the critic keeps
   improving the decision clock's low-variance bootstrap wins.
3. **Value lambda 0.95 crowds the shared trunk.** It doubled value loss and
   median pre-clip gradient norm against a fixed clip of 0.267, leaving less of
   each step for the policy.

## Recommendation and revisit triggers

- **Keep standing defaults unchanged** in `DampedPolicyLearning` and
  `manabot/recipes/tla_trophy.py`: `policy_lambda_clock="decision"`,
  `policy_lambda=0.50`, `value_lambda=0.80`, global 75% quantile filtering
  (`filter_stratify="none"`).
- **Keep credit-clock and selection knobs opt-in** for diagnostics, and never
  let a turn-aligned trace drive row selection without decoupling
  `selection_lambda_clock="decision"`.
- **Revisit if:** a wider Scene backbone (`W384L12_P6`) or a multi-set /
  instant-heavy format exhibits persistent cast-timing errors in an offline
  branch probe at late training (`>= u2000`), or if critic-trunk separation
  removes the gradient-norm competition that hurt `value_lambda=0.95`.

## Offline probe before training

Before queuing the nine warm-Adam forks, both offline probes ran locally on M4
Max MPS (`float32`, seed `67901`) against the Scene `u400` raw collection
policy (`00000400-raw.safetensors`, matching self-play collection weights):

- **Causal cast-vs-pass branch probe (120 balanced TLA roots, 1,920 paired
  continuations, 0 failures / 0 dropped pairs):** Unlike the earlier v11
  champion (which over-cast on the opponent's turn by `−4.53 ± 1.48 pp`), Scene
  `u400` under-cast in Main 2: forcing a cast beat forcing a pass by
  **+6.25 pp** (paired SE `2.08 pp`, `Q(cast) - Q(pass) = +0.1250 ± 0.0415`),
  while Main 1 (`−1.41 ± 1.75 pp`) and Opponent turn (`+1.09 ± 1.60 pp`) were
  within 1 SE of zero (overall `+1.98 ± 1.08 pp`).
- **Filter replay (20,814 complete-game rows across 2,058 rounds, mean round
  size `10.11` / row-weighted `19.50`):**

| Trace | Advantage scale | MSE | Variance | Sign agree | Pass rows kept |
| --- | ---: | ---: | ---: | ---: | ---: |
| decision 0.50 (control) | 1.000 | 0.140 | 0.006 | 35.8% | 18.8% |
| own-turn 0.00 | 0.590 | 0.121 | 0.022 | 46.7% | 25.0% |
| own-turn 0.10 | 0.578 | 0.116 | 0.022 | 47.5% | 25.0% |
| own-turn 0.50 | 0.473 | **0.101** | 0.037 | **50.0%** | 26.0% |
| phase-segment 0.70 | 0.620 | 0.113 | 0.024 | 44.2% | 25.6% |
| action-type stratify | 1.000 | — | — | — | 25.0% |

## Study design and operational notes

- **Architecture and training setup:** Scene `w160l8-p4` (5.78M params, 5×32
  BF16-aligned heads, modernized Transformer program encoder, `card_frames=False`,
  RMSNorm + SwiGLU, `ema=0.99` with warmup, #1000 VRAM caps) over closed-deck
  TLA trophy pools (`complete-games`, 256 streams, `+400` updates from warm-Adam
  `u400`, constant `lr=1e-4`, `tau=0.01259`, no kickstarting).
- **Evaluation protocol:** Local `$0` scoring on M4 Max MLX
  (`ETUDE_EVAL_WORKERS=1`, BF16, `0` failed matches, `0` invalid legs, `0`
  duplicate deals):
  - `tla-w160-native-v4-curve`: 64 crossed deals (256 games/ckpt) at
    `u100/u200/u300/u400` across all 9 arms (36 ckpts, 9,216 games).
  - `tla-w160-native-v4-endpoint-extra`: +64 deals at `u400` across all 9 arms
    (giving 128 crossed deals / 512 games per arm; 2,304 u400 games plus 256
    mid-run u300 games for `w160-v095`, 2,560 total).
  - `tla-w160-control-a-u200` (64 deals × 8 challengers, 4,096 games),
    `tla-w160-control-a-u400` (128 deals × 8 challengers, 8,192 games), plus
    mid-run `tla-w160-control-a-u300` (64 deals / 256 games for `w160-v095`).
  - `tla-w160-parent-kl`: 32 held-out deals (128 parent-driven games) at `u200`
    and `u400` across all 9 arms against `small_exit/anchor-u400@81002`
    `00000400-ema.safetensors`.
- **Strongest confounds:** Single seed per challenger arm (mitigated by the
  `w160-control-b` A/A noise floor), compact `w160l8-p4` width vs standing
  `W384L12_P6`, and TLA-only instant density.
- **Operational notes:**
  - *2026-12-12:* Historical v11 Wave 1 runs (`fork-control-a@67901`,
    `fork-control-b@67902`, `fork-round-raw@67901`) and `evals-5c52b635b602`
    already occupied those names in R2 under `credit_assignment_forks`; this
    Scene `w160l8-p4` screen uses distinct `w160-*` run names and `tla-w160-*`
    tournament/seating names for full isolation.
  - *2026-12-12:* All 9 arms trained 8-way packed on `colab-g4-s8-4cea2837dde6`
    (`max_hours=11.9`, `Resources(vram_gb=8, ram_gb=11, vcpus=2)`). Eight arms
    completed in 2 clean attempts (`exit 75` saved stops on the conservative
    attempt deadline); `w160-segment-070` finished in 1 attempt (`6,309s`
    active). An Etude Server timeout storm around 10:13–10:49 UTC delayed status
    sync for 4 finished arms after their R2 u400 checkpoints had already sealed;
    the host cycled cleanly with all 9/9 runs marked `done: succeeded` and zero
    active `credit_assignment_forks` rentals remaining.
  - *2026-12-12:* An interim report revision temporarily withdrew these results
    because it queried Doppler `manabot/prd`, which still pointed to a stale R2
    account (`4287a6a1…`). Active hosted Etude Server writes to R2 account
    `0c211658…` under Doppler `loopflow/prd`, where all 9 `w160-*` training
    runs (`u0..u400` EMA checkpoints and telemetry blocks) and all 20
    `tla-w160-*` eval folders were independently re-audited with 100% deal
    coverage and zero failures.

## Appendix: midpoint scores and cost

| Arm | vs `native-v4` u200 (64d) | vs `native-v4` u400 (128d) | H2H u200 (64d) | H2H u400 (128d) | Cost |
| --- | ---: | ---: | ---: | ---: | ---: |
| `control-a` | 58.2% | 67.2% ± 1.9 | — | — | ~$0.27 |
| `control-b` | 58.6% | 64.8% ± 2.0 | 49.6% ± 2.5 | 48.2% ± 1.6 | ~$0.26 |
| `segment-070` | 53.9% | 65.6% ± 1.7 | 52.0% ± 2.5 | 50.0% ± 1.6 | ~$0.28 |
| `strat` | 53.1% | 64.6% ± 1.7 | 49.2% ± 2.2 | 50.0% ± 1.6 | ~$0.37 |
| `round-010` | 57.0% | 64.1% ± 1.8 | 46.9% ± 2.4 | 49.8% ± 1.7 | ~$0.37 |
| `round-000` | 58.2% | 60.4% ± 1.9 | 48.8% ± 2.5 | 49.6% ± 1.8 | ~$0.35 |
| `round-fixed` | 56.6% | 61.9% ± 1.9 | 49.2% ± 2.6 | 47.9% ± 1.7 | ~$0.30 |
| `v095` | 53.1% | 62.1% ± 2.0 | 48.1% ± 2.6 | 46.9% ± 1.7 | ~$0.37 |
| `round-raw` | 49.2% | 57.8% ± 1.8 | 46.9% ± 2.5 | 45.1% ± 1.8 | ~$0.31 |

All nine arms forked from `small_exit/anchor-u400@81002`, restoring raw
weights, EMA state and Adam moments, at constant standing rates
(`lr=1e-4`, `tau=0.01259`) with EMA checkpoint export. Every arm completed 400
updates with no nonfinite, rejected or skipped steps.

## Earlier v11 probe

An earlier offline probe of the v11 TLA/FDN champion (`w384l8@65501`, raw u400)
motivated the 9-arm design: forcing a cast on the opponent's turn scored
`−4.53 ± 1.48 pp` relative to passing, `own-turn-0.50` raised global pass
retention from `11.9%` to `21.4%`, and `phase-segment-0.70` had the lowest v11
MSE (`0.0911` vs `0.1232`). Scene `u400` showed a different timing profile
(Main 2 under-casting rather than opponent-turn over-casting) and was
re-probed and recalibrated before training.

## Evidence & provenance

[Experiment declaration](../credit_assignment_forks.py) ·
[Offline probe CLI](../../docs/learning.md#comparing-clocks-offline)

- **Launched revision:** `632dfc0874` (2026-12-12, `colab-g4-s8`, `--stage train`,
  limit `$25.00`, settled launcher cost `~$2.94`).
- **Parent anchor:** `small_exit/anchor-u400@81002` (`e45f91b3e3ec`, 400 updates,
  `00000400-learner.safetensors` sha256 `5f99fed4…`, `00000400-ema.safetensors`
  sha256 `2b77aec0…`, `00000400-raw.safetensors` sha256 `69463716…`, ~14.52 CU /
  ~$1.45).
- **Completed training runs (all 9 `done: succeeded`, `updates=400`, `colab-g4-s8-4cea2837dde6`, stored in `r2://manabot/jobs/credit_assignment_forks/` under `loopflow/prd`):**
  - `credit_assignment_forks/w160-control-a@67901` (`55ffddb70536420aa57a6e288c2e5194`, 21.76M trans, 8,411s, ~$0.27)
  - `credit_assignment_forks/w160-control-b@67902` (`3434442f85bf4caebeec24f045bce3ea`, 21.17M trans, 8,644s, ~$0.26)
  - `credit_assignment_forks/w160-round-raw@67901` (`9b821c9fc9334c8b9077e226972379b2`, 22.70M trans, 8,807s, ~$0.31)
  - `credit_assignment_forks/w160-round-fixed@67901` (`284b53dd5d5040739f099258618a1ac2`, 21.23M trans, 8,212s, ~$0.30)
  - `credit_assignment_forks/w160-round-000@67901` (`f64fe4afa46f45c38836f744de02d9be`, 21.98M trans, 8,762s, ~$0.35)
  - `credit_assignment_forks/w160-round-010@67901` (`c69feb6360cb48739215e19cc48a98c3`, 22.33M trans, 8,709s, ~$0.37)
  - `credit_assignment_forks/w160-strat@67901` (`2fb6d01b345a475c9e26f87d509eb69f`, 21.55M trans, 8,439s, ~$0.37)
  - `credit_assignment_forks/w160-v095@67901` (`1c320e2e239b4adfb7f13525f779d225`, 20.75M trans, 8,140s, ~$0.37)
  - `credit_assignment_forks/w160-segment-070@67901` (`0fff306b2bc047f5831c75204bebcef3`, 21.34M trans, 6,309s, ~$0.28)
