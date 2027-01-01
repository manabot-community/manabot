from pathlib import Path
import json, gzip
from etude.eval.query import statsdb,read_blobs
from collections import Counter
def results(base):
 root=Path(base)/'track'
 d=json.loads((root.parent/'baseline.json').read_text())
 ids = {g['evidence_sha256']:(panel,g['seed'],g['game']) for panel,part in d['panels'].items() for g in part['games']}
 db=statsdb('standard_warm_start',root)
 games={}
 for sha,body in read_blobs(db,root,ids):
  raw=json.loads(gzip.decompress(body))
  assert raw['replay']['passed']
  game=raw['trace']['data']['games'][0]
  games[ids[sha]]=game['actions'],raw['winner'],raw['seat_decks'],[r['extra']['evaluation']['policy_rng_seed'] for r in game['annotations']]
 db.close()
 return d,games
a,x=results('.runs/standard_warm_start')
b,y=results('.runs/standard_warm_start-review')
assert a['checkpoint']==b['checkpoint'] and a['card_digest']==b['card_digest']
assert x.keys()==y.keys() and len(x)==768
print('same inference', a['inference']==b['inference'])
print('changed trajectories',sum(x[k][0]!=y[k][0] for k in x))
for k in sorted(x):
 assert x[k][1:3]==y[k][1:3]
 if x[k][0]!=y[k][0]:
  m,n=x[k][0],y[k][0]
  i=next((i for i,(u,v) in enumerate(zip(m,n)) if u!=v),min(len(m),len(n)))
  assert x[k][3][:i+1]==y[k][3][:i+1]
  print(k,len(m),len(n),i,m[i:i+1],n[i:i+1])
for panel,part in b['panels'].items():
 old=a['panels'][panel]
 assert part['tournament']==old['tournament']
 rows={(g['seed'],g['game']):g for g in old['games']}
 for g in part['games']:
  r=rows[g['seed'],g['game']]
  for field in ('score','match','deck','opponent_deck','game_seat','overflows','dropped_actions'): assert r[field]==g[field]
  assert len(r['offers_over_64'])==len(g['offers_over_64'])
  for left,right in zip(r['offers_over_64'],g['offers_over_64']):
   assert right.items()<=left.items()
 print(part['tournament'],len(rows),'verified',sum(r['decisions'] for r in rows.values()),sum(r['decisions'] for r in part['games']))
