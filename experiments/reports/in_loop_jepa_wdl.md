# In-Loop Action-Effect JEPA and 3-Bin WDL (`actor_critic`) on the 9-Set Champion

**Paused after a 10-minute solo G4 abort (`~$0.21` spent of `$15.00` cap, `0` checkpoints, `0` active rentals); Colab then returned `HTTP 503` on both G4 and L4.** The only completed data so far is the `0h` parent baselines below. Both bets are still open.

## The question

The 9-set champion (`geo-fast u2500-ema`) plays broader Limited than the single-set TLA policy, but it lost tactical sharpness. It solves `35/91` (38.5%) of the TLA tactics suite against `51/91` (56.0%) for `tla-u1500-ema`, and it is worst at holding up mana and at threat assessment. We designed one matched-compute warm continuation with three arms to test two cheap fixes:

1. **`control`:** keep training on the 8 non-`MSH` Limited sets with the standing scalar critic.
2. **`action-effect-jepa`:** the same run plus an auxiliary head that predicts the next board's latent from the current board and the chosen action. This is the in-loop version of the Card-JEPA idea that failed offline in `MTG-792`.
3. **`wdl-3bin-ac`:** the same run with a 3-bin win/draw/loss critic under the standing `filter_scope="actor_critic"`. `a7d6d1` had only tested it under `actor` filtering, where it gave the best calibration.

The design called for 2 seeds × 3 arms × 4 active hours under a `$15` cap. Evaluation would cover TLA tactics, seen and strictly unseen sets vs `native-v4`, direct head-to-head, and Value Lens calibration.

## What happened

1. **2026-12-28 (07:55–16:00 UTC):** Colab returned `HTTP 503` on every assignment attempt across `colab-g4-s8` (~4.7h) and `colab-l4-4x-s2` (~3.2h), even with `1,106 CU` of balance and no active runtimes. Cancelled all six queued runs at `$0.00`.
2. **2026-12-30 (00:30–01:55 UTC, revision `53aa9f1b3c4e`):** After >32h idle, `colab-g4-s8-3b9fd789a3d7` (Blackwell RTX PRO 6000 95.6 GiB VRAM, 48 CPUs, 177 GiB RAM, `12.35 CU/hr` = `$1.235/hr`) assigned immediately for `control@94001` (`39` updates in ~10 min, `2.07 CU ≈ $0.21`). Because `etude launch --resume` queues one run at a time (each ~3–5 min for git fetch), `control@94001` arrived alone first, so Etude auto-capped the G4 lease at `$2.40` (`1.94h` deadline), blocking the other runs from packing onto it (`max_hours=11.9`) while triggering `HTTP 412` on a second G4. Terminated the undersized solo G4 at `$0.21` to repack 3-wide, after which Colab immediately returned `HTTP 503` across both `colab-g4-s8` (35 min) and `colab-l4-4x-s2` fallback — and still returned `HTTP 503` on single probes to both G4 and L4 after a 20-minute completely quiet cooldown (`01:31–01:52 UTC`; `1,104.70 CU` balance, `0` active runtimes). Cancelled all queued runs (`0` active rentals) so Colab's anti-churn cooldown can clear. RunPod remains out of scope for this Task.

## What we do have: the `0h` parent anchor

All three local `$0` MLX evaluation pipelines ran end to end on the parent checkpoint. These numbers are the anchor any future endpoint is paired against:

| Probe | Parent (`geo-fast u2500-ema`) | Reference |
|---|---|---|
| TLA tactics, solved / 91 | `35` (38.5%) | heuristic `47` (51.6%), `tla-u1500-ema` `51` (56.0%) |
| Weakest buckets | `holding_up 0/3`, `alpha_strike 2/10`, `threat_assessment 1/6`, `combat_tricks 2/8`, `lethal 7/14` | |
| Value Lens, 128 `TLA+FDN` roots | `ECE 6.91 pp`, `gap_mse 0.0328 ± 0.0049`, `Brier 0.1301`, `corr 0.889`, 0 failed rollouts | `a7d6d1` 3-bin WDL (`actor`): `ECE 4.0 pp` |
| Unseen card-role probe, 854 cards | Macro-F1 `0.769` (`trick 0.444`) | |

The parent also loses to the heuristic on tactics. That gap is more of the motivation than the single-set comparison is: the deficit is absolute, not only relative to a narrower specialist.

## Best guess and next step

