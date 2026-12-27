import json,re,pathlib,sys
d=pathlib.Path(__file__).parent
for b in ['steps','search']:
    samples=[]
    for v in ['base','keys']:
        p=d/f'{v}-bench_{b}.log'
        if not p.exists(): break
        data=p.read_text()
        ins=re.search(r'(\d+)  instructions retired',data)
        if not ins: break
        rows=[json.loads(line) for line in data.splitlines() if line.startswith('{')]
        stable=[{k:v for k,v in r.items() if not k.endswith('_s')} for r in rows if 'digest' in r]
        samples.append((int(ins[1]),stable))
    if len(samples)==2:
        (a,u),(c,v)=samples
        print(b,a,c,100*(c/a-1),u==v,[x['digest'] for x in u])
        assert u==v and u
if len(sys.argv)==1: quit()
from collections import defaultdict
measure=defaultdict(list)
for line in (d/sys.argv[1]).read_text().splitlines():
    r=json.loads(line)
    if 'layer' not in r:continue
    measure[r['state'],r['checkpoint'],r['layer']].append(round(1000*r['ms'],2) if 'ms' in r else r['allocated_bytes'])
for k,v in measure.items(): print(*k,*v)
