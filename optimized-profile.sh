set -eu
file=managym/examples/profile_e53ebd.rs
test ! -e "$file"
trap 'rm -f "$file"' EXIT
sed '/^fn main() {/,$d' managym/examples/bench_states.rs > "$file"
cat >> "$file" <<'END'
fn main() {
 let r = recipe(&std::env::args().nth(1).unwrap(),32);
 let mut env = checkpoints(&build(&r),&r).pop().unwrap().1;
 let game = env.fixture_game_mut();
 for _ in 0..24000 {
   benchmark_payments::clear_cache(game);
   let actions = benchmark_layers::actions(game,PlayerId(0));
   assert_eq!(black_box(actions).len(),65);
 }
}
END
cargo build --release --features benchmark --example profile_e53ebd --manifest-path managym/Cargo.toml >.lf/scratch/optimized-build.log 2>&1 || { grep -A6 '^error' .lf/scratch/optimized-build.log; exit 1; }
for name in fires-lands fires-hand; do
managym/target/release/examples/profile_e53ebd "$name" &
pid=$!
sample "$pid" 3 1 -file ".lf/scratch/optimized-$name.txt"
wait "$pid"
done
