set -eu
p="$PWD/.lf/scratch/perf/measure"
sed '/    let mut times=/,$d' "$p/waltz.rs" > "$p/probe.rs"
cat "$p/probe.rs.part" >> "$p/probe.rs"
d=managym/target/release/deps
rustc --edition 2021 -O -Awarnings -L dependency="$d" --extern managym="$d/libmanagym.rlib" "$p/probe.rs" -o "$p/probe"
for n in 4 8 16; do
 "$p/probe" "$n" 1 >"$p/$1.$n.views" 2>"$p/$1.$n.labels"
done
