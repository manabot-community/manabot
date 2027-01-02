import json,collections,sys
for f in sys.argv[1:]:
 rows=collections.defaultdict(list)
 for l in open(f+'.jsonl'):
  r=json.loads(l)
  if "digest" in r:print(r);continue
  k=(r['state'],r['checkpoint'],r['layer'])
  v=r['work']['output']
  rows[k].append((round(r.get('ms',0)*1000,2),r.get('allocated_bytes',0),v.get('actions',v.get('steps','-'))))
 for k,vs in rows.items():
  if k[2]=='observe' and k[1]!='granted':continue
  print(*k, '/'.join(str(v[f=='alloc']) for v in vs),'/'.join(str(v[2]) for v in vs))
