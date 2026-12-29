for run in 1 2 3 4; do
sh $p/locked managym/target/release/examples/bench_states mkm-incinerator mkm-incinerator-auto mkm-codebreaker-fixed mkm-codebreaker --sizes 16,32,64 --layers actions,step:choice
done >$p/s3before
