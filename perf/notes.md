## Card perf — optimize Impending

Measured engine `3ae53119a4` against the synced Workspace and merge base `b9700ccbfd`. Commit `7bc46eb401` adds only the missing benchmark recipes and checks. All raw data below lives under `.lf/scratch/perf/`.

### Ordinary games

Mac arm64, Rust 1.98.1, two Cargo jobs, serialized builds and runs. Same workspace default members on both revisions, release `--example bench_steps --example bench_search` without benchmark instrumentation. Measured the executables once per revision with `/usr/bin/time -l`. Rejected an initial cached candidate before timing because Cargo still referenced the base archive. Rebuilt all workspace crates and checked distinct executable hashes and candidate dependency paths. Use separate Cargo target directories when reproducing across source archives.

| Measure | Base | Branch | Retired instruction change |
|---|---:|---:|---:|
| Steps, instructions | 25,891,802,151 | 25,834,888,997 | −0.220% |
| Steps/s | 62,296.3 | 62,516.0 | |
| Search, instructions | 311,480,093,590 | 311,572,698,678 | +0.030% |
| Search total / worst reply, s | 24.573 / 0.606 | 24.681 / 0.619 | |

512 games, 119,452 steps, zero capped games, digest `143573614047661880` on both. Search seeds 1–3 each ran 40 decisions, 6,400 / 6,912 / 6,464 simulations, zero cap hits. Digests `315857608085864485`, `4742163620004439216`, `17561986124750677614`, full score hashes and action counts matched. Logs in `{base,head}/bench_{steps,search}.{jsonl,time}`. No evidence of an avoidable ordinary-board scan. The shared keyword visitor still exits before the static scan without SpellKeywordGrant, and Explore and Solve run only on their effect arms. Solved uses the existing designation byte. Use CI Engine Budget for paired Linux timing.

### Constructed states

`CARGO_BUILD_JOBS=2 /usr/bin/lockf -k /tmp/manabot-native-build.lock cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- ral-storm ral-double-storm amalia-explore lively-dirge impending-overlords --sizes 4,8,16`

Each cell below is median microseconds from `states.jsonl`. All 465 work rows matched a second run via `uv run --no-project --python 3.13 python scripts/stress_states.py --suites standard_staples` (5/5 passed). Combined digest `47b33764d3fef46b4c0282963cab3b604c9d903d8826f2d00de5b462719121ad`. Debug `cargo test --locked --manifest-path managym/Cargo.toml --features benchmark --example bench_states staples_reach_their_choices -- --test-threads 2` passed at every default size.

| Checkpoint / operation | 4 | 8 | 16 |
|---|---:|---:|---:|
| Ral, one emblem, cast Opt | 17.04 | 11.79 | 12.79 |
| Ral, one emblem, resolve Storm | 10.50 | 13.25 | 20.29 |
| Ral, two emblems, cast Opt | 12.62 | 12.75 | 13.58 |
| Two emblems, first / second Storm trigger | 13.17 / 11.25 | 16.83 / 15.50 | 24.96 / 23.33 |
| Amalia, creature entry / Case life gain | 11.33 / 9.46 | 11.58 / 11.29 | 13.29 / 16.00 |
| Amalia, Explore / power-20 wipe | 18.29 / 13.75 | 18.21 / 16.83 | 20.58 / 24.67 |
| Lively Dirge, open return choice | 8.29 | 8.79 | 11.71 |
| Dirge, first / second pick | 6.96 / 11.17 | 7.67 / 11.58 | 9.83 / 13.83 |
| Impending, end-step trigger creation | 7.67 | 12.08 | 18.75 |
| Impending, cold characteristics / one counter removal | 4.29 / 13.67 | 8.12 / 21.67 | 18.38 / 38.38 |
| Impending, resolution search (8 simulations) | 476.46 | 983.71 | 2915.17 |
| Impending, last-response choice / vector | 41.08 / 36.54 | 99.17 / 94.12 | 350.08 / 371.79 |

Each Storm trigger makes N copies, rebuilding once. Case sees one entry, then 5 / 9 / 17 life-gain listeners match, with one rebuild for Explore and one for the wipe. Dirge offers 5 / 9 / 17 actions including decline, then 2 / 3 / 5 after Gray Ogre. First-pick search grows from 20 to 36 to 68 simulations, with 47 / 85 / 162 rebuilds. The picks themselves show no subset explosion.

### Scope for engine-measure

Focus on `impending-overlords`, especially `last-response/step:choice`, `last-response/vector` and `resolution/search`. With Lightning Bolt still available, a pass resolves one trigger and rebuilds once. Spending that response lets trivial skipping resolve all N independent triggers, each taking one Overlord from five time counters to four. The debug test verifies both outcomes. Rebuilds are 4 / 8 / 16 over a board of N Overlords and one Mountain. Separate `--allocations` data in `alloc.jsonl` shows 165,847 / 510,899 / 1,830,643 bytes for the last response versus 27,084 / 53,352 / 105,888 for one cold board. Resolution search rebuilds 41 / 69 / 125 times at a fixed eight simulations. This is a superlinear new-card workload even though the nightly ceilings pass.

Measure invalidation for the Overlord's self-scoped time-counter predicate in `cards/data/dsk.json`. `flow/game.rs::change_counters` advances the counters revision, `flow/layers.rs` records a counters read, and `flow/statics.rs::DerivedCache::invalidate` evicts the full board on overlap. Investigate reusing the board when only a presence test reads the changed counter and its truth is unchanged. Keep exact counts, last-counter transitions, unrelated count-sensitive effects, cast provenance, intervening conditions, priority and separate trigger resolutions intact. No CR type expansion was implicated and no compact encoding is proposed. Keep global search changes outside this measurement.
