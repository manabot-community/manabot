# Scene V(s) Calibration Screen: `filter_scope=actor`, WDL (3-bin), and HL-Gauss

*Exploratory screen (pre-run design committed before launch; tracks hosted Etude queue item `q_b492a12768`).*

## Question

Does removing critic advantage-censoring (`filter_scope="actor"`, supervising the critic on 100% of collected decisions instead of only the top 25% by `|advantage|`) and/or replacing Scene's unbounded scalar MSE value head with a bounded distributional value head — **3-bin WDL** (`categorical_value_loss`) or **21-bin HL-Gauss** (`bins=21`, `sigma_ratio=0.75`, centers evenly spaced over `[-1, +1]`) — improve Real-Game Value Lens calibration (`gap_mse`, RMSE, correlation, Brier, 10-bin ECE across game phases) and held-out playing strength on standing Scene (`W256L12_P6`)?

## Design

### Five-arm comparison (packed on one Colab G4, `<= $15` cap)

All five arms train **Scene `W256L12_P6`** (19.25M parameters, RMSNorm + SwiGLU, 6-layer rotary Transformer program encoder, `card_frames=False`) from scratch on the 7,859 closed-decklist TLA trophy training pools (`tla-v4`: `batch_closure="exact-quota"`, `transitions=64`, `256` streams = `16,384` decisions/update, `160M`-decision schedule, `advantage_quantile=0.75`, `min_advantage=0.01`, `tau_scale=0.1`, `minibatch_rows=256`, `epochs=1`, `logit_z_loss=1e-4`, `ema=0.99` with warmup, EMA checkpoints) for **3.0 active hours (`10,800 s`)** on shared seed `84201`, checkpointing every `0.5` active hours (`1,800 s`):

| Arm | `filter_scope` | Critic rows / update | Value head | Critic loss | What it isolates |
| --- | --- | ---: | --- | --- | --- |
| `control` | `actor_critic` | ~25% (`~4,096`) | Scalar (`1`) | MSE on `[-1, +1]` | Standing `tla-v4` Scene baseline |
| `critic-all-rows` | `actor` | 100% (`16,384`) | Scalar (`1`) | MSE on `[-1, +1]` | Removing critic advantage-censoring alone |
| `critic-wdl` | `actor` | 100% (`16,384`) | 3-bin WDL (`3`) | Categorical CE vs. `categorical_lambda_returns` | WDL vs. scalar MSE on 100% critic rows |
| `critic-hl-gauss-filtered` | `actor_critic` | ~25% (`~4,096`) | 21-bin HL-Gauss (`21`) | Cross-entropy vs. Gaussian-smoothed TD(`λ`) | HL-Gauss alone at control speed (~1.0×) |
| `critic-hl-gauss` | `actor` | 100% (`16,384`) | 21-bin HL-Gauss (`21`) | Cross-entropy vs. Gaussian-smoothed TD(`λ`) | HL-Gauss + 100% critic rows interaction |

- **Hardware & cost cap:** Colab G4 only (`--rent colab-g4-s8`, zero RunPod). Each arm requests `10 GiB VRAM / 9 GiB RAM / 2 vCPUs` (`tla_trophy.training_resources(W256L12_P6)`), packing all five arms concurrently on one `colab-g4-s8`. Spending cap is **$2.75/arm ($13.75 total <= $15.00 cap)**; expected paid spend is ~$5–7.
- **Matching clocks:** Primary comparison is **equal active training time (`3.0h`)** because `filter_scope="actor"` runs 4× as many learner minibatches per update (~1.5–1.9× slower per update). Every `actor`-only arm is also compared against `control` and `critic-hl-gauss-filtered` at **equal learner decisions** using their `0.5h`-grid checkpoints closest to the `actor`-only arms' final `learner_transitions`, separating per-decision calibration efficiency from equal-compute wall-clock payoff.

### Evaluation (`$0` local M4 Max MLX `bf16`)

1. **Real-Game Value Lens (`scripts/run_value_lens.py`):** Capture one shared 128-root held-out TLA root pack (`--population tla --games 128 --roots 128 --pilot 16 --half 16 --streams 16 --seed 78801 --backend mlx --precision bf16`) on the `3h` `control` EMA checkpoint, then score all five `3h` endpoints (plus equal-decision `control` / `critic-hl-gauss-filtered`) under both **parent continuations** and **candidate self-rollouts (`--self-rollouts`)**. Report split-half `gap_mse ± se`, `gap_rmse_pp`, `brier`, 10-bin `ece_pp`, `bias_pp`, `corr`, `miss20_pct`, and `sign_flip_pct` across `overall`, `contested (15-85%)`, `contested midgame (T2-7)`, `contested late (T6+)`, and turn buckets (`T0-1`, `T2-4`, `T5-7`, `T8+`).
2. **Held-out playing strength (`etude eval`, `ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx`):**
   - `64` paired closed-deck TLA deals (`256` games) vs. `native-v4` at `1h`, `2h`, and `3h` active time (plus equal-decision checkpoints).
   - Direct paired head-to-head (`64` deals / `256` games per pairing) at `3h` active time (all four challengers vs. `control`, plus `critic-wdl` vs. `critic-all-rows`, `critic-hl-gauss` vs. `critic-all-rows`, `critic-hl-gauss` vs. `critic-wdl`, and `critic-hl-gauss` vs. `critic-hl-gauss-filtered`) and at equal learner decisions.

### Strongest confound & expectation

- **Strongest confound:** One training seed (`84201`) per arm and a 3.0-hour horizon (~12–27M decisions, ~60–65% vs. `native-v4`), plus the wall-clock asymmetry between `filter_scope="actor"` (100% critic rows, ~4× learner work/update) and `filter_scope="actor_critic"` (25% critic rows). Any promotion candidate from this 1-seed screen should either win cleanly at matched active time without regressing play or be confirmed on a second seed / longer horizon.
- **Expectation:** Bounded distributional heads (especially 21-bin HL-Gauss) should reduce contested-board `gap_mse`, Brier, and 10-bin ECE relative to unbounded scalar MSE, with `critic-hl-gauss-filtered` testing whether most of that calibration win arrives at ~1.0× control speed while `critic-all-rows` / `critic-wdl` / `critic-hl-gauss` test whether uncensoring the bottom 75% of rows adds enough extra calibration to justify the learner-time overhead.

## Results

*Pending launch (`experiment-run`).*
