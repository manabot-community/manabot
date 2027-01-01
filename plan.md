# Plan: Catalog Oracle-text vs AST phrasing lints in `definitions.rs` (Ring 3)

## Outcome & demo

CI (`managym-cards --test catalog`, `definitions::*`) cross-checks every authored face's own `PrintedCharacteristics::text_box` (front faces, back faces, split halves, Adventure/Omen/Prepare insets, tokens, emblems, and meld results) against that face's AST for four high-signal MTG phrasing-vs-AST classes. `text_box` *is* the Oracle text: `managym/tests/conformance_tests.rs` (`check_face`) already fails CI when `normalize_text(text_box) != normalize_text(oracle_text)` for every face with a Scryfall printing, so the lints read one field on the definition and never open the Scryfall fixture:

1. **CR 615.12 damage prevention (`ModifyDamage`):** `"prevent that damage"` + side effect without `"prevented this way"` requires `applies_when_unpreventable() == true`; `"prevented this way"` and pure prevention require `applies_when_unpreventable() == false`; non-prevention damage replacements (`"instead"` / `"double all damage"`, without `"prevent"`) require `applies_when_unpreventable() == true`.
2. **Replacement vs trigger (`if ... would ... instead`):** non-prevention `"if ... would ... instead"` clauses map to an AST replacement construct (`ReplacementEffect`, `LeaveStackReplacement` on `CastWindow`/`PlayTerms`, or `Modification::ExileLibraryInsteadOfPayLife`), not solely a `TriggeredAbility`.
3. **Targeting vs non-targeting (`"target"` vs `"choose"`):** faces with targeting `"target"` (outside quoted granted abilities and non-targeting idioms like `"becomes the target"`, `"can't be the target"`, `"that targets"`, `"new targets"`) must carry a `TargetSpec` or `BoundController::TargetPlayer`; faces without `"target"` (and without inherently targeting keywords like Aura/Equip/Bestow/Modular/Backup/Mentor/Earthbend/etc.), including non-targeting `"choose"` faces, must carry neither.
4. **Scope & batch cardinality (`"another"`/`"other"`, `"one or more"`):**
   - Per-trigger `"when/whenever ... another"`, static/entry `"Other <permanents>"`, `"another/other target"`, and `"Sacrifice/Tap/Exile another"` clauses must carry AST self-exclusion or target distinctness (`another: true`, `Except::This`, `SourceRelation::Other`, `EntryScope::Matching`, or `TargetRelation::{DistinctFromEarlier, OtherThanHost, OtherThanTriggering}`).
   - `"Whenever ... one or more ..."` triggers over batchable events (`EntersTheBattlefield`, `Dies`, `LeavesTheBattlefield`, `Sacrificed`, `Attacks`, `AttacksUnblocked`, `Discards`, `BecomesTapped`, `BecomesUntapped`, `PutIntoGraveyard`, `LeavesGraveyard`, `DealsCombatDamage`, `DealsDamage`, `IsDealtDamage`) must use `Per::Batch` (excluding counter-count phrases on `PutsCountersOn`, color/property phrases, and inherently-batch `PutIntoExile`/`PutIntoLibrary`).

Catalog findings from probing all 7,968 printed faces are fixed in the same change. Two are rules bugs:
- `tmt.paramecia_coloniex` (`managym/cards/data/tmt.json`): `"When you do, put target creature card from your graveyard on top of your library"` was authored as inline non-targeting `SelectObjects` instead of `Effect::WhenYouDo` + `TargetClause`.
- `fra.master_of_barbs` (`managym/cards/data/fra.json`): `"Whenever one or more opponents are dealt noncombat damage"` omitted `per: "Batch"` on `DealsDamage`.

