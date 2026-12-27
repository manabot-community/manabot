. .lf/scratch/perf/measure/native.sh
q="$p/timing"
native cargo build --release --locked --features benchmark --example bench_states --manifest-path managym/Cargo.toml
cp managym/target/release/examples/bench_states "$q/after.states"
cp "$p/grants/after.states" "$q/before.states"
sh "$q/mixed.sh"
d=managym/target/release/deps
native rustc --edition 2021 -Awarnings -O -L dependency="$d" --extern managym="$d/libmanagym.rlib" "$p/routes/options.rs" -o "$q/after.options"
for n in 4 8 16; do
 native "$q/after.options" "$n" 1 >"$q/after.$n.actions"
 cmp "$p/grants/after.$n.actions" "$q/after.$n.actions"
 echo "actions match $n"
done
for name in waltz-deaths inside-information; do
 layers=actions,search
 if [ "$name" = waltz-deaths ]; then layers=step,actions,search; fi
 set -- "$name" --sizes 4,8,16 --layers "$layers"
 for side in before after repeat_after repeat_before; do
    native "$q/${side#repeat_}.states" "$@" > "$q/$side.$name.jsonl"
    tail -1 "$q/$side.$name.jsonl"
 done
 for side in before after; do
    native "$q/$side.states" "$@" --allocations > "$q/alloc.$side.$name.jsonl"
 done
done
