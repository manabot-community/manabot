# Plan: Retain chosen printed alternative costs for Baleful Mastery (`3ad94e`)

## Outcome & demo

- **Outcome:** A spell cast for its own printed unkeyworded alternative cost (`AlternativeCost::Pay`, CR 118.9, 601.2b) records `PlayKeyword::AlternativeCost` in the existing `spent.cast_with` channel, read at resolution via the existing `Condition::CastWithKeyword`, preserved on stack copies (CR 707.10), cleared on fresh casts (CR 400.7), and already projected to every consumer (`Observation`, `Experience`, `PolicyInput` in both `card_frames` layouts, `text_observation`, Academy) as `cast_with` without widening ordinary casts or moving unaffected digests. `stx.baleful_mastery` (`adfcdadd-ddda-477b-8e72-0cae2430fb63`, `stx#64`, Scryfall `35f1a6ba-e46f-44fb-93f4-fb883d677b36`) is authored with verified paper printing, rules fixtures, Oracle rulings, and Judge Q&A closure.
- **Baseline check on `main` (`08baaed1c5a3690f8e5426477c1358ee012ec316`):** Confirmed `stx.baleful_mastery` is absent from `managym/cards/data/stx.json`, `managym/cards/src/printings/stx.tsv`, and `managym/tests/fixtures/scryfall_cards/stx.jsonl`. `AlternativeCost::keyword()` returns `None` for `Pay`, so `Game::cast_keyword` records nothing for an unkeyworded printed alternative; `Toward::Alternative` is recorded only for `cast_nonmana` in `flow/play.rs` and stripped by `PaymentReceipt::without_mana` in `state/payment.rs`, so it cannot witness a mana-only own printed alternative or survive spell copying.
- **Concrete headless acceptance demo (Pass 1, bounded under both locks):**
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 cargo test --manifest-path managym/Cargo.toml -p managym-cards --test s_z --no-run && \
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 perl -e 'alarm 290; exec @ARGV' -- cargo test --manifest-path managym/Cargo.toml -p managym-cards --test s_z -- baleful_mastery
  ```
  Proves alternative vs normal cast, auto-settled vs prompted alternative, reduced/increased/equal actual mana spent, free cast / granted `SpellsHaveAlternative` / flashback exclusion, spell copy retention, fresh recast reset, all-targets-illegal fizzle, and both `Auto` and `Manual` payment modes.

## Host & execution discipline (carry in every pass)

- Run on `mini-heart` with `sccache` and one shared native build slot.
- Wrap every foreground native build, measurement, test, and extension rebuild with both locks and one Cargo job, releasing both between commands:
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 <cmd>
  ```
- Keep every test execution under 5 minutes. `mini-heart` runs macOS without GNU `timeout`: precompile targeted binaries with `cargo test --no-run` under both locks if needed, then place `perl -e 'alarm 290; exec @ARGV' --` immediately after the two `lockf` wrappers and `env CARGO_BUILD_JOBS=1`, right before the test command. Combine focused filters for the same binary into one bounded command and record matched checks.
- Run Python commands through `uv run` (or `uv run --no-sync` after rebuilding the checkout extension with `uv run python scripts/build_managym_extension.py` under both locks).
- Use the verified local Default Cards snapshot (quoted) for Scryfall printings/fixture refreshes: `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`. Rebuild the checkout extension first. Fetch newer data only if the snapshot lacks a required printing or ruling.
- Run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` from repo root after the last Rust edit before each push. Because this change appends a `managym-state` enum variant used across crates, run `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features` under both locks before the first push.
- Run `uv run --no-sync python scripts/judge_qa_census.py check` with the rebuilt checkout extension before publishing; `managym/tests/fixtures/judge_qa_index.json` article `3528#q10` (`["Baleful Mastery"]`) becomes in scope when `stx.baleful_mastery` is added and must be linked to a directed witness in `managym/tests/fixtures/judge_qa.jsonl`.
- Bounded fixtures only; no artificial load, no full training, no additional Tasks or workspaces. Preserve 0.4.x patch-clean compatibility, both `card_frames` layouts of the single graph policy input, exact legal offers, hidden information, deterministic replay, and unaffected digests.

