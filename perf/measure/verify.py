import json, re, pathlib, statistics
here=pathlib.Path(__file__).parent
def read(p): return list(map(json.loads,p.read_text().splitlines()))
def outcomes(rows): return [{k:v for k,v in row.items() if not k.endswith('_s')} for row in rows]
for bench in ('bench_steps','bench_search'):
    f=bench+'.jsonl'
    base,head,oldbase,oldhead=[read(dir/f) for dir in (here/'base',here/'head',here.parent/'base',here.parent/'head')]
    assert outcomes(base)==outcomes(head)==outcomes(oldbase)==outcomes(oldhead)
    prof=here/'head'/(bench+'.profile.out')
    if prof.exists(): assert outcomes(read(prof))==outcomes(head)
    print(bench,'all ordinary digests, decisions, scores and counts match')
for f in ('states.jsonl','alloc.jsonl'):
    rows=read(here/f)
    other=read(here.parent/f)
    def key(r):return (r['state'],r['size'],r['checkpoint'],r['layer'])
    def work(rows):return {key(r):r['work'] for r in rows if 'work' in r}
    assert rows[-1]['digest']==other[-1]['digest']
    diffs=[k for k,v in work(rows).items() if v!=work(other).get(k)]
    print(f,len(work(rows)),rows[-1],len(diffs),'changed work rows',diffs[:5])
    for r in rows:
        if 'work' not in r or r['state']!='impending-overlords':continue
        if (r['checkpoint'],r['layer']) not in [('last-response','step:choice'),('resolution','search'),('last-response','vector'),('resolution','step:resolve'),('resolution','characteristics')]:continue
        print(key(r)[1:],r['work']['boards'],round(1000*r['ms'],2) if 'ms' in r else r.get('allocated_bytes'))
