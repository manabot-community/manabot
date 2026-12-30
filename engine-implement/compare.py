import json, re, statistics
from pathlib import Path
root=Path(__file__).resolve().parent
def rows(f):
    return [json.loads(r) for r in f.read_text().splitlines()]
def normal(f):
    return [{k:v for k,v in r.items() if not k.endswith('_s') and k!='ms'} for r in rows(f)]
def count(f):
    return int(re.search(r'(\d+) +instructions retired',f.with_suffix('.time').read_text())[1])
for job in ('steps','search'):
    base=root.parent/'engine-measure'/f'base-{job}.jsonl'
    head=base.with_name(f'head-{job}.jsonl')
    assert normal(base)==normal(head)
    counts={}
    for label,paths in [('base',[base]), ('head',[head])]+[(prefix,sorted(root.glob(prefix+'*-'+job+'.jsonl'))) for prefix in ('before','after')]:
        if not paths:continue
        for f in paths:
            assert normal(f)==normal(base), f
            print(f.name, count(f),rows(f)[-1].get('total_overall_s',rows(f)[0].get('steps_per_s')))
        counts[label]=statistics.mean(map(count,paths))
    if 'after' in counts:
        print(job,counts,{k:round(100*(counts['after']/v-1),4) for k,v in counts.items() if k!='after'})
if (root/'states.jsonl').exists():
    states=normal(root/'states.jsonl')
    assert states==normal(root.parent/'engine-measure'/'states.jsonl')
    print('states matched',len(states)-1,states[-1])
