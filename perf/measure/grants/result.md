# Priority grants

Baseline e9fdbaa7ed and Slice 4 on this M4 Max, same locked workspace and features. Native commands ran sequentially under both locks in ../native.sh with CARGO_BUILD_JOBS=2 and sccache. The comparison uses ../routes/ for the uninstrumented baseline and the saved before.states executable for the benchmark baseline. From the repository root, q=.lf/scratch/perf/measure/grants. Run sh "$q/build.sh", sh "$q/pairs.sh" 4 8 16 steps, sh "$q/states.sh", sh "$q/pairs.sh" search and sh "$q/engine.sh" and sh "$q/cards.sh" separately. Before rebuilding, sh "$q/mixed.sh" before captured Inside Information using the previous benchmark library. To verify the saved output use uv run --no-sync python "$q/check.py" 4 8 16 steps search waltz-deaths inside-information.

## Matched work

The 56 steps across three Waltz fixtures matched byte-for-byte against routes/ for both seats, scalar views, history, continuation frames, state digests and labels. The benchmark library probes matched the ordered initial actions and exact flat_mc_scores(4, 1, 23, 4), plus every action's successor digest, actions and views for both seats. Waltz of Rage had 6 / 10 / 18 choices and 24 / 40 / 72 capped simulations. Inside Information had 5 / 8 / 14 choices and 7 / 18 / 30 caps in 20 / 32 / 56 simulations with varying scores. The probes use the same constructed positions as bench_states and keep trivial skipping enabled.

bench_states --sizes 4,8,16 with separate timing (both orders) and --allocations passes matched all non-measurement fields including work counts and digests. Waltz step,actions,search had 66 rows, 4e1397c9ccaa1a559004421245f9002996697bdfb45d0da477a5141a0c09189b. Inside Information actions,search had 12 rows, 0e970047cc409d79d7257deb05bf2836d518d74b7a76c5191ebfab3d69751c72.

| Search | Grants | µs/sim before first | µs/sim after first | Allocations | Bytes |
| --- | ---: | --- | --- | --- | --- |
| Waltz | 4 | 27.33 → 28.24 | 27.15 → 26.13 | 5,381 → 4,576 | 1,604,831 → 1,555,143 |
| Waltz | 8 | 33.85 → 31.56 | 32.09 → 32.12 | 10,495 → 8,522 | 3,039,440 → 2,952,016 |
| Waltz | 16 | 42.82 → 39.08 | 42.25 → 39.22 | 25,227 → 16,832 | 7,778,008 → 7,129,944 |
| Inside | 4 | 17.54 → 17.69 | 17.76 → 17.66 | 3,345 → 3,155 | 1,006,780 → 1,003,020 |
| Inside | 8 | 20.92 → 20.60 | 21.29 → 20.63 | 6,064 → 5,458 | 1,936,955 → 1,934,027 |
| Inside | 16 | 26.23 → 25.96 | 26.45 → 25.89 | 13,344 → 11,277 | 4,724,329 → 4,690,041 |

Averaging both orders, the 4-to-16 increase fell from 15.30 to 11.97 µs/sim for Waltz and 8.70 to 8.25 for Inside. The mixed timing gain is small. No speed claim at N=4. At N=16 just enumerating actions went from 23 to 5 allocations for Waltz and 74 to 56 for Inside. The index is local to the priority visit. Exact key lookup for selected actions, spell cost calculations and other non-enumeration consumers still scans grants. No linear bound on total search.

## Uninstrumented release

/usr/bin/time -l, whole process, both orders shown before → after. The granted driver ran 256 repetitions per invocation. Instructions in billions, wall in seconds.

| Size | Before first | After first |
| --- | --- | --- |
| 4 | 2.992 → 2.931, 0.25 → 0.57 | 2.934 → 2.898, 0.20 → 0.19 |
| 8 | 5.636 → 5.480, 0.37 → 0.37 | 5.638 → 5.478, 0.37 → 0.37 |
| 16 | 13.054 → 12.199, 0.84 → 0.80 | 13.052 → 12.199, 0.84 → 0.79 |

N=16 used 6.5% fewer retired instructions in both orders. User seconds 0.81 → 0.77 and 0.80 → 0.77. Curated bench_steps matched 512 games, 119,452 steps, zero caps, digest 143573614047661880. Instructions 25.385 → 25.375 and 25.339 → 25.343 billion, wall 2.17 → 2.68 and 2.03 → 2.08 seconds. The first candidate's user time was 2.08 seconds.

Curated bench_search matched every non-time field in both orders against routes/after.search.jsonl, including action counts, ordered score hashes, 40 decisions per seed, 6,400 / 6,912 / 6,464 simulations, zero caps and digests 315857608085864485 / 4742163620004439216 / 17561986124750677614. Instructions 287.344 → 285.876 and 287.205 → 285.848 billion. Total / worst seconds 24.521 / 0.575 → 24.008 / 0.570 and 23.501 / 0.561 → 23.616 / 0.560. No general wall-time win claimed.

Slice 4 commit 04225dc9e8. Debug passed 16 engine tests, 8 d_g, 2 fdn, 3 h_l and 2 hob. The two Inside Information tests ran separately with debug_test -p managym-cards --test hob inside_information. The saved cards.sh includes that target for reproduction. Existing unused import warning in cards/tests/cards/lrw.rs. Rustfmt for the four changed files and git diff --cached --check passed.
