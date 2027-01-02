# Plan: Expand Judge Q&A and XMage censuses to full catalog and add cross-card ruling transfer (Ring 5)

## Outcome & demo

Three independent MTG rules oracles now cover the live `managym` catalog instead of stopping at four closed sets or zero-ruling cards:

1. **`scripts/judge_qa_census.py`** scans the full live catalog (resolving front faces, back faces, Adventure/Omen/Prepared insets, and `A // B` split/adventure autocard links) against `managym/tests/fixtures/judge_qa_index.json` (964 playable questions vs 70 previously). `mine` defaults to full-catalog candidate questions (with `--unmined`, `--set`, and `--card` filters); `check` keeps `SETS` + `FOUNDATIONS_COLUMNS` + `QUIZ_COLUMNS` as the mandatory closed gate while admitting and validating curated rows from anywhere in the live catalog and reporting the unmined catalog backlog. `managym/tests/fixtures/judge_qa.jsonl` gains high-signal CR 615.12, shield-counter, damage-prevention, and CR 614.12 replacement Q&As backed by passing Rust witnesses.
2. **`managym/tests/fixtures/external_scenarios.jsonl`** gains CR 615.12 and prevention/shield/redirection scenarios from XMage (`ShieldCounterTest.java`, `ConditionalPreventionTest.java`, `HarmsWayRedirectDamageTest.java`, and `PreventDamageRemoveCountersTest.java` / `PantherHabitTest.java`), backed by passing Rust witnesses, with `ShieldCounterTest.java` added to `XMAGE_SUITES` in `scripts/external_census.py`.
3. **`scripts/rulings_census.py --transfer`** runs offline over `managym/cards/data/*.json` and `managym/tests/fixtures/oracle_rulings/*.{jsonl,none.txt}`, grouping cards by shared `DamageTransform`, `DamageTransform::PreventWithSideEffect`, `ReplacementEffect`, and `StaticAbility` AST shape, and reporting cards in `*.none.txt` or with sparse rulings (`<= 1`) that share a small primitive family (`<= 25` cards by default, `--max-family N`) with ruling-rich cousins (directly surfacing `m21.nine_lives` & `thb.polukranos_unchained` -> `spm.anti_venom_horrifying_healer`, `vow.magma_pummeler`, and `dsk.the_mindskinner`).

### Headless acceptance check

```bash
uv run --no-project python scripts/judge_qa_census.py check && \
uv run --no-project python scripts/judge_qa_census.py mine --unmined | head -n 5 && \
uv run --no-project python scripts/rulings_census.py --transfer --primitive DamageTransform && \
uv run --extra dev python -m pytest tests/infra/test_judge_qa_census.py tests/infra/test_rulings_census.py tests/infra/test_external_census.py -q && \
/usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=2 \
  perl -e 'alarm 285; exec @ARGV' -- \
  cargo nextest run --manifest-path managym/Cargo.toml --profile ci --test-threads 2 \
    --test rules_tests -E 'test(judge_qa_ledger) | test(external_scenarios_ledger) | test(oracle_rulings_ledger) | test(cr_citations) | test(cr_614_replacement)'
```

Plus targeted `managym-cards` nextest runs on every card test root touched by new witnesses (`snc`, `eld`, `m10`, `ktk`, `vow`, `tdm`, `c14`, `aer`, `dsk`, `mh2`, `lci`, `ltr`), plus `uv run --no-project python scripts/external_census.py` confirming zero missing or stale rows for every touched XMage file.

## Noun inventory

