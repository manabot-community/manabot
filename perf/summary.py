import json,collections
for files in [('time','alloc'),('large','large--allocations')]:
 stats=collections.defaultdict(list)
 def rows(f):return [json.loads(l) for l in open(f+'.out') if 'checkpoint' in l]
 for a,b in zip(*map(rows,files),strict=True):
  assert a['work']==b['work']
  stats[a['state'],a['checkpoint'],a['layer']].append((round(a['ms']*1000,1),b['allocations'],a['work']['calls']))
 for key, vals in stats.items():
  if key[-1]!='observe': print(*key,*('/'.join(map(str,v)) for v in zip(*vals)))
