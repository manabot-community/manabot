import json
from pathlib import Path
p=Path(__file__).resolve().parent
q=p/'projection'
def read(path):
 return [json.loads(line) for line in path.read_text().splitlines()]
def normalized(rows):
 return [{k:v for k,v in r.items() if not k.endswith('_s') and k not in ('ms','allocations','allocated_bytes')} for r in rows]
for kind in ('steps','search'):
 rows=read(q/f'{kind}.jsonl')
 assert normalized(rows)==normalized(read(p/f'head.{kind}.jsonl'))
 rows=[r for r in rows if "digest" in r]
 print(kind,'matched', [r['digest'] for r in rows], sum(r.get('total_s',r.get('elapsed_s')) for r in rows))
focus=read(p/'focus.jsonl')
for name in ('focus','alloc'):
 rows=read(q/f'{name}.jsonl')
 assert normalized(rows)==normalized(focus)
 print(name,len(rows)-1,rows[-1]['digest'])
 def batch(r): return r.get('checkpoint')=='resolve-batch' and r['layer']=='step:resolve' and r['state']=='waltz-deaths'
 before=[r for r in read(p/f'{name}.jsonl') if batch(r)]
 after=[r for r in rows if batch(r)]
 for a,b in zip(before,after,strict=True):
  print(a['size'],[(k,a[k],b[k],round((1-b[k]/a[k])*100,2)) for k in ('ms','allocations','allocated_bytes') if k in a])