Without training data there is no recommendation on either lever. Our prior is unchanged. WDL-on-`actor_critic` is the cheaper and more likely win (calibration from `6.9 pp` toward `~4 pp`, with no inference cost). In-loop JEPA is the longer shot, given that the offline version failed and the in-loop version adds a target-encoder pass to every update.

Relaunch the committed experiment as-is once Colab cooldown clears (or pack all six runs onto one shared `rp-pro6000-s8` host for 4 hours, well inside the `$15` cap, if RunPod is authorized). **Colab G4 launch recipe to avoid the solo-lease trap and `HTTP 412` storm:** first pre-rent one G4 cleanly with `etude rent colab-g4-s8 --hours 11.9 --max-usd 14.00` while zero runs are queued, wait until `etude machines` shows `available` (`~11.3h` window at `$1.235/hr`), then launch Wave 1 (3 runs) onto that G4 (`~4.2h`, `~$5.19`) and Wave 2 (3 runs) onto the same G4 once Wave 1 finishes (`~4.2h`, `~$5.19`, `~$10.60` total including the `$0.21` abort) — or submit atomically via `etude run --rent colab-g4-s8 --resume --detach`. Keep `MSH` out until `4aa838` lands.

## Revisit when

- Colab capacity returns, or RunPod is authorized for this experiment.
- `4aa838` (`MSH`) lands, which allows a 9-set rerun.
- A newer multi-set champion replaces `geo-fast u2500-ema`. If so, re-measure the parent tactics gap first.

<details>
<summary>Appendix: design record and operational log</summary>

### Pre-launch design record

- **Control:** Warm continuation from `big_scene_9set_jace_r2/jace-geometric-fast@40902` (`out/policies/00002500-ema.safetensors`, `W384L12_P6`, 41.4M params, `sha256=d108602d...`) using standing scalar MSE critic and `filter_scope="actor_critic"`, trained on the 8 non-`MSH` Limited sets (`FDN, VOW, FRA, TLA, FIN, TMT, HOB, SPM`; equal `1/8` same-set matchup weights, closed decklists), `batch_closure="exact-quota"` (`streams=256`, `transitions=64`), flat `3.0e-5` WSD learning rate after a 5-update (`81,920`-transition) Adam warmup, and pinned mature `tau = 0.0066826`.
- **Challenger 1 (`action-effect-jepa`):** Identical RL continuation plus an internal residual predictor `(z_t, a_t) -> stop_grad(EMA_BoardEncoder(board_{t+1}))` over live same-viewer self-play transitions (`z_t = [pooled_board_nodes, viewer, turn]` in `3*W`, `a_t = [src, dst, bnd, src*bnd]` in `4*W`), trained with per-slot LayerNorm Smooth-L1 loss (`beta=1.0`, `loss_weight=0.25`, NO VICReg) and an independently clipped predictor optimizer (`lr = 10x policy_lr`, `max_grad_norm = 1.0`). Predictor lives outside `Policy.state_dict` so published checkpoints keep standard scalar schema and zero inference cost.
- **Challenger 2 (`wdl-3bin-ac`):** Identical RL continuation with a 3-bin WDL cross-entropy critic (`categorical_value_loss` against `categorical_lambda_returns`) on standing `filter_scope="actor_critic"`, warm-started from `geo-fast u2500-ema` via value-preserving projection (`W_wdl = [-1.15 w, 0, +1.15 w]`, `b_wdl = [-1.15 b, -4.0, +1.15 b]`) and scaled by `value_loss_weight = 1.5` so critic readout gradient norm matches scalar MSE without starving actor updates under the `0.267` global clip.
- **Matching clock & seeds:** 2 independent seeds (`94001`, `94002`) × 3 arms = 6 runs packed concurrently on Colab (`colab-g4-s8` preferred with `max_hours=11.9`, `colab-l4-4x-s2` fallback; zero RunPod) for **4.0 active hours** (`14,400 s`, checkpointing hourly at `1h, 2h, 3h, 4h`). Primary comparison is matched active wall-clock time (`4.0h`); secondary diagnostic compares equal `learner_transitions` if `action-effect-jepa` trails `control` by >15% transitions.
- **Evaluations (`$0.00` local M4 Max MLX `bf16`, `ETUDE_EVAL_WORKERS=1`, strictly sequential):**
  1. **91-position TLA tactics suite (`subset="tla"`):** overall solved `/91` and deficit buckets (`holding_up`, `alpha_strike`, `combat_tricks`, `lethal`, `threat_assessment`).
  2. **Paired 6-set Limited play (`TLA, FDN, VOW` seen + `DFT, EOE, TDM` strictly unseen; zero `MSH`):** `32` deals/set vs `native-v4` at `0h` parent & `4h` endpoints (`16` deals/set at `2h`), `32` deals/set direct same-seed pairwise H2H across all 3 arms (`1,536` games/pair pooled across 2 seeds), and `16` deals/set `4h` vs `0h` parent.
  3. **Real-Game Value Lens & representation probes:** `128` shared `TLA+FDN` roots captured from `geo-fast-u2500` (`pilot=16, half=16`, parent + candidate self-rollouts; `ECE`, `Brier`, `gap_mse`, `bias_pp`, `corr`) plus 5-fold CV unseen card-role Macro-F1 via frozen `encode_card_rules`.
