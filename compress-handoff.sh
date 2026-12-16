#!/bin/bash
set -euo pipefail
export CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=2
log_dir="$PWD/.lf/scratch"
check() {
    local name="$1"
    shift
    printf '%s  %s\n' "$(date +%H:%M:%S)" "$name"
    if "$@" > "$log_dir/compress-$name.log" 2>&1; then
        tail -4 "$log_dir/compress-$name.log"
    else
        tail -40 "$log_dir/compress-$name.log"
        return 1
    fi
}
native() {
    /usr/bin/lockf -k /tmp/manabot-native-build.lock "$@"
}
if [[ "$1" = extension ]]; then
    check extension native uv run python scripts/build_managym_extension.py
    check printing-refresh uv run python scripts/cards/refresh_printings.py
    check fixture-refresh uv run python scripts/refresh_card_fixture.py --bulk .cache/scryfall/default-cards.jsonl.gz
fi
if [[ "$1" = rust ]]; then
    cd managym
    check conformance native cargo test --test conformance_tests
    check printings native cargo test -p managym-cards --lib printings::
    check catalog native cargo test -p managym-cards --test catalog
    check rules native cargo test --test rules_tests -- oracle_rulings mechanic_rulings cr_citations cr_601_2f --nocapture
    check state native cargo test -p managym-engine --lib -- state_edit retained_search_permission plot_offer_prices evidence_prompt_projects
fi
if [[ "$1" = python ]]; then
    check infra uv run --extra dev python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q
    check batch uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv
    check rulings uv run --no-project python scripts/rulings_census.py
    check judge uv run --no-project python scripts/judge_qa_census.py check
    check text uv run --extra dev python -m pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q
    check input uv run --extra dev python -m pytest tests/model/test_input_readings.py -q
fi
