set -eu
p=.lf/scratch/perf
for test in '-p managym-cards --test m face_down_spell_discount' '-p managym-cards --test m codebreaker' '-p managym --test rules_tests cr_601_2f'; do
case "$test" in *rules*) sh $p/buildlocked cargo test --manifest-path managym/Cargo.toml --no-run $test;; esac
sh $p/locked cargo test --manifest-path managym/Cargo.toml $test -- --test-threads 2
done
