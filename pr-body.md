The Judge Q&A census only looked at four closed sets, so most catalog questions were never seen, and finding test cases for cards with sparse Oracle rulings meant reading rulings by hand. Now `judge_qa_census.py mine` reads the whole live catalog, and `rulings_census.py --transfer` pairs rulings-poor cards with ruling-rich cards that share an engine primitive, offline.

## What changes

**Judge Q&A census covers the full catalog.** The mandatory gate is unchanged: Foundations columns 4314 and 4318, the `QUIZ_COLUMNS`, and questions linked to a card in `fdn`, `tla`, `fra` or `hob`. Everything else is now a candidate: an anchored question whose nonbasic links all exist in the catalog. `catalog_names` maps front faces, back faces, Adventure/Omen/Prepared insets, split halves and `A // B` links. It extends the existing `catalog_faces` result instead of walking the catalog again. `external_census.catalog_faces` is left alone, so XMage file matching stays strict.

- `check` validates curated rows from anywhere in the catalog and reports the unmined backlog. The README sample shows 977 candidates, 86 rows and 891 unmined. Unmined candidates do not fail CI.
- `mine` now prints full-catalog candidates, not just closed-set ones. `--unmined`, `--set` (first printing) and `--card` (any face or inset) filter the output. Running the script with no subcommand defaults to `check`. Any script that assumed `mine` output was closed-set only will now see more rows.
- `in_scope` is renamed `required`, because the old name collided with the `out-of-scope` row status.

**Offline ruling transfer.** `rulings_census.py --transfer` reads `managym/cards/data/*.json` and the Oracle rulings ledger, with no network calls. It groups cards by AST primitive (`DamageTransform`, `ReplacementEffect`, `StaticAbility`). Within each family it lists targets (cards with zero or one ruling) beside cousins (cards with more than one ruling), smallest families first. Families over 25 cards are skipped unless `--max-family` raises the limit. `DamageTransform::PreventWithSideEffect` matches the `Prevent*` variants that `applies_when_unpreventable()` in `managym/state/src/card.rs` treats as preventing with a side effect. A test pins the Python set to that Rust source, so a new variant cannot drop out silently.

**Ledger rows and witnesses.** This adds 16 rows to `judge_qa.jsonl` and 12 to `external_scenarios.jsonl`. Most cover CR 615.12 (unpreventable damage), shield counters, and CR 704.3 simultaneous loss under New Way Forward. Each `tested` row names a Rust test. `ShieldCounterTest.java` joins `XMAGE_SUITES`. Card test files for snc, m10, ltr, mh2, tdm, c14 and others gained or rewrote witnesses. The Containment Priest row records a disagreement with the column's wording about Kaito. It is counted as an overlay and has a witness the engine passes.

## Verification

After syncing onto main:

- The Judge, rulings and external census pytest files pass (48 tests).
- `judge_qa_census.py check` exits 0 with 0 missing and 0 stale.
- Ruff and `cargo fmt --check` pass.

**The Rust witnesses have not been run as a set locally, so CI's Rust jobs are their gate.** The shared native build lock and host load stopped the build before tests ran (the last attempt spent 590s without finishing `managym-engine`).

`external_census.py` already exits 1 on main with unrelated missing and stale rows. It reported none in the XMage files this change touches (checked before the final sync).

## Limits and risks

- The unmined backlog is reported but not gated. The number will stay high until someone triages it.
- Transfer output is a lead, not a ruling. Cousin rulings are about other cards, so each summary needs a relevance check before it becomes a test.
- Primitive families come from string matching on the card JSON's typed slots. A new AST shape won't group until the walker learns it.
- No engine source changed. The diff touches card tests, fixtures, docs, and the `scripts/` census tools only.

## Walkthrough

From the repo root, run `uv run --no-project python scripts/rulings_census.py --transfer --primitive DamageTransform`. It prints families such as `DamageTransform::PreventWithSideEffect`, with targets like `dsk.the_mindskinner` (1 ruling) and cousins like `m21.nine_lives` (5 rulings), each followed by its ruling summaries.

## After merge

Run `judge_qa_census.py check` on main and confirm it still exits 0. Check any script that reads `mine` output for assumptions about the old closed-set scope.

## Related

- [Cranial Insertion](https://www.cranial-insertion.com/) · source of the Judge Q&A archive that the census indexes