Four are a second spelling, not a behavior bug:
- `vow.anje_maid_of_dishonor`, `vow.blood_hypnotist`, `vow.crawling_infestation`, `vow.welcoming_vampire` (`managym/cards/data/vow.json`) spell `"one or more ... triggers only once each turn"` as `OnceEachTurn` + `Per::Object`. That plays the same as `Per::Batch` (the `crawling_infestation` note says so on purpose), but 18 other cards spell the same sentence `OnceEachTurn` + `per: "Batch"`. Move the four to `per: "Batch"` so "one or more" has one spelling and Rule 4 needs no `OnceEachTurn` exemption. Expect no behavior change; the directed `vow` tests must pass unmodified. If any needs editing, stop and take the fallback in `.lf/scratch/questions.md` #2 instead.

**Headless acceptance check (demo):**

```sh
(cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 \
  perl -e 'alarm 285; exec @ARGV' -- \
  cargo nextest run --profile ci --ignore-default-filter --test-threads 2 \
  -p managym-cards --test catalog --test tmt --test fra --test vow \
  -E 'binary(=catalog) & test(/^definitions::/) | test(paramecia_coloniex) | test(master_of_barbs) | test(anje_) | test(blood_hypnotist) | test(crawling_infestation) | test(welcoming_vampire)')
```

Passes with 0 failures, covering both whole-catalog lints (every authored face, 0 allowlist entries needed) and synthetic negative unit tests for every lint rule, plus `cargo fmt --all -- --check` and `uv run --no-project python scripts/card_tests.py`.

## Noun inventory

| Noun | Disposition | Notes |
|---|---|---|
| `ScryfallPrinting` / `ScryfallFace` (second fixture loader in `definitions.rs`) | **deleted / not added** | `conformance_tests.rs` already owns the fixture loader, the token-name exceptions, and the face pairing, and pins `text_box` to Oracle text. A second loader would re-derive that pairing and would not be selected by `scripts/verify_plan.py` when a fixture row changes (fixture edits route only to `conformance_tests`). |
| `OracleFace<'a>` | **collapsed** into `&PrintedCharacteristics` | Text and AST live on the same value, so a lint is `fn(&PrintedCharacteristics) -> Vec<String>` — the shape `silent_fields`, `misplaced_value_reads`, and `unsupported_cost_modifications` already have. The only new iteration is `printed_faces()`: `authored_definitions()` expanded so each *text box* is yielded once (split halves via `split_halves()` instead of the joined `left // right` card; Adventure/Omen/Prepare insets via `InsetSpell::characteristics()`; `Prototype`/`Cleave`/`Overload`/`Bestow` share the host text and are not yielded). |
| `oracle_lints` inline module in `definitions.rs` | **survives** (test-local) | Houses the pure-Rust text normalizer (`strip_parentheticals`, `strip_quotes`, ASCII word/phrase helpers), the four `Vec<String>` lint functions taking `&PrintedCharacteristics`, whole-catalog tests, and synthetic negative tests. Keeps `scripts/card_tests.py` happy (no new `tests/cards/*.rs` file). |
| `ALLOWLIST` (if any entry is needed) | **collapsed / absent** | Probes show 0 entries needed after fixing the 6 catalog cards above. If an unforeseen token/meld/split-half edge case requires an exception during implementation, add a typed `&[(&str, &str)]` table with an explicit staleness assertion so dead entries fail CI. |
| `regex` crate dependency | **deleted / not added** | Pure-Rust ASCII word-boundary and phrase helpers match `conformance_tests.rs`, add zero compile cost, and leave `Cargo.toml`/`Cargo.lock` unchanged. |
| `OnceEachTurn` + `Per::Object` as a spelling of "one or more ... once each turn" | **collapsed** into `OnceEachTurn` + `Per::Batch` | Same play, two spellings (4 cards vs 18). The `vow.crawling_infestation` note that justifies the old spelling goes with it. |

No production AST, wire schema, replay format, or public API types change.

## Source of truth & affected surfaces

