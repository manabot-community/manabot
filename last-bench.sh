set -e
locked() { bash .lf/scratch/locked.sh "$@"; }
wide() { bash .lf/scratch/states.sh --sizes 8,16,32 --layers actions,step:block "$@" otj-block-tax otj-block-free; }
wide > .lf/scratch/last-timing.jsonl
wide --allocations > .lf/scratch/last-allocations.jsonl
uv run --no-sync python - <<'PY'
from pathlib import Path
import json
for layer in ['timing','allocations']:
 def read(prefix):
  return [json.loads(l) for l in Path(f'.lf/scratch/{prefix}-{layer}.jsonl').read_text().splitlines()]
 old,new=read('wide'),read('last')
 assert old[-1]==new[-1]
 print(new[-1])
 for x,y in zip(old[:-1],new[:-1],strict=True):
  assert all(x[k]==y[k] for k in ['work','state','checkpoint','size','layer'])
  if x['layer']=='actions' and x['checkpoint']!='priority':
   key='ms' if layer=='timing' else 'allocated_bytes'
   print(x['state'], x['checkpoint'], x['size'],x[key], y[key])
PY
locked cargo build --release --manifest-path managym/Cargo.toml --example bench_steps --example bench_search
for bench in steps search; do
 locked /usr/bin/time -l managym/target/release/examples/bench_$bench > .lf/scratch/last-$bench.log 2>&1
done
uv run --no-sync python - <<'PY'
exec(open('.lf/scratch/measure.py').read().split('for b in')[0])
for b in ['steps','search']:
 x,a,u=read('head',b)
 y,c,v=read('last',b)
 assert x==y
 print(b,a,c,(c-a)*100/a,v)
PY
