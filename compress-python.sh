set -eu
bulk="/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
check_python() {
  name="$1"
  shift
  log=".lf/scratch/compress-$name.log"
  echo "---- $name"
  uv run --no-sync python "$@" > "$log" 2>&1 || { tail -25 "$log"; exit 1; }
  tail -3 "$log"
}
check_python print-refresh scripts/cards/refresh_printings.py "$bulk"
check_python snapshot scripts/refresh_card_fixture.py --bulk "$bulk"
check_python audit -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q
check_python batch scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv
check_python census scripts/rulings_census.py
check_python judge scripts/judge_qa_census.py check
check_python labels -m pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q
check_python readings -m pytest tests/model/test_input_readings.py -q
