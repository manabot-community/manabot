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
/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 \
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
- **Host safety:** All Rust builds/tests run sequentially under `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3` with `--test-threads 2` and `perl -e 'alarm 285; exec @ARGV' --` (releasing the lock between commands).
- **Security review:** Not needed (`lf security-review` skipped) — offline local fixtures, test harnesses, and read-only census scripts only; no auth, secrets, network protocols, or untrusted input handling added.

## What goes

- **Deleted:** Nothing deleted (no dead files, symbols, or fixtures removed).
- **Explicit exclusions:**
  - Do **not** triage the ~880 non-prevention/replacement full-catalog Cranial Insertion questions outside `SETS` in this Task; `judge_qa_census.py mine --unmined` surfaces them for incremental follow-up.
  - Do **not** triage the 280 pre-existing missing / 17 stale rows reported by `external_census.py` on `main` for unrelated card batches.
  - Do **not** modify `managym/tests/fixtures/judge_qa_index.json` or re-fetch Cranial Insertion HTML.
  - Do **not** modify card definitions (`managym/cards/data/*.json`) or `oracle_rulings/CLOSED_SETS` unless a genuine rules bug is uncovered by a new witness (in which case, file/mark per `managym/README.md`).

## Passes

### Pass 1 — Expand `scripts/judge_qa_census.py` to full catalog & mine CR 615.12 / replacement / prevention Q&As (highest risk: face/inset resolution + gate invariants + verifying real engine behavior on new Q&As)

