from pathlib import Path
import json,sys
from collections import defaultdict
p=Path(__file__).parent
if sys.argv[1]=='compare':
 for kind in ('steps','search'):
  rr=[]
  for side in ('base','head'):
   name=p/f'{side}.{kind}'
   rows=[json.loads(s) for s in Path(str(name)+'.jsonl').read_text().splitlines()]
   ti=Path(str(name)+'.time').read_text()
   ins=next(int(l.split()[0]) for l in ti.splitlines() if 'instructions retired' in l)
   print(kind,side,ins,rows[-1])
   rr.append((ins,[{k:v for k,v in r.items() if not k.endswith('_s')} for r in rows]))
  print('change %',100*(rr[1][0]/rr[0][0]-1))
  assert rr[0][1]==rr[1][1]
  print([{k:v for k,v in rr.items() if k!='action_counts'} for rr in rr[0][1]])
else:
 t=defaultdict(list)
 for s in (p/sys.argv[1]).read_text().splitlines():
  r=json.loads(s)
  if 'state' in r: t[r['state'],r['checkpoint'],r['layer']].append(r)
 for (a,c,l),rs in t.items():
  if len(rs)<3: continue
  xs=[int(r['allocated_bytes']) if 'allocated_bytes' in r else round(r['ms']*1000,2) for r in rs]
  counters={k: [r['work'][k] for r in rs] for k in ('boards','comparisons','trigger_sources','plans','calls','triggers_found','states') if any(r['work'][k] for r in rs)}
  out=[r['work']['output'] for r in rs]
  if len(sys.argv)>2:
   if sys.argv[2]=='cost':
    if max(xs)<xs[0]*4.15 and not any(v[-1]>4*v[0] for v in counters.values()):continue
   elif sys.argv[2] not in (a,c,l):continue
  elif not (l.startswith('step:') or l=='actions'):continue
  print(a,c,l,xs,counters,[list(x.values()) for x in out])
