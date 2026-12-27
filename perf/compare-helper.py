import json,statistics,re
from pathlib import Path
def rows(path):
 return [json.loads(line) for line in Path(path).read_text().splitlines() if line.startswith('{')]
for prefix in ('','helper-'):
 runs=[rows(f'{prefix}rats{i}.ndjson') for i in range(7)]
 assert all(r[-1]==runs[0][-1] for r in runs)
 print(prefix,runs[0][-1])
 for name in ('lilypad-rats','vren-rats'):
  for n in (16,32,64):
   cells=[x for r in runs for x in r[:-1] if x['state']==name and x['size']==n and x['layer']=='step:resolve']
   assert len(cells)==7
   assert all(x['work']['boards']==(n if not prefix and name=='lilypad-rats' else 1) for x in cells)
   print(name,n,round(statistics.median(x['ms'] for x in cells)*1000,3))
for name in ('steps','search'):
 def metrics(prefix):
  path=Path(f'{prefix}-{name}.log')
  return [{k:v for k,v in row.items() if not k.endswith('_s')} for row in rows(path)],int(re.search(r'(\d+) +instructions retired',path.read_text())[1])
 base,b=metrics('base')
 after,a=metrics('helper')
 assert base==after
 print(name,[r['digest'] for r in after if 'digest' in r],b,a,round((a/b-1)*100,4))
