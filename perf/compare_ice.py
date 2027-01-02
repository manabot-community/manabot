from pathlib import Path
import json
p=Path(__file__).parent
def read(f):
 return [json.loads(l) for l in f.read_text().splitlines() if l.startswith('{')]
for name in ['large','large--allocations','time','alloc','head-steps','head-search']:
 f=name if name.startswith('head') else name+'.out'
 old,new=p/f,p/'ice'/f
 if not new.exists() or not new.stat().st_size:continue
 def normalized(rows):
  return [{k:v for k,v in row.items() if k not in ('allocated_bytes','allocations','ms','steps_per_s') and not k.endswith('_s')} for row in rows]
 a,b=read(old),read(new)
 assert normalized(a)==normalized(b),name
 print(name,len(b),[v.get('digest') for v in b if 'digest' in v])
 for x,y in zip(a,b):
  if x.get('state')=='march-grants' and x['layer']=='step:cast' and x['checkpoint']!='two':
   print(x['checkpoint'],x['size'],*(v.get('allocations') or round(v['ms']*1000,1) for v in (x,y)))
 if name.startswith('head'):
  print(*(next(l for l in v.read_text().splitlines() if 'instructions retired' in l) for v in (old,new)))
for case in ['mixed','direct']:
 for flag in ['','--allocations']:
  f='diag-'+case+flag
  old,new=read(p/f),read(p/'ice'/f)
  assert normalized(old)==normalized(new)
  print(case,flag,old[-1])
  for x,y in zip(old,new):
   if x.get('checkpoint')=='targets':
    print(x['size'],*(v['allocations'] if flag else round(v['ms']*1000,2) for v in (x,y)))
