set -eu
p=.lf/scratch/perf
sh $p/buildlocked cargo build --manifest-path managym/Cargo.toml --release --features benchmark --example bench_states
sh $p/locked managym/target/release/examples/bench_states mkm-incinerator mkm-incinerator-auto mkm-izoni mkm-glint mkm-codebreaker mkm-codebreaker-fixed mkm-scapegoat --sizes 4,8,16,32,64 --layers actions,step:activate,step:resolve,step:choice >$p/s4check
tail -1 $p/s4check
sh $p/locked managym/target/release/examples/bench_states mkm-incinerator mkm-incinerator-auto --sizes 16,32,64 --layers step:choice --allocations >$p/s4alloc
for run in 1 2 3 4; do
sh $p/locked managym/target/release/examples/bench_states mkm-incinerator mkm-incinerator-auto mkm-codebreaker-fixed mkm-codebreaker --sizes 16,32,64 --layers actions,step:choice
done >$p/s4repeat
sh $p/buildlocked cargo build --release --manifest-path managym/Cargo.toml --example bench_steps --example bench_search
for b in steps search; do
sh $p/locked /usr/bin/time -l managym/target/release/examples/bench_$b >$p/s4-$b 2>&1
grep 'instructions retired' $p/s4-$b
done
