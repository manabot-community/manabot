# Decoupled Long-Horizon Critic: Detached MC Head, Privileged Distillation, and Aux MC Trunk

*Exploratory screen, one seed per arm. Four 3.0-active-hour continuations of Scene `W256L12_P6` from `u1500-ema` on one shared 2-slot Colab L4 (about $1.94 in total). Scoring ran locally on the M4 Max with MLX bf16 at $0: 4,864 held-out games with 0 failed, plus a 128-root Real-Game Value Lens with 0 censored rollouts.*

## Plain answer

**None of the three ways of training a long-horizon value head gave a value estimate more accurate than the standing short-horizon critic within three hours.** Two kept full playing strength. The third, which let the long-horizon loss reach the shared trunk, made the policy weaker.

- **On the same 128 roots and the same rollouts, every Monte Carlo head is worse than `control`** (overall `gap_mse` paired difference: `detached-mc-head` +0.0043 ± 0.0024, `privileged-critic-distill` +0.0016 ± 0.0017, `aux-mc-trunk` +0.0040 ± 0.0021). The loss is almost all a constant offset: the MC heads predict a win probability 6–8 pp higher than the games deliver, against 3.8 pp for `control`. With that offset removed, all three tie `control` within noise. For example, `privileged-critic-distill` scores −0.0007 with a 95% interval of [−0.0032, +0.0019].
- **The privileged critic does use the opponent's hand.** Seeing it raised online explained variance from 0.776 to 0.803 and moved predictions by 8.7 points on the [−1, 1] value scale, or about 4.4 pp of win probability. But distilling it into the public head did not show up as better public calibration on held-out roots.
- **Letting MC gradients into the trunk hurts play.** `aux-mc-trunk` lost head-to-head to `control` 43.75% [39.45, 48.05], and its final gradient norm was three times `control`'s.
- **Detached heads cost nothing in play.** `privileged-critic-distill` scored 80.08% [75.78, 84.38] against `native-v4` and 49.61% [44.92, 54.69] against `control` at equal decisions, even though it ran 16.6% fewer updates per hour. `detached-mc-head` added 3.8% to update time and scored 46.88% [42.19, 51.56] against `control`.

**Best guess:** horizon is not what limits the exported value head here. With the offset removed, its error sits close to the irreducible rollout noise on these roots. The anchor and the 3h `control` match each other (0.0264 vs 0.0263), so three hours of extra training did not move calibration either. Keep the detached machinery opt-in because it is cheap and harmless. Do not pipe MC loss into the trunk. Spend the next credit-assignment dollar elsewhere unless a completed-game, per-game-weighted target removes the offset and then beats `control` on paired roots.

## Question

Scene's policy critic learns `TD(λ=0.80)` targets on the top 25% of rows by |advantage|. It must stay short-horizon so policy advantages have low variance. Can a separate value head trained on full-game Monte Carlo returns (`λ = 1.0`), kept out of the trunk's gradients, give a better exported `V(s)` on Real-Game Value Lens, especially on contested midgame (T2–7) and contested late (T6+) boards? And does a critic that sees the opponent's hand reduce that error further by removing hidden-hand variance from the targets?

The earlier `scene_value_calibration` screen found that loss shape (WDL, HL-Gauss) and un-filtering critic rows did not beat `control`. Raising `value_lambda` on the shared critic to 0.95 doubled value loss and lost play (`credit_assignment_forks`). That left horizon and hidden information as the open explanations.

## What ran

All arms warm-started from `tla_scene_big_screen/swiglu-w256l12-p6@40903` `u1500-ema` (75.31% vs `native-v4`). Each continued closed-deck TLA trophy self-play with the post-plateau schedule: `exact-quota`, 64 transitions × 256 streams, flat 3.0e-5 LR, mature τ = 0.00786. Each ran for 3.0 active hours on seed 87701.

| Arm | Exported `V(s)` | Target | Gradients into trunk? |
| --- | --- | --- | --- |
| `control` | Standing GAE critic | `TD(0.80)` on top-25% \|A\| rows | yes (GAE) |
| `detached-mc-head` | Stop-gradient `aux_value` head | `MC(1.0)`: terminal outcome, or the head's own value at an exact-quota cut; 4,096 uniform rows per update | no |
| `privileged-critic-distill` | Stop-gradient `aux_value` head | Distilled from `V_priv(h_viewer, h_opp)`, which reads the opponent's own Scene view (its hand) and trains on `MC(1.0)` | no |
| `aux-mc-trunk` | `aux_value` head | `MC(1.0)` at weight 0.25 on active rows, plus 4,096 detached readout rows | yes (0.25) |

The policy loss and GAE advantages are identical across arms. Only the value head and its target change.