- **Strongest confounds:**
  1. **Cold Adam warm-start from EMA weights:** `00002500-ema.safetensors` carries no Adam moments, so all 3 arms start with fresh Adam + 5-update warmup (shared identically across all arms, paired against the `0h` parent anchor to isolate warm-start drift).
  2. **Throughput tax on `action-effect-jepa`:** Extra `EMA_BoardEncoder` target pass over `~3,900` next states/update could reduce total transitions in 4.0h; mitigated by batched no-grad compiled BF16 `CardRulesCache` inference and diagnosed directly via the equal-transitions H2H shard and logged `time/jepa_target_forward`.
  3. **Loss-scale sensitivity:** Fixed `jepa_loss_weight=0.25` and `wdl_value_loss_weight=1.5` are single-point choices; pre-clip gradient norms (`numerical/gradient_norm_before`, `numerical/gradient_norm_critic_readout`, `jepa/predictor_grad_norm`) are logged every update to detect any actor starvation immediately.
- **Cost cap:** `$15.00` (`150 CU`) hard ceiling (`6 × $2.40 = $14.40` declared job caps on Colab; `$0.00` local M4 Max MLX evaluations). No pre-set verdict bar — final recommendation will weigh full evidence across tactics, seen/unseen H2H, Value Lens calibration, throughput, and complexity.

### Operational log

- **2026-12-26 (pre-launch G4 packing fix):** `colab-g4-s8` exposes `80 GiB` usable VRAM (`up to 2` hosts), so `16 GiB` reservations quoted an asymmetric `5+1` split across 2 G4s (giving `wdl-3bin-ac@94002` a solo GPU while risking CUDA OOM on the 5-run host, since full-pool `W384L12_P6` peaks at `17–24 GiB` reserved VRAM in `big_scene_9set_geometric_expansion`). Updated `TRAIN_RESOURCES` to `Resources(vram_gb=25, ram_gb=20, vcpus=5)` before launching any runs so all 6 runs pack symmetrically `3+3` across 2 `colab-g4-s8` hosts (`75 GiB <= 80 GiB` VRAM, `15 <= 16` vCPUs per host) at the same `~$1.00/hr/G4` cost (`~$9–10` expected total).
- **2026-12-26 20:21 UTC (launch):** Set `$15.00` experiment cap and launched all 6 runs on `colab-g4-s8` from committed revision `97eb0ee2617bf07b2ef87193142d9083e2713d2f`:
  - `control@94001`: `6b0c45c2f93d41c09961ef4d3aafabf5`
  - `control@94002`: `5f68ec4eb32e4552b08eefec39e0a7a8`
  - `action-effect-jepa@94001`: `3953e3d3560b407182ddc63e0c97eef9`
  - `action-effect-jepa@94002`: `9141a368c0f6405ca797aa7693f3dc4f`
  - `wdl-3bin-ac@94001`: `563cfe7955934d9d82f2965c6aeb7201`
  - `wdl-3bin-ac@94002`: `809ef8b7f2ba4b56ac1c29bbc52c396b`
