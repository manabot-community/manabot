. .lf/scratch/perf/measure/native.sh
q="$p/routes"
d=managym/target/release/deps
native rustc --edition 2021 -Awarnings -O -L dependency="$d" --extern managym="$d/libmanagym.rlib" "$q/options.rs" -o "$q/$1.options"
for n in 4 8 16; do
  native "$q/$1.options" "$n" 1 >"$q/$1.$n.actions"
  sed -n '2p' "$q/$1.$n.actions"
  if [ "$1" = after ]; then cmp "$q/before.$n.actions" "$q/after.$n.actions"; fi
done
