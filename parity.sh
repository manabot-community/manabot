set -e
export PYTHONPATH=.
bulk="$HOME/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
uv run --no-sync python scripts/cards/refresh_printings.py "$bulk"
uv run --no-sync python scripts/refresh_card_fixture.py --bulk "$bulk"
git diff --exit-code --stat -- managym/cards/src/printings managym/tests/fixtures/scryfall_cards
uv run --no-sync python managym/cards/tests/cards/check_scryfall.py --bulk "$bulk" --key tmp.corpse_dance --key mir.shallow_grave
uv run --no-sync python scripts/cards/coverage.py report --bulk "$bulk" --batch .lf/scratch/batch.tsv >.lf/scratch/coverage.log
tail -12 .lf/scratch/coverage.log
