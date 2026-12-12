export CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=2
log="$PWD/.lf/scratch/compress-handoff"
run() {
  "$@" > "$log-$1-$index.log" 2>&1
  echo "$? $*" >> "$log.status"
  index=$((index+1))
}
index=1
cd managym || exit 1
run cargo test --test conformance_tests
run cargo test -p managym-cards --lib printings::
run cargo test -p managym-cards --test catalog
run cargo test --test rules_tests oracle_rulings
run cargo test --test rules_tests mechanic_rulings -- --nocapture
run cargo test --test rules_tests cr_citations
run cargo test -p managym-engine --lib state_edit
cd ..
run uv run python scripts/build_managym_extension.py
run uv run --extra dev python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q
run uv run --no-project python scripts/rulings_census.py
run uv run --no-project python scripts/judge_qa_census.py check
run uv run --extra dev python -m pytest tests/semantic/test_text_observation.py -k 'label or every_observed_field' -q
run uv run --extra dev python -m pytest tests/model/test_input_scales.py -q
