# Card tests

A card's behavior tests live in the file named for its first printing.
For example, `tests/cards/lea.rs` exercises cards defined in `data/lea.json`.
Run Cargo from `managym/` so workspace-local Cargo configuration applies.
Validate the catalog JSON, canonicalize formatting if edited by hand, and run
the card's test.

```sh
cargo check -p managym-cards
MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog
CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test h_l lea::ancestral_recall_draws_three -- --exact
```

After a card edit in a warm target, `cargo check -p managym-cards` reruns
`build.rs` (parsing, validating, and compiling `data/*.json` into
`OUT_DIR/cards.bin`) and rebuilds the thin `managym-cards` crate. The directed
test also rebuilds the thin `managym` crate and the selected test binary.
`managym-state`, `managym-engine`, and `managym-test-support` stay fresh
locally and can hit a warm shared cache in a new worktree.
[Card rebuild measurements](../../../../docs/benchmarks/card-rebuild.md)

## Test roots

Each set's behavior tests mount in one Cargo integration test target under
`managym/cards/tests/<root>.rs`. For example, `tests/h_l.rs` mounts
`tests/cards/lea.rs` and runs it with `--test h_l`.

| `--test` root | Mounts (`managym/cards/tests/cards/`) |
|---|---|
| `fdn`, `fin`, `fra`, `hob`, `sos`, `tdm`, `tla`, `tle`, `vow` | That set's test file (`<set>.rs`) |
| `a_c`, `d_g`, `h_l`, `m`, `n_r`, `s_z` | Sets in the matching alphabetical bucket; `a_c` also mounts digit-leading sets (`40k`, `5dn`) as `mod _<set>` |
| `catalog` | `definitions.rs` (AST invariants, Oracle-text phrasing lints, and canonical JSON format check) and `scryfall.rs` |
| `observability` | `observability.rs` (exhaustive effect witness) |

To run all tests for one set, pass its test root. For a shared root, also
filter by set:

```sh
CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test tla
CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test h_l lea::
```

With nextest: `CARGO_BUILD_JOBS=2 cargo nextest run --test-threads 2 -p managym-cards --test h_l -E 'test(lea::)'`.

Run one Cargo build at a time. For a change across several sets, pass all
affected roots together so Cargo builds shared dependencies once.

```sh
CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test fra --test h_l --test catalog
```

Run directed filters in `rules_tests`, `conformance_tests` or `scenario_tests`
only when the edit also touched `managym/state/` or `managym/src/`; leave the
full debug workspace suite to CI.

To add a new set, create `managym/cards/data/<set>.json` (discovered
automatically by `managym/cards/build.rs`, sorted by `key`). When you add
`managym/cards/tests/cards/<set>.rs`, mount it unconditionally at the top level
of Cargo's matching `<name>` test target with
`#[path = "cards/<set>.rs"] mod <set>;`, adjusting the path relative to the
target's source. Keep helpers in the behavior modules or shared test support.
The usual source is `managym/cards/tests/<name>.rs`. An explicit `[[test]]` can
move that source while keeping the target name.

From the repository root, run the catalog guard with
`uv run --no-project python scripts/card_tests.py`. It checks set
registration, file mounts and runnable tests in Cargo's active targets.
The catalog's `definitions.rs` and `scryfall.rs` and the observability
witness `observability.rs` each require a file and their owning target.
The observability target must include the runnable
`observability::every_effect_variant_reaches_the_learning_tokens` test.
Local verification and CI require that test to pass in their nextest JUnit reports.

- File a test with the set of the card it is about, even when its scenario uses
  cards from other sets (basics, removal, filler creatures).
- Engine rules that are not about one card — injected abilities, fixture cards
  such as Crossroads of Destiny, token mechanics — stay in the engine's
  `managym/tests/rules/`.
- Single-card ledger witnesses live in the card's first-printing set file.
  When renaming a `cards::<set>::<test>`, update its references in the
  [CR example](../../../tests/fixtures/cr_examples.jsonl),
  [external scenario](../../../tests/fixtures/external_scenarios.jsonl),
  [Oracle rulings](../../../tests/fixtures/oracle_rulings/),
  [release-note rulings](../../../tests/fixtures/mechanic_rulings/), and
  [judge Q&A](../../../tests/fixtures/judge_qa.jsonl) ledgers. A witness may
  cover multiple cards that share the same Oracle ruling, and both rulings
  ledgers can reference the same witness. An ignored witness needs a bug Task
  in `#[ignore = "<id>: <reason>"]` (legacy `MTG-<n>` or six lowercase hex
  digits). Removing the attribute restores active coverage without a ledger
  edit.
- A set test file is flat and in the card order of `managym/cards/data/<set>.json`
  (sorted by `key`). A setup used by one card's tests sits just before them;
  tests that exercise a mechanic across many cards follow at the end.
