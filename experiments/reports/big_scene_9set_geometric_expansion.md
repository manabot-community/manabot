# Big Scene 9-set geometric expansion curriculum with CRN probes and WSD LR

**Exploratory — paused at `u845`–`u1143` (Colab account out of paid compute units; all four runs queued for auto-resume with saved R2 states, 0 active rentals).** First full-scale combination of `tla-v4` Big Scene (`W384L12_P6`, 41.4M params, RMSNorm + SwiGLU, EMA export), all nine real 17Lands trophy corpora (`FDN, VOW, FRA, TLA, FIN, TMT, MSH, HOB, SPM` — 69,178 playable training pools, 2,360 eligible nonbasic cards), observe-only Periodic CRN Progress Probes, cohort-stratified telemetry, and Warmup-Stable-Decay (WSD) learning rates over 2,500 updates.

## Question and arms

Does staging a 9-set Limited self-play run through a geometric cross-set card-pool expansion curriculum (`64 -> 128 -> 256 -> 512 -> 1024 -> 2,360` nonbasics) or uniform set-by-set expansion improve held-out 9-set playing strength over flat 9-set training at `u2500`, and what do the observe-only CRN Progress Probe trajectories (`old` vs `new` cohort against stage-start weights and `native-v4`) tell us about empirical stage-advancement thresholds?

All four arms train from scratch at seed `40902` on standing `tla-v4` `W384L12_P6` (`bf16` CUDA, `streams=256`, `transitions=64`, `minibatch_rows=256`, `epochs=1`, `ema=0.99` with warmup, `checkpoint_weights="ema"`, `#1000` micro-batch VRAM caps ~14.4 GiB, `tau` on standing 4,000-update `IterationSchedule`), with `progress_probe_every=50` and `progress_probe_deals=63` (7 deals per set × 4 crossed legs = 252 games per cohort/opponent cell; 504g single-cohort, 1,008g two-cohort).

| Arm | Frozen R2 launch ID (`big_scene_9set_jace_r2`) | Deck schedule (`same_group_prob=1.0`, equal 1/9 set weights at full pool) | WSD LR (`warmup_updates=25`, peak `1e-4` -> `1e-5` cosine) |
| --- | --- | --- | --- |
| `flat-9set` | `flat-9set@40902` | Control: all 9 sets and all 69,178 real train pools from `u1` | Decay `u1501 -> u2500` (1,000u) |
| `geometric-expansion-fast` | `jace-geometric-fast@40902` | Cross-set top `64 -> 128 -> 256 -> 512 -> 1024 -> full` nonbasics, 150u/stage (full at `u750`) | Decay `u1501 -> u2500` (1,000u) |
| `geometric-expansion-slow` | `jace-geometric-slow@40902` | Same nested ladder, 250u/stage (full at `u1250`) | Decay `u1751 -> u2500` (750u) |
| `set-by-set-9` | `set-by-set-9@40902` | Uniform set-by-set `FDN -> VOW -> FRA -> TLA -> FIN -> SPM -> TMT -> HOB -> MSH`, 100u/stage (full at `u800`) | Decay `u1501 -> u2500` (1,000u) |

## Interim held-out results (`u250`–`u1000`, local M4 Max MLX)

All 126 eval tournaments (`2,016` matches, `0` failed, 16 disjoint playable held-out deals/set = 64 games/set, 576 games per arm/update vs `native-v4`) for checkpoints stored before Colab CU exhaustion:

### `u250` vs `native-v4` (`576` valid games/arm)

| Arm | Active stage at `u250` | FDN | VOW | FRA | TLA | FIN | TMT | MSH | HOB | SPM | 9-set mean |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `flat-9set` | `all-9set` (2,360 cards) | 35.9% | 37.5% | 39.1% | 32.8% | 32.8% | 50.0% | 43.8% | 42.2% | 43.8% | **39.8%** |
| `set-by-set-9` | `FDN+VOW+FRA` (3/9 sets) | 39.1% | 34.4% | 40.6% | 26.6% | 34.4% | 46.9% | 25.0% | 37.5% | 31.2% | **35.1%** |
| `geometric-expansion-fast` | `cards-128` | 26.6% | 34.4% | 31.2% | 17.2% | 29.7% | 50.0% | 31.2% | 34.4% | 35.9% | **32.3%** |
| `geometric-expansion-slow` | `cards-64` | 26.6% | 28.1% | 23.4% | 20.3% | 23.4% | 50.0% | 31.2% | 35.9% | 35.9% | **30.6%** |

