set -e
export PYO3_PYTHON="$PWD/.venv/bin/python"
locked_check() {
 echo "$*"
 /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 "$@" >.lf/scratch/compress-check.log 2>&1 || { tail -60 .lf/scratch/compress-check.log; return 1; }
 grep -E 'test result:|passed|warning:|ready|missing|stale' .lf/scratch/compress-check.log |tail -6
}
native_test() {
 local target="$1"
 shift
 locked_check perl -e 'alarm 285; exec @ARGV' -- cargo test --manifest-path managym/Cargo.toml $target -- "$@" --test-threads 2
}
locked_check cargo test --manifest-path managym/Cargo.toml -p managym-cards --test a_c --test d_g --test catalog --test observability --lib --no-run
native_test '-p managym-cards --test a_c' blb::
native_test '-p managym-cards --test d_g' dmu::serra_redeemer
locked_check uv run python scripts/build_managym_extension.py
bulk="/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
locked_check uv run python scripts/cards/refresh_printings.py "$bulk"
locked_check uv run python scripts/refresh_card_fixture.py --bulk "$bulk"
native_test '-p managym-cards --lib' printings::
native_test '-p managym-cards --test catalog'
native_test '-p managym-cards --test observability'
native_test '-p managym --test conformance_tests'
native_test '-p managym --features fixtures,managym-test-support/fixtures --test rules_tests' oracle_rulings mechanic_rulings cr_citations --nocapture
native_test '-p managym-engine --lib' state_edit forage graveyard_shortfall
locked_check uv run --extra dev python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py tests/model/test_input_readings.py -q
locked_check uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv
locked_check uv run --no-project python scripts/rulings_census.py --set blb --set dmu
locked_check uv run --no-project python scripts/judge_qa_census.py check
locked_check uv run --extra dev python -m pytest tests/semantic/test_text_observation.py -k 'label or every_observed_field' -q
