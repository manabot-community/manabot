from pathlib import Path
import json,re,statistics
p=Path(__file__).parent
pre=p.parent/'card-perf'
def read(path):
    return [json.loads(line) for line in path.read_text().splitlines()]
ref=json.loads(Path('managym/perf/baseline.json').read_text())
def compare(path,bench):
    data=read(path)
    if bench=='bench_steps':
        assert len(data)==1 and data[0]['capped']==0
        for f in ('digest','games','steps'):
            assert data[0][f]==ref[bench][f]
        return data[0]['steps_per_s']
    assert len(data)==4
    for row,old in zip(data[:-1], read(pre/'base-bench_search.out')[:-1]):
        assert row['digest']==ref[bench]['seeds'][str(row['seed'])]['digest']
        for k in ('decisions','seed','digest','action_counts','cap_hits','score_digest_blake3','simulations'):
            assert row[k]==old[k],(path,k)
    return data[-1]
for b in ['bench_steps','bench_search']:
    totals={}
    for path in sorted(p.glob(f'*-{b}.out')):
        metric=compare(path,b)
        instructions=int(re.search(r'(\d+) +instructions retired',path.with_suffix('.time').read_text())[1])
        print(path.stem,metric,instructions)
        totals.setdefault(path.name[:4],[]).append(instructions)
    if 'base' in totals and 'head' in totals:
        print(b, (statistics.mean(totals['head'])/statistics.mean(totals['base'])-1)*100)
    for path in sorted(p.glob(f'*-{b}.profile.out')):
        print('profile',path.stem,compare(path,b))
if (p/'alloc.jsonl').exists():
    a,b,c=[read(f) for f in (p/'boards.jsonl',p/'alloc.jsonl',pre/'final.jsonl')]
    print('states',len(a)-1,a[-1],b[-1],c[-1])
    assert len(a)==len(b)==len(c)==544 and a[-1]==b[-1]==c[-1]
    for attr in ('state','size','checkpoint','layer','work'):
        assert all(x[attr]==y[attr] for x,y in zip(a[:-1],b[:-1])),attr
        assert all(x[attr]==y[attr] for x,y in zip(a[:-1],c[:-1])),attr
    for x,y in zip(a[:-1],b[:-1]):
        if (x['checkpoint'],x['layer']) in [('order','step:choice'),('order','search'),('resolution','step:resolve'),('retarget','search'),('equipped','observe'),('temple','actions'),('target','search'),('resolution-trigger','step:resolve'),('second-target','step:choice')]:
            print(x['state'],x['checkpoint'],x['layer'],x['size'],round(x['ms']*1000,2),y['allocated_bytes'],x['work']['output'])

for path in sorted(p.glob('*-view*.out')):
    print(path.name, compare(path,'bench_steps'))
for n in [4,8,16]:
    assert (p/f'order-{n}.out').read_text().splitlines()[0] == (p/f'next-{n}.out').read_text().splitlines()[0]
