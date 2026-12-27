set -eu
d=.lf/scratch/measure
profile_benchmark() {
  name=$1; shift
  "$@" >$d/$name.out &
  pid=$!
  sleep 0.5
  sample "$pid" 3 1 -mayDie -file "$d/$name.sample" || { wait "$pid"; exit 1; }
  wait "$pid"
}
profile_benchmark base-steps .lf/scratch/measure/base/managym/target/release/examples/bench_steps
profile_benchmark yenna "$d/probe" 64 30000
