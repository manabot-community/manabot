set -eu
p="$PWD/.lf/scratch/perf/measure"
native() { /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 /usr/bin/lockf -k /tmp/manabot-native-build.lock "$@"; }
debug_test() {
  native cargo test --locked --manifest-path managym/Cargo.toml --no-run "$@"
  native perl -e 'alarm 285; exec @ARGV' -- cargo test --locked --manifest-path managym/Cargo.toml "$@" -- --test-threads 2
}

q="$p/projection"
mkdir -p "$q"
native cargo build --release --locked --example bench_steps --example bench_search --manifest-path managym/Cargo.toml
d=managym/target/release/deps
for name in waltz granted probe; do
  native rustc --edition 2021 -Awarnings -O -L dependency="$d" --extern managym="$d/libmanagym.rlib" "$p/$name.rs" -o "$q/$name"
done
for n in 4 8 16; do
 native "$q/probe" "$n" 1 >"$q/$n.views" 2>"$q/$n.labels"
 cmp "$p/before.$n.views" "$q/$n.views"
 echo "views match $n"
done
for name in waltz granted; do
 reps=2048
 if [ "$name" = granted ]; then reps=256; fi
 for side in before after repeat_after repeat_before; do
   case "$side" in *before) dir="$p";; *) dir="$q";; esac
   native /usr/bin/time -l "$dir/$name" 16 "$reps" >"$q/$side.$name.out" 2>"$q/$side.$name.time"
   echo "$side $name"
   grep -E 'instructions retired|real ' "$q/$side.$name.time"
 done
done
for name in steps search; do
 cp "managym/target/release/examples/bench_$name" "$q/"
 native /usr/bin/time -l "$q/bench_$name" >"$q/$name.jsonl" 2>"$q/$name.time"
 grep -E 'instructions retired|real ' "$q/$name.time"
done
native cargo build --release --locked --features benchmark --example bench_states --manifest-path managym/Cargo.toml
set -- waltz-deaths --sizes 4,8,16 --layers step,actions,search
native managym/target/release/examples/bench_states "$@" >"$q/focus.jsonl"
native managym/target/release/examples/bench_states "$@" --allocations >"$q/alloc.jsonl"
