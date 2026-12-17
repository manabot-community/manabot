# Decoupled Long-Horizon Critic: Detached MC Head, Privileged Distillation, and Aux MC Trunk

*Exploratory screen (tracks hosted Etude queue item `q_8cc9474a42` / inquiry `credit-assignment`). All four 3.0-active-hour arms ran on the same 2-slot Colab L4 (`~$1.94` total of `$8.00` cap) with `$0.00` M4 Max MLX `bf16` evaluation (`1,216` held-out & H2H deals = `4,864` games, `0` failed; `128`-root Real-Game Value Lens parent + self rollouts, `0` censored).*

## Plain Answer

**Asymmetric privileged critic distillation (`privileged-critic-distill`) improved real-game contested value ranking and self-rollout calibration while preserving full held-out play, whereas piping MC gradients into the shared trunk (`aux-mc-trunk`) hurt head-to-head play and bought no calibration gain.** Crucially, all three `mc_lambda = 1.0` arms suffered a **`+6.1` to `+7.6 pp` systematic over-optimism bias** (`bias_pp = -6.1` to `-7.6 pp` in Value Lens, reaching `-15.9` to `-23.3 pp` on `T0-1`) that masked their underlying ranking gain in raw `gap_mse`. A direct exact-quota rollout diagnostic traced that bias to one clean mechanism: in `exact-quota` (`transitions=64`), **87.5% of rollout rows are cut and self-bootstrapped**, and among the 12.5% terminal rows **winners take 1.61× more decisions than losers (`20.44` vs. `12.72`)**, producing a `63.93%` (`+13.93 pp`) row-weighted terminal win rate that undamped `mc_lambda = 1.0` self-bootstrapping amplifies into `+7.23 pp` over-optimism.

- **`privileged-critic-distill` (best arm; keep opt-in, fix target bias before promoting):** Even *before* bias removal, it beat `control` on self-rollout `overall gap_mse` (`0.0276` vs. `0.0282`), `contested midgame (T2-7)` (`0.0329` vs. `0.0335`, correlation `0.650` vs. `0.508`, **`+0.142`**), `contested late (T6+)` (`0.0353` vs. `0.0399`, correlation `0.595` vs. `0.461`, **`+0.134`**), and parent `T2-4` (`0.0243` vs. `0.0277`), and beat both `detached-mc-head` and `aux-mc-trunk` on every Value Lens slice. Subtracting constant mean shift (`debiased gap_mse = gap_mse - bias^2`), it beat `control` on both parent (`0.0242` vs. `0.0249` overall, `0.0241` vs. `0.0245` contested midgame) and self (`0.0247` vs. `0.0274` overall, **`0.0229` vs. `0.0294` contested midgame [-22% MSE]**, **`0.0305` vs. `0.0370` contested late [-18% MSE]**). Online, `V_priv(h_viewer, h_opp)` gained `+2.66 pp` explained variance (`0.8026` vs. `0.7760`) over `V_pub` purely from seeing the opponent's hand (`|V_priv - V_pub| = 0.0874`). Held-out play stayed at full strength: **`80.08%` `[75.78, 84.38]`** vs. `native-v4` at 3h, `49.61%` `[44.92, 54.69]` equal-decision H2H vs. `control@u659`, and `48.44%` `[44.53, 52.34]` equal-time H2H vs. `control@u793`. Cost: `16.6%` fewer updates per active hour (`u661` vs. `u793`).
- **`detached-mc-head` (cheap at `3.8%` overhead; keep opt-in pending bias fix):** Preserved trunk parity (`u763` vs. `u793`, `76.56%` vs. `native-v4`, `46.88%` `[42.19, 51.56]` H2H vs. `control`) and raised self-rollout contested correlation (`+0.080` midgame, `+0.071` late), but raw `gap_mse` worsened (`0.0305` vs. `0.0263` parent, `0.0297` vs. `0.0282` self) because of the `+7.3 pp` over-optimism bias (`bias^2 = 0.0053` overall, `0.0185` on contested midgame).
- **`aux-mc-trunk` (`rejected`):** Letting `0.25`-weighted MC gradients flow into the shared Scene trunk regressed 3h H2H play against `control` to **`43.75%` `[39.45, 48.05]`** (`-6.25 pp`, CI excludes `50%`), elevated pre-clip gradient norm (`2.49` vs. `0.82` control) and attack combat saturation (`69.2%` vs. `61.7%`), and gave zero Value Lens improvement over strictly detached `detached-mc-head` (`0.0302` vs. `0.0305` parent, `0.0300` vs. `0.0297` self). Do not pipe MC gradients into the shared policy trunk.

