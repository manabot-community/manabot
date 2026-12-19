# Plan: Retain chosen printed alternative costs for Baleful Mastery (`3ad94e`)

## Outcome & demo

- **Outcome:** A spell cast for its marked printed unkeyworded alternative cost (`AlternativeCost::Pay`, CR 118.9, 601.2b) records `PlayKeyword::AlternativeCost` in the existing `spent.cast_with` channel, read at resolution via the existing `Condition::CastWithKeyword`, preserved on stack copies (CR 707.10), cleared on fresh casts (CR 400.7), and already projected to every consumer (`Observation`, `Experience`, `PolicyInput` in both `card_frames` layouts, `text_observation`, Academy) as `cast_with` without widening ordinary casts or moving unaffected digests. `stx.baleful_mastery` (`adfcdadd-ddda-477b-8e72-0cae2430fb63`, `stx#64`, Scryfall `35f1a6ba-e46f-44fb-93f4-fb883d677b36`) is authored with verified paper printing, rules fixtures, Oracle rulings, and Judge Q&A closure.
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

## Updated design and review targets

Steer bea67396 supersedes blanket recording. The original membership test cannot distinguish an equally priced grant from the printed entry and would change 17 prior cards. Use optional `AlternativeCost::Pay.cast_with: Option<PlayKeyword>`, omitted for existing definitions. Only Baleful Mastery opts in with `"AlternativeCost"`. Derived equality keeps equally priced routes separate. Existing `AlternativeCost::keyword()` feeds Game::cast_keyword and all receipt, copy and projection paths. No additional stack fields, bools, Condition or API changes.

- Verify an equally priced untagged grant leaves the receipt unmarked while the tagged choice draws. Check exact old Force receipt and legacy serialization.
- Verify both policy layouts, snapshot compatibility and public projections. No changes to frozen artifacts. See .lf/scratch/printed-pay-scan.md.
- Review wording for cast_with (schema descriptions still say keyword). Keep wire shape. Academy view.test.ts should exercise generic badge, manabot/semantic/text_observation.py needs "its alternative cost".
- Two-player EachOpponent represents an opponent here.

## Passes

Pass 1 — 2a0692e52. All five s_z baleful_mastery witnesses and a_c Force of Will exact receipt parity passed, plus focused rustfmt. See findings below. Carry ordinary serialized stack parity into Pass 2. Engine vocabulary and observability filters deferred to CI.

Pass 2 — 25ab62f12. Both graph layouts and viewers, historical JSON, cross-catalog digest, Academy badge and drift, frozen Emrakul replays and live Baleful cold replay passed. Scenario injection breaks replay journaling, so play from opening hands. Debug checkout extension installed. Defer printed-face conformance until fixture refresh, plus match_state_hash_tests and broader CI.

Pass 3 — cc49c904b and f7a5b8e32. Schema wording, canonical card, paper printing, face and five rulings complete. Ten focused Rust tests, printed-face pytest, fmt, Ruff, both censuses and cube-staples --members --bulk (tested and verified) passed. Use PYTHONPATH="$PWD" for refresh_card_fixture.py. Defer both-mode seeded QA, cost measurement, match_state_hash_tests, admission, printing suite and all-target clippy to QA/pre-push and CI.

## Pass 1 implementation findings
- Adding cast_with beside an inline PaymentCost failed the 272-byte AlternativeCost assertion in flow/game.rs. Pay now shares its immutable cost by Arc and keeps the same JSON with cast_with omitted when unset.
- If the shared build queue has an inverted lock holder, use lockf -t 45 on the inner lock. Keep both locks and one Cargo job.
Plan correction — scripts/judge_qa_census.py in_scope restricts ordinary columns to fdn/tla/fra/hob. 3528 is neither a quiz nor Foundations. The proposed 3528#q10 ledger row was rejected as stale and removed. Its multiplayer choice cannot be exercised in two-player play.

## Concept review (built, decision pass 1) — advance

All four review targets above are met by tests on the branch (stx.rs `baleful_mastery` module, all.rs Force of Will receipt, policy_input/tests.rs both viewers, test_text_observation.py replay). Read, not rerun, in the review step.

## Deferred findings

- Marker type: `AlternativeCost::Pay.cast_with: Option<PlayKeyword>` parses 23 values; only `AlternativeCost` is meaningful and nothing validates it. A unit-valued marker would be exact. Choose before the first 0.4.x release that ships the key; afterwards narrowing waits for 0.5.0. See questions.md #6.
- Wording: `play_keyword_words(AlternativeCost)` returns "its alternative cost", so the `cast_with` predicate arm (ability_description.rs ~2212) would read "cast for its its alternative cost cost" and the play-permission header (static_ability.rs ~770) "Its alternative cost:". Unreachable today. Returning "alternative" fixes both and removes the special condition arm; recheck execution note text.
- 17 unmarked printed Pay cards do not record their choice (steer bea67396, digest stability). Close at 0.5.0 by recording every own printed Pay and deleting the marker and the special offer label.
- `{"PaidToward": "Alternative"}` (spm) and `{"CastWithKeyword": "AlternativeCost"}` both ask whether an alternative cost was paid; Web-Slinging, Cleave and Overload record no keyword. Separate small outcome when a card needs to ask across them.

## Compress handoff — 11b631af1

Reused pay_or_decline in three witnesses and linked the card definition from the engine guide. Only docs and test code changed. Reused the checkout extension from catalog verification. Both locks, one job, separate builds, alarms after acquisition. Logs in .lf/scratch/compress-*.log.

Passed on 11b631af1: s_z baleful_mastery 5, conformance_tests 6, printings:: 4, catalog 62, observability 116, rules_tests 6 (oracle_rulings 1, mechanic_rulings 2, cr_citations 3), engine state_edit 29. Python Scryfall and coverage audit 87, labels/every_observed_field 20, input readings 5. Coverage report no problems (no batch.tsv, assigned identity verified in Pass 3). Judge census zero missing/stale. STX snapshot 2026-12-19T10:00:32.287+00:00, 75 tested, 0 ignored, 5 existing needs on other cards, 33 out-of-scope, zero missing/stale. Baleful Mastery 4 tested and multiplayer out of scope. No Python edit API changes. git diff --check passed.
