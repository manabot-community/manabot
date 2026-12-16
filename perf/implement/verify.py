from pathlib import Path
import json, re
d=Path(__file__).parent
def read(path):
    return list(map(json.loads,path.read_text().splitlines()))
def instructions(path):
    return int(re.search(r'(\d+)\s+instructions retired',path.read_text())[1])
def outcomes(rows):
    return [{k:v for k,v in row.items() if not k.endswith('_s')} for row in rows]
for b in ['bench_steps','bench_search','impending','boundary']:
    base,head=[instructions(d/r/(b+'.time')) for r in ('base','head')]
    print(f'{b} {base:,} -> {head:,} ({(head/base-1)*100:+.3f}%)')
    if b.startswith('bench_'):
        a,c,prev=[read(p/(b+'.jsonl')) for p in (d/'base',d/'head',d.parent/'measure/head')]
        assert outcomes(a)==outcomes(c)==outcomes(prev)
        print('same counts, decisions, scores and digests',a[-1],c[-1])
for f in ['states','alloc']:
    if not (d/'head'/(f+'.jsonl')).exists(): continue
    a,c,prev=[read(p/(f+'.jsonl')) for p in (d/'base',d/'head',d.parent/'measure')]
    assert a[-1]==c[-1]==prev[-1] and len(a)==len(c)==len(prev)
    print(f, len(a)-1,a[-1])
    changes=set()
    for x,y,z in zip(a[:-1],c[:-1],prev[:-1]):
        key=lambda row: tuple(row[k] for k in ['state','size','checkpoint','layer'])
        assert key(x)==key(y)==key(z) and x['work']==z['work']
        diffs={k for k,v in x['work'].items() if y['work'][k]!=v}
        assert diffs<={'boards','allocated_bytes','source_plans','comparisons','trigger_sources'},(key(x),diffs)
        if diffs: changes.add((x['state'],*sorted(diffs)))
        if x['state']!='impending-overlords': continue
        if (x['checkpoint'],x['layer']) in [('last-response','step:choice'),('resolution','search'),('last-response','vector'),('resolution','step:resolve'),('last-response','search')]:
            nums=[round(r['ms']*1000,2) if 'ms' in r else r['allocated_bytes'] for r in (x,y)]
            print(*key(x)[1:], 'boards',x['work']['boards'],y['work']['boards'], 'us' if f=='states' else 'bytes',*nums)
    print('changed work', changes)