- **Canonical Oracle text:** `PrintedCharacteristics::text_box`. Its equality with Scryfall `oracle_text` (modulo reminder text and whitespace) is owned by `managym/tests/conformance_tests.rs`; this change neither reads the fixture nor touches that test.
- **Canonical ASTs:** `managym_cards::{catalog, token_catalog, emblem_catalog, managym_card_sets}` compiled from `managym/cards/data/*.json`, inspected via `managym_state::walk::{Visitor, Walk}` (never `serde_json::to_value`).
- **One text box, one AST:** each lint must compare a text box with exactly the AST that text describes. The host face's walk must not count nodes under its `inset` or `back_face` (they are linted as their own faces), and a split card is linted per half.
- **Absent / error states:**
  - A face with an empty `text_box` yields no clauses and passes trivially; assert the whole-catalog tests saw more than a floor of faces with non-empty text so a broken iterator cannot pass on zero.
  - Tokens without a Scryfall printing and emblems are linted too: their `text_box` is what players read, even though no fixture verifies it. The 7,968-face probe covered printed faces only, so expect a re-probe; fix the card or its text rather than adding an allowlist entry.
- **Affected files:**
  - `managym/cards/tests/cards/definitions.rs` — add the `printed_faces()` iterator, 4 phrasing-vs-AST lint helpers, whole-catalog lint tests, and synthetic negative unit tests.
  - `managym/cards/data/tmt.json` & `managym/cards/tests/cards/tmt.rs` — fix `tmt.paramecia_coloniex` to use `Effect::WhenYouDo` + `TargetClause` and add a directed test exercising its reflexive targeted dies trigger (including target legality/stack response).
  - `managym/cards/data/fra.json` & `managym/cards/tests/cards/fra.rs` — set `per: "Batch"` on `fra.master_of_barbs` and add a directed test verifying simultaneous noncombat damage from two sources triggers it only once.
  - `managym/cards/data/vow.json` — set `per: "Batch"` on `vow.anje_maid_of_dishonor`, `vow.blood_hypnotist`, `vow.crawling_infestation`, and `vow.welcoming_vampire` (and remove the stale `Per::Object` note on `vow.crawling_infestation`).
  - `managym/cards/tests/cards/README.md` — document the `definitions::oracle_*` phrasing lints (command, scope, all four rules, and troubleshooting) under `## Oracle-text phrasing lints`.
  - `docs/engine.md` — add the Oracle-text phrasing lints bullet to `Catalog invariants (--test catalog)` under `## Cards as programs`.

## Boundaries & security

- **Runtime & memory:** No fixture I/O. `Walk` across every authored face plus string scans of `text_box` is well under a second in debug mode.
- **Compatibility & budgets:** No `managym-state`, `managym-engine`, replay hash, `card_frames`, or public API changes. None of the 6 edited cards appear in Academy fixtures or replay receipts. Respelling the 4 `vow` triggers as `Per::Batch` moves their trigger subscription from `CardMoved`/`PermanentSacrificed` to `Simultaneous`; verify `managym/cards/tests/cards/vow.rs` and `bench_states` (`blood-listeners`, `survey-selection`, `swarm-attack`) remain healthy.
- **Security review:** Not needed (`lf security-review` skipped) — offline test-only lints over checked-in JSON fixtures and static card data; no auth, secrets, network I/O, or untrusted runtime input.

## What goes

- `vow.crawling_infestation`'s outdated `notes` entry in `managym/cards/data/vow.json` (the `Per::Object` spelling it explains is gone).
- `tmt.paramecia_coloniex`'s non-targeting `SelectObjects` dies branch in `managym/cards/data/tmt.json` (replaced by `Effect::WhenYouDo` + `TargetClause`).
- **Exclusions:**
  - Do not add a `regex` dependency to `managym/cards/Cargo.toml`.
  - Do not touch `managym/tests/conformance_tests.rs` or `managym/state/` or `managym/src/`.
  - Do not add a new `managym/cards/tests/cards/*.rs` file (would violate `scripts/card_tests.py` ownership checks).

## Passes

### Pass 1 — Catalog phrasing lints & synthetic negative tests (proves the plan)

Implement the `printed_faces()` iterator, pure-Rust phrasing helpers, all four lint checkers (`Walk`/`Visitor`-based), their whole-catalog tests, and synthetic negative unit tests in `managym/cards/tests/cards/definitions.rs`:

