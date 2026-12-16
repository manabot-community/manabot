from pathlib import Path
here=Path(__file__).parent
s=(here/'summary.md').read_text()
s=s.replace('In separate HEAD profiles,', '''Search wall time rose 32% in this pair. Involuntary switches rose from 595 to 3,520 and process user time rose from 24.83 to 26.89 s. The same HEAD executable took 24.429 s in the separate sampling run. These timings are too variable to isolate a branch effect. Neither the retired counts nor the profiles identify a new ordinary-board cost worth a slice.

In separate HEAD profiles,''')
s+="""
The pass with Bolt available rebuilds once. Spending it triggers one rebuild per Overlord on a board of N Overlords and a Mountain. Fixed-width search amplifies the same work. Both Storm boards rebuild once per wave. Amalia rebuilds once for Explore and once for the wipe. Dirge offers 5/9/17 first choices, then 2/3/5 after Gray Ogre. Its search grows with the legal first choices (20/36/68 simulations). No other card-specific repeated work stood out.

"""
s+=(here/'slice.md').read_text()
p=here.parents[1]/'plan.md'
old=p.read_text()
assert old.count('## Card perf — optimize Impending')==1
assert old.count('## Review targets')==1
new=old[:old.index('## Card perf — optimize Impending')]+s+'\n'+old[old.index('## Review targets'):]
new=new.replace('For `card-perf` (`bench_states` across sizes `4, 8, 16` + non-mechanic `bench_steps` / `bench_search` vs synced base `b9700ccbfd9f38be0d54b6849f12a1501a523beb`):','Measure `bench_states` at 4, 8 and 16, plus ordinary `bench_steps` and `bench_search` against the synced base.')
p.write_text(new)