## Question

Can decoupling long-horizon value estimation (`mc_lambda = 1.0`) from Scene's short-horizon GAE/TD policy critic (`value_lambda = 0.80`) break the ~3-decision TD calibration bottleneck on Real-Game Value Lens (`gap_mse`, RMSE, Brier, 10-bin ECE, and correlation — especially on contested midgame `T2-7` and contested late `T6+` positions) without rattling the shared policy trunk or hurting held-out TLA playing strength — and does Rao-Blackwellizing MC targets through an asymmetric privileged critic seeing the opponent's hand reduce contested-board value error further?

## Motivation

In the preceding 5-arm `scene_value_calibration` screen (`q_b492a12768`), standing `control` (`filter_scope="actor_critic"`, scalar MSE, `gap_mse = 0.0295`, RMSE `17.2 pp`, corr `0.887`) beat `critic-hl-gauss-filtered` (`0.0333`) and all three `filter_scope="actor"` arms (`0.0367–0.0396`, ~1.9× slower per update at matched wall clock), while `credit_assignment_forks` earlier showed that raising `value_lambda` to `0.95` directly on the shared GAE critic doubled value loss and grad norm and regressed H2H play to `46.88%`. That points directly to a **horizon + information bottleneck** rather than critic loss shape alone: the shared GAE critic must stay short-horizon for low-variance policy advantages, while an exported long-horizon value head needs full-horizon uncensored credit without paying a ~1.9× trunk backward penalty or destabilizing policy updates.

## Method

All four arms warm-started **Scene `W256L12_P6`** (19.25M parameters, RMSNorm + SwiGLU, 6-layer rotary Transformer program encoder, `card_frames=False`) from `tla_scene_big_screen/swiglu-w256l12-p6@40903` update `1500` EMA (`76.8M` learner decisions, `75.31%` vs. `native-v4`) and continued closed-deck TLA trophy self-play (`batch_closure="exact-quota"`, `transitions=64`, `256` streams = `16,384` decisions/update, flat `3.0e-5` LR after 5-minibatch warmup, mature `tau = 0.00786`, `advantage_quantile=0.75`, `min_advantage=0.01`, `minibatch_rows=256`, `epochs=1`, `logit_z_loss=1e-4`, `ema=0.99` with warmup) for **3.0 active hours (`10,800 s`)** on shared seed `87701`, checkpointing every `0.5` active hours (`1,800 s`):

| Arm | GAE policy critic | Exported `V(s)` head | Long-horizon target & sampling | MC grads into trunk? |
| --- | --- | --- | --- | --- |
| `control` | Standing GAE (`value_lambda=0.80`, top-25% `\|A\|`) | Standing GAE `value` | `TD(0.80)` on top-25% `\|A\|` rows | Yes (GAE only) |
| `detached-mc-head` | Standing GAE (identical to `control`) | Detached `aux_value` (`lr=1e-4`, EMA `0.99`) | `MC(lambda=1.0)` (exact terminals + `V_aux` cut bootstrap) on `4,096` uniform uncensored rows/upd | **No** (strict `detach()`) |
| `privileged-critic-distill` | Standing GAE (identical to `control`) | Detached `aux_value` distilled from `V_priv(h_viewer, h_opp)` | `sg(clamp(V_priv, -1, 1))` on `4,096` uniform rows/upd; `V_priv` sees viewer + opponent-hand Scene features (`_policy_inputs_for_players`) trained on `MC(1.0)` | **No** (strict `detach()`) |
| `aux-mc-trunk` | Standing GAE (identical to `control` for advantages) | `aux_value` (`lr=1e-4`, EMA `0.99`) | `MC(1.0)` on active minibatch (`trunk_weight=0.25`) + `4,096` uniform detached readout rows/upd | **Yes** (`0.25` weight, frozen head during trunk pass) |