1. **Rule 1 (`oracle_damage_prevention_matches_modify_damage`):** Walk `ReplacementEffect::ModifyDamage { transform, .. }`. Classify damage/prevention clauses in `text_box` with reminder text stripped ("stripped text" below):
   - `"prevent that damage"` + additional side-effect clause (`"and "` after `"prevent that damage"` in the same sentence, without `"prevented this way"`) -> require `transform.applies_when_unpreventable()`.
   - `"prevented this way"` -> require `!transform.applies_when_unpreventable()`.
   - Pure prevention (`"prevent"` in the damage clause, neither `"and "` side effect nor `"instead"`) -> require `!transform.applies_when_unpreventable()`.
   - Non-prevention damage replacement (`"instead"` or `"double all damage"`, no `"prevent"`) -> require `transform.applies_when_unpreventable()`.
2. **Rule 2 (`oracle_instead_clauses_use_replacements_not_triggers`):** Detect non-prevention `"if ... would ... instead"` clauses in stripped unquoted Oracle text (same sentence/line):
   - Require the face's AST to contain a replacement construct (`ReplacementEffect`, `LeaveStackReplacement` != `None` in `CastWindow`/`PlayTerms`, or `Modification::ExileLibraryInsteadOfPayLife`).
3. **Rule 3 (`oracle_targeting_matches_target_specs`):** Walk `TargetSpec` and `BoundController::TargetPlayer`:
   - If stripped unquoted Oracle text has `"target"` outside non-targeting idioms (`becomes the target`, `become the target`, `can't be the target`, `cannot be the target`, `that targets`, `that target`, `change the target`, `change a target`, `new targets`, `new target`, `only target`, `same target`, `targets only`, `target only`, `single target`, `legal target`, `could target`, `target of`, `targeting`, `was targeted`, `is targeted`, `are targeted`, `spells that target`, `abilities that target`), require at least one `TargetSpec` or `BoundController::TargetPlayer` in the AST.
   - If stripped Oracle text has NO `"target"` word and no inherently targeting subtype/keyword (`Aura`, `Equipment`, `Enchant`, `Equip`, `Bestow`, `Reconfigure`, `Modular`, `Backup`, `Mentor`, `Earthbend`, `Airbend`, `Support`, `Mutate`, `Fortify`, `Soulbond`, `Haunt`, `Reinforce`, `Scavenge`, `Outlast`, `Bolster`, `Partner with`) — covering `"choose"`-without-`"target"` — require ZERO `TargetSpec` and ZERO `BoundController::TargetPlayer` in the AST.
4. **Rule 4 (`oracle_another_and_one_or_more_match_ast_scope`):**
   - Self-exclusion (`"another"`/`"other"`):
     - Per-trigger count: lines matching `when/whenever [... and/or] another` in stripped unquoted text <= count of `TriggeredAbility` conditions containing self-exclusion (`another: true`, `Except::This`, `SourceRelation::Other`).
     - Static/entry `"Other <permanents>"` lines -> AST statics/replacements carry self-exclusion (`StaticScope::Matching { another: true, .. }`, `EntryScope::Matching { .. }`, `Except::This`, `SourceRelation::Other`).
     - `"another [up to N] target"` / `"up to N other target"` -> AST carries self-exclusion or `TargetRelation::{DistinctFromEarlier, OtherThanHost, OtherThanTriggering}`.
     - `"Sacrifice/Tap/Exile another"` -> AST carries self-exclusion (`another: true`, `Except::This`, `SourceRelation::Other`).
   - Batch cardinality (`"one or more"`):
     - Stripped unquoted trigger lines with `whenever [player verb] [... and/or] one or more` (excluding counter-count `"one or more ... counters"` on `PutsCountersOn`, `"one or more colors"`, `"with one or more"`, `"targets one or more"`, and faces whose matching trigger is inherently-batch `PutIntoExile`/`PutIntoLibrary`) require at least one batchable `TriggerCondition` with `per: Per::Batch`.
