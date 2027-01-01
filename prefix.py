import managym, json,gzip
from managym.recording import GameInputs
from etude.eval.query import statsdb,read_blobs
from pathlib import Path
from manabot.policy.rows import PolicySpace
from manabot.env.decision_settings import DecisionSettings
base=Path('.runs/standard_warm_start')
db=statsdb('standard_warm_start',base/'track')
baseline=json.loads((base/'baseline.json').read_text())
samples=[g['evidence_sha256'] for p in baseline['panels'].values() for g in p['games'] if g['overflows']]
for sha,body in read_blobs(db,base/'track',samples):
 raw=json.loads(gzip.decompress(body))
 sample=raw['trace']['data']['context']['evaluation']['policy_action_cutoff']['samples'][0]
 inp=GameInputs.model_validate(sample['game'])
 print(inp.player_policies); env=managym.Env(seed=inp.seed,player_policies=inp.player_policies,skip_trivial=raw['trace']['data']['skip_trivial'],decision_memory=inp.decision_memory,decision_memory_include_own=inp.decision_memory_include_own)
 obs,_=env.reset(inp.setup())
 for a in inp.actions:
  obs,*_=env.step(a)
 print(env.action_count(),inp.actor,env.current_agent_index())
 assert env.action_count()==sample['original_count']
 try:
  PolicySpace(DecisionSettings(max_actions=64,action_overflow='error')).encode(env)
  raise AssertionError
 except managym.ObservationCapacity: pass
 assert PolicySpace(DecisionSettings(max_actions=512,action_overflow='error')).encode(env).inputs[0].action_count==env.action_count()
 chosen=raw['trace']['data']['games'][0]['actions'][len(inp.actions)]
 game=next(g for panel in baseline["panels"].values() for g in panel["games"] if g["evidence_sha256"]==sha)
 offer,=game["offers_over_64"]
 offer.update({k:obs.action_space.actions[i].description for k,i in [("first",0),("selected",chosen),("last_retained",63),("last",-1)]})
 print(raw['seat_decks'][inp.actor], [obs.action_space.actions[i].description for i in [0,chosen,63,-1]])
for panel in baseline["panels"].values():
 for g in panel["games"]:
  assert g.pop("parent_decisions")==g["decisions"]
baseline['player']='geo-fast-u2500'
baseline['opponent']='native-v4'
Path('experiments/data/standard_warm_start/baseline.json').write_text(json.dumps(baseline,indent=1)+'\n')
