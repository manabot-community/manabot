import json
from pathlib import Path
def rows(name):
    return [json.loads(l) for l in Path(name).read_text().splitlines() if l.startswith('{')]
def stable(data):
    return [{k:v for k,v in r.items() if k!='ms' and not k.endswith('_s')} for r in data]
for name in ['states','pair']:
    pre,post=[rows(f'{p}-{name}.jsonl') for p in ('opt','pass2')]
    assert pre and stable(pre)==stable(post)
    print(name,len(post),post[-1])
    for x,y in zip(pre,post):
        if x.get('state')=='mkm-tomik' and (x['checkpoint'],x['layer']) in [('last-attacker','step:attack'),('resolution','step:resolve')]:
            print(x['size'],x['layer'],round(x['ms']*1000,2),round(y['ms']*1000,2),round(x['ms']/y['ms'],2))
for name in ['bench_steps','bench_search']:
    data=[rows(f'{p}-{name}.log') for p in ['base','opt','pass2']]
    assert data[0] and stable(data[0])==stable(data[1])==stable(data[2])
    print(name,data[-1][-1])
assert rows('opt-mkm-tomik.jsonl')==rows('pass2-mkm-tomik.jsonl')
