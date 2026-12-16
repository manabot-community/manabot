set -eu
cd .lf/scratch/perf/measure
# Use the exact pid even when another checkout is profiling.
profile() {
  "./$1" >"$1.profile.out" &
  live=$!
  /usr/bin/sample "$live" "$2" 1 -file "$1.sample" || { wait "$live"; exit 1; }
  wait "$live"
  tail -1 "$1.profile.out"
}
profile impending 3
profile head/bench_steps 1
profile head/bench_search 5
