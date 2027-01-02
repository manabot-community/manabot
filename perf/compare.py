import json,re
for bench in ['steps','search']:
 def read(rev):
  s=open(f'{rev}-{bench}.log').read()
  rows=[json.loads(l) for l in s.splitlines() if l.startswith('{')]
  i=int(re.search(r'(\d+)  instructions retired',s)[1])
  return i, rows[-1].get('elapsed_s',rows[-1].get('total_overall_s')), [{k:v for k,v in r.items() if not k.endswith('_s') and k!='steps_per_s'} for r in rows]
 a,b=map(read,['isolated','head'])
 assert a[2]==b[2] and a[2]
 print(bench,a[:2],b[:2],(b[0]/a[0]-1)*100,[r['digest'] for r in a[2] if 'digest' in r])
