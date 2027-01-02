set -eu
p=.lf/scratch/perf
name=$1
shift
"$@" >"$p/$name.out" 2>"$p/$name.err" &
pid=$!
sample "$pid" 12 1 -file "$p/$name.sample" || true
wait "$pid"
