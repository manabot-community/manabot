. .lf/scratch/perf/measure/native.sh
set -- -p managym-engine --lib
native cargo test --locked --manifest-path managym/Cargo.toml --no-run "$@"
native perl -e 'alarm 285; exec @ARGV' -- cargo test --locked --manifest-path managym/Cargo.toml "$@" -- --test-threads 2 priority_play_grants_share_terms priority_keeps_a_cards_own_flash_permission
