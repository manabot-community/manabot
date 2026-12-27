. .lf/scratch/perf/measure/native.sh
q="$p/timing"
d=managym/target/release/deps
native cargo build --release --locked --example bench_steps --example bench_search --manifest-path managym/Cargo.toml
cp managym/target/release/examples/bench_{steps,search} "$q/"
for name in granted probe; do
  native rustc --edition 2021 -Awarnings -O -L dependency="$d" --extern managym="$d/libmanagym.rlib" "$p/$name.rs" -o "$q/$name"
done
for n in 4 8 16; do
 native "$q/probe" "$n" 1 >"$q/$n.views" 2>"$q/$n.labels"
 for format in views labels; do cmp "$p/grants/$n.$format" "$q/$n.$format"; done
 echo "views & labels match $n"
done