## Results

### Calibration on held-out roots

The 128 roots come from held-out TLA games played by the `u1500` anchor, one root per game, stratified by game progress. *Parent* continuations finish every root with the anchor policy, so every arm is scored against identical rollouts and the differences are paired. *Self* continuations finish each root with the candidate itself. They are not paired across arms. `bias` is outcome minus prediction in pp, so a negative value means over-optimism.

| Arm (3h EMA) | Parent `gap_mse` | Paired Δ vs `control` | Δ with offset removed [95% CI] | Parent bias | Contested T2–7 corr (parent / self) | Self `gap_mse` |
| --- | ---: | ---: | ---: | ---: | --- | ---: |
| anchor `u1500` | 0.0264 | +0.0001 ± 0.0013 | +0.0010 [−0.0010, +0.0029] | −2.3 | 0.608 / — | — |
| `control` (u793) | **0.0263** | — | — | **−3.8** | 0.641 / 0.508 | 0.0282 |
| `detached-mc-head` (u763) | 0.0305 | +0.0043 ± 0.0024 | +0.0003 [−0.0026, +0.0034] | −7.4 | 0.627 / 0.588 | 0.0297 |
| `privileged-critic-distill` (u661) | 0.0279 | +0.0016 ± 0.0017 | −0.0007 [−0.0032, +0.0019] | −6.1 | 0.651 / 0.650 | 0.0276 |
| `aux-mc-trunk` (u738) | 0.0303 | +0.0040 ± 0.0021 | −0.0003 [−0.0032, +0.0025] | −7.6 | 0.644 / 0.588 | 0.0300 |

On contested midgame boards the raw paired gap grows: +0.0156 ± 0.0056 for `detached-mc-head`, +0.0078 ± 0.0044 for `privileged-critic-distill`, and +0.0160 ± 0.0056 for `aux-mc-trunk`. The offset is largest where the board says least. With the offset removed, those gaps shrink to within ±0.005 of zero. On contested late boards every MC arm stays slightly worse than `control`, but each interval still crosses zero.

The self-rollout columns favor `privileged-critic-distill`: contested-midgame correlation 0.650 against 0.508, and `gap_mse` 0.0276 against 0.0282. Two things argue against reading these as a real gain:

- Under parent continuations, where all arms share the same targets, the correlations collapse together (0.627–0.651).
- Each self-rollout standard error (≈0.006) is ten times the `gap_mse` difference.

These gaps come from differences between each arm's own rollouts, not from better value reading.

### Held-out play (64 paired deals, 256 games per cell)

| Arm | vs `native-v4` at 3h | 3h head-to-head vs `control` |
| --- | ---: | ---: |
| `control` | 75.78% [71.47, 80.08] (u793); 79.69% at u659 | — |
| `detached-mc-head` | 76.56% [72.26, 81.25] | 46.88% [42.19, 51.56] |
| `privileged-critic-distill` | 80.08% [75.78, 84.38] | 48.44% [44.53, 52.34]; 49.61% [44.92, 54.69] at equal decisions |
| `aux-mc-trunk` | 74.22% [69.14, 78.91] | **43.75% [39.45, 48.05]** |

Against each other, `privileged-critic-distill` and `aux-mc-trunk` each tie `detached-mc-head` (50.78% and 51.17%).

### Cost and training signals (2-slot L4)

| Arm | Updates in 3h | Extra s/update | Grad norm (last 50) | Attack saturation | Online MC Brier / explained variance |
| --- | ---: | ---: | ---: | ---: | --- |
| `control` | 793 | 0.00 | 0.82 | 61.7% | — |
| `detached-mc-head` | 763 | 1.28 | 1.15 | 62.0% | 0.0281 / 0.791 |
| `privileged-critic-distill` | 661 | 2.43 | 1.88 | 63.0% | public 0.0283 / 0.776; privileged **0.0274 / 0.803** |
| `aux-mc-trunk` | 738 | 1.45 | **2.49** | **69.2%** | 0.0289 / 0.792 |

Guard columns were clean for every arm: 0 rejected updates, 0 non-finite values, peak VRAM ≤ 7.04 GiB.

## Why the MC heads are over-optimistic

All three MC heads predict a mean win probability of 0.53–0.55 on roots whose observed mean is 0.47. The error is worst on turn 0–1, where the board carries little information (−16 to −23 pp). A diagnostic on `detached-mc-head`'s 3h rollouts points at the training distribution:

- Under `exact-quota` with 64 transitions, 87.5% of rollout rows are cut before the game ends. Those rows train on the head's own value with no decay.
- Among the 61 trajectories that finished inside the window, winners took 20.4 decisions on average and losers took 12.7. Rows from finished games therefore resolve as wins 64% of the time, even though the seats split 52/48.

