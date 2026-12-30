set -e
locked() { bash .lf/scratch/locked.sh "$@"; }
bounded() { locked perl -e 'alarm 285; exec @ARGV' -- cargo test --manifest-path managym/Cargo.toml "$@" -- --test-threads 2; }
bounded -p managym-engine --lib block_requirements
locked cargo test --manifest-path managym/Cargo.toml -p managym-cards --test n_r --no-run
bounded -p managym-cards --test n_r archangel_of_tithes
