# Waltz of Rage after a land play

Compared e057ba5241 with e9fdbaa7ed on the same Mac. All native commands ran sequentially under both locks in ../native.sh with two build jobs. From the repo root, the scripts in .lf/scratch/perf/measure/routes/ are compare.sh (uninstrumented examples, views and drivers), curated.sh (examples in both search orders, benchmark feature and individual decisions), scaling.sh (smaller searches and reverse steps) and cards.sh (debug card cases). The saved baseline examples and probes are in ../descriptions/. Before editing, options.sh before captured the previous benchmark library's ordered actions, search results and every successor. Run uv run --no-sync python .lf/scratch/perf/measure/routes/check.py to compare saved work.

| Deaths | Choices | Simulations | Granted search µs | µs per simulation | Allocations | Bytes |
| --- | --- | --- | --- | --- | --- | --- |
| 4 | 6 | 24 | 824 → 709 | 34.3 → 29.5 | 6,657 → 5,381 | 1,686,495 → 1,604,831 |
| 8 | 10 | 40 | 2,130 → 1,323 | 53.2 → 33.1 | 15,655 → 10,495 | 3,369,680 → 3,039,440 |
| 16 | 18 | 72 | 6,036 → 3,092 | 83.8 → 43.0 | 45,757 → 25,227 | 9,091,928 → 7,778,008 |

Uninstrumented granted driver, 256 trials in both orders, whole-process retired instructions in billions and wall seconds from /usr/bin/time -l.

| Deaths | Before first | After first, shown before → after |
| --- | --- | --- |
| 4 | 3.582 → 2.938, 0.25 → 0.23 | 3.582 → 2.934, 0.24 → 0.22 |
| 8 | 8.305 → 5.637, 0.56 → 0.37 | 8.309 → 5.638, 0.59 → 0.37 |
| 16 | 24.169 → 13.082, 1.58 → 1.17 | 24.111 → 13.050, 1.53 → 0.77 |

N=16 user CPU was 1.53 → 0.80 and 1.52 → 0.77 seconds. Cost per simulation still rises with size. The remaining grant scans and broader search costs stay outside this slice.

The same 56 steps matched byte for byte across state digests, labels, scalar and both seat observations, history and continuation frames. The extra probe matched the initial ordered choices and exact scores plus every successor for all 31 land actions and three passes. All bounded four-step simulations hit the cap on both sides and scored 0.5. The timed and allocation runs of bench_states waltz-deaths --sizes 4,8,16 --layers step,actions,search matched 66 work rows and digest 4e1397c9ccaa1a559004421245f9002996697bdfb45d0da477a5141a0c09189b. Trivial skipping stayed on.

The separate uninstrumented 2,048-batch resolution driver at N=16 yielded 12.162 → 12.184 and 12.161 → 12.395 billion instructions, summed step means 342.8 → 338.5 and 342.5 → 344.9 µs. At N=4, 2.380 → 2.425 and 2.380 → 2.380 billion instructions, 64.57 → 64.80 and 64.57 → 64.68 µs. The focused N=16 resolution batch took 346.7 → 357.8 µs. Resolution allocation count was 4,618 → 4,778 (+2,688 bytes) on the first pass. The same candidate binary gave 4,714 in reverse size order, 4,618 with reordered layers and 4,618 with steps alone. All shared rows matched by state, size, checkpoint and layer. Cause of this variability unknown. The N=16 granted search count was 25,227 on all three passes including search. No resolution speedup claimed.

Curated bench_steps matched 512 games, 119,452 steps, zero caps, digest 143573614047661880. Steps/s 62,020 → 63,388 and 57,628 → 57,761, instructions 25.329 → 25.376 and 25.339 → 25.327 billion. Curated bench_search matched every non-time field including scores, action counts, 6,400 / 6,912 / 6,464 simulations, zero caps and digests 315857608085864485 / 4742163620004439216 / 17561986124750677614. Total / worst seconds 23.776 / 0.571 → 28.266 / 0.607 and 26.992 / 0.795 → 23.498 / 0.563. Instructions 287.451 → 287.501 and 287.790 → 287.284 billion. Involuntary context switches 965 → 23,126 and 28,539 → 565. No general search timing conclusion.

Debug passed 10 engine cases (play_land, an_airbent_land, hand routes, split halves, flash, cleanup and activation order), 8 d_g (seven Waltz and Walk-In Closet), 2 fdn (overlapping grants and extra plays) and 3 h_l (morph and Fastbond). Existing unused import in lrw.rs. Rustfmt for action.rs and git diff --check passed.
