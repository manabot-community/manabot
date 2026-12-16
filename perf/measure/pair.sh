set -eu
cd .lf/scratch/perf/measure
export RAYON_NUM_THREADS=1
for bench in bench_steps bench_search; do
    for rev in base head; do
        /usr/bin/time -l "$rev/$bench" >"$rev/$bench.jsonl" 2>"$rev/$bench.time"
        tail -1 "$rev/$bench.jsonl"
        grep 'retired\|instructions\|real\|resident set' "$rev/$bench.time"
    done
done
