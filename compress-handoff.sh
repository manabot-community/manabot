set -eu
logs="$PWD/.lf/scratch"
native() {
  /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 /usr/bin/lockf -k /tmp/manabot-native-build.lock "$@"
}
check() {
    name=$1
    shift
    echo "Running $name"
    "$@" > "$logs/$name.log" 2>&1 || { tail -40 "$logs/$name.log" | cut -c1-300; return 1; }
    grep -E '^test result:|^ *[0-9]+ passed|Finished|^Ready|^Problems' "$logs/$name.log" || tail -4 "$logs/$name.log" | cut -c1-300
}
tests() {
    native perl -e 'alarm 285; exec @ARGV' -- cargo test "$@" --test-threads 2
}
case $1 in
rust)
cd managym
check catalog tests -p managym-cards --test catalog --
check observability tests -p managym-cards --test observability --
check printings tests -p managym-cards --lib -- printings::
check engine tests -p managym-engine --lib -- state_edit record_vocabulary effect_execution revealed_cost_card_stays_public
check prebuild native cargo test --workspace --test conformance_tests --test rules_tests --no-run
check conformance tests --workspace --test conformance_tests --
check rules tests --workspace --test rules_tests -- oracle_rulings mechanic_rulings cr_citations cr_examples_ledger_is_valid external_scenarios_ledger_is_valid --nocapture
;;
extension)
check extension native uv run --no-sync python scripts/build_managym_extension.py
;;
python)
check coverage uv run --no-sync python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv
for set in dsk m13; do
    check "rulings-$set" uv run --no-project python scripts/rulings_census.py --set "$set"
done
check qa uv run --no-project python scripts/judge_qa_census.py check
check infra uv run --no-sync python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q
check text uv run --no-sync --with anyio==4.12.1 python -m pytest tests/semantic/test_text_observation.py -k 'label or every_observed_field' -q
check readings uv run --no-sync python -m pytest tests/model/test_input_readings.py -q
;;
esac
