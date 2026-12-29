set -eu
p=.lf/scratch/perf
for test in '-p managym-engine --lib disguise_counts' '-p managym-cards --test m codebreaker'; do
sh $p/locked cargo test --manifest-path managym/Cargo.toml --no-run $test
sh $p/locked cargo test --manifest-path managym/Cargo.toml $test -- --test-threads 2
done
sh $p/locked cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- mkm-incinerator mkm-incinerator-auto mkm-izoni mkm-glint mkm-codebreaker mkm-codebreaker-fixed mkm-scapegoat --sizes 4,8,16,32,64 --layers actions,step:activate,step:resolve,step:choice >$p/s1check
tail -1 $p/s1check
for b in steps search; do
sh $p/locked /usr/bin/time -l managym/target/release/examples/bench_$b >$p/s1-$b 2>&1
grep 'instructions retired' $p/s1-$b
done
