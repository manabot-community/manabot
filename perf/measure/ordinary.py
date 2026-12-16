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
