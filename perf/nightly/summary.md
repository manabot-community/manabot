# Stress States

Commit `3ae53119a42c3bd69d512f18917bf9a1b814a519`

5 states across 1 suites, 0 failed

Work counts are the cross-machine measure. Timing is in seconds per run and milliseconds per benchmark cell.

## Suites

| Suite | Passed | Wall s | Max ms (cell) | Work peaks |
| --- | ---: | ---: | --- | --- |
| standard_staples | 5/5 | 0.385 | 3.55 (impending-overlords[16]/last-response/search) | boards=162, trigger_sources=3152, plans=8, simulations=68, cap_hits=68 |

## States

| Suite | State | Result | Wall s | Max ms (cell) | Work peaks | Instructions retired |
| --- | --- | --- | ---: | --- | --- | ---: |
| standard_staples | ral-storm | ok | 0.060 | 0.50 (ral-storm[16]/priority/search) | boards=39, plans=7, simulations=12, cap_hits=12 | 445754148 |
| standard_staples | ral-double-storm | ok | 0.059 | 0.49 (ral-double-storm[16]/priority/search) | boards=33, plans=7, simulations=12, cap_hits=12 | 555597045 |
| standard_staples | amalia-explore | ok | 0.110 | 0.33 (amalia-explore[4]/order/search) | boards=23, trigger_sources=327, plans=7, simulations=68, cap_hits=68 | 475055426 |
| standard_staples | lively-dirge | ok | 0.068 | 1.89 (lively-dirge[16]/first/search) | boards=162, plans=6, simulations=68, cap_hits=68 | 506650873 |
| standard_staples | impending-overlords | ok | 0.088 | 3.55 (impending-overlords[16]/last-response/search) | boards=141, trigger_sources=3152, plans=8, simulations=64, cap_hits=64 | 975917053 |
