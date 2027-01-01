from pathlib import Path
p=Path('.lf/scratch/verify-baseline.py')
s=p.read_text()
s=s.replace(' if summary[\'overflows\']: print(g)',""" game=raw['trace']['data']['games'][0]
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
 assert len(g['offers_over_64'])==summary['overflows']""")
p.write_text(s)
