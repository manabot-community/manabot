set -ex
uv run --no-sync python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q
uv run --no-sync python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv --bulk "$HOME/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz" >.lf/scratch/coverage.log
tail -8 .lf/scratch/coverage.log
uv run --no-project python scripts/rulings_census.py >.lf/scratch/rulings.log
head -12 .lf/scratch/rulings.log
uv run --no-project python scripts/judge_qa_census.py check
uv run --no-sync python -m pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q
uv run --no-sync python -m pytest tests/model/test_input_readings.py -q
