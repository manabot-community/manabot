from collections import defaultdict
import subprocess,statistics,json
from pathlib import Path
cells=defaultdict(list)
names=['vren-rats','lilypad-rats','--sizes','16,32,64','--layers','actions,step,clone']
for i in range(7):
 raw=subprocess.check_output(['./branch-target/release/examples/bench_states',*names],timeout=100)
 Path(f'rats{i}.ndjson').write_bytes(raw)
 for line in raw.splitlines():
  x=json.loads(line)
  if 'layer' in x: cells[x['state'],x['checkpoint'],x['layer'],x['size']].append(x)
for s,c,l in sorted(set(k[:3] for k in cells)):
 rows=[cells[s,c,l,n] for n in ([1] if s=='city-no-rabbits' else [16,32,64])]
 times=[round(1000*statistics.median(x['ms'] for x in r),2) for r in rows]
 w=[r[0]['work'] for r in rows]
 if (l in ['actions','step:activate','step:resolve','step:damage','step:choice','observe','clone'] and (c not in ['resolution-trigger','resolution','damage'] or l in ['step:resolve','step:damage'])) or times[-1]>4*times[0]:
  print(s,c,l,times, ' '.join(f'{k}='+str([a[k] for a in w]) for k in ['boards','calls','comparisons','plans','trigger_sources','source_plans'] if w[-1].get(k)),[a['output'].get('actions') for a in w] if 'actions' in w[-1]['output'] else '')
