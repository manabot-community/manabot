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

## Pass 1 implementation findings
- Adding cast_with beside an inline PaymentCost failed the 272-byte AlternativeCost assertion in flow/game.rs. Pay now shares its immutable cost by Arc and keeps the same JSON with cast_with omitted when unset.
- If the shared build queue has an inverted lock holder, use lockf -t 45 on the inner lock. Keep both locks and one Cargo job.
