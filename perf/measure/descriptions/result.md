# Waltz of Rage delayed trigger descriptions

Compared against 7943601941 on the same Mac using both locks. From the repository root run sh .lf/scratch/perf/measure/verify_descriptions.sh and uv run --no-sync python .lf/scratch/perf/measure/check_descriptions.py. Saved uninstrumented drivers and examples in descriptions/ and prior binaries in projection/. No change to skip_trivial.

All 56 post-step records matched byte for byte, including state digests, exact labels, scalar and both seat observations with history and continuation frames. The timed and allocation passes of bench_states waltz-deaths --sizes 4,8,16 --layers step,actions,search matched all 66 work rows and digest 4e1397c9ccaa1a559004421245f9002996697bdfb45d0da477a5141a0c09189b.

| Deaths | Batch µs before → after | Allocations | Bytes |
| --- | --- | --- | --- |
| 4 | 87.29 → 78.38 | 1,087 → 878 | 214,749 → 208,337 |
| 8 | 176.92 → 146.79 | 2,955 → 1,938 | 546,003 → 511,187 |
| 16 | 441.75 → 346.67 | 9,171 → 4,618 | 1,570,695 → 1,408,319 |

Uninstrumented 2,048-batch driver in both orders at N=16. Retired instructions 15.232B → 12.198B and 15.435B → 12.174B. Sum of 32 step means 426.43 → 358.53 and 426.17 → 355.06 µs. Whole-process wall time mixed at 0.96 → 1.14 and 0.92 → 0.77 s, user CPU 0.91 → 0.76 and 0.90 → 0.75 s. At N=4 the same comparison gave 2.547B → 2.383B and 2.498B → 2.382B, 67.85 → 63.75 and 70.59 → 63.37 µs.

Granted search (256 trials at 16 deaths) used 24.192B → 24.148B and 24.133B → 24.134B instructions. Focused search took 824 / 2,130 / 6,036 µs for 24 / 40 / 72 simulations at 4 / 8 / 16 deaths. This is the baseline for Slice 3.

Curated steps 61,180 → 61,405 steps/s, 25.403B → 25.397B instructions. Curated search total / worst 24.157 / 0.584 → 24.976 / 0.613 s, 287.822B → 287.688B instructions.
Reversed curated search 23.431 / 0.564 → 23.669 / 0.572 s, 287.587B → 287.593B instructions. Both timings rose (+3.4% and +1.0% total), with instruction deltas of −0.047% and +0.002%. No claim of faster search. All non-time fields matched, including step digest 143573614047661880, search digests 315857608085864485 / 4742163620004439216 / 17561986124750677614, score hashes, action counts and simulations.

Debug filters trigger_descriptions, trigger_order_descriptions and pending_ability_focus passed 7 cases, waltz_of_rage passed 7. Rustfmt on both files and git diff --check passed.