1. Update `scripts/judge_qa_census.py`:
   - Add `catalog_names(root)` resolving front face, `back_face`, `inset` names, split halves (`" // "`), and combined `"Front // Secondary"` names (keeping `external_census.catalog_faces` untouched).
   - Rename `in_scope` to `required(question, names)` (mandatory closed gate: `FOUNDATIONS_COLUMNS`, `QUIZ_COLUMNS`, or `SETS`) and add `candidate(question, names)` = `required` or an anchored question with non-empty `names <= catalog`. `required` must imply `candidate` (3 of today's 70 rows are required without being anchored-and-fully-catalogued).
   - Update `mine` to print full-catalog `candidate` questions and support `--unmined`, `--set CODE` (repeatable), and `--card NAME` (repeatable; matches any linked card by `name_key`, including insets and split halves). No `--rule` or `--scope` flag.
   - Update `check` to validate every row in `judge_qa.jsonl` against `candidate` (admitting curated full-catalog rows without marking them stale), enforce zero missing rows for `required`, and print `required: N (...)` in place of `in-scope mined:` plus a `candidates: N, rows M` coverage line. Default missing subcommand to `check`.
   - Add unit tests in `tests/infra/test_judge_qa_census.py` covering split/adventure autocard resolution, full-catalog `mine` filters (`--unmined`, `--set`, `--card`), `required` implying `candidate`, admitting curated full-catalog rows in `check` while still rejecting unplayable/removed cards, and keeping `test_real_catalog_judge_qa_ledger_is_closed` passing.
2. Add high-signal CR 615.12, shield-counter, prevention, and CR 614.12 replacement rows to `managym/tests/fixtures/judge_qa.jsonl` (in strict numeric-rule, URL order) with Rust witnesses (reusing existing tests where exact, adding focused witnesses where missing):
   - CR `615.12`: `3761#q3` (Disciplined Duelist + Bonecrusher Giant // Stomp — unpreventable damage removes shield counter and kills Duelist), `4046#q10` (The One Ring + Questing Beast — combat damage bypasses protection's prevention).
   - CR `122.1c`: `3761#q2` (Disciplined Duelist shield counter mandatory), `3761#q4` (multiple shield counters vs Murder removes only one), `4235#q1` (Death's Shadow + Titan of Industry — shield counter does not prevent lethal-damage SBA 704.5g).
   - CR `615.1a` / `615.5` / `615.6`: `3682#q6` (Magma Pummeler 3 counters blocks 5/5 -> deals 3), `3810#q15` (Inkmoth Nexus + Deflecting Palm -> regular life loss, not poison), `4075#q10` (The One Ring prevents Ragavan combat damage trigger), `4344#q6` (Comeuppance prevents and retaliates during combat damage), `4380#q17` / `4383#q12` / `4386#q14` (New Way Forward reflexive trigger draw vs lethal SBA loss).
   - CR `614.1a` / `614.12`: `3810#q2` (Murktide Regent + Dress Down, `cites: ["614.12"]`), `4344#q1` (Kaito, Bane of Nightmares + Containment Priest, `cites: ["614.12"]`), `4344#q17` (Walking Ballista + Dress Down, `cites: ["614.12"]`), `4133#q12` (Ojer Axonil + End the Festivities).
3. Verify `judge_qa_census.py check`, `test_judge_qa_census.py`, `judge_qa_ledger_is_valid`, and every new/referenced Rust witness in debug nextest.

### Pass 2 — Add XMage CR 615.12 & prevention/shield/redirection scenarios to `external_scenarios.jsonl`

1. Add `cards/replacement/ShieldCounterTest.java` to `XMAGE_SUITES` in `scripts/external_census.py` and classify all 4 methods (`testNoncombatDamage`, `testCombatDamage`, `testDestroyEffect`, `testDamagePrevention` under CR `615.12`) in `managym/tests/fixtures/external_scenarios.jsonl` with Rust witnesses in `cards::snc`.
2. Add curated CR 615.12 and companion prevention/redirection scenarios to `managym/tests/fixtures/external_scenarios.jsonl`:
   - `ConditionalPreventionTest.java`: `test_UnpreventableCombatDamageToPlayer` (CR `615.12`, Questing Beast + The One Ring -> `tested`).
   - `HarmsWayRedirectDamageTest.java`: `testRedirectNotPreventableDamage` (CR `615.12`, Harm's Way + unpreventable burn -> `tested` via new witness in `cards::m10::harms_way`), plus `testRedirectTwoDamage` and `testRedirectCombatDamage` (CR `614.9`, backed by `cards::m10::harms_way`).
   - `PantherHabitTest.java`: `test_DamageCantBePrevented_CountersAreStillPut` (CR `615.12`, backed by `cards::spm::anti_venom_gains_counters_before_lethal_unpreventable_damage_is_checked` or `needs` per ledger conventions — verify exact rule alignment during implementation).
   - Check `PreventDamageRemoveCountersTest.java` remaining methods (`test_OathswornKnight_CounterRemoval`, `test_UndergrowthChampion_DoubleBlocked`, `test_ProteanHydra_Boosted`) and record accurate `needs` rows if helpful without inflating unbuilt scope.
3. Verify `external_scenarios_ledger_is_valid`, `test_external_census.py`, targeted Rust tests, and `external_census.py` (confirming 0 missing/stale rows for every touched file).

### Pass 3 — Add offline cross-card ruling transfer report to `scripts/rulings_census.py`

1. Add AST primitive extraction and `--transfer` mode to `scripts/rulings_census.py`:
   - Walk every card in `managym/cards/data/*.json` (skipping `tokens`, `emblems`, `meld_results`, `dungeons`), traversing faces, `replacement_effects` (unwrapping `ActiveIf`), `statics` (sub-grouping `Continuous` by `Modification` variant and unwrapping `Modification::Replacement`), and `ApplyContinuous` modifications inside spells/abilities.
   - Emit canonical primitive keys: `DamageTransform::<Variant>`, `DamageTransform::PreventWithSideEffect` (`PreventAndAddCounters`, `PreventAndRemoveCounters`, `PreventAndMill`), `ReplacementEffect::<Variant>`, and `StaticAbility::<Variant>` / `StaticAbility::Continuous/<Modification>`.
   - Join with `oracle_rulings/*.jsonl` and `*.none.txt` (100% offline — no Scryfall download). Identify every primitive that has at least one sparse/zero-ruling target (`card in none` or `ruling_count <= 1`, a module constant) and at least one richer cousin (`ruling_count > 1`), and whose family has at most `--max-family N` cards (default `25`). Measured at `ed17ba7c21`: uncapped, the report is 70 families and 2,124 target lines, 1,159 of them from three families over 500 cards (`Continuous`, `ModifyPt`, `AddKeywords`); families of `<= 10` give 34 families and 66 targets.
   - Rank groups by signal: `DamageTransform` first, then `ReplacementEffect`, then `StaticAbility`, ordered by smallest family size first (sharpest cousin matches at the top). Print sparse targets (marked `none` or `<n> ruling(s)`) alongside cousin cards and their ruling summaries, plus `--set CODE`, `--primitive PREFIX`, `--max-family N`, and `--json` flags. Extract the `*.none.txt` loop out of `check` into one loader used by both modes.
2. Add comprehensive offline unit tests in `tests/infra/test_rulings_census.py` (including synthetic fixture tests for `*.none.txt` -> cousin ruling transfer, sparse `<= 1` transfer, `PreventWithSideEffect` cross-variant transfer, `--set`/`--primitive`/`--max-family`/`--json` filtering, a pin test that parses `managym/state/src/card.rs` and asserts the Python `PreventWithSideEffect` set equals the `Prevent*` variants in the true arm of `applies_when_unpreventable`, AND a real-catalog test verifying that `spm.anti_venom_horrifying_healer` and `vow.magma_pummeler` surface under `DamageTransform` with `m21.nine_lives` and `thb.polukranos_unchained` as cousins).
3. Update `managym/README.md` with concise usage docs for full-catalog `judge_qa_census.py mine/check` and `rulings_census.py --transfer` (as a card-batch step: `--transfer --set <set>`).

### Pass 4 — Full verification sweep

1. Run `cargo fmt --all -- --check` and targeted `cargo nextest` under `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3` on `rules_tests` (`judge_qa_ledger`, `external_scenarios_ledger`, `oracle_rulings_ledger`, `cr_citations`, `cr_614_replacement`) and all modified `managym-cards` test targets.
2. Run `uv run --extra dev python -m pytest tests/infra/test_judge_qa_census.py tests/infra/test_rulings_census.py tests/infra/test_external_census.py tests/infra/test_context_docs.py tests/infra/test_verify_plan.py -q`.
3. Run the three census commands (`judge_qa_census.py check`, `judge_qa_census.py mine --unmined`, `rulings_census.py --transfer`, `rulings_census.py` against local/live snapshot if appropriate, and `external_census.py`) and verify clean `git diff` / `git status`.

## Review targets

Set by the plan-pass concept review (`.lf/scratch/concept-review.html`); all unmet until code exists.

1. `scripts/judge_qa_census.py` has `required` and `candidate` and no `in_scope` or `playable`; every `required` question is a `candidate`; `check` passes on the real catalog with all 70 existing rows admitted.
2. `judge_qa_census.py mine --unmined --card "The One Ring"` prints only unmined questions linking that card; `mine` has no `--rule` or `--scope` flag.
3. A test fails when the Python `PreventWithSideEffect` set differs from the `Prevent*` variants in the true arm of `DamageTransform::applies_when_unpreventable` in `managym/state/src/card.rs`.
4. `rulings_census.py --transfer` with no filters prints only families of `<= 25` cards, still lists `spm.anti_venom_horrifying_healer`, `vow.magma_pummeler`, and `dsk.the_mindskinner` as targets with `m21.nine_lives` and `thb.polukranos_unchained` as cousins, and `*.none.txt` is parsed by one function.

## Deferred findings

For `ship-review`:

- **Neither new report gates anything (separate outcome, ~1 day).** 894 candidate questions stay unclassified with no ratchet, and a new zero-ruling card with a ruling-rich cousin passes CI. A count ratchet would fail unrelated card batches as the catalog grows. The narrower gate (a `*.none.txt` card in a small `DamageTransform`/`ReplacementEffect` family with a ruled cousin needs a recorded disposition) is a new ledger concept and needs its own decision.
- **`external_census.py` exits 1 on `main` (separate outcome, size unknown).** 280 missing / 17 stale per the plan; not re-measured in review. This Task claims only zero missing or stale rows in the XMage files it touches.
- **Note:** cousin rulings are mostly off-topic (7 of Polukranos's 10 are Escape rulings); a ruling hash that also appears outside the family could be dropped from the cousin list.
- **Note:** `--transfer` is a subcommand spelled as a flag (`--rulings`, `--dump-missing` mean nothing with it); left to keep the documented `rulings_census.py --set` invocation.
- **Note:** curated rows for XMage topic files outside `XMAGE_SUITES` are checked only for existing at the pin, so a partly classified file never reports its remaining methods.
