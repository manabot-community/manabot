# Waltz of Rage continuation frame projection

Compare against fc4207749c. From the repo root, see ../verify_projection.sh and ../check_projection.py for the commands and work comparisons. This directory contains the saved binaries for the next comparison. The paired comparison uses the saved ../head-bin and ../waltz for the prior revision. No change to skip_trivial.

All 56 post-step observations, both viewers with history, continuation frames and state digests matched byte for byte. Focused bench_states waltz-deaths --sizes 4,8,16 --layers step,actions,search matched all 66 work rows and digest 4e1397c9ccaa1a559004421245f9002996697bdfb45d0da477a5141a0c09189b in the timed and separate allocation runs.

| Deaths | Batch µs before → after | Allocations | Bytes allocated |
| --- | --- | --- | --- |
| 4 | 83.75 → 87.29 | 1,278 → 1,087 | 248,118 → 214,749 |
| 8 | 205.33 → 176.92 | 3,998 → 2,955 | 694,694 → 546,003 |
| 16 | 600.83 → 441.75 | 13,934 → 9,171 | 2,197,566 → 1,570,695 |

Uninstrumented driver with 2,048 resolution batches at 16 deaths, in both orders. Whole-process instructions 21,615,204,124 → 15,447,848,720 and 23,984,735,251 → 15,199,239,862. Mean time summed across the 32 steps 680 → 498 and 954 → 536 µs. Contended host. The separate granted driver with 256 trials showed 24.42 → 24.15 and 24.39 → 24.12 billion instructions. No claim of faster granted search.

Debug tests passed under both locks, agent::continuation 6 and waltz_of_rage 7. Changed files passed rustfmt and git diff --check.

Paired 4-death batches (2,048 iterations) in both orders gave 77.08 → 72.47 and 78.37 → 71.55 µs, 2.795 → 2.544 and 2.795 → 2.540 billion whole-process instructions. The small timing increase above did not repeat.

Paired curated examples matched all non-time fields against the earlier comparison, including the step and three search digests, full score hashes, decisions and simulation counts. Steps/s 64,758 → 65,355, instructions 25,430,018,365 → 25,324,227,728. Search total/worst 23.184/0.559 → 23.167/0.563 s, instructions 287,416,568,493 → 287,476,306,894 (+0.021%). The earlier unpaired run during contention was 61,399 steps/s, search 24.328/0.598 s.
