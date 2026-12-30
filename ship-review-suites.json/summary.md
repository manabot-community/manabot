# Stress States

Commit `6ebea813d6e9d5414522e1adbbe68af09280d804`

25 states across 3 suites, 0 failed

Work counts are the cross-machine measure. Timing is in seconds per run and milliseconds per benchmark cell.

## Suites

| Suite | Passed | Wall s | Max ms (cell) | Work peaks |
| --- | ---: | ---: | --- | --- |
| cube_enlist | 9/9 | 2.870 | 602.33 (brewmaster-food[16]/priority/search) | calls=186, states=110, max_plan_calls=7, boards=6263, trigger_sources=5084, plans=68, simulations=1092, cap_hits=1092 |
| elemental_selection | 8/8 | 2.818 | 132.49 (rockets-split[16]/announce/search) | calls=3072, states=1808, max_plan_calls=62, boards=1682, trigger_sources=1377, coupled_forks=26712, plans=170, simulations=72, cap_hits=72 |
| woe_instants | 8/8 | 0.978 | 22.95 (stopgap-treasures[16]/bargained/search) | calls=16488, states=10728, max_plan_calls=52, boards=495, plans=2520, simulations=72, cap_hits=72 |

## States

| Suite | State | Result | Wall s | Max ms (cell) | Work peaks | Instructions retired |
| --- | --- | --- | ---: | --- | --- | ---: |
| elemental_selection | rockets-split | ok | 0.844 | 132.49 (rockets-split[16]/announce/search) | boards=1049, trigger_sources=1044, coupled_forks=26712, plans=170, simulations=68, cap_hits=68 | 7361788281 |
| elemental_selection | shared-taps | ok | 1.437 | 108.84 (shared-taps[4]/priority/search) | calls=3072, states=1808, max_plan_calls=62, boards=1682, trigger_sources=1377, coupled_forks=15278, plans=87, simulations=48, cap_hits=48 | 12193417588 |
| elemental_selection | gearhulk-keeps | ok | 0.087 | 0.86 (gearhulk-keeps[16]/keep/search) | boards=16, trigger_sources=183, simulations=36, cap_hits=36 | 714997865 |
| elemental_selection | sage-proliferate | ok | 0.097 | 0.58 (sage-proliferate[16]/proliferate/search) | boards=20, trigger_sources=4, simulations=72, cap_hits=72 | 650951216 |
| elemental_selection | ao-seven | ok | 0.094 | 1.17 (ao-seven[16]/select/search) | calls=1, max_plan_calls=1, boards=28, trigger_sources=15, coupled_forks=22, plans=1, simulations=32, cap_hits=32 | 706878993 |
| elemental_selection | rankle-modes | ok | 0.081 | 0.55 (rankle-modes[16]/modes/search) | boards=29, trigger_sources=4, simulations=16, cap_hits=16 | 653115107 |
| elemental_selection | priest-fodder | ok | 0.096 | 0.52 (priest-fodder[16]/activate/search) | boards=38, simulations=12, cap_hits=12 | 659056958 |
| elemental_selection | lorehold-modes | ok | 0.082 | 0.56 (lorehold-modes[16]/modes/search) | boards=28, simulations=12, cap_hits=12 | 676968373 |
| cube_enlist | triplets-entry | ok | 0.091 | 0.46 (triplets-entry[16]/resolution/search) | boards=28, trigger_sources=222, simulations=8, cap_hits=8 | 673594751 |
| cube_enlist | dancers-eerie | ok | 0.086 | 0.50 (dancers-eerie[16]/resolution/search) | boards=16, trigger_sources=866, simulations=8, cap_hits=8 | 680997602 |
| cube_enlist | guardian-enlist | ok | 0.101 | 2.62 (guardian-enlist[16]/last/search) | boards=91, trigger_sources=1024, simulations=68, cap_hits=68 | 917232320 |
| cube_enlist | guardian-tax | ok | 0.128 | 4.71 (guardian-tax[16]/first/search) | boards=102, trigger_sources=1088, plans=68, simulations=68, cap_hits=36 | 1164393515 |
| cube_enlist | brewmaster-food | ok | 2.079 | 602.33 (brewmaster-food[16]/priority/search) | boards=6263, trigger_sources=4, simulations=1092, cap_hits=1092 | 26226890838 |
| cube_enlist | fleshraker-spawn | ok | 0.084 | 0.29 (fleshraker-spawn[16]/resolution/search) | calls=12, states=1, max_plan_calls=4, boards=14, trigger_sources=190, plans=12, simulations=8, cap_hits=8 | 680652480 |
| cube_enlist | larcenist-targets | ok | 0.124 | 3.46 (larcenist-targets[16]/opponent/search) | calls=186, states=110, max_plan_calls=7, boards=165, trigger_sources=195, plans=54, simulations=68, cap_hits=68 | 950133185 |
| cube_enlist | triplets-death | ok | 0.084 | 0.50 (triplets-death[16]/resolution/search) | boards=28, trigger_sources=422, simulations=8, cap_hits=8 | 672345057 |
| cube_enlist | dancers-rooms | ok | 0.092 | 3.36 (dancers-rooms[16]/rooms/search) | boards=186, trigger_sources=5084, simulations=64, cap_hits=64 | 828508238 |
| woe_instants | asinine-roles | ok | 0.087 | 1.09 (asinine-roles[16]/priority/search) | boards=141, plans=7, simulations=12, cap_hits=12 | 764829755 |
| woe_instants | asinine-doubled | ok | 0.102 | 2.02 (asinine-doubled[16]/resolve-batch/search) | boards=285, plans=7, simulations=12, cap_hits=12 | 899763012 |
| woe_instants | graceful-targets | ok | 0.119 | 2.84 (graceful-targets[16]/first/search) | boards=26, simulations=68, cap_hits=68 | 1065923548 |
| woe_instants | conquest-batch | ok | 0.092 | 0.98 (conquest-batch[16]/first/search) | boards=23, plans=5, simulations=68, cap_hits=68 | 776062301 |
| woe_instants | debut-library | ok | 0.163 | 3.74 (debut-library[16]/first/hypothesize) | boards=101, plans=5, simulations=68, cap_hits=68 | 1404187937 |
| woe_instants | expel-power | ok | 0.087 | 0.31 (expel-power[16]/resolve-batch/search) | boards=10, plans=5, simulations=12, cap_hits=12 | 656644125 |
| woe_instants | stopgap-treasures | ok | 0.207 | 22.95 (stopgap-treasures[16]/bargained/search) | calls=16488, states=10728, max_plan_calls=50, boards=495, plans=2520, simulations=72, cap_hits=72 | 1966664553 |
| woe_instants | torch-treasures | ok | 0.121 | 2.91 (torch-treasures[16]/priority/search) | calls=2678, states=1801, max_plan_calls=52, boards=49, plans=224, simulations=12, cap_hits=12 | 1026868931 |
