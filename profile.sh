set -eu
name=$1
shift
"$@" > .lf/scratch/$name.out &
pid=$!
sample "$pid" 10 1 -file ".lf/scratch/$name.sample" || true
wait "$pid"
