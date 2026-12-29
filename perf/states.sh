set -eu
p=.lf/scratch/perf
sh $p/locked cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- mkm-incinerator mkm-incinerator-auto mkm-izoni mkm-glint mkm-codebreaker mkm-codebreaker-fixed mkm-scapegoat --sizes 4,8,16,32,64 --layers actions,step:activate,step:resolve,step:choice >$p/check
for b in codebreaker codebreaker-fixed incinerator-auto; do
layer=actions
if [ "$b" = incinerator-auto ]; then layer=step:choice; fi
sh $p/locked sh $p/capture.sh $b managym/target/release/examples/bench_states mkm-$b --sizes "$(yes 64 | head -60 | paste -sd, -)" --layers $layer
done
