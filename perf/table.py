import json,sys
from pathlib import Path
from collections import defaultdict
d=Path(__file__).parent
table=defaultdict(dict)
for file in sys.argv[1:]:
    for line in (d/file).read_text().splitlines():
        row=json.loads(line)
        if not 'state' in row:continue
        state,cp,layer,size=map(row.get,('state','checkpoint','layer','size'))
        if layer not in ('step:resolve','step:choice','step:attack','step:activate','step:cast','actions','characteristics'):continue
        if layer=='actions' and cp not in ('priority','linked','after'):continue
        if layer=='characteristics' and cp not in ('after','linked'):continue
        if layer=='step:activate' and cp!='priority':continue
        if layer=='step:cast' and cp!='linked':continue
        table[state,cp,layer].setdefault(size,{}).update(row)
for k,by in table.items():
    print(*k, ' | ', *(round(r.get('ms',0)*1000,2) for _,r in sorted(by.items())), ' | ', *(r.get('allocations',0) for _,r in sorted(by.items())), ' | ', *(r.get('allocated_bytes',0) for _,r in sorted(by.items())))
