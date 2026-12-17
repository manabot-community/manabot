# Decoupled Long-Horizon Critic: Detached MC Head, Privileged Distillation, and Aux MC Trunk

*Exploratory screen (pre-run design committed before launch; tracks hosted Etude queue item `q_8cc9474a42` / inquiry `credit-assignment`).*

## Question

Can decoupling long-horizon value estimation (`mc_lambda = 1.0`) from Scene's short-horizon GAE/TD policy critic (`value_lambda = 0.80`) break the ~3-decision TD calibration bottleneck on Real-Game Value Lens (`gap_mse`, RMSE, Brier, 10-bin ECE, and correlation — especially on contested midgame `T2-7` and contested late `T6+` positions) without rattling the shared policy trunk or hurting held-out TLA playing strength — and does Rao-Blackwellizing MC targets through an asymmetric privileged critic seeing the opponent's hand reduce contested-board value error further?

## Motivation

In the preceding 5-arm `scene_value_calibration` screen (`q_b492a12768`), standing `control` (`filter_scope="actor_critic"`, scalar MSE, `gap_mse = 0.0295`, RMSE `17.2 pp`, corr `0.887`) beat `critic-hl-gauss-filtered` (`0.0333`) and all three `filter_scope="actor"` arms (`0.0367–0.0396`, ~1.9× slower per update at matched wall clock), while `scene-credit-assignment-forks` earlier showed that raising `value_lambda` to `0.95` directly on the shared GAE critic doubled value loss and grad norm and regressed H2H play to `46.88%`. That points directly to a **horizon + information bottleneck** rather than critic loss shape alone: the shared GAE critic must stay short-horizon for low-variance policy advantages, while an exported long-horizon value head needs full-horizon uncensored credit without paying a ~1.9× trunk backward penalty or destabilizing policy updates.

## Design

### Four-arm continuation screen (packed on one Colab G4, `<= $8.00` cap)

All four arms warm-start **Scene `W256L12_P6`** (19.25M parameters, RMSNorm + SwiGLU, 6-layer rotary Transformer program encoder, `card_frames=False`) from the canonical mature champion `tla_scene_big_screen/swiglu-w256l12-p6@40903` update `1500` EMA (`76.8M` learner decisions, `75.31%` vs. `native-v4`, pinned in `experiments/post_plateau_exit.py`) and continue closed-deck TLA trophy self-play (`batch_closure="exact-quota"`, `transitions=64`, `256` streams = `16,384` decisions/update, post-plateau flat `3.0e-5` LR after 5-minibatch warmup, mature `tau = 0.00786`, `advantage_quantile=0.75`, `min_advantage=0.01`, `minibatch_rows=256`, `epochs=1`, `logit_z_loss=1e-4`, `ema=0.99` with warmup) for **3.0 active hours (`10,800 s`)** on shared seed `87701`, checkpointing every `0.5` active hours (`1,800 s`):

| Arm | GAE policy critic | Exported `V(s)` head | Long-horizon target & sampling | MC grads into trunk? | What it isolates |
| --- | --- | --- | --- | --- | --- |
| `control` | Standing GAE (`value_lambda=0.80`, top-25% `\|A\|`) | Standing GAE `value` | `TD(0.80)` on top-25% `\|A\|` rows | Yes (GAE only) | Standing `tla-v4` post-plateau baseline |
| `detached-mc-head` | Standing GAE (identical to `control`) | Detached `aux_value` (`lr=1e-4`, EMA `0.99`) | `MC(lambda=1.0)` (exact terminal outcomes + self-bootstrap at exact-quota cuts) on `4,096` uniform uncensored rows/upd | **No** (strict `detach()`) | Pure horizon + uncensored readout fix with zero trunk perturbation |
| `privileged-critic-distill` | Standing GAE (identical to `control`) | Detached `aux_value` distilled from `V_priv(h_viewer, h_opp)` | `sg(clamp(V_priv, -1, 1))` on `4,096` uniform uncensored rows/upd; `V_priv` sees viewer + opponent-hand Scene features (`_policy_inputs_for_players`) trained on `MC(1.0)` | **No** (strict `detach()`) | Whether hidden opponent-hand variance reduction beats raw MC targets on contested midgame/late boards |
| `aux-mc-trunk` | Standing GAE (identical to `control` for advantages) | `aux_value` (`lr=1e-4`, EMA `0.99`) | `MC(1.0)` on active minibatch (`trunk_weight=0.25`) + `4,096` uniform uncensored detached readout rows/upd | **Yes** (`0.25` weight, frozen head during trunk pass) | Representation vs. readout limit: whether damped MC trunk gradients improve `V(s)` and/or held-out play |

