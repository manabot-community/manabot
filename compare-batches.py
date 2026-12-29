import json,re,statistics as st
from pathlib import Path
def read(tag):
    data=[json.loads(l) for l in Path(tag+'.jsonl').read_text().splitlines() if l.startswith('{')]
    times=[r['ms'] for r in data if r.get('checkpoint')=='resolve-batch' and r['layer']=='step:resolve']
    for r in data: r.pop('ms',None)
    print(tag,len(data), times if len(times)<16 else st.median(times))
    return data
base=read('before1')
for tag in ['after1','after2','before2']:
    assert read(tag)==base
for tag in ['before1','after1','after2','before2']:
    print(tag,re.search(r'(\d+) +instructions retired',Path(tag+'.err').read_text())[1])
assert read('batches')==read('forms')
