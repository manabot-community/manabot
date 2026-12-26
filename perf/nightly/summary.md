# Stress States

Commit `8c713beb21f21c39fbe25ca75bd535dde1abad99`

8 states across 1 suites, 0 failed

Work counts are the cross-machine measure. Timing is in seconds per run and milliseconds per benchmark cell.

## Suites

| Suite | Passed | Wall s | Max ms (cell) | Work peaks |
| --- | ---: | ---: | --- | --- |
| dsk_spells | 8/8 | 0.480 | 6.03 (waltz-deaths[16]/granted/search) | boards=256, coupled_forks=43, plans=68, simulations=72, cap_hits=72 |

## States

| Suite | State | Result | Wall s | Max ms (cell) | Work peaks | Instructions retired |
| --- | --- | --- | ---: | --- | --- | ---: |
| dsk_spells | delirium-modes | ok | 0.046 | 0.31 (delirium-modes[16]/priority/search) | boards=22, plans=12, simulations=12, cap_hits=12 | 535976598 |
| dsk_spells | parting-targets | ok | 0.067 | 1.16 (parting-targets[16]/target-3/search) | boards=145, plans=68, simulations=68, cap_hits=68 | 809424616 |
| dsk_spells | clobbering-targets | ok | 0.057 | 1.12 (clobbering-targets[16]/target-0/search) | boards=99, plans=64, simulations=64, cap_hits=64 | 657044970 |
| dsk_spells | agony-targets | ok | 0.063 | 1.39 (agony-targets[16]/target-0/search) | boards=256, plans=64, simulations=64, cap_hits=64 | 656765172 |
| dsk_spells | malfunction-targets | ok | 0.053 | 1.23 (malfunction-targets[16]/target-0/search) | boards=215, plans=64, simulations=64, cap_hits=64 | 602643544 |
| dsk_spells | waltz-deaths | ok | 0.095 | 6.03 (waltz-deaths[16]/granted/search) | boards=198, plans=8, simulations=72, cap_hits=72 | 1277020024 |
| dsk_spells | emergence-payment | ok | 0.057 | 1.34 (emergence-payment[16]/choose/search) | boards=99, plans=64, simulations=64, cap_hits=64 | 749539249 |
| dsk_spells | say-its-name | ok | 0.042 | 0.58 (say-its-name[16]/priority/search) | boards=22, coupled_forks=43, plans=7, simulations=12, cap_hits=12 | 505676739 |
