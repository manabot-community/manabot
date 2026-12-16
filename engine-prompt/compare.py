import json, gzip, re
from pathlib import Path
p=Path(__file__).parent
before=p.parent/'engine-measure'
def instructions(file):
    return int(re.search(r'(\d+) +instructions retired',file.read_text())[1])
for n in [4,8,16]:
    b,c=(instructions(d/f'next-{n}.time') for d in (before,p))
    print(n,b,c,round(100*(c/b-1),2))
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
    if a.get('checkpoint')=='order' and a['layer']=='observe':
        print(a['state'],a['size'],round(a['ms']*1000,3),round(b['ms']*1000,3),c['allocated_bytes'],d['allocated_bytes'])
