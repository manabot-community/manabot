set -eu
lock() {
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env RUSTC_WRAPPER=sccache CARGO_BUILD_JOBS=2 perl -e 'alarm 285; exec @ARGV' -- "$@"
}
out=.lf/scratch
lock cargo run --release --manifest-path managym/Cargo.toml --features benchmark --example bench_states -- mkm-voja mkm-melek mkm-tomik --sizes 4,8,16,20,32,64 --layers actions,step:attack,step:cast,step:resolve,characteristics >$out/opt-states.jsonl
diff <(jq -c 'del(.ms)' $out/states-final.jsonl) <(jq -c 'del(.ms)' $out/opt-states.jsonl)
lock cargo build --release --manifest-path managym/Cargo.toml --example bench_steps --example bench_search
for name in bench_steps bench_search; do
  lock /usr/bin/time -l managym/target/release/examples/$name >$out/opt-$name.log 2>&1
  grep 'instructions retired' $out/opt-$name.log
  keys='del(.elapsed_s,.steps_per_s,.median_s,.samples_s,.total_s,.worst_s)'
  diff <(grep '^{' $out/head-$name.log|jq -c "$keys") <(grep '^{' $out/opt-$name.log|jq -c "$keys")
done
