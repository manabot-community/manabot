set -eu
logs="$PWD/.lf/scratch"
native() {
    /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 "$@"
}
check_test() {
    package="$1"
    target="$2"
    shift 2
    echo "Checking $package $target $*"
    filters=("${@-}")
    if [ "$target" = lib ]; then set -- --lib; else set -- --test "$target"; fi
    native cargo test -p "$package" --no-run "$@" >"$logs/$package-$target.build" 2>&1 || { tail -30 "$logs/$package-$target.build"; exit 1; }
    native perl -e 'alarm 285; exec @ARGV' -- cargo test -p "$package" "$@" -- --test-threads 2 "${filters[@]}" >"$logs/$package-$target.log" 2>&1 || { tail -40 "$logs/$package-$target.log"; exit 1; }
    grep 'test result:' "$logs/$package-$target.log"
}
cd managym
check_test managym conformance_tests
check_test managym-cards lib printings::
check_test managym-cards catalog
check_test managym-cards observability
check_test managym rules_tests oracle_rulings mechanic_rulings cr_citations
cd ..
native uv run python scripts/build_managym_extension.py >"$logs/extension.log" 2>&1 || { tail -25 "$logs/extension.log"; exit 1; }
uv run --extra dev python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q
uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv >"$logs/compress-batch.log"
tail -6 "$logs/compress-batch.log"
uv run --no-project python scripts/rulings_census.py >"$logs/compress-census.log"
tail -5 "$logs/compress-census.log"
uv run --no-project python scripts/judge_qa_census.py check
uv run --extra dev python -m pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q
uv run --extra dev python -m pytest tests/model/test_input_readings.py -q
