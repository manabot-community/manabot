import json, re, statistics
from pathlib import Path
root=Path(__file__).resolve().parent
def normal(f):
    return [{k:v for k,v in json.loads(r).items() if not k.endswith('_s') and k!='ms'} for r in f.read_text().splitlines()]
for job in ('steps','search'):
    expected=normal(root.parent/'engine-measure'/f'base-{job}.jsonl')
    print(job,expected)
    counts={}
    for label in ('base','before','after'):
        instr=[]
        for i in (1,2):
            f=root/f'{label}{i}-{job}.jsonl'
            assert normal(f)==expected,f
            instr.append(int(re.search(r'(\d+) +instructions retired',f.with_suffix('.time').read_text())[1]))
        counts[label]=statistics.mean(instr)
        print(label,instr,counts[label])
    print('change',[(k,round(100*(counts['after']/v-1),4)) for k,v in counts.items() if k!='after'])
if (root/'states.jsonl').exists():
    states=normal(root/'states.jsonl')
    assert states==normal(root.parent/'engine-implement'/'states.jsonl')==normal(root.parent/'engine-measure'/'states.jsonl')
    print('states matched',len(states)-1,states[-1])
if (root/'after-search.sample').exists():
    assert normal(root/'after-search-sample.jsonl')==expected
    for f in (root.parent/'engine-measure'/'base-search.sample',root.parent/'engine-performance-review'/'head-search.sample',root/'after-search.sample'):
        graph=f.read_text().split('Call graph:')[1].split('Total number in stack')[0]
        print(f.name,graph.splitlines()[1])
        for name in ('added_creature_types','off_battlefield_matcher','stack_spell_has_added_subtypes'):
            print(name,sum(map(int,re.findall(r'(\d+) _R\w*'+name,graph))))
