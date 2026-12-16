# Stress States

Commit `08e8e9f9f17151d0a0e3be2f123800cca5c9c9cb`

8 states across 1 suites, 0 failed

Work counts are the cross-machine measure. Timing is in seconds per run and milliseconds per benchmark cell.

## Suites

| Suite | Passed | Wall s | Max ms (cell) | Work peaks |
| --- | ---: | ---: | --- | --- |
| staples | 8/8 | 0.409 | 4.04 (leyline-retarget[16]/retarget/search) | boards=960, trigger_sources=1024, plans=84, simulations=128, cap_hits=128 |

## States

| Suite | State | Result | Wall s | Max ms (cell) | Work peaks | Instructions retired |
| --- | --- | --- | ---: | --- | --- | ---: |
| staples | leyline-retarget | ok | 0.072 | 4.04 (leyline-retarget[16]/retarget/search) | boards=960, trigger_sources=1024, plans=64, simulations=64, cap_hits=64 | 731659852 |
| staples | ojer-history | ok | 0.050 | 0.31 (ojer-history[16]/priority/search) | boards=20, trigger_sources=96, plans=10, simulations=8, cap_hits=8 | 431174463 |
| staples | ojer-order | ok | 0.061 | 3.61 (ojer-order[16]/order/search) | boards=42, trigger_sources=193, plans=33, simulations=68, cap_hits=68 | 673851641 |
| staples | tyrant-doublers | ok | 0.037 | 0.86 (tyrant-doublers[16]/priority/search) | boards=8, plans=14, simulations=12, cap_hits=12 | 425668236 |
| staples | valiant-history | ok | 0.039 | 0.18 (valiant-history[16]/equipped/search) | boards=16, trigger_sources=17, plans=9, simulations=12, cap_hits=12 | 335649107 |
| staples | manifold-combat | ok | 0.049 | 1.68 (manifold-combat[16]/target/search) | boards=40, trigger_sources=22, plans=15, simulations=128, cap_hits=128 | 570942445 |
| staples | sunspine-entry | ok | 0.051 | 2.06 (sunspine-entry[16]/priority/search) | boards=25, trigger_sources=8, plans=10, simulations=12, cap_hits=12 | 695729300 |
| staples | get-out-targets | ok | 0.050 | 0.99 (get-out-targets[16]/first-target/search) | boards=86, plans=84, simulations=64, cap_hits=64 | 454636342 |
