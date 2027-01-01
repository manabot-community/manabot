from etude.eval.query import statsdb,read_blobs
from collections import Counter
import gzip,json
from pathlib import Path
root=Path('.runs/standard_warm_start-review/track')
db=statsdb('standard_warm_start',root)
p=root.parent/'baseline.json'
baseline=json.loads(p.read_text())
games={}
for folder in (root/'standard_warm_start').glob('standard-*'):
 t=json.loads((folder/'tournament.json').read_text())['tournament']
 panel=baseline['panels'][t['name'].removeprefix('standard-')]
 panel['tournament']=folder.name
 panel['scoring_sources']=t['environment']['files']
 assert t['environment']['config']==dict(heuristic="native-v4",card_digest=baseline['card_digest'],corpus=baseline['corpus_sha256'])
 for row in panel['games']: games[row['run'],row['match'],row['game']]=row
blobs={sha:(run,match) for run,match,sha in db.execute("""select b.run,b.match,b.sha256 from blobs b join matches m using(run,match) where m.state='done'""").fetchall()}
assert len(blobs)==len(games)==768
for execution, in db.execute('select distinct execution from matches').fetchall():
 info=json.loads(execution)['inference']['candidate']
 assert info['backend']=='mlx' and info['precision']=='bf16'
baseline['inference']=info
totals=Counter()
for sha,body in read_blobs(db,root,blobs):
 raw=json.loads(gzip.decompress(body))
 g=games.pop((*blobs[sha],raw['leg']))
 assert raw['replay']['passed']
 seat=g['game_seat']
 assert raw['seat_players'][seat]=='candidate' and raw['seat_decks'][seat]==g['deck']
 assert g['score']==float(raw['winner']==seat)
 cutoff=raw['trace']['data']['context']['evaluation']['policy_action_cutoff']
 assert raw['trace']['data']['context']['evaluation']['observation_hypers']['max_actions']==64
 summary=Counter()
 for v in cutoff['counts_by_kind'].values(): summary.update(v)
 totals.update(summary)
 g.update(summary,evidence_sha256=sha)
 game=raw['trace']['data']['games'][0]
 assert len(game['actions'])==len(game['annotations'])==summary['decisions']
 g['parent_decisions']=sum(a['extra']['evaluation']['actor']==seat for a in game['annotations'])
 g['offers_over_64']=[]
 for sample in cutoff['samples']:
  idx=len(sample['game']['actions'])
  assert sample['game']['actions']==game['actions'][:idx]
  ev=game['annotations'][idx]['extra']['evaluation']
  assert ev['actor']==sample['game']['actor']
  v=dict(index=idx,deck=raw['seat_decks'][ev['actor']],player=raw['seat_players'][ev['actor']],kind=sample['decision_kind'],offered=sample['original_count'],chosen=game['actions'][idx])
  g['offers_over_64'].append(v)
  print(g['seed'],g['game'],v)
 assert len(g['offers_over_64'])==summary['overflows']
assert not games
print(totals)
p.write_text(json.dumps(baseline,indent=1)+'\n')
previous=json.loads(Path('experiments/data/standard_warm_start/baseline.json').read_text())
for panel,after in baseline['panels'].items():
 before=previous['panels'][panel]
 print(panel,before['tournament'],after['tournament'])
 def indexed(x):
  return {(g['seed'],g['game']):g for g in x['games']}
 old,new=indexed(before),indexed(after)
 assert len(old)==len(new)==256 and old.keys()==new.keys()
 diffs=Counter(k for ix in old for k,v in old[ix].items() if new[ix].get(k)!=v)
 print('changed fields',diffs)
 assert set(diffs)<={'run','match','evidence_sha256'}
