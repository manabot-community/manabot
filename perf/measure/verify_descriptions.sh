. .lf/scratch/perf/measure/native.sh
q="$p/descriptions"
old="$p/projection"
native cargo build --release --locked --example bench_steps --example bench_search --manifest-path managym/Cargo.toml
d=managym/target/release/deps
for name in waltz granted probe; do
  native rustc --edition 2021 -Awarnings -O -L dependency="$d" --extern managym="$d/libmanagym.rlib" "$p/$name.rs" -o "$q/$name"
done
for n in 4 8 16; do
 native "$q/probe" "$n" 1 >"$q/$n.views" 2>"$q/$n.labels"
 for format in views labels; do cmp "$old/$n.$format" "$q/$n.$format"; done
 echo "views & labels match $n"
done
for workload in waltz small granted; do
 name=$workload
 reps=2048
 size=16
 if [ "$workload" = small ]; then name=waltz; size=4; fi
 if [ "$name" = granted ]; then reps=256; fi
 for side in before after repeat_after repeat_before; do
   case "$side" in *before) dir="$old";; *) dir="$q";; esac
   native /usr/bin/time -l "$dir/$name" "$size" "$reps" >"$q/$side.$workload.out" 2>"$q/$side.$workload.time"
   echo "$side $workload"
   grep -E 'instructions retired|real ' "$q/$side.$workload.time"
 done
done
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
set -- waltz-deaths --sizes 4,8,16 --layers step,actions,search
native managym/target/release/examples/bench_states "$@" >"$q/focus.jsonl"
native managym/target/release/examples/bench_states "$@" --allocations >"$q/alloc.jsonl"
for side in after before; do
   case "$side" in before) dir="$old";; after) dir="$q";; esac
   native /usr/bin/time -l "$dir/bench_search" >"$q/reverse.$side.search.jsonl" 2>"$q/reverse.$side.search.time"
done