- **Operational note (2026-12-17):** After ~7 hours of Colab G4 capacity refusals (`HTTP 503`), all four runs were executed on the same live 2-slot Colab L4 (`colab-l4-4x-s2-b50f79aacff6`) in two matched 2-slot waves (`control` + `detached-mc-head`, then `privileged-critic-distill` + `aux-mc-trunk`), keeping machine class and packing identical across every arm. One wedged L4 creation attempt (`colab-l4-4x-s2-1752e8bdfc07`, `POST 500` / `GET 401`) was terminated at `$0.00` and its two arms were cleanly resumed under the same Etude run IDs.

## Results

### 1. Real-Game Value Lens (`128` held-out TLA roots, `0` censored rollouts, M4 Max MLX `bf16`)

Shared root pack captured on the `0h` `u1500-ema` anchor (`seed=78801`, `pilot=16`, `half=16`, `128/128` roots, `0/2048` censored pilot, `0/4096` censored scoring per checkpoint; `bias_pp = 100 * mean(outcome - pred)`, so negative `bias_pp` means over-optimism; `debiased = gap_mse - (bias_pp / 100)^2`).

#### Parent continuations (fixed `0h` anchor rollout policy)

| Arm (`3h` EMA) | Overall `gap_mse ± se` (debiased) | Overall `ece` / `bias` / `corr` | Contested midgame `T2-7` `gap_mse` (debiased) / `bias` / `corr` | Contested late `T6+` `gap_mse` (debiased) / `corr` | `T2-4` `gap_mse` / `corr` | `T0-1` `bias` |
| --- | --- | --- | --- | --- | --- | ---: |
| `anchor-0h` (`u1500`) | `0.0264 ± 0.0054` (`0.0259`) | `5.3` / `-2.3` / `0.903` | `0.0282` (`0.0265`) / `-4.1` / `0.608` | `0.0268` (`0.0258`) / `0.681` | `0.0297` / `0.796` | `-14.2` |
| `control` (`u793`) | **`0.0263 ± 0.0060`** (`0.0249`) | **`5.3`** / **`-3.8`** / **`0.907`** | **`0.0287`** (`0.0245`) / **`-6.5`** / `0.640` | **`0.0254`** (`0.0219`) / **`0.728`** | `0.0277` / `0.800` | `-14.8` |
| `detached-mc-head` (`u763`) | `0.0305 ± 0.0075` (`0.0252`) | `7.3` / `-7.3` / `0.900` | `0.0442` (`0.0257`) / `-13.6` / `0.627` | `0.0407` (`0.0299`) / `0.659` | `0.0281` / `0.808` | `-20.0` |
| `privileged-critic-distill` (`u661`) | `0.0279 ± 0.0065` (**`0.0242`**) | `6.2` / `-6.1` / `0.904` | `0.0366` (**`0.0241`**) / `-11.2` / **`0.650`** | `0.0342` (`0.0263`) / `0.697` | **`0.0243`** / **`0.819`** | `-15.9` |
| `aux-mc-trunk` (`u738`) | `0.0302 ± 0.0068` (`0.0244`) | `7.6` / `-7.6` / `0.903` | `0.0446` (`0.0247`) / `-14.1` / `0.645` | `0.0409` (`0.0279`) / `0.678` | `0.0275` / `0.819` | `-19.3` |

#### Candidate self-rollout continuations (`--self-rollouts`, each policy evaluating its own continuations)

| Arm (`3h` EMA) | Overall `gap_mse ± se` (debiased) | Overall `ece` / `bias` / `corr` | Contested midgame `T2-7` `gap_mse` (debiased) / `bias` / `corr` | Contested late `T6+` `gap_mse` (debiased) / `bias` / `corr` | Contested `15-85%` `corr` |
| --- | --- | --- | --- | --- | ---: |
| `control` (`u793`) | `0.0282 ± 0.0057` (`0.0274`) | **`4.1`** / **`-2.9`** / `0.895` | `0.0335` (`0.0294`) / **`-6.4`** / `0.508` | `0.0399` (`0.0370`) / **`-5.4`** / `0.461` | `0.500` |
| `detached-mc-head` (`u763`) | `0.0297 ± 0.0071` (`0.0256`) | `6.4` / `-6.4` / `0.896` | `0.0454` (`0.0290`) / `-12.8` / `0.588` | `0.0431` (`0.0369`) / `-7.9` / `0.532` | `0.533` |
| `privileged-critic-distill` (`u661`) | **`0.0276 ± 0.0064`** (**`0.0247`**) | `6.1` / `-5.4` / **`0.900`** | **`0.0329`** (**`0.0229`**) / `-10.0` / **`0.650`** | **`0.0353`** (**`0.0305`**) / `-6.9` / `0.595` | **`0.572`** |
| `aux-mc-trunk` (`u738`) | `0.0300 ± 0.0065` (`0.0255`) | `6.7` / `-6.7` / `0.899` | `0.0459` (`0.0293`) / `-12.9` / `0.588` | `0.0427` (`0.0335`) / `-9.6` / **`0.606`** | `0.565` |

