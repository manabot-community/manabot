set -eu
p=.lf/scratch/perf
f=managym/examples/measure_modern.rs
test ! -e "$f"
trap 'rm -f "$f"' EXIT
sed -e 's/let samples = if allocations { 1 } else { 3 };/let samples = if allocations { 1 } else if checkpoint == "resolve-batch" { 900 } else if checkpoint == "priority" { 101 } else { 3 };/' -e 's/times\[1\]/times[times.len()\/2]/' -e 's/let recipe = recipe(name, size);/let mut recipe = recipe(name, size); if name == "blaze-pairs" \&\& std::env::var_os("CONTROL").is_some() {recipe.seats[0].hand.retain(|s| s != "Searing Blaze");}/' -e 's/in checkpoints(\&root, \&recipe) {/in if name == "blaze-pairs" {vec![(String::from("priority"),root)]} else {checkpoints(\&root, \&recipe)} {/' managym/examples/bench_states.rs > "$f"
function locked() {
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache RAYON_NUM_THREADS=2 perl -e 'alarm 285; exec @ARGV' -- "$@"
}
locked cargo build --release --features benchmark --example measure_modern --manifest-path managym/Cargo.toml
bin=managym/target/release/examples/measure_modern
locked "$bin" --sizes 4,8,16 --layers actions blaze-pairs >$p/blaze.out
locked env CONTROL=1 "$bin" --sizes 4,8,16 --layers actions blaze-pairs >$p/without.out
for state in ray-stun otj-carnage; do
locked bash "$p/profile.sh" "$state" "$bin" --sizes 64 --layers step:resolve "$state"
done
