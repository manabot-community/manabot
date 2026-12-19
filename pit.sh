set -e
export CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
cargo test --locked --manifest-path pitfight/Cargo.toml --lib --no-run >.lf/scratch/pit.log 2>&1 || { tail -30 .lf/scratch/pit.log; exit 1; }
exe=$(sed -n 's/.*(\(.*deps\/managym_pitfight_wasm-[^)]*\)).*/\1/p' .lf/scratch/pit.log)
perl -e 'alarm 285; exec @ARGV' -- "$exe" restore_preserves_the_recorded_graveyard_rule visibility_round_trips --test-threads 1
