## Engine measure — one planned slice for Impending

Use `e1ce87a8ac` as the pre-optimization reference. The branch picked up `5d98d7a3e4` after card-perf measured `b9700ccbfd` → `3ae53119a4`. The original pair and sweep remain in `.lf/scratch/perf/notes.md`. Raw results below are in `.lf/scratch/perf/measure/`.

### Ordinary games after sync

Mac arm64, Rust 1.98.1, two Cargo jobs, one Rayon thread, separate targets and the same workspace defaults. Built with `cargo build --locked --release --example bench_steps --example bench_search --manifest-path managym/Cargo.toml`, without the benchmark feature. Each executable ran once under `/usr/bin/time -l`, separately from sampling. Use retired instructions for the comparison on this shared host.

| Workload | Base instructions | HEAD instructions | Change | Base → HEAD timing |
|---|---:|---:|---:|---|
| `bench_steps` | 25,896,846,781 | 25,800,824,626 | -0.371% | 46,115.5 → 48,967.7 steps/s |
| `bench_search` | 311,462,686,118 | 311,672,857,095 | +0.067% | 24.904 / 0.597 → 32.863 / 0.872 s total / worst |

Both revisions matched card-perf. Steps played 512 games and 119,452 steps, zero caps, digest `143573614047661880`. Search ran 40 decisions per seed with 6,400 / 6,912 / 6,464 simulations, zero cap hits and digests `315857608085864485`, `4742163620004439216`, `17561986124750677614`. All action counts and full BLAKE3 score hashes matched.

Search wall time rose 32% in this pair. Involuntary switches rose from 595 to 3,520 and process user time rose from 24.83 to 26.89 s. The same HEAD executable took 24.429 s in the separate sampling run. These timings are too variable to isolate a branch effect. Neither the retired counts nor the profiles identify a new ordinary-board cost worth a slice.

In separate HEAD profiles, `project_full_board` accounted for 172/488 samples under main in steps and `priority_actions` for 1,162/3,491 in search. Ordinary `evaluate_board` shares were 17/488 and 278/3,491. These global costs are already filed under engine-performance in Work `3b068e` and `918709`. The Storm visitor returns before visiting statics without `SpellKeywordGrant`. Explore and Solve run on their own effect arms.

### Constructed boards

Ran `cargo run --locked --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- ral-storm ral-double-storm amalia-explore lively-dirge impending-overlords --sizes 4,8,16`. The separate allocation run used `impending-overlords --allocations --layers characteristics,step:choice,step:resolve,search --sizes 4,8,16`.

All 465 work rows matched card-perf, digest `47b33764d3fef46b4c0282963cab3b604c9d903d8826f2d00de5b462719121ad`. The 36-row allocation run matched byte for byte, digest `e951fad713cd2fe17ef22eff31c2b32e660f59d127b299dacb8dabe7b4ca19cc`. Times are median µs over three operations.

| Impending | 4 | 8 | 16 |
|---|---:|---:|---:|
| Pass with Bolt available (µs) | 13.42 | 20.67 | 37.38 |
| Spend last response (µs) | 39.21 | 97.12 | 342.83 |
| Last response via vector (µs) | 35.96 | 92.96 | 337.33 |
| Last response rebuilds | 4 | 8 | 16 |
| Last response allocated bytes | 165,847 | 510,899 | 1,830,643 |
| Resolution search, eight simulations (µs) | 461.25 | 972.96 | 2,895.29 |
| Resolution search rebuilds | 41 | 69 | 125 |

Quadrupling the number of Overlords multiplied last-response time by 8.7 and allocation traffic by 11.0. The pass with Bolt available rebuilds once. Spending it triggers one rebuild per Overlord on a board of N Overlords and a Mountain. Fixed-width search amplifies the same work. Both Storm boards rebuild once per wave. Amalia rebuilds once for Explore and once for the wipe. Dirge offers 5/9/17 first choices, then 2/3/5 after Gray Ogre. Its search grows with the legal first choices (20/36/68 simulations). No other card-specific repeated work stood out.

### One slice — reuse the layer board while a counter stays present

**Evidence.** The last response spends Lightning Bolt. Each of N separate end-step triggers removes one time counter from its own Overlord, leaving four. At N = 16, macOS `sample` put 864 of 1,128 samples in that `Env::step` (76.6%) inside `evaluate_board`, all via `check_state_based_actions` → `layer_board`. These inclusive samples identify the cost. The achievable speedup remains unmeasured. `measure/fixture.sh` builds a scratch driver against the same uninstrumented release library, using the registered recipe and checkpoint. It forked that decision 4,096 times and checked all 65,536 removals. The sampled 372 µs per replay includes fork and verification. The sample fraction counts only the step itself. Rebuild the driver before enabling benchmark instrumentation.

**Hypothesis and deletions.** A 5 → 4 write leaves the layer-4 condition true. Delete the unnecessary board eviction, trigger-index discard and repeated construction of all N layered views after each such write. Keep the exact counter write and the state-based action check. The goal is to remove the N full rebuilds from this decision. Other trigger and priority work can still grow with board size.

1. In `managym/src/flow/layers.rs`, distinguish a presence dependency from an exact count in `StateReads`. In `ReadSet::condition`, recognize just the existing typed `Compare(Property(This, Counters(kind), Sum), Ge, 1)` inside `AllOf`. Leave evaluation and the catalog intact. Merge dependencies through nested, granted and keyword plans. An exact reader anywhere still invalidates on every count change. Leave other comparisons, selectors, aggregates and unknown reads conservative.
2. In `flow/game.rs`, keep advancing `Revisions.counters` on each applicable change. Record the most recent counter revision that could change presence on `TrackedState` and carry it through forks. A changed positive count staying positive is the only exemption. First addition, last removal, stun untap, player counters and untyped writes can conservatively mark presence changed. Keep P/T and keyword invalidation, counter-duration expiry, history and payment dependencies intact.
3. In `flow/statics.rs::DerivedCache::invalidate`, use the cached counter revision to check whether **any** presence change intervened, including across multiple writes. Retain the raw board only when all dependencies permit it. Use the existing counter revision for exact readers and dynamic finalization. No additional field in the size-limited `DerivedCache`, no per-permanent scan on cache hits. Remove the hard-coded claim that every resolution rebuilds from the `standard_staples.rs` state description once verified.

**Focused checks.** Extend `counter_revision_reuses_unrelated_board_and_evicts_counter_readers` with a warmed board and trigger index, a fork, 5 → 4 reuse, 1 → 0 and 0 → 1 type transitions, a boundary followed by another write before a read, and a simultaneous exact reader that changes at 5 → 4. Keep debug fresh-board equality. Run the counter and stun tests, the DSK Overlord tests (including copies and normal casting), and `bench_states staples_reach_their_choices` in debug. Preserve both the single pass with Bolt available and the full countdown after targeting, including intervening conditions, priority, complete offers, observations, and `skip_trivial`.

**Keep only a measured win.** Compare to this pre-optimization HEAD on the same Mac. Repeat the uninstrumented pair and the scratch replay, then all five states and the separate allocation pass at 4/8/16. Require identical behavioral digests, scores, choices and simulation counts. Verify fewer rebuilds and allocated bytes, lower last-response time and improvement in vector and fixed-eight-simulation resolution search. Check ordinary instructions and the positive-to-zero case for regressions. Revert a miss or a semantic change.