## Source of truth & affected surfaces

> **Concept review (2026-12-19, plan stage):** the first draft stored the choice as `AnnouncedPrintedCost::Alternative` plus `Condition::AlternativeCostPaid` plus an `alternative_cost_paid` bool on five surfaces. That is a second spelling of a concept the engine already owns end to end: "the alternative cost this spell was cast for" is `PaymentReceipt.cast_with` (`spent.cast_keyword()`). This plan now extends that one channel. See `.lf/scratch/concept-review.html`.

### 1. Canonical cast/stack fact: `spent.cast_with` (`managym/state/src/{permission,payment}.rs`)

- **Chosen mechanism:** Append `PlayKeyword::AlternativeCost` after `Madness` (append-only; preserves `CatalogBin` discriminants and token ids). Doc: the spell was cast for its own printed "rather than pay this spell's mana cost" alternative, which has no keyword (CR 118.9).
- **Everything the outcome asks for is already true of this channel — verify, do not rebuild:**
  - Written once at CR 601.2i in `flow/play.rs` (`let keyword = self.cast_keyword(object, &cast); … receipt.cast_with(keyword)`), derived from `cast.alternative`, so it is independent of mana actually spent, reductions, taxes and how the alternative was chosen (prompted, auto-settled, forced).
  - Copies keep it: `PaymentReceipt::without_mana` preserves `cast_with` (CR 707.10); `flow/retarget.rs` clears only `Warp`/`Dash`.
  - Fresh casts start from an empty receipt (CR 400.7).
  - Read at resolution by the existing `Condition::CastWithKeyword(keyword)` (`flow/statics.rs`, `flow/layers.rs`), carried to permanents by `SpellEntry.cast_keyword`, to triggers by `trigger.spent.cast_with`.
  - Projected already: `Observation.cast_with` (string), `Experience.StackEntryView.cast_with`, `PolicyInput` `fact(TextTerm::CastWith, program(&keyword))` in `policy_input/runtime_facts.rs` (both `card_frames` layouts), `text_observation` "cast with …", Academy `stackProvenance()`.
- **Passed over:**
  - *`AnnouncedPrintedCost::Alternative` in `AnnouncedCost::Printed`*: every `AnnouncedPrintedCost` is an additional cost (CR 118.8) and `slot` indexes `additional_costs`; an alternative cost (CR 118.9) there needs four slot-namespace guards, a second copy of `cast.alternative` kept in sync at two choosing sites, a new `Condition`, and a new bool on five surfaces that `PolicyInput` would fold straight back into `TextTerm::CastWith`.
  - *`Condition::PaidToward(Toward::Alternative)`*: records only `cast_nonmana` contributions and is stripped on copies.
  - *A field on `SpellOnStack` / `CastChoices`*: widens every cast.
- **Do not touch** `AnnouncedCosts`, `AnnouncedPrintedCost`, `Condition`, `StackObjectData`, `protocol/experience-v1.schema.json`, `tests/public_api.json`, `managym/__init__.pyi`. If one of them seems to need an edit, the model here is wrong — stop and record why in `questions.md`.

### 2. Recording site (`managym/src/flow/play.rs`, one function)

- `Game::cast_keyword`: for `Some(CastAlternative::Cost(_))`, when the chosen entry is `AlternativeCost::Pay { .. }` **and is one of the spell's own printed alternatives** (`cast.spell(card).alternative_costs.contains(&chosen)` — `alternative_costs()` already deduplicates by value, so membership is the printed test), return `Some(PlayKeyword::AlternativeCost)`. Keep `AlternativeCost::keyword()` returning `None` for `Pay`, since it cannot see whether the entry is printed or a `StaticAbility::SpellsHaveAlternative` grant.
- Never recorded for: a granted `SpellsHaveAlternative` cost that is not also printed, `CastAlternative::{Free, Permission, Warp, FaceDown, Mana, PayCountersManaValue, TextSwap}`, or a normal cast. `cast.window_keyword` keeps its existing precedence.
- No new helper, no `alternative_cost_entries`, no change to `settle_alternative_costs` / `payable_alternative_branches` / `answer_alternative`.

