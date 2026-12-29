source .lf/scratch/perf.sh
export RUSTC_WRAPPER=sccache
b=managym/target/release/examples
profile() {
local label=$1 seconds=$2
shift 2
native perl -e 'alarm 285; exec @ARGV' -- bash -ec '
label=$1; duration=$2; shift 2
"$@" > "$label.out" &
pid=$!
sample "$pid" "$duration" 1 -file "$label.sample" > "$label.log" 2>&1 || cat "$label.log"
wait "$pid"
' bash "$d/$label" "$seconds" "$@"
}
