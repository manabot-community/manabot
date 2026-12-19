locked() { /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 "$@"; }
bounded() { locked perl -e 'alarm 290; exec @ARGV' -- "$@"; }
check() {
 local name=$1; shift
 local log=.lf/scratch/compress-$name.log
 echo "$name"
 "$@" > "$log" 2>&1 || { tail -24 "$log"; echo "FAILED $name"; return 1; }
 tail -4 "$log"
}
rustcheck() {
 local name=$1; shift
 check "$name-build" locked cargo test --manifest-path managym/Cargo.toml -p "$1" "$2" "$3" --no-run || return 1
 check "$name" bounded cargo test --manifest-path managym/Cargo.toml -p "$@" --test-threads 2
}
handoff() {
 rustcheck conformance managym --test conformance_tests --
 rustcheck printings managym-cards --lib printings:: --
 rustcheck catalog managym-cards --test catalog --
 rustcheck observability managym-cards --test observability --
 rustcheck rules managym --test rules_tests -- oracle_rulings mechanic_rulings cr_citations --nocapture
 rustcheck edits managym-engine --lib state_edit --
 check infra bounded uv run --no-sync python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q
 check coverage bounded uv run --no-sync python scripts/cards/coverage.py report
 check rulings bounded uv run --no-sync python scripts/rulings_census.py --set stx
 check judge bounded uv run --no-sync python scripts/judge_qa_census.py check
 check labels bounded uv run --no-sync python -m pytest tests/semantic/test_text_observation.py -k 'label or every_observed_field' -q
 check readings bounded uv run --no-sync python -m pytest tests/model/test_input_readings.py -q
}
