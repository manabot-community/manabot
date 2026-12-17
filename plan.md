# Plan: 447a67 — SPM Limited closure (already delivered on `main` via `0dcf9a` / `23c86f7ef`)

## Build and runtime constraints (carry across passes)

- Use `mini-heart`, `sccache`, and one shared native build slot.
- Prefix every native build, measurement, test, and extension rebuild with:
  `/usr/bin/lockf -k /tmp/manabot-cube-native.lock env CARGO_BUILD_JOBS=1`
- Use `uv run` for Python commands. Bounded fixtures only; no artificial load or full training.

## Audit against `main` (`761b51f52`)

Task `447a67` (*SPM Limited closure: remaining SPM-MAR bonus-sheet cards to close 100% SPM Limited*) is an exact duplicate of completed Task `0dcf9a` (rank 169), which already landed on `main` in commit `23c86f7ef969155126f8abe73ec6a12a1a0b94cb` (*Open and play complete Marvel's Spider-Man Limited pools*, 2026-12-12).

Every requirement in the Task brief was re-verified against `main` (`761b51f52`) after rebuilding the native extension under `/usr/bin/lockf -k /tmp/manabot-cube-native.lock env CARGO_BUILD_JOBS=1`:

1. **Coverage missing report** (`uv run --no-sync python scripts/cards/coverage.py report --set spm --missing`):
   - `spm`: 0 missing (188/188 admitted, indexed, verified)
   - `spm-boosters`: 0 missing (227/227 admitted, indexed, verified)
   - `spm collation`: 0 missing
2. **Closed-Limited gate** (`uv run --no-sync python scripts/cards/coverage.py report --set spm --close spm`):
   - Exited `0`, `Problems: None`.
   - `spm` is already registered in `CLOSED_LIMITED_SETS` (`scripts/cards/coverage.py:39`), `CLOSED_COLLATIONS` (`managym/cards/tests/cards/scryfall.rs:373`), `SOURCES` (`managym/cards/src/collation.rs:22`), `CLOSED_SETS` (`managym/tests/rules/oracle_rulings_ledger.rs:20`, 264 rulings), and `SETS` (`managym/tests/rules/mechanic_rulings_ledger.rs:56`, 0 `needs` rows).
   - `spm` is absent from `SHEETS` (`scripts/cards/limited_sheets.py`).
3. **Collation & 17Lands validation** (`uv run --no-sync python -m scripts.cards.validate_collation --table --set spm`):
   - `common z=+0.9`, `uncommon z=-1.8`, `rare z=+0.3`, `mythic z=+0.1`, `rare_or_mythic z=+0.4`, `mythic_rate z=+0.0`, `basic z=+0.8`, `land z=-1.1`, `bonus z=-0.3`, `five_color_commons z=+20.7` (documented OM1 floor).
4. **Rulings & Judge Q&A ledgers**:
   - `uv run --no-project python scripts/rulings_census.py --set spm`: `193 cards: 78 with 264 rulings, 115 with none` (`246 tested, 0 ignored, 1 needs, 17 out-of-scope`, `0 missing`, `0 stale`).
   - `uv run --no-project python scripts/judge_qa_census.py check`: `0 missing`, `0 stale`.
5. **Offline coverage & collation test suites**:
   - `uv run --no-sync pytest tests/infra/test_card_coverage_audit.py tests/training/test_pack_collation.py -q`: `123 passed`.
   - Frozen 17Lands trophy corpus (`experiments/data/spm/{corpus-v1,pools-v1}` in `experiments/data.manifest.json` + `tests/fixtures/trophy_pool_cards/spm.json`) is present and verified.

## Disposition

No code, catalog, printing, collation, or ledger edits remain for `spm` Limited closure. There are 0 unassigned Oracle IDs to place in `.lf/scratch/batch.tsv`. Completing/stopping Task `447a67` as already delivered by `0dcf9a` (`23c86f7ef`) avoids an empty PR and unnecessary downstream `coverage` Flow steps.
