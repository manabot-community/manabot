import json,pathlib
p=pathlib.Path('.lf/scratch/perf')
def rows(f):
 return [{k:v for k,v in json.loads(l).items() if not k.endswith('_s') and k not in ('ms','steps_per_s')} for l in (p/f).read_text().splitlines() if l.startswith('{')]
for a,b in [('check','s2check'),('head-steps','s2-steps'),('head-search','s2-search')]:
 x,y=rows(a),rows(b)
 assert x and x==y,(a,b,len(x),len(y))
 print(b,len(y), 'matched')