5. Synthetic negative unit tests for each of the four rules verifying that a crafted `PrintedCharacteristics` whose `text_box` disagrees with its AST produces a failure, and that a host face is not blamed for (or excused by) nodes under its inset or back face.

Run `cargo nextest` on `definitions::` first to confirm the 6 expected catalog failures, and see what unprinted tokens, emblems, split halves, and insets add.

### Pass 2 — Fix uncovered catalog bugs & add directed card tests

1. Fix `tmt.paramecia_coloniex` in `managym/cards/data/tmt.json` to wrap the `"When you do, ..."` graveyard-to-top-of-library effect in `Effect::WhenYouDo` with a `TargetClause` targeting a creature card in your graveyard; add a directed test in `managym/cards/tests/cards/tmt.rs` verifying the reflexive trigger goes on the stack, chooses a legal graveyard creature target, and can be responded to.
2. Fix `fra.master_of_barbs` in `managym/cards/data/fra.json` to set `"per": "Batch"` on `DealsDamage`; add a directed test in `managym/cards/tests/cards/fra.rs` verifying simultaneous noncombat damage from two sources triggers `Master of Barbs` only once (+1/+0, not +2/+0).
3. Respell `vow.anje_maid_of_dishonor`, `vow.blood_hypnotist`, `vow.crawling_infestation`, and `vow.welcoming_vampire` in `managym/cards/data/vow.json` to set `"per": "Batch"` (and drop the stale `Per::Object` note on `vow.crawling_infestation`).
4. Canonicalize JSON formatting with `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog`.

### Pass 3 — Full validation & hygiene

Run under `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3` (releasing between commands, bounded by `perl -e 'alarm 285; exec @ARGV' --`):
1. `cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-cards --test catalog --test tmt --test fra --test vow`
2. `cargo nextest run --profile ci --ignore-default-filter --test-threads 2 --test conformance_tests` (confirm Oracle text/keywords conformance remains green)
3. `cargo fmt --all -- --check`
4. `uv run --no-project python scripts/card_tests.py`
5. Smoke-check `bench_states` (`--test` on `bench_states`) if `vow.json` changed `Crawling Infestation` / `Blood Hypnotist` / `Welcoming Vampire` subscriptions.

## Deferred findings

For `ship-review`; none blocks the outcome.

- **Idiom and keyword tables are hand-grown.** Rule 3's non-targeting idioms and inherently-targeting keywords, and Rule 4's batchable events, are string tables in a test. Each new keyword that targets without printing "target" needs a row. Acceptable while the tables are the only place the fact lives; if the engine later needs "does this keyword target" as a rules fact, derive the table from that type instead. Separate outcome, small.
- **Rule 2 no longer checks for a stand-in trigger.** The dropped half ("no `TriggeredAbility` when the text has no trigger words") is a different lint — triggers without trigger text — and needed a trigger-keyword list of its own. A face with a non-prevention `instead` clause and no replacement construct already fails. Note, not a fix.
- **Face-level presence is coarse.** Rules 3 and 4 ask "does this face have at least one" rather than matching clause to ability, so a face with two "target" sentences and one `TargetSpec` passes. Tightening to per-ability counts is more behavior, not review. Note.
- **Unverified text boxes.** Emblems and tokens without a Scryfall printing are linted on authored text nothing cross-checks. Closing that is a conformance-test outcome, not this one.

## Pass 1 status (implement)
Pass 1 code written, rustfmt-clean, **never compiled or run**: `mod oracle_lints` + `oracle_text_phrasing_matches_the_ast` + `oracle_lints_reject_text_that_disagrees_with_the_ast` at the end of `managym/cards/tests/cards/definitions.rs`. Compile was blocked ~30 min waiting on `/tmp/manabot-local-native.lock` held by other Work. Next: run `cargo test -p managym-cards --test catalog oracle_` (lockf), fix compile errors (Visitor `variant` owner/variant strings and `TargetSpec` import path are guesses), triage catalog failures (expect the 6 in Pass 2 plus heuristic false positives to tune in the tables), then Pass 2 and 3.
