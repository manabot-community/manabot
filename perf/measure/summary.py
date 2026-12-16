from pathlib import Path
import json,re
here=Path(__file__).parent
def read(p): return list(map(json.loads,p.read_text().splitlines()))
def data(bench):
    for rev in ('base','head'):
        lines=read(here/rev/(bench+'.jsonl'))
        timing=(here/rev/(bench+'.time')).read_text()
        yield lines[-1],int(re.search(r'(\d+)\s+instructions retired',timing)[1])
print('''## Engine measure — one planned slice for Impending

Use `e1ce87a8ac` as the pre-optimization reference. The branch picked up `5d98d7a3e4` after card-perf measured `b9700ccbfd` → `3ae53119a4`. The original pair and sweep remain in `.lf/scratch/perf/notes.md`. Raw results below are in `.lf/scratch/perf/measure/`.

### Ordinary games after sync

Mac arm64, Rust 1.98.1, two Cargo jobs, one Rayon thread, separate targets and the same workspace defaults. Built with `cargo build --locked --release --example bench_steps --example bench_search --manifest-path managym/Cargo.toml`, without the benchmark feature. Each executable ran once under `/usr/bin/time -l`, separately from sampling. Use instructions for the comparison on this shared host.

| Workload | Base instructions | HEAD instructions | Change | Base → HEAD timing |
|---|---:|---:|---:|---|''')
for bench in ['bench_steps','bench_search']:
    (a,x),(b,y)=data(bench)
    if bench=='bench_steps':
        time=f"{a['steps_per_s']:,.1f} → {b['steps_per_s']:,.1f} steps/s"
    else:
        time=f"{a['total_overall_s']:.3f} / {a['worst_overall_s']:.3f} → {b['total_overall_s']:.3f} / {b['worst_overall_s']:.3f} s total / worst"
    print(f'| `{bench}` | {x:,} | {y:,} | {100*(y/x-1):+.3f}% | {time} |')
print('''
Both revisions matched card-perf. Steps played 512 games and 119,452 steps, zero caps, digest `143573614047661880`. Search ran 40 decisions per seed with 6,400 / 6,912 / 6,464 simulations, zero cap hits and digests `315857608085864485`, `4742163620004439216`, `17561986124750677614`. All action counts and full BLAKE3 score hashes matched.

In separate HEAD profiles, `project_full_board` accounted for 172/488 samples under main in steps and `priority_actions` for 1,162/3,491 in search. Ordinary `evaluate_board` shares were 17/488 and 278/3,491. These global costs are already filed under engine-performance in Work `3b068e` and `918709`. The Storm visitor returns before visiting statics without `SpellKeywordGrant`. Explore and Solve run on their own effect arms.

### Constructed boards

Ran `cargo run --locked --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- ral-storm ral-double-storm amalia-explore lively-dirge impending-overlords --sizes 4,8,16`. The separate allocation run used `impending-overlords --allocations --layers characteristics,step:choice,step:resolve,search --sizes 4,8,16`.
''')
rows=read(here/'states.jsonl')
alloc=read(here/'alloc.jsonl')
print(f"All {len(rows)-1} work rows matched card-perf, digest `{rows[-1]['digest']}`. Times are median µs over three operations.\n")
print('| Impending | 4 | 8 | 16 |\n|---|---:|---:|---:|')
for checkpoint,layer,key,label in [('resolution','step:resolve','ms','Pass with Bolt available (µs)'),('last-response','step:choice','ms','Spend last response (µs)'),('last-response','vector','ms','Last response via vector (µs)'),('last-response','step:choice','boards','Last response rebuilds'),('last-response','step:choice','allocated_bytes','Last response allocated bytes'),('resolution','search','ms','Resolution search, eight simulations (µs)'),('resolution','search','boards','Resolution search rebuilds')]:
    matches=[r for r in (alloc if key=='allocated_bytes' else rows) if r.get('state')=='impending-overlords' and r['checkpoint']==checkpoint and r['layer']==layer]
    assert [r['size'] for r in matches]==[4,8,16]
    cells=[f"{1000*r[key]:,.2f}" if key=='ms' else f"{r.get(key,r['work'].get(key)):,}" for r in matches]
    print('| '+label+' | '+' | '.join(cells)+' |')