| Noun | Disposition | Rationale / distinct behavior |
| --- | --- | --- |
| `judge_qa_census.py` `required` (closed-set gate, renamed from `in_scope`) | `survives`, renamed | `in_scope` collided with the row status `out-of-scope` and with curated rows outside the gate. Mandatory closure gate (`FOUNDATIONS_COLUMNS`, `QUIZ_COLUMNS`, `SETS`) so `check` and CI stay closed without requiring immediate triage of ~880 unrelated questions. |
| `judge_qa_census.py` `candidate` (full-catalog scope; not `playable`) | `survives` | `required(q)` or an anchored question whose non-empty linked non-basic cards (incl. insets & `A // B` split names) all exist in the live catalog. Not called `playable`: Foundations-column questions with unbuilt cards qualify and get `needs` rows, and the script already calls this set `candidates`. Drives `mine`, admits curated ledger rows in `check`, and prints backlog counts. |
| `judge_qa_census.py` `catalog_names` | `survives` | Distinct from `external_census.catalog_faces` (which intentionally excludes inset names so XMage test-file matching stays strict): maps front, back, inset, split halves, and `Front // Secondary` autocard links to catalog keys. Built by extending the `catalog_faces(root)` result, not by a second walk of front and back faces. |
| `judge_qa_census.py` `SETS` | `survives` | Still names the closed sets whose questions are mandatory in `check`; no longer blocks mining or admitting curated questions from other catalog sets. |
| Separate companion transfer script | `deleted` (not created) | Collapsed into `scripts/rulings_census.py --transfer` to reuse `ledger()`, `*.none.txt` loading, `test_rulings_census.py`, and existing CI/verify_plan routing. |
| `rulings_census.py` AST primitive key (`DamageTransform::*`, `DamageTransform::PreventWithSideEffect`, `ReplacementEffect::*`, `StaticAbility::*`) | `survives` | Canonical grouping key extracted from `managym/cards/data/*.json` (walking faces, `replacement_effects`, `statics`, `Continuous` modifications, and `ApplyContinuous` effects). `PreventWithSideEffect` (`PreventAndAddCounters`, `PreventAndRemoveCounters`, `PreventAndMill`) is exactly the `Prevent*` variants in the true arm of `DamageTransform::applies_when_unpreventable()` (`managym/state/src/card.rs`); that predicate is also true for `Double`, `Triple`, `Add`, `AtLeast`, the redirects and others, which are not in this family. A test pins the Python set to the Rust source so a new `Prevent*` variant cannot fall out silently. |
| `rulings_census.py` `--max-rulings` flag | `deleted` (not created) | The sparse threshold is a module constant (`<= 1`); the tunable that matters is family size (`--max-family`). |
| `judge_qa_census.py` `mine --rule` and `--scope` flags | `deleted` (not created) | 949 of 964 candidates carry no `cites` and none cite 615, so a rule filter prints nothing; `--card NAME` replaces it. `check` already lists the closed gate's missing rows, so `--scope closed` duplicates it. |
| `external_census.py` `XMAGE_SUITES` | `survives` | Extended with `cards/replacement/ShieldCounterTest.java` (all 4 methods playable and classified); multi-card topic files with unbuilt cards (`ConditionalPreventionTest.java`, `HarmsWayRedirectDamageTest.java`, `PreventDamageRemoveCountersTest.java`, `PantherHabitTest.java`) remain curated rows in `external_scenarios.jsonl`. |
| `external_census.catalog_faces` | `survives` (unchanged) | Preserved as-is so XMage dedicated-file discovery and `test_external_census.py` stay untouched. |

## Source of truth & affected surfaces

- **Judge Q&A index & ledger:** `managym/tests/fixtures/judge_qa_index.json` (read-only pinned index of 236 columns / 4,307 questions + CR 2026-11-06 rules) and `managym/tests/fixtures/judge_qa.jsonl` (sorted by numeric `rule`, then `url`).
  - Consumers: `scripts/judge_qa_census.py`, `managym/tests/rules/judge_qa_ledger.rs`, `managym/tests/rules/cr_citations.rs`, `tests/infra/test_judge_qa_census.py`, `scripts/verify_plan.py`.
  - Absent/error states: missing/mismatched index fails closed with `stale index (...); run fetch`; duplicate URL, invalid CR rule, missing Rust witness, wrong date/cites, or ledger URL outside `candidate` fails `check` (exit 1) and/or `judge_qa_ledger_is_valid`. Running `judge_qa_census.py` with no subcommand defaults to `check`.
- **External scenarios ledger:** `managym/tests/fixtures/external_scenarios.jsonl` (sorted by numeric `rule`, then `(engine, source_file, source_test)`).
  - Consumers: `scripts/external_census.py`, `managym/tests/rules/external_scenarios_ledger.rs`, `tests/infra/test_external_census.py`.
  - Absent/error states: nonexistent upstream method at pin, duplicate key, out-of-order row, invalid `out-of-scope` reason, or missing Rust witness fails `external_census.py` or `external_scenarios_ledger_is_valid`.
- **Oracle rulings ledger & card AST data:** `managym/cards/data/*.json` (excluding `tokens.json`, `emblems.json`, `meld_results.json`, `dungeons.json`) joined with `managym/tests/fixtures/oracle_rulings/*.jsonl` and `*.none.txt`.
  - Consumers: `scripts/rulings_census.py` (both existing live/bulk check and new offline `--transfer` mode), `tests/infra/test_rulings_census.py`, `managym/tests/rules/oracle_rulings_ledger.rs`.
  - Absent/error states: `--transfer` never hits the network; malformed card JSON or ruling shard raises `ValueError` and exits 1; unknown `--set` filter with zero matching cards exits 1; `--transfer` exits 0 with a deterministic report (human-readable text by default, JSON lines with `--json`). Zero-ruling cards load through one function shared by `check` and `--transfer` (today the `*.none.txt` loop is inline in `check`).
