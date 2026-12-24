---
extends: builtin
---
## In this repository

- Keep runs, builds, and `ETUDE_HOME` under ignored `.runs/`; never induce load ([TESTING.md](../../TESTING.md)) or mask exit status behind pipes (`| tail` without `pipefail`). Pre-build Rust tests (`cargo test --no-run`) and the native extension at `HEAD` without a timeout (rebuild whenever `managym/` changed since the last `.so`, e.g. after `compress`); bound only the test or QA run under 5 min with `perl -e 'alarm 285; exec @ARGV' -- <cmd>` (after any `lockf`) or `subprocess.run(timeout=285)`. Report only completed witnesses, distinguishing earlier-commit measurements from `HEAD`.
- When `MATCH_STATE_HASH_VERSION`, rules, or a card in Academy demos or conformance matchups changes, run `uv run --extra dev python scripts/refresh_academy_fixtures.py`, check [conformance fixtures](../../conformance/README.md), and re-record the three canonical receipts in place via `./scripts/record-conformance` (no suffixed copies). Unrelated cards leave them unchanged.
- Edit existing `##` sections of `.lf/qa/<surface>.md` in place with current commands only (no `.runs/` script paths), within `tests/infra/test_context_docs.py` byte caps.
