set -eu
p=.lf/scratch/perf
for test in '-p managym-state --lib' '-p managym-engine --lib' '-p managym-cards --test m' '-p managym --test interchangeable'; do
case "$test" in
 *state*) filters=effect_records_tests;;
 *engine*) filters='channel_ a_library_reveal_names_every_watched';;
 *cards*) filters='incinerator_of_the_guilty evidence_preserves_order evidence_rejects_reserved codebreaker';;
 *) filters='fold many_targets';;
esac
sh $p/buildlocked cargo test --manifest-path managym/Cargo.toml --no-run $test
sh $p/locked cargo test --manifest-path managym/Cargo.toml $test -- --test-threads 2 $filters
done
