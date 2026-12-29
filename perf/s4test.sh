set -eu
p=.lf/scratch/perf
for test in '-p managym-engine --lib' '-p managym-cards --test m --test a_c --test h_l'; do
case "$test" in
 *engine*) filters='payment:: evidence forage delve';;
 *cards*) filters='incinerator_of_the_guilty evidence forage delve';;
esac
sh $p/buildlocked cargo test --manifest-path managym/Cargo.toml --no-run $test
sh $p/locked cargo test --manifest-path managym/Cargo.toml $test -- --test-threads 2 $filters
done
