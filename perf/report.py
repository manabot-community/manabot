from pathlib import Path
from collections import defaultdict
import json, re, sys
here=Path(__file__).parent
def lines(file):
    return [json.loads(row) for row in file.read_text().splitlines()]
if 'pair' in sys.argv:
    for bench in ('bench_steps','bench_search'):
        measures=[]
        baseline=None
        for rev in ('base','head'):
            prefix=here/rev/bench
            parsed=lines(prefix.with_suffix('.jsonl'))
            timing=prefix.with_suffix('.time').read_text()
            retired=int(re.search(r'(\d+)\s+instructions retired',timing)[1])
            print(bench, rev, parsed[-1], retired)
            outcomes=[{k:v for k,v in row.items() if not k.endswith('_s') and k!='steps_per_s'} for row in parsed]
            if baseline is not None:
                assert baseline==outcomes,(baseline,outcomes)
            else: baseline=outcomes
            for row in outcomes:
                print({k:v for k,v in row.items() if k!='action_counts'})
            measures.append(retired)
        print('delta %',100*(measures[1]/measures[0]-1))
else:
    keys=['boards','comparisons','source_plans','trigger_sources','triggers_found','plans','calls','states']
    data=defaultdict(list)
    for row in lines(here/'states.jsonl'):
        if 'digest' in row:
            print(row)
            continue
        data[row['state'],row['checkpoint'],row['layer']].append(row)
    print(len(data))
    for key,rows in data.items():
        if len(rows)!=3:print(key,'incomplete');continue
        times=[round(r['ms']*1000,2) for r in rows]
        work={k:[r['work'][k] for r in rows] for k in keys}
        work={k:v for k,v in work.items() if max(v)>0}
        if key[2]=='search':work['sims']=[r['work']['output']['simulations'] for r in rows]
        if key[2]=='observe':work['actions']=[r['work']['output']['actions'] for r in rows]
        if 'all' in sys.argv or (key[2].startswith('step:') or times[-1] > 4 * times[0] or any(v[-1] > 4 * v[0] for v in work.values())):
            print(*key,times,*[f'{k}={v}' for k,v in work.items()])