- **2026-12-28 07:55 UTC (re-launch after cancellation):** Prior 6 queued runs had been cancelled at `$0.00` (zero records in R2) while `stage2_1_deckbuilder_jepa` (`1f4df5`) held Colab capacity. Resumed all 6 runs under the same run IDs on `colab-g4-s8` from `97eb0ee2617bf07b2ef87193142d9083e2713d2f` (`$14.40` in flight under `$15.00` cap).
- **2026-12-28 12:40 UTC (`colab-l4-4x-s2` fallback after G4 HTTP 503):** After ~4.7 hours and 365+ consecutive `Colab has no G4 capacity right now (HTTP 503)` refusals at `$0.00` spent, switched all 6 runs cleanly to the pre-approved `colab-l4-4x-s2` fallback (1 dedicated L4 per run, `Resources(vram_gb=20, ram_gb=20, vcpus=5)`, up to 4 concurrent L4s, matching `flat-9set` `W384L12_P6` L4 peak `18.32 GiB` VRAM / `5.44 GiB` RAM, `~$5–6` expected total <= `$15.00` cap; same 3 arms, 2 seeds, 4.0 active hours, 8 non-`MSH` sets). Also fixed two local-eval CLI bugs (`CheckpointRef.policy.{job,seed}` and `managym.card_definitions_json()`) before any evals ran (commit `6be1ffc0a75e`).
- **2026-12-28 16:00 UTC (paused — Colab HTTP 503 across G4 and L4):** Google Colab also returned `HTTP 503` on every `colab-l4-4x-s2` assignment attempt for 3.2 additional hours (`12:45–16:00 UTC`; >8 hours total across both G4 and L4 despite `1,106.56 CU` balance and `0` active runtimes). Cancelled all 6 queued runs at `$0.00` spent and `0` active rentals to stop the `POST /tun/m/assign` retry storm pending Colab capacity recovery or RunPod authorization. Verified all three `$0` local M4 Max MLX evaluation pipelines end-to-end on the `0h` parent (`geo-fast-u2500`): 91-position TLA tactics `35/91` (`38.5%`, `holding_up 0/3`, `alpha_strike 2/10`, `threat_assessment 1/6`, `combat_tricks 2/8`, `lethal 7/14`; `heuristic 47/91 = 51.6%`), cached `128`-root `TLA+FDN` Value Lens `overall` (`gap_mse 0.0328 ± 0.0049`, `ECE 6.91 pp`, `Brier 0.1301`, `corr 0.8893`, `0` failed rollouts), and 5-fold unseen card-role probe (`0.769` Macro-F1 across `854` unseen cards; `trick 0.444`).
- **2026-12-30 00:30–01:55 UTC (re-launch from `53aa9f1b3c4eda419f892dc8bfb2ed26cb0a42a4`, solo-lease abort at `~$0.21`, then Colab `HTTP 503` on G4 & L4):** After >32h Colab idle, `control@94001` (`6b0c45c2f93d41c09961ef4d3aafabf5`) immediately acquired `colab-g4-s8-3b9fd789a3d7` (Blackwell RTX PRO 6000 95.6 GiB VRAM, 48 CPUs, 177 GiB RAM, `12.35 CU/hr` = `$1.235/hr`) and ran `39` updates cleanly (`2.07 CU ≈ $0.21`, `0` checkpoints written). Because sequential `etude launch --resume` calls take ~3–5 min each for git fetch, `control@94001` landed alone and Etude auto-capped the G4 rental at `$2.40` (`1.94h` deadline, `02:28 UTC`), blocking `control@94002` (`5f68ec4eb32e4552b08eefec39e0a7a8`) and `action-effect-jepa@94001` (`3953e3d3560b407182ddc63e0c97eef9`) from packing onto it (`max_hours=11.9`) while hitting `HTTP 412` on a second G4. Terminated `colab-g4-s8-3b9fd789a3d7` at `00:41 UTC` (`~$0.21` committed) to repack 3-wide across all 6 runs (`6b0c45c2f93d41c09961ef4d3aafabf5`, `5f68ec4eb32e4552b08eefec39e0a7a8`, `3953e3d3560b407182ddc63e0c97eef9`, `9141a368c0f6405ca797aa7693f3dc4f`, `563cfe7955934d9d82f2965c6aeb7201`, `809ef8b7f2ba4b56ac1c29bbc52c396b`). Colab then returned `HTTP 503` on every `colab-g4-s8` attempt (`00:42–01:18 UTC`) and `colab-l4-4x-s2` fallback (`01:28–01:31 UTC`). Cancelled all queued runs (`0` active) and held completely quiet for 20 min (`01:31–01:52 UTC`), then sent single non-retrying `etude rent` probes to `colab-g4-s8` (`colab-g4-s8-5cd8286a49d2`, `01:53 UTC`) and `colab-l4-4x-s2` (`colab-l4-4x-s2-7653f30d901d`, `01:55 UTC`) — both still returned `HTTP 503` (`1,104.70 CU` balance, `0` active runtimes, `~$0.21` of `$15.00` committed, `0` active rentals). Next Colab launch after cooldown clears should pre-rent one G4 (`etude rent colab-g4-s8 --hours 11.9 --max-usd 14.00`) before queuing Wave 1 (3 runs) and Wave 2 (3 runs).

</details>
