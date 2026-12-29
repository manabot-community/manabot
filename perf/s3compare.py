import json,pathlib,statistics
p=pathlib.Path('.lf/scratch/perf')
def data(name):
 return [json.loads(l) for l in (p/name).read_text().splitlines() if l.startswith('{')]
def rows(name):
 return [{k:v for k,v in row.items() if not k.endswith('_s') and k not in ('ms','steps_per_s')} for row in data(name)]
for a,b in [('s2bcheck','s3check'),('base-steps','s3-steps'),('base-search','s3-search'),('s3baseline','s3repeat')]:
 if not (p/b).exists():continue
 x,y=rows(a),rows(b)
 assert x and x==y,(a,b,len(x),len(y))
 print(b,len(y),'matched')
for name in ['s3baseline','s3repeat','stressalloc','s3alloc']:
 if not (p/name).exists():continue
 lines=data(name)
 for state in ['mkm-incinerator-auto','mkm-incinerator','mkm-codebreaker-fixed','mkm-codebreaker']:
  if 'alloc' in name and 'codebreaker' in state:continue
  for cp in (['disguise','priority'] if 'codebreaker' in state else ['x','evidence'] if state=='mkm-incinerator' else ['x']):
   layer='step:choice' if cp in ('x','evidence') else 'actions'
   def metric(size):
    records=[r for r in lines if r.get('state')==state and r['checkpoint']==cp and r['layer']==layer and r['size']==size]
    if 'alloc' in name: return (records[0]['allocated_bytes'],records[0]['allocations'])
    assert len(records)==4,len(records)
    return round(1000*statistics.median(r['ms'] for r in records),2)
   print(name,state,cp,[metric(size) for size in (16,32,64)])