- **Docs:**
  - `managym/README.md` (updated before implementation): documents full-catalog `judge_qa_census.py` (`required` vs `candidate`, default `check` subcommand, `required:` / `candidates: N, rows M (U unmined)` output lines, `mine --unmined` / `--set` / `--card` with realistic JSONL output), offline `rulings_census.py --transfer` (`--primitive`, `--set`, `--max-family`, `--json`, card-batch `--transfer --set <set>` step, with realistic `DamageTransform` output), and updated XMage suite wording (`the pinned XMage mechanic suites`).
  - `docs/development.md` (updated before implementation): adds offline `rulings_census.py --transfer --set <set>` and `judge_qa_census.py mine --unmined --set <set>` to the card-batch handoff checks.
  - `managym/cards/AGENTS.md` (updated before implementation): updates `judge_qa_census.py check` guidance from `newly in-scope Q&A` to `newly required Q&A`.
  - **Details settled while writing docs:** `rulings_census.py --transfer --set <set>` narrows *targets* to that set (including reprints via `printings/*.tsv`, matching `check`) while keeping *cousins* and family-size counts across the full catalog; `judge_qa_census.py mine --set CODE` filters by a linked card's first-printing set code (matching `SETS`); `judge_qa_census.py check` prints `candidates: N, rows M (U unmined)` for the backlog line. No open design questions block implementation.

## Boundaries & security

- **Offline-first & fast:** `judge_qa_census.py check/mine` and `rulings_census.py --transfer` perform zero network calls and complete in `< 2s` over the full 7,384-card catalog and 4,307-question index.
- **No engine/protocol/state surface changes:** No changes to `managym/state/`, `managym/src/`, `cards/data/*.json`, `cards/src/printings/`, observations, replay hashes, `card_frames`, or public Python APIs. 0.4.x compatibility and Engine Budget / Stress States budgets are preserved verbatim.
- **Host safety:** All Rust builds/tests run sequentially under `/usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=2` with `--test-threads 2` and `perl -e 'alarm 285; exec @ARGV' --` (releasing the lock between commands).
- **Security review:** Not needed (`lf security-review` skipped) — offline local fixtures, test harnesses, and read-only census scripts only; no auth, secrets, network protocols, or untrusted input handling added.

## What goes

- **Deleted:** Nothing deleted (no dead files, symbols, or fixtures removed).
- **Explicit exclusions:**
  - Do **not** triage the ~880 non-prevention/replacement full-catalog Cranial Insertion questions outside `SETS` in this Task; `judge_qa_census.py mine --unmined` surfaces them for incremental follow-up.
  - Do **not** triage the 280 pre-existing missing / 17 stale rows reported by `external_census.py` on `main` for unrelated card batches.
  - Do **not** modify `managym/tests/fixtures/judge_qa_index.json` or re-fetch Cranial Insertion HTML.
  - Do **not** modify card definitions (`managym/cards/data/*.json`) or `oracle_rulings/CLOSED_SETS` unless a genuine rules bug is uncovered by a new witness (in which case, file/mark per `managym/README.md`).

## Passes