A perfect per-state regressor would not care about this weighting. A small, slowly updated head (lr 1e-4) shrinks toward its training mean, and here that mean is optimistic. The shrinkage hurts most where features are weakest. That matches the turn 0–1 pattern. Self-bootstrapping at 87.5% of rows then has no anchor that would pull the mean back. The Value Lens, meanwhile, takes one root per game.

This is the leading explanation, not a settled one:

- The anchor and `control` are already 14–15 pp over-optimistic on turn 0–1. Some of the offset predates the MC heads.
- The diagnostic covers one arm and four batches.

The privileged critic's smaller offset (−6.1 against −7.4 and −7.6) fits it slightly, but one seed cannot separate that from noise.

## Recommendation

- **`aux-mc-trunk`: rejected.** Keep long-horizon value losses out of the shared trunk. The evidence is one seed, but the head-to-head interval excludes 50%, and the gradient norm and attack saturation move in the same direction.
- **`detached-mc-head` and `privileged-critic-distill`: inconclusive in this regime (exact-quota, 3h, self-bootstrapped MC).** The code stays opt-in under `DecoupledCriticConfig` because it is cheap and does not hurt play. Neither is a promotion candidate on this evidence.
- **If this is revisited:** train the detached head on completed games only, with targets weighted per game (one decision per game, or 1/N per decision) and no cut bootstrap. Optionally add the zero-sum constraint `V(s_p0) + V(s_p1) = 0` using the dual views the privileged arm already collects. Judge the result on paired parent roots against `control`. Use a larger root pack than 128, because offset-removed differences of about 0.001 need roughly four times the roots to resolve.

## Limits

- One seed per arm, and three hours from a mature checkpoint. A long-horizon head that pays off slowly would not show up here.
- 128 roots, all from one deck population (TLA). The contested slices hold 23–35 roots.
- Removing the offset is a post-hoc analysis chosen after the bias appeared. It shows what a recentred head could reach, not what any arm actually delivered.
- `privileged-critic-distill` ran 16.6% fewer updates. Its equal-decision comparison covers play, but calibration was only scored at the 3h endpoint.

<details>
<summary>Receipts: commits, runs, spend, evaluation coverage</summary>

- **Launch commit:** `7fd4ce27e42a8ab7fa8335d0428fd744e9da3491` (base `ff5b5ef7c9032efc3d64ce477c251c18cfe0eb33`). Queue item `q_8cc9474a42`.
- **Warm-start anchor:** `tla_scene_big_screen/swiglu-w256l12-p6@40903/out/policies/00001500-ema.safetensors` (sha256 `2bd2fafef222673338866102e8dec5069a5a0ac73143a4226706f8399f75d5c8`).
- **Hardware:** planned for Colab G4. After about 7 hours of G4 capacity refusals (HTTP 503), all four arms ran on `colab-l4-4x-s2-b50f79aacff6` in two matched 2-slot waves: `control` with `detached-mc-head`, then `privileged-critic-distill` with `aux-mc-trunk`. One wedged L4 creation (`colab-l4-4x-s2-1752e8bdfc07`) was terminated at $0, and its arms resumed under the same run IDs.
- **Etude runs (seed 87701, about $0.48 each):**
  - `control`: `99233e2fc1af4b6dadf37072012ff69f` (u793, 12.99M transitions)
  - `detached-mc-head`: `7bc8318958824cbc8ff1b16fdf7b9eb8` (u763, 12.50M)
  - `privileged-critic-distill`: `b49b6509b18344edb58efc3876ca7f9d` (u661, 10.83M)
  - `aux-mc-trunk`: `4c3c8f1a202f4b8e82a1a58a1697e846` (u738, 12.09M)
- **Evals** (`ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx`):
  - `dlhc-{1,2,3}h-native`: 256 deals each
  - `dlhc-endpoint-h2h`: 320 deals, 5 pairs
  - `dlhc-eqdec-native` and `dlhc-eqdec-h2h`: 64 deals each
  - Every eval finished with 0 failed games.
- **Value Lens:** `scripts/run_value_lens.py`, population `tla`, seed 78801, 128 roots, pilot 16, half 16, parent and `--self-rollouts`. Paired differences come from re-reading each checkpoint's critic on the cached root pack. Each standard error is the SE of per-root `gap_mse` differences. Offset-removed intervals come from a 4,000-sample root bootstrap of `gap_mse − bias²`.
- **Online privileged diagnostics:** `distill_mse` 0.0152. Mean `|V_priv − V_pub|` was 0.0874 on the [−1, 1] value scale.

</details>
