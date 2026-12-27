# Shared play terms and priority enumeration

Compared with 217a4a5fa4 in ../timing/ on the same M4 Max. From the repository root run sh .lf/scratch/perf/measure/inline/verify.sh for the focused comparisons and debug tests. The scripts use both native.sh locks, two Cargo jobs, sccache and two test threads. Release compilation is limited to the requested examples. The layout probe in ../shared/size.sh measured 152 bytes for PlayGrant (formerly 880) using the same layout as this pass. The guard allows 160. Serde rc serializes Arc by value.

## Uninstrumented release

The 56 Waltz steps at 4, 8, 16 deaths matched both viewer histories, labels, scalar observations, continuations and state digests byte for byte. Each cell shows retired instructions in billions, real and user seconds before → after. Granted uses 256 repetitions per invocation.

| Workload | Baseline first | Candidate first |
| --- | --- | --- |
| Granted 4 | 2.687 → 2.515, 0.18 → 0.51, 0.17 → 0.16 | 2.684 → 2.484, 0.18 → 0.17, 0.17 → 0.16 |
| Granted 8 | 4.877 → 4.287, 0.32 → 0.28, 0.32 → 0.28 | 4.876 → 4.286, 0.32 → 0.29, 0.32 → 0.28 |
| Granted 16 | 10.428 → 8.506, 0.63 → 0.52, 0.62 → 0.51 | 10.431 → 8.506, 0.64 → 0.52, 0.63 → 0.52 |
| bench_steps | 25.265 → 25.297, 2.10 → 2.50, 2.07 → 1.91 | 25.261 → 25.271, 1.97 → 2.06, 1.95 → 2.04 |

At 16 grants retired instructions fell 18.4% in both orders. With 8 inline slots (../shared/result.md), repeated spills added 1,624 allocations to granted Waltz search, 125 to Inside Information and limited the Waltz instruction improvement to 17.6%. Reserve 16 slots inline and exercise spill in the 17-land test. All four steps runs matched 512 games, 119,452 steps, zero caps and digest 143573614047661880. Steps instructions rose 0.13% and 0.04%. Wall time rose on the first size-4 run and both step runs.

## Granted search

bench_states sizes 4, 8, 16 matched all non-measurement fields in both timing orders and both allocation runs. Waltz step,actions,search had 66 rows with digest 4e1397c9ccaa1a559004421245f9002996697bdfb45d0da477a5141a0c09189b. Inside Information actions,search had 12 rows with digest 0e970047cc409d79d7257deb05bf2836d518d74b7a76c5191ebfab3d69751c72. The 34 Waltz and 27 Inside Information actions matched order, flat_mc_scores(4,1,23,4), and every successor digest, action list, observation and continuation. Trivial skipping stayed enabled. Waltz hit all 24 / 40 / 72 caps, Inside Information hit 7 / 18 / 30 of 20 / 32 / 56 and scored distinct choices.

Timings in µs per simulation. Allocations and bytes cover each whole decision.

| Position | Grants | Baseline first | Candidate first | Allocations both | Bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Waltz | 4 | 24.189 → 25.045 | 23.964 → 22.118 | 4,502 | 1,535,015 → 1,453,479 |
| Waltz | 8 | 28.090 → 24.344 | 28.222 → 23.959 | 8,414 | 2,894,128 → 2,637,872 |
| Waltz | 16 | 32.581 → 27.057 | 32.460 → 26.670 | 16,670 | 6,957,576 → 6,072,328 |
| Inside | 4 | 16.498 → 16.090 | 16.608 → 16.369 | 3,140 | 998,940 → 929,052 |
| Inside | 8 | 19.146 → 17.764 | 18.747 → 18.457 | 5,456 | 1,932,955 → 1,723,291 |
| Inside | 16 | 21.898 → 20.386 | 23.100 → 20.143 | 11,277 | 4,690,041 → 3,991,161 |

At 16, the two-order means fell 17.4% for Waltz and 9.9% for Inside Information. The candidate still takes 13.9% / 24.9% more per simulation at 16 than at 4. Waltz resolution creates one Arc per separate trigger. At 16 deaths the resolution batch gained 16 allocations (4,425 → 4,441) with fewer bytes (1,395,447 → 1,387,095), and times 324.71 → 320.42 µs and 327.54 → 317.00 µs. At 4 deaths bytes rose by 96 and the first timing rose from 67.96 to 81.04 µs, reverse order flat at 69.42 µs.

## Curated search and checks

Commit 1ca8450d62. All three curated seed digests matched 315857608085864485 / 4742163620004439216 / 17561986124750677614 along with all score hashes, simulation counts, caps and action counts. Instructions in billions were 284.074 → 282.422 and 284.009 → 282.376 (−0.58% in both orders). Overall / worst seconds were 22.916 / 0.550 → 22.832 / 0.570 and 23.555 / 0.603 → 22.646 / 0.536. Whole-process wall times 22.99 → 23.40 and 23.59 → 22.68. No general wall-time claim.

36 focused debug engine tests passed, including the 17-land overflow and fork case, printed plus granted flash, the size ceiling and 143 profile/cost pairs. The initial card build found an old PlayGrant struct initializer in fdn.rs. Converted it and typed the defaults in akh, war and tla, then ran the expanded cards.sh and curated search checks separately. All 32 focused card tests passed. Existing unused import warning in cards/tests/cards/lrw.rs. See verify.log for initial checks and cards.log for the corrected fixtures. Touched-file rustfmt, public_api.py check and git diff --cached --check passed.
