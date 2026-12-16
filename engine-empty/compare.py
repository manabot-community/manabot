import json, gzip, re
from pathlib import Path
p=Path(__file__).parent
before=p.parent/'engine-measure'
def instructions(file):
    return int(re.search(r'(\d+) +instructions retired',file.read_text())[1])
for bench in ["bench_steps","view","bench_search"]:
    samples=[[instructions(path) for path in sorted(d.glob(f'head*-{bench}.time'))] for d in (before,p)]
    b,c=[sum(xs)/len(xs) for xs in samples]
    print(bench,samples,round((c/b-1)*100,4))
    if bench=="view":
        assert max(samples[1])<min(samples[0])
def read(f):
    return [json.loads(row) for row in f]
old=read(gzip.open(before/'ojer-recipes.jsonl.gz'))
new=read(open(p/'ojer-recipes.jsonl'))
assert len(new)==len(old)>0
for a,b in zip(old,new):
    for k in ['checkpoint','recipe','continuation','observation','capture']:
        assert a[k]==b[k],(k,a['checkpoint'])
print('matched complete recipes',len(new))
def rows(d,which):
    return read(open(d/(which+'.jsonl')))
for a,b,c,d in zip(rows(before,'boards'),rows(p,'boards'),rows(before,'alloc'),rows(p,'alloc'), strict=True):
    for field in ['state','size','checkpoint','layer','work']:
        assert a.get(field)==b.get(field)==c.get(field)==d.get(field)
    if a.get('state') in ('ojer-history', 'valiant-history') and a['layer']=='observe' and a['checkpoint'] in ('temple','equipped','order'):
        print(a['state'],a['checkpoint'],a['size'],round(a['ms']*1000,3),round(b['ms']*1000,3),c['allocated_bytes'],d['allocated_bytes'])
