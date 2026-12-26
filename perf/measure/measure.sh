set -eu
perf="$PWD/.lf/scratch/perf/measure"
native() { /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 /usr/bin/lockf -k /tmp/manabot-native-build.lock "$@"; }

for bench in steps search; do
 for side in base head; do
  native /usr/bin/time -l "$perf/$side-bin/bench_$bench" >"$perf/$side.$bench.jsonl" 2>"$perf/$side.$bench.time"
  echo "$side $bench"
  tail -1 "$perf/$side.$bench.jsonl"
  grep -E 'instructions retired|maximum resident' "$perf/$side.$bench.time"
 done
done
