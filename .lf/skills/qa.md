---
extends: builtin
---
## In this repository

- Keep runs, builds, and `ETUDE_HOME` under ignored `.runs/`; never induce load ([TESTING.md](../../TESTING.md)) or mask exit status behind pipes (`| tail` without `pipefail`). Bound macOS subprocesses under 5 min with `perl -e 'alarm 285; exec @ARGV' -- <cmd>` or `subprocess.run(timeout=285)` (pre-build Rust tests with `cargo test --no-run` so compilation doesn't consume the limit), and report only completed witnesses. Build the native extension once after Rust edits.
- When `MATCH_STATE_HASH_VERSION`, rules, or a card in Academy demos or conformance matchups changes, run `uv run --extra dev python scripts/refresh_academy_fixtures.py`, check [conformance fixtures](../../conformance/README.md), and re-record the three canonical receipts in place via `./scripts/record-conformance` (no suffixed copies). Unrelated cards leave them unchanged.
- Edit existing `##` sections of `.lf/qa/<surface>.md` in place with current commands only — no per-Task diaries or `.runs/` script paths, staying within `tests/infra/test_context_docs.py` byte caps.
