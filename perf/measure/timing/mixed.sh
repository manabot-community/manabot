. .lf/scratch/perf/measure/native.sh
q="$p/timing"
d=managym/target/release/deps
native rustc --edition 2021 -Awarnings -O -L dependency="$d" --extern managym="$d/libmanagym.rlib" "$p/grants/mixed.rs" -o "$q/after.mixed"
for n in 4 8 16; do
 native "$q/after.mixed" "$n" 1 >"$q/after.$n.mixed"
 sed -n '2p' "$q/after.$n.mixed"
 cmp "$p/grants/after.$n.mixed" "$q/after.$n.mixed"
done
