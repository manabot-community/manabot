from pathlib import Path
import json,re
root = Path(__file__).parent
def rows(name):
    return [json.loads(line) for line in (root/name).read_text().splitlines() if line.startswith('{')]
def count(name):
    return int(re.search(r'(\d+)  instructions retired',(root/name).read_text())[1])
def outcome(rows):
    return [{k:v for k,v in row.items() if k not in {'ms','steps_per_s'} and not k.endswith('_s')} for row in rows]
for name in ('bench_steps','bench_search','layers'):
    candidate=f'activation-{name}.log'
    base=f'measure-base-{name}.log' if name!='layers' else 'activation-base-layers.log'
    if not (root/candidate).exists() or not (root/base).exists(): continue
    a,b=rows(base),rows(candidate)
    if not b: continue
    assert a and outcome(a)==outcome(b), name
    print(name,count(base),count(candidate),[row['digest'] for row in b if 'digest' in row])
if (root/'activation-captain.jsonl').exists():
    old=rows('full-captain.jsonl')
    new=rows('activation-captain.jsonl')
    assert old[-1]==new[-1]
    assert outcome(old)==outcome(new)
    print(len(new)-1, new[-1])
    for row in new:
        if row.get('checkpoint')=='priority' and row['layer'] in ('search','step:activate'):
            print(row['size'],row['layer'],row['ms'])
