set -eu
p="$PWD/.lf/scratch/perf/measure"
native() { /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 /usr/bin/lockf -k /tmp/manabot-native-build.lock "$@"; }
for side in head base; do
 native /usr/bin/time -l "$p/$side-bin/bench_steps" >"$p/$side.repeat.jsonl" 2>"$p/$side.repeat.time"
 cat "$p/$side.repeat.jsonl"
 grep 'instructions retired' "$p/$side.repeat.time"
done
for bench in steps search; do
 for side in head base; do
  seconds=2
  if [ "$bench" = search ]; then seconds=23; fi
  native uv run --no-sync python "$p/profile.py" "$side.$bench" "$p/$side-bin/bench_$bench" "$seconds"
 done
done