### 3. Condition & descriptions

- No new `Condition`. Baleful Mastery reads `{"CastWithKeyword": "AlternativeCost"}`.
- Add the exhaustive-match arms the compiler asks for (precedent: Madness, `75b1a4d2c`): `PlayKeyword::note()` / `agent/ability_description.rs` ("its alternative cost"), `record_vocabulary.rs`, `cards/tests/cards/observability.rs`.
- Describe `Condition::CastWithKeyword(PlayKeyword::AlternativeCost)` as "its alternative cost was paid" rather than a keyword phrase.

### 4. Card definition (`managym/cards/data/stx.json`)

- Insert `stx.baleful_mastery` in sorted key order (between `stx.archmage_emeritus` and `stx.burrog_befuddler`):
  - `scryfall_id`: `"35f1a6ba-e46f-44fb-93f4-fb883d677b36"` (`stx#64`), `mana_cost`: `"{3}{B}"`, `types`: `["Instant"]`.
  - `alternative_costs`: `[{"Pay": {"cost": {"Mana": "{1}{B}"}}}]`.
  - `spell_effects` (in printed order per CR 608.2c; fizzles completely if target illegal per CR 608.2b):
    1. `{"effect": "If", "condition": {"CastWithKeyword": "AlternativeCost"}, "then": [{"effect": "DrawCards", "who": "EachOpponent", "count": 1}]}`
    2. `{"effect": "Move", "what": {"select": "Target", "zones": ["Battlefield"], "card_types_any": ["Creature", "Planeswalker"]}, "to": "Exile"}`

### 5. Consumer projections (same PR; wording only, no new fields)

- **`PolicyInput`:** nothing to wire — `runtime_facts.rs` emits `fact(TextTerm::CastWith, program(&keyword))` for any `spent.cast_keyword()`, and permanents via `entry.cast_keyword`. Tests must show it, not code.
- **`Observation` / `Experience` / schema / bindings:** nothing to add; `cast_with: "AlternativeCost"` rides the existing optional string.
- **`text_observation` (`manabot/semantic/text_observation.py`):** `_play_keyword_phrase("AlternativeCost")` → `"its alternative cost"` (today `.lower()` would print `alternativecost`).
- **Academy (`academy/ui/src/lib/board/view.ts`):** the generic branch already renders `alternative cost`; add the pair to the table test in `view.test.ts`.
- **Docs (drafted in `write-docs`):**
  - `docs/engine.md` (`### Spell costs`, `**Current state.**`, `**Stack objects.**`)
  - `managym/README.md` (`alternative_costs` and `cast_with` summary)
  - `docs/academy.md` (`On the stack` provenance badges)
- **Open doc/schema question from `write-docs`:** `managym/src/experience.rs` (lines 516, 937) and generated `protocol/experience-v1.schema.json` (lines 1194, 4003) — plus comments in `academy/ui/src/lib/types.ts` (246, 509), `managym/experience.py` (871), and `managym/src/agent/observation{,.rs,/permanent.rs}` — currently describe `cast_with` as *"The keyword whose alternative cost paid for the cast/spell"*. Because `AlternativeCost` is not a keyword, decide during Pass 2/3 whether to leave `protocol/experience-v1.schema.json` untouched (per Section 1) or reword those doc comments and regenerate the schema (no wire-shape change).

## Review targets

