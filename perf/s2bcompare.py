import json,pathlib
p=pathlib.Path('.lf/scratch/perf')
def rows(f):
 return [{k:v for k,v in json.loads(l).items() if not k.endswith('_s') and k not in ('ms','steps_per_s')} for l in (p/f).read_text().splitlines() if l.startswith('{')]
for a,b in [('check','s2bcheck'),('head-steps','s2b-steps'),('head-search','s2b-search')]:
 x,y=rows(a),rows(b)
 assert x and x==y,(a,b,len(x),len(y))
 print(b,len(y), 'matched')
from statistics import median
for name in ['s2repeat','s2brepeat']:
 lines=[json.loads(l) for l in (p/name).read_text().splitlines() if l.startswith('{')]
 for state in ['mkm-codebreaker-fixed','mkm-codebreaker']:
  for cp in ['disguise','priority']:
   print(name,state,cp,[round(1000*median(r['ms'] for r in lines if r.get('state')==state and r['checkpoint']==cp and r['layer']=='actions' and r['size']==size),2) for size in (16,32,64)])
