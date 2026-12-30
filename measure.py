from pathlib import Path
import json,collections
d=Path('.lf/scratch')
def read(side,b):
 lines=(d/f'{side}-{b}.log').read_text().splitlines()
 rows=[json.loads(l) for l in lines if l.startswith('{')]
 work=[{k:v for k,v in row.items() if not k.endswith('_s')} for row in rows]
 ins=next(int(l.split()[0]) for l in lines if 'instructions retired' in l)
 elapsed=rows[-1]['elapsed_s' if b=='steps' else 'total_overall_s']
 return work,ins,elapsed
for b in ('steps','search','search2'):
 x,a,u=read('base',b)
 y,c,v=read('head',b)
 assert x==y
 print(f'| {b} | {a:,} | {c:,} | {(c-a)*100/a:+.3f}% | {u} → {v} |')
print()
groups=collections.defaultdict(list)
for line in (d/'full.jsonl').read_text().splitlines():
 row=json.loads(line)
 if 'state' not in row:
  digest=row['digest']
  continue
 name,checkpoint,layer=row['state'],row['checkpoint'],row['layer']
 if layer=='observe' and checkpoint in ['block','prefix','land','first','second','artifact','retarget','sacrifice','hand','attack']:groups[name,checkpoint,'offers'].append(str(row['work']['output']['actions']))
 if layer in ('step:block','step:resolve','step:choice','hypothesize','step:attack','step:activate') or layer=='actions' and (checkpoint in ['block','prefix'] or name=='otj-akul') or name=='otj-calamity' and checkpoint=='first' and layer=='observe':
  groups[name,checkpoint,layer].append(f"{row['ms']*1000:.2f}")
print(f"Stress digest `{digest}`. {len((d/'full.jsonl').read_text().splitlines())-1} rows.\n")
print('| Recipe | Checkpoint | Operation (µs except offers) | 4 | 8 | 16 |\n| --- | --- | --- | ---: | ---: | ---: |')
for key,series in groups.items():
 assert len(series)==3
 print('|',' | '.join([*key,*series]),'|')
