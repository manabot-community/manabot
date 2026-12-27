# Shared play terms and priority enumeration

Baseline 217a4a5fa4 in ../timing/, same M4 Max and native.sh locks, two Cargo jobs and sccache. From the repository root use q=.lf/scratch/perf/measure/shared. Run scripts via sh. engine.sh runs debug cases including the two tightened cases also in overlap.sh. cards.sh selects card tests. build.sh saves the uninstrumented release examples and probes before states.sh builds the benchmark-feature example. size.sh reads the linked layout. pairs.sh 4 8 16 steps search runs each comparison in both orders. Check results with uv run --no-sync python "$q/check_probes.py" and uv run --no-sync python "$q/check.py" 4 8 16 steps search waltz-deaths inside-information. Only these benchmark examples use release mode.

## Uninstrumented release

The release library reports 152 bytes per PlayGrant, down from 880. The guard permits at most 160 bytes. Serde rc serializes Arc by value. The 56 Waltz steps at 4, 8, 16 deaths matched both viewer histories, labels, observations, continuations and state digests byte for byte.

Each cell shows retired instructions in billions, real and user seconds before → after. Granted uses 256 repetitions per invocation.

| Workload | Baseline first | Candidate first |
| --- | --- | --- |
| Granted 4 | 2.684 → 2.515, 0.18 → 0.52, 0.17 → 0.17 | 2.688 → 2.483, 0.18 → 0.17, 0.17 → 0.16 |
| Granted 8 | 4.876 → 4.289, 0.32 → 0.28, 0.31 → 0.27 | 4.880 → 4.290, 0.31 → 0.27, 0.31 → 0.27 |
| Granted 16 | 10.427 → 8.588, 0.62 → 0.52, 0.61 → 0.52 | 10.428 → 8.587, 0.62 → 0.53, 0.61 → 0.52 |
| bench_steps | 25.259 → 25.300, 1.92 → 2.46, 1.90 → 1.92 | 25.264 → 25.270, 1.93 → 1.90, 1.91 → 1.89 |

At 16 grants retired instructions fell 17.6% in both orders. All four steps runs matched 512 games, 119,452 steps, zero caps and digest 143573614047661880. Steps instructions rose 0.16% and 0.025%. First candidate wall times increased on 4 and steps.

## Eight-slot buffer

All 34 Waltz and 27 mixed choices with scores, successor digests, actions and observations matched. Each of 66 Waltz and 12 Inside Information work rows matched all non-measurement fields. At 16 grants Waltz search retired fewer instructions, but allocations rose 16,670 → 18,294 and bytes fell 6,957,576 → 6,280,200. Inside Information allocations rose 11,277 → 11,402 and bytes fell 4,690,041 → 4,007,161. Even a single actions read showed one extra 128-byte allocation in both positions. No extra allocation at 4 or 8. Test 16 inline slots in ../inline/ to avoid repeated spills at 16. Wall timing includes a reverse-order baseline outlier of 68.745 µs/sim at 16 for Waltz versus 32.566 forward.

Curated search matched every non-time field and all seed digests. Retired instructions 284.097 → 282.565 and 284.050 → 282.524 billion. Wall seconds 24.38 → 25.08 and 24.32 → 24.04.