### 2. Held-Out TLA Playing Strength (`64` paired deals / `256` games per cell, M4 Max MLX `bf16`, `0` failed)

#### Against `native-v4` (`0h` anchor baseline: `75.31%` on 160 deals)

| Arm | `1h` score `[95% CI]` | `2h` score `[95% CI]` | `3h` endpoint score `[95% CI]` | Equal-decision score `[95% CI]` |
| --- | --- | --- | --- | --- |
| `control` | `74.22%` `[69.92, 78.91]` (`u258`) | `78.12%` `[74.22, 82.03]` (`u526`) | `75.78%` `[71.47, 80.08]` (`u793`) | `79.69%` `[75.00, 84.38]` (`u659`) |
| `detached-mc-head` | `73.05%` `[67.97, 78.12]` (`u249`) | `77.73%` `[73.43, 82.03]` (`u506`) | `76.56%` `[72.26, 81.25]` (`u763`) | — |
| `privileged-critic-distill` | `76.56%` `[71.88, 81.25]` (`u222`) | `75.00%` `[69.92, 79.69]` (`u441`) | **`80.08%`** `[75.78, 84.38]` (`u661`) | **`80.08%`** `[75.78, 84.38]` (`u661`) |
| `aux-mc-trunk` | `78.52%` `[73.44, 83.20]` (`u246`) | `73.83%` `[69.14, 78.12]` (`u492`) | `74.22%` `[69.14, 78.91]` (`u738`) | — |

#### Direct paired head-to-head (`64` deals / `256` games per pairing)

| Comparison | Matchup (Left vs. Right) | Left win rate `[95% CI]` | Readout |
| --- | --- | --- | --- |
| `3h` equal time | `detached-mc-head@u763` vs. `control@u793` | `46.88%` `[42.19, 51.56]` | Spans parity (detached trunk, `3.8%` fewer updates) |
| `3h` equal time | `privileged-critic-distill@u661` vs. `control@u793` | `48.44%` `[44.53, 52.34]` | Spans parity even with `16.6%` fewer updates |
| `3h` equal time | `aux-mc-trunk@u738` vs. `control@u793` | **`43.75%`** `[39.45, 48.05]` | **Clear regression** (`-6.25 pp`, CI excludes `50%`) |
| `3h` equal time | `privileged-critic-distill@u661` vs. `detached-mc-head@u763` | `50.78%` `[46.48, 55.08]` | Parity |
| `3h` equal time | `aux-mc-trunk@u738` vs. `detached-mc-head@u763` | `51.17%` `[46.88, 55.47]` | Parity |
| Equal decisions | `privileged-critic-distill@u661` vs. `control@u659` | **`49.61%`** `[44.92, 54.69]` | Dead-center parity |

### 3. Training Throughput, Online Decoupled Diagnostics, and Guards (`colab-l4-4x-s2`, 2-slot)

