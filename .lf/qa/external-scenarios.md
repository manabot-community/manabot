Read when the change touches the external-engine scenario ledger (`managym/tests/fixtures/external_scenarios.jsonl`, `scripts/external_census.py`, its ignored bug witnesses or the README section that documents them).

# External scenario ledger and census

## Reach it

The census reads its root from the script's location, so a scratch root
leaves the checkout's ledger and `.cache/external/` alone:

```sh
mkdir -p .runs
R=$(mktemp -d "$PWD/.runs/qa-census.XXXXXX")
mkdir -p "$R/scripts" "$R/managym/tests"
cp scripts/external_census.py scripts/card_tests.py "$R/scripts/"
ln -s "$PWD/managym/cards" "$R/managym/cards"
cp -R managym/tests/fixtures "$R/managym/tests/"
uv run --no-project python "$R/scripts/external_census.py"
```

The first run fetches both pins. Later runs reuse them offline and end with
zero missing and zero stale rows. To rehearse an older Forge cache, run
`git -C "$R/.cache/external/forge" sparse-checkout set forge-gui-desktop/src/test/java/forge`
and rerun. The report should match and `forge-game` should be present.

## Break it

- Edit the scratch ledger: drop a whole-file row (exit 1 naming the method),
  duplicate a row, append a broken or blank line (exit 1 with
  `external_scenarios.jsonl:<line>:`), or add a stale row (an absent upstream
  method, a `needs` slug matching a catalog card, or a `needs` slug matching a
  definition identifier used in `cards/data/*.json`; exit 1 under `stale ledger
  rows:`). Set an existing catalog card and a used definition identifier (such
  as `madness`) as CR example `needs` slugs and check for diagnostics naming
  the rule and example number.
- Check that `cr_examples_ledger_is_valid` and
  `external_scenarios_ledger_is_valid` reject an `out-of-scope` `reason`
  outside `multiplayer`, `table procedure`, `unmodeled casual variant`, and
  `upstream engine internals`.
- Append a line to an upstream test file, or make an empty commit in the
  cached checkout: each exits 1 naming the cache path and saying to delete it.
- Move `.cache/external` aside and run with
  `GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=url.https://qa-offline.invalid/.insteadOf GIT_CONFIG_VALUE_0=https://github.com/`:
  exit 1 and no staging directory is left behind. Retry with Git access.
- Start two runs against the same cold cache or old Forge cache. Both should
  finish with the same report. Hidden lock files persist beside the checkouts.
- New card batch: replace the `managym/cards` symlink with copies of `src/`
  and `sets/`, append a stub `CardDefinition` named for an XMage
  `cards/single/**/<Name>Test.java`, and the census lists that file's methods.

## Witnesses

Run the README's guard and query commands as written. Ignored witnesses run
by test root, not set: `zen` is in `s_z` (see the root table in
`managym/cards/tests/cards/README.md`). Every `#[ignore = "<task ID>: …"]`
must fail at the assertion its reason names, and `lf task status <task ID>`
must find the Task.
