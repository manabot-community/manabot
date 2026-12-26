. .lf/scratch/perf/measure/native.sh
q="$p/routes"
old="$p/descriptions"
for name in steps search; do
 cp "managym/target/release/examples/bench_$name" "$q/"
 for side in before after; do
   case "$side" in before) dir="$old";; after) dir="$q";; esac
   native /usr/bin/time -l "$dir/bench_$name" >"$q/$side.$name.jsonl" 2>"$q/$side.$name.time"
   echo "$side $name"
   grep -E 'instructions retired|real ' "$q/$side.$name.time"
 done
done
native cargo build --release --locked --features benchmark --example bench_states --manifest-path managym/Cargo.toml
sh "$q/options.sh" after
set -- waltz-deaths --sizes 4,8,16 --layers step,actions,search
native managym/target/release/examples/bench_states "$@" >"$q/focus.jsonl"
native managym/target/release/examples/bench_states "$@" --allocations >"$q/alloc.jsonl"
for side in after before; do
   case "$side" in before) dir="$old";; after) dir="$q";; esac
   native /usr/bin/time -l "$dir/bench_search" >"$q/reverse.$side.search.jsonl" 2>"$q/reverse.$side.search.time"
done
