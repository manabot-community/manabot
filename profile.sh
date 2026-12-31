set -eu
out=.lf/scratch/$1
shift
"$@" > "$out.jsonl" &
pid=$!
sample "$pid" 4 1 -file "$out.sample" || true
wait "$pid"