- **Exact-quota unbiased MC returns:** Terminal trajectories receive exact signed game outcomes `{-1, 0, +1}`; unfinished trajectories cut at the exact-quota boundary bootstrap from the decoupled critic's own frozen prediction (`V_aux` or `V_priv`) clamped to `[-1, 1]`, eliminating survivorship/length bias without abandoning `exact-quota` throughput.
- **Zero-init privileged residual:** `PrivilegedValueHead(h_viewer, h_opp) = base_mlp(h_viewer) + residual_mlp(cat[h_viewer, h_opp])` initializes `base_mlp` from the parent's trained `value` MLP and zero-initializes the residual output layer, so step 0 begins at full parent calibration (`corr ~0.89`) and learns only the opponent-hand correction without cold-start corruption.
- **Portable checkpoint compatibility:** `aux_value` (and its EMA) matches `Policy.value`'s exact parameter layout and is exported as `value.*` in portable `.safetensors` milestones while keeping live GAE critic weights intact in training and continuation saves. All decoupled critic forward/backward time is charged inside `time/learning` (`training_seconds`).
- **Hardware & cost cap:** Colab G4 only (`--rent colab-g4-s8`, zero RunPod). Each arm requests `tla_trophy.training_resources(W256L12_P6)` (`10 GiB VRAM / 9 GiB RAM / 2 vCPUs`), `max_hours=4.0`, and `max_usd=$2.00` (**$8.00 total hard cap**; expected paid spend ~$3–4).
- **Matching clocks:** Primary comparison is **equal active training time (`3.0 h`)**; if any challenger processes `<85%` of `control`'s learner transitions in `3.0 h`, `eval_jobs` also scores `control` at equal learner transitions.

### Evaluation (`$0` local M4 Max MLX `bf16`)

1. **Real-Game Value Lens (`scripts/run_value_lens.py`):** Capture one shared 128-root held-out TLA root pack (`--population tla --games 128 --roots 128 --pilot 16 --half 16 --streams 16 --seed 78801 --backend mlx --precision bf16`) on the `0h` `u1500-ema` parent anchor (or reuse the cached `u1500-ema` pack if byte-identical), then score the `0h` anchor and all four `3h` EMA endpoints under both **parent continuations** and **candidate self-rollouts (`--self-rollouts`)**. Report split-half `gap_mse ± se`, `gap_rmse_pp`, `brier`, 10-bin `ece_pp`, `bias_pp`, `corr`, `miss20_pct`, and `sign_flip_pct` across `overall`, `contested (15-85%)`, `contested midgame (T2-7)`, `contested late (T6+)`, and turn buckets.
2. **Held-out playing strength (`etude eval`, `ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx`):**
   - `64` paired closed-deck TLA deals (`256` games) vs. `native-v4` at `1h`, `2h`, and `3h` active time.
   - Direct paired head-to-head (`64` deals / `256` games per pairing) at `3h` active time (`detached-mc-head`, `privileged-critic-distill`, and `aux-mc-trunk` vs. `control`, plus `privileged-critic-distill` vs. `detached-mc-head` and `aux-mc-trunk` vs. `detached-mc-head`).

### Strongest confound & expectation

- **Strongest confound:** One training seed (`87701`) per arm over a `3.0 h` continuation window, plus the dual-view privileged encoder approximation (`[h_viewer, h_opp]` combines opponent hand representations after 12-layer board encoding rather than cross-attending individual hero and villain hand cards inside a single omniscient graph). If `privileged-critic-distill` beats `detached-mc-head` even under post-pooling fusion, a single-graph privileged critic has even more headroom; if `privileged-critic-distill` matches `detached-mc-head` while `priv_mc_brier` beats `aux_mc_brier`, we can tell directly whether the bottleneck is distillation capacity or privileged representation.
- **Expectation:** `detached-mc-head` should cut `contested late (T6+)` and overall Value Lens `gap_mse` / `ece_pp` at ~1.05–1.10× control wall time while preserving full held-out playing strength; `privileged-critic-distill` should achieve lower online `priv_mc_brier` than `aux_mc_brier` and test whether distilling that variance-reduced target improves midgame (`T2-7`) Value Lens calibration; `aux-mc-trunk` tests whether gently shaping the trunk with MC targets improves Value Lens further without the `value_lambda=0.95` policy regression.

## Results

*Pending launch (`experiment-run`).*