- Scenario helpers shared with the rules tests live in the
  `managym-test-support` crate (`managym/tests/support/`): `game.rs` builds a
  game, `play.rs` drives it, `inspect.rs` reads it and `cards.rs` holds shared
  card-test helpers. It depends on `managym-engine` rather than `managym-cards`,
  so card edits never recompile it.
- Direct fixture moves can queue triggers at an existing priority decision.
  Step through trigger placement before calling `settle`, which also returns
  when the stack and suspended decisions are already empty.

A card joins the playable world pool when its set file defines it, including
cards with known rules bugs (see `managym/src/world.rs`).

## Coverage

Run `scripts/cards/coverage.py` from the repository root to audit set coverage,
find unbuilt or untested cards, and refresh the versioned target lists under
`.lf/wave/coverage/`. Rebuild the [native extension](../../../AGENTS.md#rust-commands-and-bindings)
after card edits so `managym.content_pool("world")` and `managym.set_cards`
are current, or pass `--catalog-json <path>` in an unbuilt checkout.

List unbuilt cards for a set offline (no Scryfall download required):

```sh
uv run python scripts/cards/coverage.py report --set fin --missing
```

When a set has a booster list (`<set>-boosters`), its `--missing` section adds
cards such as Cori-Steel Cutter or bonus-sheet reprints that are in boosters
outside the Standard list. Cards shared by the set list and booster list appear
once. Use `--set tdm-boosters --missing` to see all missing booster cards
directly.

Omit `--missing` to inspect one set's offline counts and its problems list
(including admitted cards that have no test in their set file):

```sh
uv run python scripts/cards/coverage.py report --set fdn
```

Omit `--set` to audit the whole catalog. Use `--set lea` to see admission and
test gaps for an authored set outside the target lists. For recorded targets,
`--members` shows each identity's Oracle ID, owner, definition key, test
witness status and verification. Both `--members` and `--missing` are
informational views.

To include release dates, Standard legality gaps and Arena buckets, download
[Scryfall Default Cards](https://scryfall.com/docs/api/bulk-data) and pass
the JSONL archive to the report.

```sh
uv run python scripts/cards/coverage.py report --set fin \
  --bulk .cache/scryfall/default-cards.jsonl.gz
```

```text
## fin — Final Fantasy

| Scope | List | Total | New | Reprinted | Admitted | Indexed | Verified | Missing |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Standard | fin | 305 | 300 | 5 | 149 | 149 | 149 | 156 |
| Limited (collation) | fin-boosters | 357 | 288 | 69 | 157 | 157 | 157 | 200 |

## Ownership
…
## Arena buckets
…
## Collation status (informational)
- collation_missing_cards: fin — 200 cards

## Problems
None
```

- **Admitted** means an eligible definition in `managym.content_pool("world")`.
- **Indexed** counts admitted cards found in the relevant index. Paper and
  Standard rows use `managym.set_cards([code])`. A `Limited (collation)` row
  joins the non-basic cards in `<set>-boosters.tsv` to definition keys through
  the printing records. Uncollated main boosters and bonus sheets use the
  booster memberships in those records. An uncollated host without a main-booster list shows
  `booster_flags_unpopulated`.
- **Collation gates (`CLOSED_LIMITED_SETS` and `--close <set>`):**
  `missing_collation`, `collation_missing_cards`, and
  `collation_target_mismatch` fail in `## Problems` (exit status 1) only for
  sets in `CLOSED_LIMITED_SETS` (`eoe`, `fdn`, `fra`, `hob`, `sos`, `tdm`, `tla`, `tmt`, `vow`) or
  sets explicitly claiming closure with `--close <set>`. Sets still in progress
  (such as `fin`, `msh`, or `spm`) report the same lines under
  `## Collation status (informational)` and exit 0:
  - `missing_collation: <set>` — no checked-in collation file exists. A set is
    not Limited-complete until its collation is generated.
  - `collation_missing_cards: <set> — <N> cards` — a checked-in collation can
    produce unadmitted cards. Passing `--missing` also lists them under
    `Missing: <set> collation` (excluding cards already shown under the set's
    other missing tables).
  - `collation_target_mismatch: <set> — ...` — `<set>-boosters.tsv` is missing
    or disagrees with `managym/cards/src/collation/<set>.json` (run
    `coverage.py refresh` to regenerate it).
- **Trophy corpus gate (`CLOSED_LIMITED_SETS` and `--close <set>`):**
  Checks offline that a set's frozen 17Lands PremierDraft corpus is registered,
  its committed pool card list matches the manifest, and every card its pools
  use is an eligible `managym` definition. Findings stop at the first that
  applies, fail in `## Problems` (exit status 1) for sets in
  `CLOSED_LIMITED_SETS` or `--close <set>`, and report under
  `## Trophy corpus status (informational)` (exit 0) for in-progress sets:
  - `missing_trophy_corpus: <set> — missing <paths>` —
    `experiments/data.manifest.json` is missing one or more of the set's frozen
    corpus files (`experiments/data/<set>/corpus-v1/{source.json,games.csv.gz,corpus.json}`
    and `experiments/data/<set>/pools-v1/corpus.json`; `fdn` and `tla` retain
    their frozen `mtg540` and `mtg213`/`mtg409` paths).
  - `stale_trophy_pool_cards: <set> — run refresh_trophy_corpus.py --set <set> --cards-only`
    — `tests/fixtures/trophy_pool_cards/<set>.json` is absent or unreadable, or
    its `pools_sha256` differs from the pools entry in
    `experiments/data.manifest.json`.
  - `trophy_pool_unsupported_cards: <set> — <N> cards: <names>` — one or more
    distinct card names from the frozen pools are not eligible definitions in
    `managym`.
  `tests/infra/test_card_coverage_audit.py` runs this gate offline in CI
  (`python_unit`) for all `CLOSED_LIMITED_SETS`. See
  [Trophy corpora](#trophy-corpora).
- **Tested** means the card's name appears as a string literal in
  `managym/cards/tests/cards/<definition_set>.rs`. The definition key supplies
  the set prefix. Comments are ignored. A helper argument or an ignored bug
  reproducer counts. Every admitted card, including basic lands, needs a
  literal in its own set file. For each gap in the selected cards,
  `report` prints an `admitted_untested` line under `## Problems` and to
  stderr, names any other files containing the literal, and exits 1.
  CI checks the whole catalog in `managym-cards --test catalog` and
  `tests/infra/test_card_coverage_audit.py`.
- **Verified** means `admitted`, `tested`, and no open defect in `review.jsonl`.
- Both report modes count the committed set, main-booster, sheet and cube lists.
  Bulk data supplies printing dates, paper Arena membership and the total of
  all admitted Oracle identities in Ownership. These fields show
  `requires --bulk` offline. New and Reprinted
  show `dates unavailable` when bulk data lacks the host or a member date.
- Set and paper Arena membership exclude basic lands. Cube membership follows
  the supplied export.
- Every bulk report flags Standard-legal cards outside all Standard lists
  whose first paper printing was on or after the earliest Standard target's
  release. Each `standard_outside_targets` line groups cards by their first
  paper printing's set, even when `--set` filters the report.
- Pass `--tasks-json <path>` (from `lf task list --json > .cache/open-tasks.json`)
  to flag any defect in `review.jsonl` whose linked Task is no longer open as
  `stale_defect`.

### Batch handoff check

Open targets can pass with a whole slice missing. During planning, copy each
assigned Oracle ID once from `--missing` or `--members` into the gitignored
`.lf/scratch/batch.tsv`. Include cards already admitted after sync.

```tsv
oracle_id	slice	blocked_on	name
d6d72f5f-8f5d-4180-b514-f22ff5482902	slice-1	-	Bonecrusher Giant // Stomp
e3c85068-b4b6-40b9-a16c-5c3b2d059ec4	slice-2	-	Academy Rector
5f15125e-ae89-471e-b055-226a783bc7c1	slice-2	abc123	Aetherflux Reservoir
```

```sh
uv run python scripts/cards/coverage.py report --set cube-staples \
  --batch .lf/scratch/batch.tsv
```

```text
## Batch (.lf/scratch/batch.tsv)

| Slice | Assigned | Printed | Eligible | Ready | Blocked |
|---|---|---|---|---|---|
| slice-1 | 1 | 1 | 1 | 1 | 0 |
| slice-2 | 2 | 0 | 0 | 0 | 1 |

Blocked:
- Aetherflux Reservoir — abc123

## Problems

- batch_incomplete: slice-2 — 0/1 ready
- batch_unprinted: slice-2 — e3c85068-b4b6-40b9-a16c-5c3b2d059ec4 (Academy Rector) — not in printings/*.tsv (unbuilt, or run refresh_printings.py)
```

Use canonical lowercase UUIDs. Empty batches, duplicate IDs and blank fields
fail. Slice order follows the file. Names are for display only, so a front
face and its full split name identify the same card by Oracle ID.

Keep deferred rows and replace `-` with the blocking Task or missing mechanic.
Blocked cards appear under the table for review and count only toward
`Assigned` and `Blocked`.

Each remaining card must have a committed printing, an eligible definition
and a directed test to count as `Ready`. The report exits 1 and prints the
first failure per card in `## Problems` and on stderr.

- `batch_unknown_id` means no target, collation, printing or supplied bulk
  inventory knows the ID. Check for typos, tokens and back faces.
- `batch_unprinted` means a known ID lacks a row in `src/printings/*.tsv`.
  Build the card and run `refresh_printings.py`.
- `batch_not_eligible` means the printing key lacks an eligible catalog
  definition. Check the printing and rebuild the extension or snapshot.
- `batch_untested` means the registry name lacks a string literal in the
  authored set's `tests/cards/<set>.rs`, even if another set tests the reprint.

`batch_incomplete` counts ready cards against all unblocked assignments in
each incomplete slice. An omitted slice shows `0/N ready`. Unrelated missing
cards on open targets can stay missing.

`--set` filters the ordinary report only. `--batch` checks the entire file
and fails if it is missing or combined with `--missing` or `--members`.
Without `--batch`, the report ignores scratch files.

### Coverage records and refresh

The records under `.lf/wave/coverage/` hold target ordering, membership and
card judgment. `report` derives build and test status from the catalog and
tests.

- `targets.tsv` (`list`, `kind`, `label`) gives the delivery order for
  `vow`, the Standard sets, the cube targets (`elemental`, `crucible`,
  `cube-staples`, `gaelaria`), and `arena`. Each set's `<set>-boosters` list
  follows the set; for uncollated sets, Special Guests and bonus sheets follow
  in the order defined in `scripts/cards/limited_sheets.py` (collated sets fold
  bonus sheets into `<set>-boosters.tsv`).
- `targets/<list>.tsv` (`oracle_id`, `copies`, `name`, sorted by
  `(name.casefold(), oracle_id)`): Oracle membership for each set, booster,
  sheet and cube list. `refresh` derives `<set>-boosters.tsv` from
  `managym/cards/src/collation/<set>.json` for collated sets (preserving full
  Scryfall display names such as `A // B` split and double-faced names), or
  from Scryfall's booster flags for uncollated sets. Standard-banned cards can
  still belong to the set's Limited work. `arena` has no membership file and is
  computed from `--bulk`.
- `review.jsonl` (one JSON object per `oracle_id`, sorted by `oracle_id`):
  judgment for unbuilt cards (`cohort`, optional `tier`, `dependencies` with
  primary family first, optional `obligation`, `uncertainty`, and `defects` as
  `MTG-<n>`). A blank cohort in `--missing` means the identity has no recorded
  cohort. Read its Oracle text and review the affected rules before assigning
  it to a batch. Use the reported Oracle ID to record the cohort and the
  behavior the tests must exercise. Card PRs leave `review.jsonl` untouched when
  admitting cards: planning fields on an already-admitted card are inert
  (`report` skips them without flagging a problem) and are pruned later by the
  coverage Wave. Record or keep `defects` only when an admitted card has an open
  bug Task.

For a new release, add its row to `targets.tsv` in delivery order. Until the
set has a checked-in collation, add any Special Guests or bonus sheets to
`SHEETS` in `scripts/cards/limited_sheets.py`. Once
`managym/cards/src/collation/<set>.json` is checked in, remove the set's
entries from `SHEETS` and delete any split `<set>-*.tsv` sheet lists;
`refresh` derives `<set>-boosters.tsv` directly from the collation. Run
`refresh` after adding a release, checking in a collation, or updating
printings, and commit the regenerated files. Pass `--cube <list>=<path>` to
replace a single-cube target's membership (`elemental`, `crucible`, `gaelaria`)
from a plain-text export; `cube-staples` is built from its archived history
with `scripts/cards/cube_staples.py` instead (see
[Cube staples union](#cube-staples-union)).

```sh
uv run python scripts/cards/coverage.py refresh \
  --bulk .cache/scryfall/default-cards.jsonl.gz
uv run python scripts/cards/coverage.py refresh \
  --bulk .cache/scryfall/default-cards.jsonl.gz \
  --cube elemental=.cache/cubes/elemental.txt
```

### Cube staples union

The [dated report](../../../../.lf/wave/coverage/research/cube-staples-2026-12/README.md)
lists the five sources, gaps, exclusions and implementation order. Every paper
Oracle ID seen on a mainboard during the window counts, even if removed.
The target uses the highest simultaneous copy count in any one source.
Earlier targets keep their assignments. Gaelaria remains a separate list for
measuring playability.

Run these commands offline without the native extension or a Scryfall download.

```sh
uv run --no-project python scripts/cards/cube_staples.py verify
uv run --no-project python scripts/cards/cube_staples.py build
uv run --no-project python scripts/cards/cube_staples.py report
```

- `verify` replays `sources.json`, `snapshots/` and `identities.jsonl` and compares
  the target, `ledger.jsonl`, `excluded.jsonl` and `unresolved.jsonl` byte for byte.
  Add `--bulk .cache/scryfall/default-cards.jsonl.gz` to report changes in
  Scryfall identities and paper eligibility since capture.
- `build` rewrites those four outputs. Each ledger row records paper printing
  evidence and dated membership by source.
- `report` reads the checkout's printing shards and target order. It ranks
  missing cards by source count and group size, preserving reviewed cohorts
  and grouping unreviewed cards by layout or type. For the live catalog use
  `uv run python scripts/cards/coverage.py report --set cube-staples --missing`.

For a new window, update `VINTAGE`, `POWERED` (including mirror dates) and the
date limit in `fetch`. Keep the December archive frozen. Capture into a new
directory and pass the same `--archive` to `build`, `verify` and `report`.

```sh
uv run --no-project python scripts/cards/cube_staples.py fetch \
  --bulk .cache/scryfall/default-cards.jsonl.gz \
  --archive .lf/wave/coverage/research/cube-staples-YYYY-MM \
  --window-start YYYY-MM-DD --window-end YYYY-MM-DD
```

## Scryfall printing check

`managym/tests/fixtures/scryfall_cards/<set>.jsonl` stores one printing JSON object
per line (identified by its Scryfall printing `id`) for each non-fixture card,
meld result, and printed token. Each printing keeps its own faces, including
transform and modal backs, Adventure, Omen, and Prepare insets, and double-faced
tokens.

The snapshot is split by printing set. Git applies `merge=union` to set
files during local `lf sync`. GitHub can require that sync for concurrent
additions to the same set file. Offline readers accept any line order and
name duplicate printing IDs. Refresh writes each set in printing ID order.

After changing the catalog, rebuild the native extension and refresh the
snapshot. The default fetches printings from Scryfall in batches. Pass
`--bulk .cache/scryfall/default-cards.jsonl.gz` to use a local Default Cards
archive. If any catalog printing cannot be fetched, the script names it on
stderr, exits 1, and leaves the existing snapshot untouched.
[Extension rebuild instructions](../../../AGENTS.md#rust-commands-and-bindings) ·
[Scryfall bulk downloads](https://scryfall.com/docs/api/bulk-data)

```sh
uv run python scripts/refresh_card_fixture.py
```

CI runs three offline checks from the repository root.

```sh
# Catalog printing IDs, face structure, names, type lines, mana costs, colors, P/T, loyalty and defense
uv run --extra dev python -m pytest tests/infra/test_check_scryfall.py -q

# Oracle text, keyword flags and the naming catalog
(cd managym && CARGO_BUILD_JOBS=2 cargo nextest run --profile ci --test-threads 2 --test conformance_tests)

# ID format and uniqueness, definition keys, reprints, booster pools and admitted-card test coverage
(cd managym && CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test catalog scryfall:: -- --test-threads 2)
```

`managym/tests/fixtures/scryfall_exceptions.json` pins verified Scryfall
errors (or creator-set token overrides) by printing ID and field name. Check
mismatches against the printed card or token and creating card's Oracle text
and fix the definition first; add an exception only when Scryfall is
demonstrably wrong, citing that evidence in `reason`. Each entry pins both
values, and the checker fails if either changes, they agree, `reason` is
blank, or the printing leaves the catalog.
The snapshot refresh updates rows in place and appends new printings to
`scryfall_cards/<set>.jsonl`, keeping existing row order for local union merges.

To check printing structure and fields against live or bulk data without
refreshing the snapshot, run the drift check. Repeated `--key` and `--set`
options select their union. Sets match catalog key prefixes, so `--set token`
selects tokens. With no filter the check includes unkeyed meld results.

```sh
uv run python managym/cards/tests/cards/check_scryfall.py \
  --key tdm.disruptive_stormbrood --key token.jace
uv run python managym/cards/tests/cards/check_scryfall.py \
  --bulk .cache/scryfall/default-cards.jsonl.gz --set tla
```

The command reports the definition, face, field and values for mismatches.
Any problem, including an unknown filter or missing printing, gives exit status 1.

## Oracle-text phrasing lints

`conformance_tests` verifies that every printed face's `text_box` matches
Scryfall `oracle_text` (modulo reminder text and whitespace). Building on that
guarantee, `definitions.rs` cross-checks every authored face's own `text_box`
against that face's own AST across four high-signal phrasing rules. Run the
phrasing lints from `managym/`:

```sh
CARGO_BUILD_JOBS=2 cargo nextest run --profile ci --ignore-default-filter --test-threads 2 \
  -p managym-cards --test catalog -E 'test(/^definitions::oracle_/)'
```

```text
PASS managym-cards::catalog definitions::oracle_lints::oracle_another_and_one_or_more_match_ast_scope
PASS managym-cards::catalog definitions::oracle_lints::oracle_damage_prevention_matches_modify_damage
PASS managym-cards::catalog definitions::oracle_lints::oracle_instead_clauses_use_replacements_not_triggers
PASS managym-cards::catalog definitions::oracle_lints::oracle_targeting_matches_target_specs
```

Each lint inspects one text box against the AST it describes: front faces, back
faces, split halves, Adventure/Omen/Prepare insets, tokens, emblems, and meld
results. A host face is neither credited nor blamed for nodes under its `inset`
or `back_face`. Unprinted tokens and emblems are linted on their authored
`text_box`.

- **CR 615.12 damage prevention (`oracle_damage_prevention_matches_modify_damage`).**
  Matches `ReplacementEffect::ModifyDamage` transforms against stripped
  `text_box`: `"prevent that damage"` plus a side effect without
  `"prevented this way"` requires `applies_when_unpreventable() == true`;
  `"prevented this way"` and pure prevention require
  `applies_when_unpreventable() == false`; non-prevention damage replacements
  (`"instead"` or `"double all damage"`, without `"prevent"`) require
  `applies_when_unpreventable() == true`.
- **Replacement vs trigger (`oracle_instead_clauses_use_replacements_not_triggers`).**
  A non-prevention `"if ... would ... instead"` clause (outside reminder text
  and quoted granted abilities) requires a replacement construct on that face
  (`ReplacementEffect`, a non-`None` `LeaveStackReplacement` on
  `CastWindow`/`PlayTerms`, or `Modification::ExileLibraryInsteadOfPayLife`)
  rather than only a `TriggeredAbility`.
- **Targeting vs non-targeting (`oracle_targeting_matches_target_specs`).**
  Unquoted `"target"` text outside non-targeting idioms (such as
  `"becomes the target"`, `"can't be the target"`, `"that targets"`, and
  `"new targets"`) requires a `TargetSpec` or `BoundController::TargetPlayer`
  (catching, for example, a `"When you do, put target ..."` reflexive trigger
  authored with non-targeting `SelectObjects`). A face with no `"target"` word
  and no inherently targeting subtype or keyword (`Aura`, `Equipment`, `Equip`,
  `Bestow`, `Modular`, `Backup`, `Mentor`, `Earthbend`, etc.) — including
  non-targeting `"choose"` cards — must carry neither.
- **Scope and batch cardinality (`oracle_another_and_one_or_more_match_ast_scope`).**
  Per-trigger `"when/whenever ... another"`, static/entry
  `"Other <permanents>"`, `"another/other target"`, and
  `"Sacrifice/Tap/Exile another"` clauses require AST self-exclusion or target
  distinctness (`another: true`, `Except::This`, `SourceRelation::Other`,
  `EntryScope::Matching`, or
  `TargetRelation::{DistinctFromEarlier, OtherThanHost, OtherThanTriggering}`).
  `"Whenever ... one or more ..."` triggers over batchable events
  (`EntersTheBattlefield`, `Dies`, `LeavesTheBattlefield`, `Sacrificed`,
  `Attacks`, `AttacksUnblocked`, `Discards`, `BecomesTapped`,
  `BecomesUntapped`, `PutIntoGraveyard`, `LeavesGraveyard`,
  `DealsCombatDamage`, `DealsDamage`, `IsDealtDamage`) require
  `"per": "Batch"` — including `"triggers only once each turn"` triggers, so
  `"one or more"` has one canonical spelling. Counter-count phrases on
  `PutsCountersOn`, property phrases (`"one or more colors"`,
  `"with one or more"`, `"targets one or more"`), and inherently-batch
  `PutIntoExile`/`PutIntoLibrary` triggers are excluded.

When a lint fails, fix the face's AST (or an unprinted token/emblem's
`text_box`) rather than bypassing the check. If a newly added keyword targets
without writing `"target"` in `text_box` or introduces a new non-targeting
idiom, update the corresponding table in `definitions.rs`. See
[Cards as programs](../../../../docs/engine.md#cards-as-programs) for the full
catalog invariant list.

## Booster collation

Checked-in per-set Play and Draft Booster tables live under
`managym/cards/src/collation/<set>.json` and back
`managym.format.BoosterCollation` ([Opening booster packs](../../../../docs/deck-building.md#opening-booster-packs)).
Each file stores booster-scoped card metadata (`oracle_id`, booster-printing
rarity, colors, `is_basic`, `is_land`) and exactly two booster definitions,
`paper` and `arena` (`arena: "paper"` when the two collapse identically). A set
Arena released under another code (`ARENA_SET` in
`scripts/cards/refresh_collation.py`) also records `arena_set`, plus
`arena_name` on each card Arena renamed. Card
admission joins `oracle_id -> key` through `managym/cards/src/printings/<set>.tsv`.
Each row stores the definition key, Oracle ID, reprint sets and uncollated
booster sets. Set lists use spaces, and `-` marks an empty list.
`refresh_printings.py` checks the [native catalog](../../../../docs/development.md#card-batch-handoff-checks)
before fetching bulk data or writing files. It appends new cards, generates
the compile-time shard list in `printings/sources.rs` and leaves unchanged
files alone.
For collated sets, the engine reads booster membership from the collation JSON.

Rebuild one or more collations from the pinned MTGJSON v5 snapshot:

```sh
uv run python scripts/cards/refresh_collation.py --set msh --set spm
```

The generator checks each download's `meta.version` against `MTGJSON_VERSION`
before caching it under `.cache/mtgjson/<version>/`. Each generated set records
its source version, date, and file hashes. If the live snapshot has changed,
supply the pinned files or bump the pin before regenerating. A new bonus sheet
name goes in `BONUS_SHEETS` in `scripts/cards/limited_sheets.py`.

When Arena observations or publisher evidence disagree with MTGJSON, cite the
evidence beside the `(set, "paper" | "arena", sheet)` entry in `OVERRIDES`
(sheet adjustments) or `(set, "paper" | "arena")` entry in `VARIANT_SHARES`
(pack-variant weights). The generator rejects unknown set codes, unknown
options, unmatched sheets, and unmatched card names.

- `balance_colors` enables or disables color balancing in the native sampler.
- `card_weights` adjusts individual card membership and weights on a sheet
  before `rarity_weights` rescales it. Map a card name to `None` to remove it
  from the sheet, or to another card name on the sheet to match that reference
  card's total sheet weight. This collapses multiple printings of the same
  card. To add a card already indexed by another booster sheet, the generator
  uses a printing that matches the reference card's rarity.
- `rarity_weights` sets positive integer relative totals by rarity before
  printings merge by Oracle ID: `common`, `uncommon`, and either combined
  `rare_or_mythic` or separate `rare` and `mythic` (never both), matching the
  buckets present on the sheet. Printings within each bucket retain their
  relative weights.

When MTGJSON has no Arena booster for a set (for example, sets that ship only
`"play"` without `"play-arena"`), referencing a missing booster name in
`BOOSTERS` exits with the booster names MTGJSON does define and the fallback
procedure: point both products in `BOOSTERS` at the paper booster (e.g.,
`("play", "play")`), express Arena differences in `OVERRIDES` and
`VARIANT_SHARES` using
[Draftmancer `BoosterFactory.ts`](https://github.com/Senryoku/Draftmancer/blob/master/src/BoosterFactory.ts)
(citing a pinned commit and line) or the
[MTG Arena drop rates](https://magic.wizards.com/en/mtgarena/drop-rates) for
candidate weights, and validate the result against 17Lands unopened Arena packs
with `validate_collation.py`.

Compare 100,000 opened Arena packs per set (adjust with `--packs`) against
the frozen 10,000-pack 17Lands sample (`validate_collation.py` discovers sets
from `managym/cards/src/collation/*.json`):

```sh
uv run python -m scripts.cards.validate_collation --table --set msh --set spm
```

The table reports rarity mix, mythic rate, basics, lands, bonus cards, and
five-color common coverage. Offline tests also compare each card's copies per
pack and the rates of commons grouped by color count. A column can reach `|z|`
between 2 and 3 through sampling variance. Check a larger 17Lands sample
before adjusting a weight. `spm`'s five-color column is expected to fail: opened
packs always cover all five common colors, while 219 of 59,587 unopened OM1
packs do not, nearly all with a bonus card and six non-land commons. Use
`--refresh` to cache the source under `.cache/17lands/` and rebuild the
histograms and per-card counts in
`tests/fixtures/collation/17lands_p1p1_sample.json`; with `--set`, other sets'
samples stay as they are.

Run the offline collation guards (no network required) from the repository root
after rebuilding the native extension:

```sh
(cd managym && CARGO_BUILD_JOBS=2 cargo nextest run --profile ci --test-threads 2 -p managym-cards --test catalog scryfall:: -p managym-engine --lib format::collation)
uv run --extra dev python -m pytest tests/infra/test_refresh_collation.py tests/training/test_pack_collation.py -q
```

## Trophy corpora

Every closed Limited set pairs its booster collation with a frozen 17Lands
PremierDraft trophy-deck and pool corpus registered in
`experiments/data.manifest.json` (content-addressed in `r2://manabot/sha256/<digest>`;
`experiments/data/` is gitignored) and a committed distinct card-name list in
`tests/fixtures/trophy_pool_cards/<set>.json` (`{"cards": [...], "pools_sha256": "..."}`).

Rebuild the [native extension](../../../AGENTS.md#rust-commands-and-bindings),
then freeze and publish a set's corpus from the repository root:

```sh
doppler run -p manabot -c prd -- \
  uv run --extra artifacts python scripts/cards/refresh_trophy_corpus.py --set hob
```

```text
hob: 5,369 trophies (5,369 eligible); 5,369/5,369 pools playable (100 held out)
wrote 193 distinct pool cards to tests/fixtures/trophy_pool_cards/hob.json
published 4 files to experiments/data.manifest.json
```

The command downloads the public CC BY 4.0 17Lands PremierDraft game dump into
`experiments/data/<set>/corpus-v1/{source.json,games.csv.gz}` (capped at
256 MiB via `curl`), extracts every completed 7-win trophy deck into
`corpus-v1/corpus.json`, derives every draft into
`experiments/data/<set>/pools-v1/corpus.json` (`--held-out` defaults to `100`),
prints `playable/total` pools and any unsupported card names, writes the sorted
union of `pool.cards` and `pool.human_build` with the pools file's SHA-256 to
`tests/fixtures/trophy_pool_cards/<set>.json`, and publishes the four corpus
files to R2 and `experiments/data.manifest.json`. Commit both the manifest
update and `tests/fixtures/trophy_pool_cards/<set>.json`.

- **Frozen once:** Rerunning refuses to overwrite a `corpus-v1/corpus.json` or
  `pools-v1/corpus.json` that exists locally or in the manifest (resuming from a retained
  `source.json` + `games.csv.gz` works). To re-freeze, choose a new versioned
  directory. To regenerate `tests/fixtures/trophy_pool_cards/<set>.json` from an
  already-frozen pool corpus (reading the local cache or R2), pass
  `--cards-only`:

```sh
uv run --extra artifacts python scripts/cards/refresh_trophy_corpus.py --set dft --cards-only
```

- **Pre-closure sets and local runs:** Every source draft becomes a pool so
  defining the remaining cards later raises the playable count without moving
  any pool between train and held-out splits. Pass `--no-publish` to build the
  corpus and write `tests/fixtures/trophy_pool_cards/<set>.json` locally without
  R2 credentials.
- **Replayed matches:** 17Lands occasionally records a second game for one
  match. The whole event is left out and its id printed; no result is repaired.
- **17Lands card-name fixes:** If a 17Lands CSV column mangles a non-ASCII card
  name (such as `"Bespoke B?"` for `"Bespoke Bō"`), add the mapping to
  `CARD_NAMES` in `scripts/cards/seventeen_lands.py` so both corpus builds and
  collation validation normalize it.
- **Pool-bytes consistency check:** Verify that every committed
  `tests/fixtures/trophy_pool_cards/<set>.json` matches the frozen pool
  corpus's SHA-256 and exact distinct card set (fetches pool corpora from R2 or
  the local cache; skips with the fetch command when R2 is unreachable):

```sh
doppler run -p manabot -c prd -- \
  uv run --extra dev --extra artifacts python -m pytest tests/training/test_trophy_corpora.py -q
```

## Effect vocabulary checks

On the default content pack, debug builds check every stream leaving
`TokenWriter::into_rules_tokens` against the program-token vocabulary
(`catalog_tokens()` ∪ `runtime_tokens()`).
A failure panics with each missing `(kind, 0x…)` pair, covering live effects,
suspended frames and last-known characteristics. The exact admission rules
are in the [engine guide](../../../../docs/engine.md#program-token-vocabulary).

- For an engine enum serialized by a runtime projection, list one constructor
  per variant in `witnesses!` in `managym/src/agent/record_vocabulary.rs`. For
  example, `Number(1)` registers both `ValueChoice::Number` (serialized as
  `EntryChoice::Number`) and its closing
  token. List variants handled outside the serializer under `omit`. The
  compiler checks coverage. For a struct, supply a complete literal and
  populate the optional fields that the projection can emit.
- For a new label written by `Projection`, add an `IDENT, "label", <hash>;`
  entry to `execution_fields!` (which generates `EXECUTION_TEXT` and the
  `field::*` constants) in `managym/src/agent/effect_execution.rs`. The
  `execution_field_values_match_the_catalog` test checks every precomputed hash
  and the debug writer checks `EXECUTION_TEXT` on every field.
- For an `Effect` variant, extend `effect_witnesses` and its exhaustive map in
  `observability.rs`. The test reports missing keys with their serialization
  path. Register runtime-only variant, closing and field names in
  `record_vocabulary.rs`.

Use catalog values for incidental witness data. Project storage IDs as
viewer-visible references or clear them before serialization.

Run the engine vocabulary and card observability checks from `managym/`.

```sh
CARGO_BUILD_JOBS=2 cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-engine -p managym-cards --lib --test observability -E 'test(record_vocabulary) | test(effect_execution) | test(observability::every_effect_variant_reaches_the_learning_tokens)'
```

After [rebuilding the native extension](../../../AGENTS.md#rust-commands-and-bindings),
run the Python admission and checkpoint-compatibility checks from the
repository root:

```sh
uv run --extra dev python -m pytest tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q
```
