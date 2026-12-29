from pathlib import Path
import re,json
for bench in ['steps','search']:
    baseline=None
    for tag in ['isolated','head','check','forms']:
        s=Path(tag+'.'+bench).read_text()
        records=[json.loads(l) for l in s.splitlines() if l.startswith('{')]
        work=[{k:v for k,v in row.items() if not k.endswith('_s')} for row in records]
        baseline=baseline or work
        assert work==baseline and len(work)==(1 if bench=='steps' else 4)
        ins=int(re.search(r'(\d+) +instructions retired',s)[1])
        if tag=='isolated': base=ins
        print(bench,tag,ins,round(100*(ins/base-1),5),[row.get('digest') for row in records])
