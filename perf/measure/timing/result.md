# Priority timing

Compared to Slice 4 (04225dc9e8) on the same M4 Max. From the repository root set q=.lf/scratch/perf/measure/timing and run each script with sh. Run engine.sh and cards.sh for debug, build.sh, pairs.sh 4 8 16 steps, states.sh and pairs.sh search for measurements. Both locks, CARGO_BUILD_JOBS=2 and the sccache configuration apply as in ../native.sh. Baseline executables and probe output are from ../grants/. Only the requested benchmark examples use release mode. Verify with uv run --no-sync python "$q/check_probes.py" and uv run --no-sync python "$q/check.py" 4 8 16 steps search waltz-deaths inside-information.

## Equality

The uninstrumented Waltz probe matched all 56 resolution steps byte for byte, including both viewer histories, scalar observations, continuations, state digests and labels. Benchmark-feature probes matched ordered actions, exact flat_mc_scores(4, 1, 23, 4) and every action's successor digest, action list, observations and continuations across 34 Waltz and 27 Inside Information choices. Trivial skipping stayed enabled. Waltz capped all 24 / 40 / 72 simulations. Inside Information capped 7 / 18 / 30 of 20 / 32 / 56 with varied scores.

bench_states sizes 4,8,16 matched every non-measurement field in both timing orders and both allocation runs. Waltz step,actions,search had 66 rows with digest 4e1397c9ccaa1a559004421245f9002996697bdfb45d0da477a5141a0c09189b. Inside Information actions,search had 12 rows with digest 0e970047cc409d79d7257deb05bf2836d518d74b7a76c5191ebfab3d69751c72.

## Granted search

Both columns show baseline → candidate microseconds per simulation. Allocation counts and bytes cover the whole decision.

| Fixture | Grants | Baseline first | Candidate first | Allocations | Bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Waltz | 4 | 26.34 → 24.18 | 27.45 → 24.66 | 4,576 → 4,502 | 1,555,143 → 1,535,015 |
| Waltz | 8 | 32.04 → 28.12 | 31.95 → 27.92 | 8,522 → 8,414 | 2,952,016 → 2,894,128 |
| Waltz | 16 | 39.59 → 32.82 | 39.14 → 32.65 | 16,832 → 16,670 | 7,129,944 → 6,957,576 |
| Inside | 4 | 18.29 → 16.85 | 18.20 → 17.43 | 3,155 → 3,140 | 1,003,020 → 998,940 |
| Inside | 8 | 21.28 → 19.08 | 21.01 → 19.34 | 5,458 → 5,456 | 1,934,027 → 1,932,955 |
| Inside | 16 | 26.26 → 23.25 | 25.93 → 22.51 | 11,277 → 11,277 | 4,690,041 → 4,690,041 |

At 16 grants the two-order mean fell 16.8% for Waltz and 12.3% for Inside Information. Search still costs more per simulation at 16 than at 4. Priority checks skip route construction when no instant timing is possible. The exact timing check retains all restrictions and shares cast keyword precedence with selected actions. General grant pricing and selected route resolution still read by key.

## Uninstrumented release

/usr/bin/time -l on 256 repetitions per invocation for granted. Retired instructions in billions and real time in seconds, baseline → candidate.

| Fixture | Baseline first | Candidate first |
| --- | --- | --- |
| Granted 4 | 2.955 → 2.720, 0.25 → 0.56 | 2.899 → 2.686, 0.20 → 0.18 |
| Granted 8 | 5.480 → 4.877, 0.36 → 0.32 | 5.479 → 4.884, 0.36 → 0.32 |
| Granted 16 | 12.195 → 10.480, 0.77 → 0.66 | 12.250 → 10.425, 0.78 → 0.62 |
| bench_steps | 25.388 → 25.293, 1.95 → 2.49 | 25.332 → 25.259, 1.91 → 1.91 |

At 16 grants instructions dropped 14.1% and 14.9%, with user seconds 0.76 → 0.61 and 0.73 → 0.61. First candidate wall times at 4 and on steps rose, with user seconds 0.20 → 0.19 and 1.90 → 1.94. All four steps runs matched 512 games, 119,452 steps, zero caps and digest 143573614047661880.

Curated bench_search matched every action count, score hash and non-time field per seed, including 40 decisions, 6,400 / 6,912 / 6,464 simulations, zero caps and digests 315857608085864485 / 4742163620004439216 / 17561986124750677614. Instructions 285.917 → 284.047 and 285.872 → 284.018 billion (−0.65% both orders). Total / worst seconds 23.491 / 0.567 → 23.197 / 0.556 and 23.238 / 0.546 → 22.960 / 0.562. Whole-process wall seconds 23.57 → 23.79 and 23.27 → 23.00. No general wall-time claim.

Commit 217a4a5fa4 passed 18 focused engine and 27 card debug tests including both Impossible Inferno cases run separately with the prebuilt d_g target (the saved cards.sh filter now includes them). Existing unused import warning in cards/tests/cards/lrw.rs. Rustfmt on the four touched files and git diff --cached --check passed. The code shares cast_keyword_or for both selected and already-resolved permissions so neither timing path needs a second grant lookup for Sneak.
