from pathlib import Path
import json,re
def rows(file):
 return [json.loads(s) for s in Path(file).read_text().splitlines() if s.startswith('{')]
for n in ('measured','optimized'):
 data=rows(n+'.jsonl')
 print(n, [round(x['ms']*1000,2) for x in data[:-1]],data[-1])
for n in ('steps','search'):
 for build in ('base','head','optimized'):
  f=build+'-'+n+'.log'
  print(f,re.search(r'(\d+)  instructions retired',Path(f).read_text())[1])
  result=[{k:v for k,v in x.items() if not k.endswith('_s') and k!='steps_per_s'} for x in rows(f)]
  if build=='base':
   baseline=result
   print([list(x) for x in result[:1]])
  assert result==baseline, result
for state in ['fires-hand','fires-lands']:
 for prefix in ['','optimized-']:
  log=Path(prefix+state+'.txt').read_text().split('Total number in stack')[0]
  for key in ['priority_actions','with_namesakes','land_count_on']:
   hits=re.findall(r'(\d+) managym_engine::[^\n ]*::'+key+r'(?:\S*closure\S*)?::h[0-9a-f]+ ',log)
   print(prefix,state,key,sum(map(int,hits)))
