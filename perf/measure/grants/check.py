import json, re, statistics as st, sys
from pathlib import Path
q=Path(__file__).resolve().parent
old=q.parent/'routes'
def rows(path):
    return [json.loads(line) for line in path.read_text().splitlines()]
def work(rs):
    return [{k:v for k,v in r.items() if not k.endswith('_s') and k not in ('ms','allocations','allocated_bytes')} for r in rs]
runs=('before','after','repeat_after','repeat_before')
for name in sys.argv[1:]:
    if name in ('inside-information','waltz-deaths'):
        focus=rows(old/'focus.jsonl' if name.startswith('waltz') else q/'inside-actions,search.jsonl')
        allruns={s:rows(q/f'{s}.{name}.jsonl') for s in (*runs,'alloc.before','alloc.after')}
        for s,r in allruns.items(): assert work(r)==work(focus),(name,s)
        print(name,len(focus)-1,focus[-1])
        for i,row in enumerate(focus):
            if row.get('checkpoint') not in ('grants','granted','resolve-batch'): continue
            sims=row['work']['output'].get('simulations',1)
            timing=[round(allruns[s][i]['ms']*1000/sims,3) for s in runs]
            alloc=[(allruns[s][i]['allocations'],allruns[s][i]['allocated_bytes']) for s in ('alloc.before','alloc.after')]
            print(row['size'],row['layer'],sims,'us per',timing,'alloc',alloc)
        continue
    for side in runs:
        log=(q/f'{side}.{name}.time').read_text()
        count=int(re.search(r'(\d+)\s+instructions retired',log).group(1))
        data=rows(q/f'{side}.{name}.jsonl')
        if name in ('steps','search'):
            assert work(data)==work(rows(old/f'after.{name}.jsonl'))
        print(name,side,round(count/1e9,4),log.splitlines()[0].strip(),[r['digest'] for r in data if 'digest' in r])