### `u500` vs `native-v4` (`576` valid games/arm)

| Arm | Active stage at `u500` | FDN | VOW | FRA | TLA | FIN | TMT | MSH | HOB | SPM | 9-set mean |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `flat-9set` | `all-9set` (2,360 cards) | 40.6% | 51.6% | 54.7% | 42.2% | 54.7% | 60.9% | 46.9% | 62.5% | 46.9% | **51.2%** |
| `geometric-expansion-fast` | `cards-512` (22% of pool) | 39.1% | 51.6% | 54.7% | 43.8% | 46.9% | 65.6% | 50.0% | 60.9% | 48.4% | **51.2%** |
| `set-by-set-9` | 6/9 sets (`FDN..SPM`) | 56.2% | 54.7% | 54.7% | 43.8% | 50.0% | 62.5% | 43.8% | 43.8% | 46.9% | **50.7%** |
| `geometric-expansion-slow` | `cards-128` | 35.9% | 37.5% | 37.5% | 23.4% | 45.3% | 50.0% | 35.9% | 56.2% | 39.1% | **40.1%** |

### `u750` vs `native-v4` (`576` valid games/arm)

| Arm | Active stage at `u750` | FDN | VOW | FRA | TLA | FIN | TMT | MSH | HOB | SPM | 9-set mean |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `flat-9set` | `all-9set` | 53.1% | 54.7% | 64.1% | 60.9% | 62.5% | 65.6% | 57.8% | 67.2% | 60.9% | **60.8%** |
| `set-by-set-9` | 8/9 sets (all except MSH) | 56.2% | 62.5% | 67.2% | 59.4% | 60.9% | 67.2% | 46.9% | 59.4% | 60.9% | **60.1%** |
| `geometric-expansion-fast` | `cards-1024 -> full` | 56.2% | 60.9% | 68.8% | 45.3% | 51.6% | 73.4% | 57.8% | 59.4% | 54.7% | **58.7%** |
| `geometric-expansion-slow` | `cards-256` | 42.2% | 43.8% | 60.9% | 29.7% | 57.8% | 68.8% | 48.4% | 51.6% | 53.1% | **50.7%** |

### `u1000` vs `native-v4` (`576` valid games/arm; `geometric-expansion-fast` & `slow` paused at `u845`/`u865`)

| Arm | Active stage at `u1000` | FDN | VOW | FRA | TLA | FIN | TMT | MSH | HOB | SPM | 9-set mean |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `flat-9set` | `all-9set` | 62.5% | 67.2% | 75.0% | 59.4% | 67.2% | 68.8% | 64.1% | 67.2% | 60.9% | **65.8%** |
| `set-by-set-9` | `all-9set` (full from `u800`) | 59.4% | 62.5% | 70.3% | 57.8% | 60.9% | 71.9% | 56.2% | 65.6% | 65.6% | **63.4%** |

Early read before consolidation (`u1000`–`u2500` pending Colab CU top-up): `geometric-expansion-fast` matched `flat-9set` at `u500` (51.2% vs 51.2%) despite training on only 512 nonbasic cards (22% of the 9-set pool), and trailed `flat-9set` by only 2.1 pp at `u750` (58.7% vs 60.8%) right as it reached the full 2,360-card pool; `set-by-set-9` jumped +9.3 pp on MSH (46.9% -> 56.2%) immediately after MSH entered at `u800` and sits 2.4 pp behind `flat-9set` at `u1000` (63.4% vs 65.8%). The primary question remains open until all four arms complete `u1250`, `u1750`, and `u2500` WSD consolidation + `u2500` head-to-head.

## Method, confounds, and cost