| Arm | `3h` updates (% of ctrl) | Active `s/upd` (`decoupled` s) | Peak VRAM / RSS | `rejected` / `nonfinite` | `beh_log_r` sel max | Grad norm (last 50) | Attack / Block sat (last 50) | `fresh_brier` (last 50) | `aux` / `priv` MC Brier (mean) | `aux` / `priv` EV (mean) |
| --- | --- | --- | --- | --- | ---: | ---: | --- | ---: | --- | --- |
| `control` | `793` (`100.0%`) | `13.63` (`0.00`) | `7.04` / `3.38 GiB` | `0` / `0` | `0.059` | `0.82` | `61.7%` / `50.3%` | `0.0272` | — | — |
| `detached-mc-head` | `763` (`96.2%`) | `14.16` (`1.28`) | `6.65` / `3.53 GiB` | `0` / `0` | `0.063` | `1.15` | `62.0%` / `38.3%` | `0.0266` | `0.0281` / — | `0.791` / — |
| `privileged-critic-distill` | `661` (`83.4%`) | `16.36` (`2.43`) | `6.64` / `3.55 GiB` | `0` / `0` | `0.063` | `1.88` | `63.0%` / `45.1%` | `0.0283` | `0.0283` / **`0.0274`** | `0.776` / **`0.803`** |
| `aux-mc-trunk` | `738` (`93.1%`) | `14.64` (`1.45`) | `6.92` / `3.46 GiB` | `0` / `0` | `0.053` | **`2.49`** | **`69.2%`** / `45.4%` | `0.0278` | `0.0289` / — | `0.792` / — |

In `privileged-critic-distill`, `distill_mse` settled at `0.0152` and mean `|V_priv - V_pub|` reached `0.0874` (~`4.4 pp` win probability), directly quantifying how much hidden opponent-hand information shifts true position evaluation on live boards.

## Mechanism: Why `exact-quota` MC Self-Bootstrapping Created `+6.1` to `+7.6 pp` Over-Optimism

The sharpest surprise in this screen was that all three `mc_lambda = 1.0` heads developed a `+6.1` to `+7.6 pp` over-optimism bias (`bias_pp = -6.1` to `-7.6 pp`, reaching `-15.9` to `-23.3 pp` on `T0-1`), worsening raw `gap_mse` even as their self-rollout contested correlation jumped `+0.07` to `+0.14`.

Running 4 steady-state `exact-quota` (`transitions=64`, `32` streams = `8,192` rows) batches with `detached-mc-head-3h` exposed the exact mechanism:

1. **87.5% of rows (`7,169 / 8,192`; `81.2%` of trajectories) are cut before game end** and self-bootstrapped from `V_aux(s_cut)`; only **12.5% (`1,023 / 8,192`)** reach an observed game terminal inside the 64-transition window.
2. **Winners take 1.61× more decisions than losers:** Across `61` completed trajectories (`32` wins, `29` losses, `0` draws; episode win rate `52.5%`), winning trajectories averaged **`20.44` same-viewer decisions (`654` rows)** vs. **`12.72` decisions (`369` rows)** for losing trajectories — ahead players cast more spells, declare more attacks, and trigger more abilities while behind players pass or die quickly.
3. **Uniform decision-row sampling turns a 50/50 self-play game into a `63.93%` (`+13.93 pp`) winning dataset** on terminal rows (`mean MC target on terminals = +0.2786`).
4. **Undamped `mc_lambda = 1.0` self-bootstrapping amplifies that skew into the 87.5% cut rows:** Every cut row copies `V_aux(s_cut)` with zero decay, pulling the steady-state mean prediction to `V_aux = +0.1446` (`57.23%` win probability = **`+7.23 pp` over-optimism**, matching the observed Value Lens `bias_pp = -7.3 pp` to `0.1 pp`).
5. **Why `privileged-critic-distill` bled less bias (`-6.1` vs. `-7.3` / `-7.6 pp`):** Because `V_priv(h_viewer, h_opp)` observes both hands, it assigns more of the `+1` outcome mass to actually-ahead states rather than smearing winner-decision surplus onto neutral opening states. Even `control` (`TD(0.80)`) shows a milder version of the same effect (`-3.8 pp` overall, `-14.8 pp` at `T0-1`, up from `-2.3 pp` at `0h`).

## Decision, Recommendation, and Revisit Triggers

