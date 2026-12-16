set -eu
export CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=1
dir=.lf/scratch/perf
uv run --no-project --python 3.13 python scripts/stress_states.py --suites standard_staples --artifact "$dir/nightly"
/usr/bin/time -l managym/target/release/examples/bench_states impending-overlords --sizes 4,8,16 --allocations --layers step:resolve,step:choice,characteristics,search >"$dir/alloc.jsonl" 2>"$dir/alloc.time"
jq -r 'select(.state and (.checkpoint=="resolution" or .checkpoint=="last-response")) | [.size,.checkpoint,.layer,.work.boards,.allocated_bytes,.allocations]|@tsv' "$dir/alloc.jsonl"
