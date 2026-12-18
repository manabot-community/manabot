---
extends: builtin
---
## In this repository

- Keep runs, builds, and `ETUDE_HOME` under ignored `.runs/`; never induce load ([TESTING.md](../../TESTING.md)) or mask check exit status behind pipes (e.g. `| tail`) without `pipefail`. Build the native extension once after Rust edits.
- When `MATCH_STATE_HASH_VERSION`, rules, or a card in Academy demos or conformance matchups changes, run `uv run --extra dev python scripts/refresh_academy_fixtures.py`, check [conformance fixtures](../../conformance/README.md), and re-record the three canonical receipts in place with `./scripts/record-conformance` (never add suffixed copies). Unrelated cards leave them unchanged.
- Edit existing `##` sections of `.lf/qa/<surface>.md` in place with current commands only — no per-Task diaries or `.runs/` script paths, staying within the byte cap in `tests/infra/test_context_docs.py`.