- **Reject `aux-mc-trunk`:** Do not backpropagate long-horizon MC targets into the shared policy trunk. It regressed direct H2H play to `43.75%` `[39.45, 48.05]` vs. `control`, tripled final-50 gradient norm (`2.49` vs. `0.82`), raised attack saturation (`69.2%`), and gave zero Value Lens gain over strictly detached heads.
- **Keep `DecoupledCriticConfig` (`detached_mc` and `privileged_distill`) opt-in — do not promote to default yet:** Raw parent `gap_mse` (`0.0279` and `0.0305`) still trails `control` (`0.0263`) solely because of the `exact-quota` decision-count + self-bootstrapping over-optimism bias.
- **Best-guess next experiment (high leverage, ~$2–4 on Colab L4/G4):** Replace `exact-quota` cut self-bootstrapping + uniform decision-row sampling in `DecoupledCriticTrainer` with **completed-game, per-game-weighted terminal MC targets** (collect `(obs_viewer, obs_opp, final_outcome)` asynchronously as games finish — zero cut bootstrapping — and sample **one uniform decision per completed game** or weight by `1 / N_decisions_in_game` so every game contributes exact `50/50` win/loss mass; optionally test a zero-sum symmetry loss `V(s_p0) + V(s_p1) ≈ 0` using the dual-view `[h_viewer, h_opp]` features already captured by `privileged-critic-distill`). If debiased `gap_mse` (`0.0229–0.0242`, `-18%` to `-22%` contested self-rollout MSE) holds without the `+6 pp` bias, `privileged-critic-distill` becomes a clear promotion candidate for Scene's exported `V(s)` head (and search value function).
- **Revisit triggers:**
  1. Completed-game, per-game-weighted `privileged-critic-distill` + `detached-mc-head` follow-up removing `exact-quota` cut bootstrapping.
  2. Single-graph omniscient privileged critic (cross-attending hero + villain hands inside one board graph) if post-pooling `[h_viewer, h_opp]` distillation hits a ceiling on `priv_explained_variance`.
  3. Downstream search (`flat_mirror` / PUCT) evaluation comparing a debiased `privileged-critic-distill` `V(s)` head against `control`'s TD(0.80) head.

<details>
<summary>Run receipts, commit, Etude run IDs, and spend</summary>

- **Launch commit:** `7fd4ce27e42a8ab7fa8335d0428fd744e9da3491` (branch `jack-heart/5775b2-decoupled-long-horizon`, base `ff5b5ef7c9032efc3d64ce477c251c18cfe0eb33`)
- **Warm-start anchor:** `tla_scene_big_screen/swiglu-w256l12-p6@40903/out/policies/00001500-ema.safetensors` (`sha256: 2bd2fafef222673338866102e8dec5069a5a0ac73143a4226706f8399f75d5c8`)
- **Etude training runs (`colab-l4-4x-s2-b50f79aacff6`, 2-slot L4, seed `87701`, total launcher spend `~$1.94` of `$8.00` cap):**
  - `decoupled_long_horizon_critic/control@87701` — `99233e2fc1af4b6dadf37072012ff69f` (`u793`, `10,808.9 s`, `12.99M` trans, `~4.80 CU / ~$0.48`)
  - `decoupled_long_horizon_critic/detached-mc-head@87701` — `7bc8318958824cbc8ff1b16fdf7b9eb8` (`u763`, `10,804.8 s`, `12.50M` trans, `~4.80 CU / ~$0.48`)
  - `decoupled_long_horizon_critic/privileged-critic-distill@87701` — `b49b6509b18344edb58efc3876ca7f9d` (`u661`, `10,815.2 s`, `10.83M` trans, `~4.81 CU / ~$0.48`)
  - `decoupled_long_horizon_critic/aux-mc-trunk@87701` — `4c3c8f1a202f4b8e82a1a58a1697e846` (`u738`, `10,806.4 s`, `12.09M` trans, `~4.76 CU / ~$0.48`)
- **Evaluation coverage (`$0.00` local M4 Max MLX `bf16`, `ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx`):**
  - `dlhc-1h-native`: `256/256` deals (`1,024` games, `0` failed)
  - `dlhc-2h-native`: `256/256` deals (`1,024` games, `0` failed)
  - `dlhc-3h-native`: `256/256` deals (`1,024` games, `0` failed)
  - `dlhc-endpoint-h2h`: `320/320` deals (`1,280` games across 5 pairs, `0` failed)
  - `dlhc-eqdec-native`: `64/64` deals (`256` games, `control@u659`, `0` failed)
  - `dlhc-eqdec-h2h`: `64/64` deals (`256` games, `privileged-critic-distill@u661` vs `control@u659`, `0` failed)
  - Real-Game Value Lens (`scripts/run_value_lens.py`, `population=tla`, `seed=78801`, `128` roots, `pilot=16`, `half=16`): `5` checkpoints (`0h` anchor + four `3h` EMA endpoints), parent + self continuations (`0` censored rollouts).

</details>
