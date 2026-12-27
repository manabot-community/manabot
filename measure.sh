set -eu
for name in steps search; do
managym/target/release/examples/bench_$name >.lf/scratch/sample-$name.jsonl &
pid=$!
sample $pid 2 1 -file .lf/scratch/sample-$name.txt || true
wait $pid
done
