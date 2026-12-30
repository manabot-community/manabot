# Stress States

Commit `6ebea813d6e9d5414522e1adbbe68af09280d804`

5 states across 4 suites, 0 failed

Work counts are the cross-machine measure. Timing is in seconds per run and milliseconds per benchmark cell.

## Suites

| Suite | Passed | Wall s | Max ms (cell) | Work peaks |
| --- | ---: | ---: | --- | --- |
| core | 1/1 | 1.377 | 164.38 (pentad-prisms[16]/priority/search) | boards=297, trigger_sources=297, coupled_forks=16872, plans=24, simulations=28, cap_hits=28 |
| cube_enlist | 1/1 | 2.063 | 600.39 (brewmaster-food[16]/priority/search) | boards=6263, trigger_sources=4, simulations=1092, cap_hits=1092 |
| elemental_selection | 2/2 | 2.100 | 130.84 (rockets-split[16]/announce/search) | calls=3072, states=1808, max_plan_calls=62, boards=1682, trigger_sources=1377, coupled_forks=26712, plans=170, simulations=68, cap_hits=68 |
| woe_instants | 1/1 | 0.202 | 23.02 (stopgap-treasures[16]/bargained/search) | calls=16488, states=10728, max_plan_calls=50, boards=495, plans=2520, simulations=72, cap_hits=72 |

## States

| Suite | State | Result | Wall s | Max ms (cell) | Work peaks | Instructions retired |
| --- | --- | --- | ---: | --- | --- | ---: |
| core | pentad-prisms | ok | 1.377 | 164.38 (pentad-prisms[16]/priority/search) | boards=297, trigger_sources=297, coupled_forks=16872, plans=24, simulations=28, cap_hits=28 | 14694324432 |
| elemental_selection | rockets-split | ok | 0.747 | 130.84 (rockets-split[16]/announce/search) | boards=1049, trigger_sources=1044, coupled_forks=26712, plans=170, simulations=68, cap_hits=68 | 7111033996 |
| elemental_selection | shared-taps | ok | 1.353 | 108.41 (shared-taps[4]/priority/search) | calls=3072, states=1808, max_plan_calls=62, boards=1682, trigger_sources=1377, coupled_forks=15278, plans=87, simulations=48, cap_hits=48 | 11979287306 |
| cube_enlist | brewmaster-food | ok | 2.063 | 600.39 (brewmaster-food[16]/priority/search) | boards=6263, trigger_sources=4, simulations=1092, cap_hits=1092 | 26151522621 |
| woe_instants | stopgap-treasures | ok | 0.202 | 23.02 (stopgap-treasures[16]/bargained/search) | calls=16488, states=10728, max_plan_calls=50, boards=495, plans=2520, simulations=72, cap_hits=72 | 1919226124 |
