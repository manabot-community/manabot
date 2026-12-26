import json, re
from pathlib import Path
p=Path(__file__).resolve().parents[1]
old=p/'descriptions'
q=p/'routes'
def read(path):
    return [json.loads(line) for line in path.read_text().splitlines()]
def work(rows):
    return [{k:v for k,v in r.items() if not k.endswith('_s') and k not in ('ms','allocations','allocated_bytes')} for r in rows]
def count(name):
    log=(q/f'{name}.time').read_text()
    return int(re.search(r'(\d+)\s+instructions retired',log).group(1))
for name in ('waltz','small','granted'):
    for rep in ('','repeat_'):
        for run in ('before','after'):
            base=rep+run+'.'+name
            out=(q/f'{base}.out').read_text()
            if out:
                path=json.loads(out.split('path=')[1].split(' ns=')[0])
                if run=='before': ref=path
                assert path==ref
                ns=json.loads(out.split(' ns=')[1])
                print(base,count(base),sum(ns)/1000)
            else:
                print(base,count(base))
for name in ('steps','search'):
    base=read(old/f'after.{name}.jsonl')
    for side in ('before','after'):
        rows=read(q/f'{side}.{name}.jsonl')
        assert work(rows)==work(base)
        print(name,side,'matched',[r['digest'] for r in rows if 'digest' in r],count(side+'.'+name))
        if name=='steps':
            print(rows[0])
        else:
            print(sum(r['total_s'] for r in rows if 'digest' in r),max(r['worst_s'] for r in rows if 'digest' in r))
for name in ('focus','alloc'):
    rows=read(q/f'{name}.jsonl')
    prev=read(old/f'{name}.jsonl')
    assert work(prev)==work(rows)==work(read(old/'focus.jsonl'))
    print(name,len(rows)-1,rows[-1]['digest'])
    for a,b in zip(prev,rows,strict=True):
        if a.get('checkpoint')=='resolve-batch' and a['layer']=='step:resolve':
            print(a['size'],[(k,a[k],b[k],round((1-b[k]/a[k])*100,2)) for k in ('ms','allocations','allocated_bytes') if k in a])
        if a.get('checkpoint')=='granted' and a['layer']=='search':
            print('granted',a['size'],a.get('ms'),b.get('ms'),b['work']['output'])
for side in ('after','before'):
    rows=read(q/f'reverse.{side}.search.jsonl')
    assert work(rows)==work(read(old/'after.search.jsonl'))
    print('reverse search',side,'matched',count('reverse.'+side+'.search'),rows[-1])
for side in ('after','before'):
    if not (q/f"reverse.{side}.steps.jsonl").exists(): continue
    rows=read(q/f'reverse.{side}.steps.jsonl')
    assert work(rows)==work(read(old/'after.steps.jsonl'))
    print('reverse steps',side,'matched',count('reverse.'+side+'.steps'),rows[-1])
for name in ('alloc','focus'):
    for a,b in zip(read(old/f'{name}.jsonl'),read(q/f'{name}.jsonl'),strict=True):
        if a.get('checkpoint')=='granted':
            print(a['size'],a['layer'],[(k,a[k],b[k],round((1-b[k]/a[k])*100,2)) for k in ('ms','allocations','allocated_bytes') if k in a])
