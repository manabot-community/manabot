#!/bin/bash
set -eu
dir="$PWD/.lf/scratch"
native() { /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 "$@"; }
bounded() { native perl -e 'alarm 285; exec @ARGV' -- "$@"; }
cd managym
native cargo test -p managym-engine --lib --no-run
bounded cargo test -p managym-engine --lib -- one_last_job binding_negotiation aura attach state_edit --test-threads 2
native cargo test -p managym-cards --test n_r --no-run
bounded cargo test -p managym-cards --test n_r otj:: -- --test-threads 2
native cargo test -p managym --test conformance_tests --test rules_tests --no-run
bounded cargo test -p managym --test conformance_tests -- --test-threads 2
bounded cargo test -p managym --test rules_tests -- oracle_rulings mechanic_rulings cr_citations --nocapture --test-threads 2
native cargo test -p managym-cards --lib --test catalog --test observability --no-run
bounded cargo test -p managym-cards --test catalog --test observability -- --test-threads 2
bounded cargo test -p managym-cards --lib printings:: -- --test-threads 2
cd ..
native uv run python scripts/build_managym_extension.py
bounded uv run --extra dev python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q
bounded uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv
bounded uv run --no-project python scripts/rulings_census.py --set otj
bounded uv run --no-project python scripts/judge_qa_census.py check
bounded uv run --extra dev python -m pytest tests/semantic/test_text_observation.py -k 'label or every_observed_field' -q
bounded uv run --extra dev python -m pytest tests/model/test_input_readings.py -q
