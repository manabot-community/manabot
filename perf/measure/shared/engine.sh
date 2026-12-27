. .lf/scratch/perf/measure/native.sh
set -- -p managym-engine --lib
native cargo test --locked --manifest-path managym/Cargo.toml --no-run "$@"
native perl -e 'alarm 285; exec @ARGV' -- cargo test --locked --manifest-path managym/Cargo.toml "$@" -- --test-threads 2 flow::action::identity_tests::priority_ play_land an_airbent_land play_routes_evaluates_conditional_grant play_grant_ play_grants_ end_turn_resumes_ alternative_cost_tests::
