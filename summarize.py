import json,sys,statistics,collections
from pathlib import Path
p=Path('.lf/scratch')
def metrics(name):
    lines=(p/f'{name}.log').read_text().splitlines()
    values=[json.loads(line) for line in lines if line.startswith('{')]
    counts=[int(line.split()[0]) for line in lines if 'instructions retired' in line]
    return values,counts
if len(sys.argv)==1:
    b,c=metrics('base')
    h,d=metrics('head')
    for x,y in zip(b,h,strict=True):
        for key in ('digest','steps','capped','score_digest_blake3','action_counts','simulations','cap_hits'):
            assert x.get(key)==y.get(key),key
        print(y.get('digest'),y.get('elapsed_s',y.get('total_overall_s')))
    for x,y in zip(c,d,strict=True):print(x,y,100*(y/x-1))
else:
    groups=collections.defaultdict(lambda:collections.defaultdict(list))
    for filename in sys.argv[1:]:
        for line in open(filename):
            r=json.loads(line)
            if 'state' not in r:continue
            groups[r['state'],r['checkpoint'],r['layer']][r['size']].append(r)
    for k,rows in groups.items():
        print(*k,*(round(statistics.median(v.get('allocated_bytes',v.get('ms',0)*1000) for v in rows[n]),2) for n in sorted(rows)),*(rows[n][0]['work']['output'].get('actions','') for n in sorted(rows)))
