## Engine measure — one planned slice for Impending

Use `e1ce87a8ac` as the pre-optimization reference. The branch picked up `5d98d7a3e4` after card-perf measured `b9700ccbfd` → `3ae53119a4`. The original pair and sweep remain in `.lf/scratch/perf/notes.md`. Raw results below are in `.lf/scratch/perf/measure/`.

### Ordinary games after sync

Mac arm64, Rust 1.98.1, two Cargo jobs, one Rayon thread, separate targets and the same workspace defaults. Built with `cargo build --locked --release --example bench_steps --example bench_search --manifest-path managym/Cargo.toml`, without the benchmark feature. Each executable ran once under `/usr/bin/time -l`, separately from sampling. Use instructions for the comparison on this shared host.

| Workload | Base instructions | HEAD instructions | Change | Base → HEAD timing |
|---|---:|---:|---:|---|
| `bench_steps` | 25,896,846,781 | 25,800,824,626 | -0.371% | 46,115.5 → 48,967.7 steps/s |
| `bench_search` | 311,462,686,118 | 311,672,857,095 | +0.067% | 24.904 / 0.597 → 32.863 / 0.872 s total / worst |

Both revisions matched card-perf. Steps played 512 games and 119,452 steps, zero caps, digest `143573614047661880`. Search ran 40 decisions per seed with 6,400 / 6,912 / 6,464 simulations, zero cap hits and digests `315857608085864485`, `4742163620004439216`, `17561986124750677614`. All action counts and full BLAKE3 score hashes matched.

In separate HEAD profiles, `project_full_board` accounted for 172/488 samples under main in steps and `priority_actions` for 1,162/3,491 in search. Ordinary `evaluate_board` shares were 17/488 and 278/3,491. These global costs are already filed under engine-performance in Work `3b068e` and `918709`. The Storm visitor returns before visiting statics without `SpellKeywordGrant`. Explore and Solve run on their own effect arms.

### Constructed boards

Ran `cargo run --locked --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- ral-storm ral-double-storm amalia-explore lively-dirge impending-overlords --sizes 4,8,16`. The separate allocation run used `impending-overlords --allocations --layers characteristics,step:choice,step:resolve,search --sizes 4,8,16`.

All 465 work rows matched card-perf, digest `47b33764d3fef46b4c0282963cab3b604c9d903d8826f2d00de5b462719121ad`. Times are median µs over three operations.

| Impending | 4 | 8 | 16 |
|---|---:|---:|---:|
| Pass with Bolt available (µs) | 13.42 | 20.67 | 37.38 |
| Spend last response (µs) | 39.21 | 97.12 | 342.83 |
| Last response via vector (µs) | 35.96 | 92.96 | 337.33 |
| Last response rebuilds | 4 | 8 | 16 |
| Last response allocated bytes | 165,847 | 510,899 | 1,830,643 |
| Resolution search, eight simulations (µs) | 461.25 | 972.96 | 2,895.29 |
| Resolution search rebuilds | 41 | 69 | 125 |