- [ ] `git diff --stat origin/main` shows no edit to `managym/state/src/stack_object.rs`, no new `Condition` variant, and no `alternative_cost_paid` anywhere (`git grep -n alternative_cost_paid` is empty).
- [ ] `Game::cast_keyword` is the only producer of `PlayKeyword::AlternativeCost` (`git grep -n "PlayKeyword::AlternativeCost" managym/src managym/state/src` shows one producer plus description/vocabulary arms).
- [ ] Directed test: a functioning `SpellsHaveAlternative` `{0}` grant taken on Baleful Mastery leaves `spent.cast_keyword() == None` and the opponent does not draw; a grant whose cost equals the printed `{1}{B}` is the printed entry and does record.
- [ ] Directed test: a copy of an alternative-cast Baleful Mastery has `spent.cast_keyword() == Some(AlternativeCost)` with no mana in its receipt, and its controller's opponent draws.
- [ ] Before/after scan recorded in the PR body: which shipped `AlternativeCost::Pay` cards now show `cast_with: "AlternativeCost"`, and that no conformance, Academy or replay fixture casts one of them (unaffected digests).

## Boundaries & security

- **Performance / allocation:** no struct grows; ordinary casts are untouched (`cast.alternative.is_none()` short-circuits before the printed check). An alternative cast's receipt was already allocated whenever it spent mana; a mana-free printed alternative (Force of Will's exile) now allocates one `PaymentReceipt` Arc for `cast_with` — measure nothing, note it.
- **Blast radius beyond Baleful Mastery:** every shipped card with a printed `AlternativeCost::Pay` now records `cast_with: "AlternativeCost"` on the stack, on the resulting permanent's `SpellEntry.cast_keyword`, and in `PolicyInput`. This is intended (it is public information the stack entry dropped), and it moves state digests only for games that take such a cast. Re-run the repo scan that showed no conformance or Academy fixture does.
- **Compatibility:** one appended `PlayKeyword` variant; `cast_with` is already a free string on every wire surface. The name `AlternativeCost` becomes a serialized token and catalog key on first release — see `questions.md` #1.
- **Security:** No auth, secrets, outbound network calls, or untrusted input paths; `lf security-review` is not required.

## What goes

- **Deletions:** None.
- **Exclusions:** Do not add other STX Mastery cards or Staples 13 cards; do not alter `PaymentReceipt::without_mana` or Web-Slinging's `Toward::Alternative` semantics; do not touch frozen worlds or unrelated conformance receipts. Folding Web-Slinging / Cleave / Overload (the other `keyword() == None` alternatives) into `cast_with` is a separate outcome — see Deferred findings.

## Deferred findings

- *Separate outcome (small):* `AlternativeCost::{WebSlinging, Cleave, Overload}` still retain their choice through `Toward::Alternative` and `SpellProfile::Swapped` rather than `cast_with`. Each has a working reader today; unify only when a card needs to ask.
- *Note:* `PlayKeyword` now has a member that is not a keyword (it already holds `Prepared`, `Foretold`, `Plot`). A rename to something like `CastWith` is a `0.5.0` wire/catalog break, not this Task.
- *Note:* "an opponent draws a card" lets the caster choose in multiplayer; `EachOpponent` is exact for two players only.

## Passes

### Pass 1 — `PlayKeyword::AlternativeCost`, `cast_keyword`, and `stx.baleful_mastery` rules witnesses
- Append the variant, add the printed-`Pay` arm in `Game::cast_keyword`, add description/vocabulary arms, add `stx.baleful_mastery`.
- Directed tests in `managym/cards/tests/cards/stx.rs` + unit tests beside `alternative_cost_tests` in `flow/play.rs`:
  - Alternative `{1}{B}` vs normal `{3}{B}` (creature & planeswalker targets, draw-before-exile order, MV=4 on stack).
  - Prompted alternative (with `{3}{B}` available) vs auto-settled alternative (with only `{1}{B}` available).
  - Reduced normal `{3}{B} -> {1}{B}` (no draw), reduced alternative `{1}{B} -> {B}` (draws), taxed alternative `{1}{B} -> {3}{B}` (draws).
  - Free cast grant (`NextSpellFree`), static `SpellsHaveAlternative` `{0}` grant, and Flashback permission (no draw; `cast_with` is `None` / `Flashback`).
  - Spell copy of alternative cast (both copy and original draw) vs spell copy of normal cast (neither draws).
  - Bounce/recast fresh cast resets choice (second cast for `{3}{B}` does not draw).
  - All targets illegal on resolution (CR 608.2b: fizzles, opponent does not draw).
  - Both payment modes (`ManaPayment::Auto` and `ManaPayment::Manual`).
  - An ordinary cast's stack JSON is byte-identical to `main` (empty receipt, `"kicked": false`).
