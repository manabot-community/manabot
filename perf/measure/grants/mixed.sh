. .lf/scratch/perf/measure/native.sh
q="$p/grants"
d=managym/target/release/deps
native rustc --edition 2021 -Awarnings -O -L dependency="$d" --extern managym="$d/libmanagym.rlib" "$q/mixed.rs" -o "$q/$1.mixed"
for n in 4 8 16; do
 native "$q/$1.mixed" "$n" 1 >"$q/$1.$n.mixed"
 sed -n '2p' "$q/$1.$n.mixed"
 if [ "$1" = after ]; then cmp "$q/before.$n.mixed" "$q/after.$n.mixed"; fi
done
