. .lf/scratch/perf/measure/native.sh
q="$p/shared"
d=managym/target/release/deps
native rustc --edition 2021 -L dependency="$d" --extern managym="$d/libmanagym.rlib" "$q/size.rs" -o "$q/size"
"$q/size"
