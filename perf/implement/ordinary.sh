set -eu
export CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=1
d=.lf/scratch/perf/implement
cd "$d"
for bench in bench_steps bench_search; do
    for rev in base head; do
        /usr/bin/time -l "$rev/$bench" >"$rev/$bench.jsonl" 2>"$rev/$bench.time"
        tail -2 "$rev/$bench.jsonl" | cut -c 1-120
        grep -E 'retired|real|resident set' "$rev/$bench.time"
    done
done
