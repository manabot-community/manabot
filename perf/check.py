from pathlib import Path
import json
def rows(path):
 return [json.loads(line) for line in Path(path).read_text().splitlines() if line.startswith('{')]
def core(data):
 return [{k:v for k,v in row.items() if not k.endswith('_s') and k not in ('ms','allocations','allocated_bytes')} for row in data]
for name in ('states','alloc','marvin-donors','niko-shards','analyst-dread','rip-powers','restored-states','restored-alloc','hosts','hosts--allocations','profile','bench_steps','bench_search'):
 ext='.log' if name.startswith(('bench','profile')) else '.jsonl'
 old=('head-'+name if name.startswith('bench') else name.replace('profile','profile-bench_states').replace('hosts--allocations','hosts-alloc').split('-states')[0].replace('restored-alloc','restored'))+ext
 new='new-'+name+ext
 if not Path(new).exists(): continue
 a=rows(old); b=rows(new)
 print(name,len(b),core(a)==core(b),b[-1].get('digest') if b else '')
 if name.startswith(('restored','hosts')):
  for r in b:
   if r.get('checkpoint')=='priority':
    print(r['state'],r['size'],round(r['ms']*1000,2) if 'ms' in r else r['allocations'])