- **Cross-set geometric expansion projection:** Card frequency is normalized per set (equal weight across all 9 sets) and interleaved across `WUBRGWUBRGMC` so `cards-64` spans all five colors plus multicolor/colorless lands (`31` spells, `29` creatures, `4` nonbasic lands). Projected stages `64..1024` use 1,024 deterministically subsampled train pools per set (9,216 decks/stage, 115,258 total decks across 54 groups, ~2.7 GiB peak RSS during admission) while the final `full` stage uses all 69,178 unchanged real train pools — matching `flat-9set` and `set-by-set-9` identically during consolidation. Each geometric expansion run writes `out/deck-pool-audit.json`.
- **Strongest confounds:** Single seed (`40902`) per arm (exploratory — cannot separate small effects from seed variance); projected early geometric expansion stages change card-pool size, power level, duplicate copies, and deck coherence together; `geometric-expansion-slow` delays WSD decay to `u1751` (`750u` decay vs `1,000u` on the other three arms).
- **Clocks and evaluation:** Report updates, active training hours (`training_seconds`, excluding `time/progress_probe`), `time/progress_probe` overhead, games, and environment decisions alongside scores. Held-out evaluation plays disjoint playable held-out pools separately on each of the 9 sets locally on M4 Max MLX (`ETUDE_EVAL_WORKERS=1`, `$0` rental): 16 deals/set on the every-250u ladder vs `native-v4`, 32 deals/set at `u2500` vs `native-v4` (288 deals = 1,152 games/arm), and 32 deals/set direct paired head-to-head across all 6 arm pairs at `u2500` (32 disjoint deals fit inside FIN's 76 playable held-out pools).
- **Hardware and cap:** Colab ONLY — pack all four arms (`4 x 16 GiB = 64 GiB`) onto shared `colab-g4-s8` alongside sibling tasks (`MTG-691`, `98287f`), falling back to `colab-l4-4x-s2` if G4 returns 503. Declared cap is `$24.00` (`$6.00`/run original cap; `$22.50` cap / `$5.60` per run on clean `big_scene_9set_jace_r2` so combined ceiling stays under `$24.00`, `max_hours=11.9` per Colab G4 lease rule, `16` attempts; Colab CU billing).

## Operational log and run provenance

- **2026-12-11 (operational):** Updated `max_hours` from `120.0` to `11.9` at commit `002984f8176f` before any run started (cancelling the `$0.00` queued admission at `051de89692`) to comply with the Colab G4 11.9h lease rule, and submitted all four arms onto `colab-g4-s8` under a `$24.00` ceiling.
- **2026-12-11 (blocked on R2 account split):** All four arms placed on `colab-g4-s8-4cea2837dde6` and ended `lost (input_undelivered)` during input preparation (`~$0.26` estimated across attempts; `~$0.04` committed in `etude limits`) because the five new corpora (`FIN, TMT, MSH, HOB, SPM`) had been published to the legacy R2 account rather than active Etude Server R2 account `0c2116589ccf3a86ed97e12f122b37e4`.
- **2026-12-12 (operational — unblocked R2 & fixed 5 Scene projection bugs across 9-set mechanics):** After all five missing corpora were copied to `0c2116589ccf3a86ed97e12f122b37e4`, resuming at `570a39058a64` verified all nine corpora on `colab-g4-s8-4cea2837dde6`, but `flat-9set` failed at `u1` with `GameErrorLimit` (`MSH` `Ward—GetCounters` hitting `unknown resolving cost` in `scene/choices.rs` and `SPM` `Effect::ChooseValue(CardName)` hitting `missing replacement batch` in `scene/replacements.rs`). Cancelled the three running sibling arms (`u0`–`u16`), fixed those two Scene projection bugs plus three more found by a local 9-set Scene sweep (`FIN` `GameEvent::Proliferated` completion in `scene/execution.rs`, `FRA` `Decision::ExileLinked` opponent-hand visibility in `flow/selection_sampling.rs`, and `HOB` stripping runtime `ManaCost.purpose` inside `CostComponent::AnyOf` in `scene/choices.rs` — verified 0 errors across 2,304 games / 457,693 decisions across all 9 sets) at commit `ab5398067400`.
- **2026-12-12 (operational — clean `big_scene_9set_jace_r2` launch, L4 fallback & G4 packing):** Because resuming the original `flat-9set` run ID re-read its pre-fix `out/game-attempts/0000.jsonl` ledger at startup, launched all four arms fresh from `u0` at `ab5398067400` under experiment label `big_scene_9set_jace_r2` with a `$22.50` cap (`$5.60`/run; combined spend across `big_scene_9set_jace` + `big_scene_9set_jace_r2` stays under `$24.00`). While Colab G4 returned HTTP 503, `flat-9set@40902` trained on `colab-l4-4x-s2` fallback (`u0 -> u502` where attempt 2 hit `exit 137`, resumed cleanly from `u500` state save; later hit cumulative 11.9h `out_of_time` at `u1058`, extended to `max_hours=23.8` and resumed on L4 `f40ab6816291`). All three curriculum arms trained together on fresh 11.9h G4 `colab-g4-s8-e3b5f703af8e`.
- **2026-12-12 (operational — paused on Colab CU exhaustion & renamed curriculum vocabulary):** At `~20:31 UTC`, Colab account paid compute units reached `0` (`Colab account has no paid compute units remaining`), ending both `colab-g4-s8-e3b5f703af8e` and `colab-l4-4x-s2-f40ab6816291` cleanly with 0 active rentals and all four runs auto-queued (`retrying after machine_lost`) with saved states in R2 (`u815`–`u1138`). Scored all stored `u250`–`u1000` checkpoints locally on M4 Max MLX (`126` eval runs, `2,016` matches, `0` failed). Renamed curriculum identifiers, file/report paths, and headings from `jace` to `geometric expansion` while keeping frozen `big_scene_9set_jace_r2` R2 launch IDs mapped via `LAUNCH_ALIASES` so training auto-resumes seamlessly once Colab CU are topped up.

### Active runs (`big_scene_9set_jace_r2`, commit `ab5398067400`)

| Arm | Run ID (`big_scene_9set_jace_r2`) | Saved state / updates | Stored checkpoints | State (at `20:58 UTC`) | Launcher cost |
| --- | --- | --- | --- | --- | --- |
| `flat-9set` | [`2e409ff326ed4ede8cfd5c44e11cd67f`](https://server.etude.gg/runs/2e409ff326ed4ede8cfd5c44e11cd67f) | `u1138` / `u1143` | `u0, u250, u500, u750, u1000` | `queued (retrying; 0 Colab CU)` | `~37.69 CU (~$3.77)` |
| `geometric-expansion-fast` (`jace-geometric-fast@40902`) | [`a6e51d1f59b943b9930c771d21903df1`](https://server.etude.gg/runs/a6e51d1f59b943b9930c771d21903df1) | `u832` / `u845` | `u0, u250, u500, u750` | `queued (retrying; 0 Colab CU)` | `~15.69 CU (~$1.57)` |
| `geometric-expansion-slow` (`jace-geometric-slow@40902`) | [`f43184dd73c645d4bd21e3c872b9a050`](https://server.etude.gg/runs/f43184dd73c645d4bd21e3c872b9a050) | `u815` / `u865` | `u0, u250, u500, u750` | `queued (retrying; 0 Colab CU)` | `~16.72 CU (~$1.67)` |
| `set-by-set-9` | [`9a3ec8ed56b24043a04d64c160c1cd51`](https://server.etude.gg/runs/9a3ec8ed56b24043a04d64c160c1cd51) | `u1026` / `u1049` | `u0, u250, u500, u750, u1000` | `queued (retrying; 0 Colab CU)` | `~16.72 CU (~$1.67)` |

### Superseded pre-fix runs (`big_scene_9set_jace`, commits `002984f8176f` / `570a39058a64`, `~$2.71` committed)

| Arm | Run ID | State |
| --- | --- | --- |
| `flat-9set@40902` | [`cbed80538fd147679e0abf02a026e356`](https://server.etude.gg/runs/cbed80538fd147679e0abf02a026e356) | `failed` (`input_undelivered` on `002984f8`, then `GameErrorLimit` at `u1` on `570a3905`) |
| `jace-geometric-fast@40902` | [`dde25fb39bad4244a80b40a9a77569cf`](https://server.etude.gg/runs/dde25fb39bad4244a80b40a9a77569cf) | `cancelled` at `u16` on `570a3905` |
| `jace-geometric-slow@40902` | [`f1080ea59b6948c69728a33f92b28d53`](https://server.etude.gg/runs/f1080ea59b6948c69728a33f92b28d53) | `cancelled` at `u7` on `570a3905` |
| `set-by-set-9@40902` | [`86a6fcd9c0fd43a4bb3c1c40afe57766`](https://server.etude.gg/runs/86a6fcd9c0fd43a4bb3c1c40afe57766) | `cancelled` at `u0` on `570a3905` |
