import json
import os
from collections import Counter,defaultdict
from contextlib import closing
from pathlib import Path
import numpy as np
from etude.eval.query import statsdb
from etude.eval.records import TournamentRun, assemble

root=Path(os.environ['ETUDE_TRACK_DIR'])
experiment="standard_warm_start"
data=json.loads(Path("experiments/data/standard/corpus-v1/corpus.json").read_text())
field={d["deck_id"]:d for d in data["decks"]}
smoke="smoke" in str(root)
by_panel={}
with closing(statsdb(experiment,root)) as db:
 print(db.execute("select run,name from runs").fetchall())
 for p in sorted((root/experiment).rglob("tournament.json")):
  held=TournamentRun.model_validate_json(p.read_bytes())
  tour=held.tournament
  panel=tour.name.removeprefix("standard-")
  scheduled={s.match.key:s.match for s in assemble([held]).schedule()}
  assert len(scheduled)==(3 if smoke else 64)
  results=db.execute("""
    select p.run,p.match,p.game,p.game_seat,p.deck,p.opponent_deck,p.split,p.archetype,p.macro,p.score,p.valid,NULL,m.execution
    from plays p join matches m using (run, match) join runs r using (run)
    where r.name=? and m.state='done' and p.seat=0 and r.environment=? and p.match=any(?)
    order by p.match,p.game
  """,[p.parent.name,tour.environment.identity, list(scheduled)]).fetchall()
  print(p,panel,len(results),Counter((r[10],r[11]) for r in results))
  assert len(results)==4*len(scheduled)
  if not smoke: print(str(results[0][-1])[:420])
  deals=defaultdict(list)
  for run,key,leg,seat,deck,opp,split,arch,macro,score,valid,failure,execution in results:
   match=scheduled[key]
   assert {deck,opp}=={match.config['first'],match.config['second']}
   assert valid and failure is None and score in (0,0.5,1),(run,key,failure)
   d=field[deck]
   assert (d['split'],d['archetype'],d['macro'])==(split,arch,macro)
   if not smoke: assert match.players[0].name=="geo-fast-u2500"
   deals[key].append(dict(run=run,match=key,seed=match.config['seed'],game=leg,game_seat=seat,deck=deck,opponent_deck=opp,split=split,archetype=arch,macro=macro,score=score))
  assert len(deals)==len(scheduled)
  for rows in deals.values():
   assert {r["game"] for r in rows}==set(range(4))
   assert len({(r['deck'],r['game_seat']) for r in rows})==4
  assert panel not in by_panel
  by_panel[panel]=dict(environment=tour.environment.identity,games=[r for rows in deals.values() for r in rows])
if smoke:
 assert sum(len(p['games']) for p in by_panel.values())==12
 raise SystemExit
assert len(by_panel)==3
def score(rows):
 return f"{sum(r['score'] for r in rows):g}/{len(rows)} ({100*np.mean([r['score'] for r in rows]):.1f}%)" if rows else "—"
def ci(rows):
 groups=defaultdict(list)
 for r in rows: groups[r['seed']].append(r['score'])
 assert len(groups)==64
 draws=np.random.default_rng(0).integers(64,size=(10000,64))
 counts=np.array([len(x) for _,x in sorted(groups.items())])
 wins=np.array([sum(x) for _,x in sorted(groups.items())])
 return np.round(np.quantile(wins[draws].sum(1)/counts[draws].sum(1),[.025,.975])*100,1)
info=json.loads((root.parent/'admission.json').read_text())
audit=json.loads((root.parent/'audit.json').read_text())
subsets={}
for panel in ['train','held_out_archetype','held_out_late']:
 games=by_panel[panel]['games']
 rows=subsets[panel]=[r for r in games if r['split']==panel]
 assert len(rows)==(170 if panel=='held_out_archetype' else 256)
 print(panel,score(rows),ci(rows),Counter(r['score'] for r in rows),"all",score(games),ci(games))
 print("excluded",score([r for r in games if r['split']!=panel]))
for key,vals in [('macro',['aggro','midrange_combo','control']),('archetype',sorted(audit['archetypes']))]:
 for name in vals:
  cells=[score([r for r in rows if r[key]==name]) for rows in subsets.values()]
  if key=='archetype':
   a=audit['archetypes'][name]
   cells=[str(info['admitted_weights'][name]),str(a['decisions']),str(a['peak']),f"{a['overflow']} ({a['overflow_rate']:.2%})",*cells]
  print('|',' | '.join([name,*cells]),'|')
assert {r['deck'] for s in subsets.values() for r in s}=={d['cluster_id'] for d in field.values() if d['deck_id']!='913720'}
(root.parent/'baseline.json').write_text(json.dumps(dict(checkpoint=audit['checkpoint'],corpus_sha256=info['corpus_sha256'],card_digest=info['card_digest'],panels=by_panel),indent=1)+'\n')