Pass 1a complete — fc0efbba08 and 5fe7a93ca7 added full-catalog Judge mining/checking and six shield/Ring rows (3761#q2–4, 4235#q1, 4046#q10, 4075#q10). 33 focused pytest checks passed, Ruff and focused rustfmt clean, check has 971 candidates / 76 rows / 895 unmined and 0 missing/stale. Shared external_census.catalog_cards(root) streams the live catalog once, reuse it for transfer. Wall time exceeded 2s under contention (0.68 CPU seconds). Rust deferred after two native lock timeouts.

Pass 1b complete — 2a940b7438 added the ten remaining Judge questions with nine Rust witnesses and refreshed the example (974 candidates / 86 rows / 888 unmined, 0 missing/stale). All 32 Judge tests passed using uv run --no-sync --offline --with pytest --with pydantic --with etude-sdk==0.7.0 python -m pytest tests/infra/test_judge_qa_census.py -q. Focused rustfmt and git diff --check clean. Rust deferred to pass 4 or CI for both 1a and 1b. Shared lock acquired on the second command but the 285s alarm expired while compiling managym-engine before any tests ran. Targets for these passes are managym-cards a_c, d_g, h_l, m, s_z, tdm, vow and managym rules_tests (judge_qa_ledger, cr_citations). Next is pass 2.

Pass 2 complete — 8a1bd86e24 added ShieldCounterTest to XMAGE_SUITES, nine tested rows, three needs and three new Rust witnesses. The pinned census has no diagnostics for the five touched files (283 missing and 17 stale elsewhere, .lf/scratch/pass2-census.txt). All 12 methods and nine Rust references matched by source inspection, two focused external pytest tests passed, Ruff and focused rustfmt clean. The bounded native prebuild exited 70 while compiling managym-state before any tests ran. Defer m10::harms_way, snc, ltr, spm and external_scenarios_ledger to CI if contention persists. Next is pass 3.

Pass 3 complete — ca0f577ffe added offline ruling transfer in scripts/rulings_census.py, six tests in tests/infra/test_rulings_census.py and README details. All 14 focused tests passed, with the six new tests rerun after refinements, Ruff and git diff --check clean. Review targets 3 and 4 passed on 7,463 cards. The default report showed 54 families, including three sparse prevention targets and both cousins. The final catalog JSON test took 1.19s and --transfer --set spm --primitive DamageTransform took 1.94s, though earlier timings were slower under contention. Next is pass 4, particularly Rust witness execution still outstanding from passes 1–2. Use .lf/scratch/native for bounded commands and defer unavailable checks to CI.

Pass 4 complete — verification at 9d2468c941 (includes ca0f577ffe), no tracked changes. All 237 checks passed across the five planned pytest files (229 first run, eight verify_plan tests passed on retry with Maturin beside Python). 70 required Judge rows, 977 candidates, 86 recorded, 891 unmined, zero missing/stale. Transfer's 54 families match pass 3 byte for byte. Scryfall 2027-01-01T22:00:32.581+00:00 passed on 7,463 cards and 21,254 rulings. External census exits 1 with the same 283 missing / 17 stale as pass 2, zero diagnostics in touched XMage files. Both ledger orders and all 20 distinct Rust witness names checked from source. Native prebuild and fmt each timed out on the cross-checkout lock before execution. Defer fmt, debug nextest and uncontended timing to CI/review (see questions.md item 10). git diff --check clean.

## Review targets

Built concept review pass 1 at 9d2468c941 (`.lf/scratch/concept-review.html`): all four targets met, none open.

1. Met — no `in_scope` or `playable` in `scripts/judge_qa_census.py`; `check` exits 0 with `required: 70`, `candidates: 977, rows 86 (891 unmined)`, 0 missing, 0 stale.
2. Met — `mine --unmined --card "The One Ring"` prints seven unmined Ring questions; `mine --rule 615` is rejected as an unrecognized argument.
3. Met — `test_prevention_family_matches_unpreventable_damage_in_rust` compares the Python set to the Rust match arms and passes.
4. Met — unfiltered `--transfer` prints 54 families, largest 24, with the three targets and two cousins; `*.none.txt` is globbed only in `zero_ruling_cards`.

The three census pytest files pass (48 tests).

## Deferred findings

For `ship-review`:

- **Neither new report gates anything (separate outcome, ~1 day).** 894 candidate questions stay unclassified with no ratchet, and a new zero-ruling card with a ruling-rich cousin passes CI. A count ratchet would fail unrelated card batches as the catalog grows. The narrower gate (a `*.none.txt` card in a small `DamageTransform`/`ReplacementEffect` family with a ruled cousin needs a recorded disposition) is a new ledger concept and needs its own decision.
- **`external_census.py` exits 1 on `main` (separate outcome, size unknown).** 280 missing / 17 stale per the plan; not re-measured in review. This Task claims only zero missing or stale rows in the XMage files it touches.
- **Note:** cousin rulings are mostly off-topic (7 of Polukranos's 10 are Escape rulings); a ruling hash that also appears outside the family could be dropped from the cousin list.
- **Note:** `--transfer` is a subcommand spelled as a flag (`--rulings`, `--dump-missing` mean nothing with it); left to keep the documented `rulings_census.py --set` invocation.
- **Note:** curated rows for XMage topic files outside `XMAGE_SUITES` are checked only for existing at the pin, so a partly classified file never reports its remaining methods.
- **Rust witnesses not executed locally (this work, via CI).** The native build lock was held by another Task in every pass; the review's own attempt (`lockf -t 270`, `cargo test --locked --no-run -p managym-cards`) exited 75 without compiling. CI's Rust jobs are the gate for the 20 witness names in `judge_qa.jsonl` and `external_scenarios.jsonl`, `cargo fmt --check`, and the five `rules_tests` ledgers. Commands are in `questions.md` item 10.
- **Note:** `check` in `scripts/judge_qa_census.py` still names its `catalog_names` argument `faces`.
- **Note:** a one-shot `ApplyContinuous` effect is reported under `StaticAbility::Continuous/<Modification>`; report vocabulary only.