- **Verify (under both locks + `CARGO_BUILD_JOBS=1` + `perl -e 'alarm 290; exec @ARGV' --` after `--no-run`):**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test s_z -- baleful_mastery`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib -- alternative_cost_tests record_vocabulary`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test observability -- every_effect_variant_reaches_the_learning_tokens`

### Pass 2 — Consumer evidence & snapshot/replay parity
- No projection code beyond `_play_keyword_phrase` and the Academy table test. Add tests covering:
  - Both `card_frames: false` and `card_frames: true` graph policy layouts distinguishing `{1}{B}` vs `{3}{B}` on the stack for both caster and opponent (a `TextTerm::CastWith` program present vs absent), plus `PolicyInput::admit()` and unchanged ordinary-cast facts.
  - `Observation` JSON: no `cast_with` on the normal cast, `"cast_with": "AlternativeCost"` on the alternative cast; `text_observation` phrase; Academy `view.test.ts`.
  - Cold snapshot/replay roundtrip of mid-stack alternative-cast Baleful Mastery plus unchanged `conformance_tests` and legacy snapshot tests.
- **Verify (under both locks + `CARGO_BUILD_JOBS=1` + bounded timeout):**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib -- policy_input::tests`
  - `cargo test --manifest-path managym/Cargo.toml --test conformance_tests --test match_state_hash_tests`
  - Rebuild extension (`uv run python scripts/build_managym_extension.py` under both locks), then `uv run --no-sync python -m pytest tests/semantic/test_text_observation.py tests/academy/test_academy_drift_gates.py -q` and Academy vitest on `view.test.ts`.

### Pass 3 — Catalog hygiene, rulings, Judge Q&A census, docs, and CI closure
- Canonicalize `stx.json` via `MANAGYM_CARDS_FORMAT=write cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog`.
- Rebuild checkout extension under both locks, then refresh printings and Scryfall fixture from `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`:
  - `uv run --no-sync python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  - `uv run --no-sync python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
- Author all Baleful Mastery Oracle rulings in `managym/tests/fixtures/oracle_rulings/stx.jsonl` (`uv run --no-project python scripts/rulings_census.py` -> 0 missing, 0 stale).
- Run `uv run --no-sync python scripts/judge_qa_census.py check` and link a directed test for `3528#q10` in `managym/tests/fixtures/judge_qa.jsonl`.
- Verify the pre-written docs (`docs/engine.md`, `managym/README.md`, `docs/academy.md`) match the implemented behavior and resolve the `cast_with` schema-description wording question above.
- Final verification gates (all native commands under both locks + `CARGO_BUILD_JOBS=1` + `perl -e 'alarm 290; exec @ARGV' --` for test runs):
  - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
  - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --lib printings::` and `--test catalog`
  - `cargo test --manifest-path managym/Cargo.toml --test rules_tests -- oracle_rulings mechanic_rulings cr_citations`
  - `uv run --no-sync python -m pytest tests/infra/test_check_scryfall.py tests/model/test_admission.py -q`
  - `uv run --no-sync python scripts/cards/coverage.py report --set cube-staples` (confirm `Baleful Mastery` Ready) and `uv run --no-project python scripts/card_tests.py`.
  - Bounded seeded QA covering both payment modes and bounded cost/allocation check on affected cast path.
