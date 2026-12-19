# Plan: Retain chosen printed alternative costs for Baleful Mastery (`3ad94e`)

## Outcome & demo

- **Outcome:** Spells retain whether one of their own printed `AlternativeCost::Pay` costs was chosen during casting (CR 118.9, 601.2b), read at resolution via `Condition::AlternativeCostPaid`, preserved on stack copies (CR 707.10), cleared on fresh casts (CR 400.7), and projected to every consumer (`Observation`, `Experience`, `PolicyInput` in both `card_frames` layouts, `text_observation`, and Academy) without widening ordinary casts or moving unaffected digests. `stx.baleful_mastery` (`adfcdadd-ddda-477b-8e72-0cae2430fb63`, `stx#64`, Scryfall `35f1a6ba-e46f-44fb-93f4-fb883d677b36`) is authored with verified paper printing, rules fixtures, Oracle rulings, and Judge Q&A closure.
- **Baseline check on `main` (`08baaed1c5a3690f8e5426477c1358ee012ec316`):** Confirmed `stx.baleful_mastery` is absent from `managym/cards/data/stx.json`, `managym/cards/src/printings/stx.tsv`, and `managym/tests/fixtures/scryfall_cards/stx.jsonl`. `AnnouncedPrintedCost` has no `Alternative` variant and `Condition` has no `AlternativeCostPaid` variant; `Toward::Alternative` is recorded only for `cast_nonmana` in `flow/play.rs` and stripped by `PaymentReceipt::without_mana` in `state/payment.rs`, so it cannot witness a mana-only own printed alternative or survive spell copying.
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
- Run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` from repo root after the last Rust edit before each push. Because this change adds variants/fields to `managym-state` / `managym` enums and structs used across crates, run `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features` under both locks before the first push.
- Run `uv run --no-sync python scripts/judge_qa_census.py check` with the rebuilt checkout extension before publishing; `managym/tests/fixtures/judge_qa_index.json` article `3528#q10` (`["Baleful Mastery"]`) becomes in scope when `stx.baleful_mastery` is added and must be linked to a directed witness in `managym/tests/fixtures/judge_qa.jsonl`.
- Bounded fixtures only; no artificial load, no full training, no additional Tasks or workspaces. Preserve 0.4.x patch-clean compatibility, both `card_frames` layouts of the single graph policy input, exact legal offers, hidden information, deterministic replay, and unaffected digests.

## Source of truth & affected surfaces

### 1. Canonical cast/stack fact: `AnnouncedCosts` (`managym/state/src/stack_object.rs`)

- **Chosen mechanism:** Append `AnnouncedPrintedCost::Alternative` to `AnnouncedPrintedCost` (preserving all existing enum discriminants) and store it via existing `AnnouncedCost::Printed { slot, kind: AnnouncedPrintedCost::Alternative, count: 1 }` through two focused methods:
  - `AnnouncedCosts::record_alternative(&mut self, slot: usize)`
  - `AnnouncedCosts::was_alternative_paid(&self) -> bool`
- **Passed over:**
  - *Reusing `Condition::PaidToward(Toward::Alternative)`*: only records `cast_nonmana` contributions and is intentionally stripped on copies by `PaymentReceipt::without_mana` (for Web-Slinging, CR 702.188a). Fails both mana-only printed alternatives and spell copies.
  - *Adding a `bool` or `Option<usize>` field on `SpellOnStack` / `CastChoices`*: widens every ordinary cast and duplicates the existing `AnnouncedCosts` copy/LKI/entry plumbing.
  - *Recording for all printed `AlternativeCost` variants (Evoke/Dash/Sneak/WebSlinging/Cleave/Overload/etc.)*: keyword alternatives already use `spent.cast_with(PlayKeyword)` or `SpellProfile::Swapped` or `Toward::Alternative`, and recording them in `announced_costs` would needlessly alter their stack JSON payloads. Scoping strictly to the spell's own printed `AlternativeCost::Pay { .. }` preserves every other alternative cast's payload.
- **Slot-namespace isolation (critical invariant):** Existing `AnnouncedCost::Printed` callers assume `slot` indexes `spell.additional_costs`. With `AnnouncedPrintedCost::Alternative`, `slot` indexes `spell.alternative_costs`, so guard all four existing sites so a card with both `alternative_costs[0]` and `additional_costs[0]` never collides:
  1. `AnnouncedCosts::printed_payments`: filter `kind != AnnouncedPrintedCost::Alternative`.
  2. `AnnouncedCosts::has_printed_slot`: filter `kind != AnnouncedPrintedCost::Alternative`.
  3. `AnnouncedCosts::record`: match `AnnouncedPrintedCost::Alternative` independently of `additional_costs` slots (replacing any prior `Alternative` entry, per CR 118.9a).
  4. `managym/src/flow/play.rs` (`unpriced_spell_cost_with`): check `kind == AnnouncedPrintedCost::Replicate` before indexing `card_ref.additional_costs.get(slot)`.
- **Inherited properties (zero extra plumbing):**
  - `AnnouncedCosts::has_optional_additional_cost()` excludes `Alternative` -> `kicked` stays `false`.
  - `AnnouncedCosts::for_copy()` already preserves all `AnnouncedCost::Printed { .. }` -> stack copies (`zones.rs`, `resolution.rs`, `retarget.rs`, `triggers.rs`) keep `Alternative` automatically (CR 707.10).
  - `SpellOnStack`, `SpellLki`, `EffectFrame`, `SpellEntry`, and `CastChoices` already carry `announced_costs`; fresh casts start with `CastChoices::default()` (`AnnouncedCosts::NONE`), clearing the choice across zone changes (CR 400.7).
  - Ordinary casts keep `AnnouncedCosts::NONE` (`size_of::<AnnouncedCosts>() == 8`, zero heap allocation, serializes `"kicked": false` — byte-identical legacy payload).

### 2. Recording site (`managym/src/flow/play.rs`)

- Introduce `Game::alternative_cost_entries(&self, object, cast) -> Vec<(Option<usize>, AlternativeCost)>` tagging each entry from `spell.alternative_costs` with `Some(printed_slot)` and each functioning `StaticAbility::SpellsHaveAlternative` grant with `None` (keeping `alternative_costs()` as a thin view over it).
- Share one helper `choose_alternative_entry(cast, index, printed_slot, cost) -> Option<CastChoices>` between:
  - prompted choice (`cast_cost_choice_action` -> `CastChoiceStep::Alternative(index)` when `pay == true`), and
  - auto-settled choice (`payable_alternative_branches` -> `settle_alternative_costs` returning `SettledChoice::Fixed(first)` when only the alternative is payable).
- Record `chosen.announced_costs.record_alternative(slot)` iff `(Some(slot), AlternativeCost::Pay { .. })`. Static `SpellsHaveAlternative` grants (`None`), `CastAlternative::Free`, `CastAlternative::Permission`, `CastAlternative::Warp`, `CastAlternative::FaceDown`, `CastAlternative::Mana`, `CastAlternative::TextSwap`, and normal casts (`None`) never record it.

### 3. Condition & evaluation (`managym/state/src/ability.rs`, `managym/src/flow/{statics,layers}.rs`)

- Append `Condition::AlternativeCostPaid` at the end of `Condition` (preserving existing `CatalogBin` discriminants):
  - `Condition::reads`: `ContextRead::SourceCastPayment` (same as `Kicked`/`Bargained`/`OffspringPaid`).
  - `Condition::needs`: `ValueNeeds::SOURCE`.
- Evaluate in `flow/statics.rs` (`announced_costs().is_some_and(|costs| costs.was_alternative_paid())`) and `flow/layers.rs` (`spell.is_some_and(|spell| spell.announced_costs.was_alternative_paid())` plus layer-condition dependency match arm).
- Register in `agent/ability_description.rs` (`"its alternative cost was paid"`), `agent/record_vocabulary.rs` (both `AnnouncedPrintedCost::Alternative` in `CastChoices` witness and `Condition::AlternativeCostPaid`), and `cards/tests/cards/observability.rs`.

### 4. Card definition (`managym/cards/data/stx.json`)

- Insert `stx.baleful_mastery` in sorted key order (between `stx.archmage_emeritus` and `stx.burrog_befuddler`):
  - `scryfall_id`: `"35f1a6ba-e46f-44fb-93f4-fb883d677b36"` (`stx#64`), `mana_cost`: `"{3}{B}"`, `types`: `["Instant"]`.
  - `alternative_costs`: `[{"Pay": {"cost": {"Mana": "{1}{B}"}}}]`.
  - `spell_effects` (in printed order per CR 608.2c; fizzles completely if target illegal per CR 608.2b):
    1. `{"effect": "If", "condition": "AlternativeCostPaid", "then": [{"effect": "DrawCards", "who": "EachOpponent", "count": 1}]}`
    2. `{"effect": "Move", "what": {"select": "Target", "zones": ["Battlefield"], "card_types_any": ["Creature", "Planeswalker"]}, "to": "Exile"}`

### 5. Consumer projections (all updated in the same PR)

- **`PolicyInput` (`managym/src/policy_input/{mod,coverage}.rs`):**
  - Emit `fact(TextTerm::CastWith, program(&AnnouncedPrintedCost::Alternative)?)` on a stacked spell node when `s.announced_costs.was_alternative_paid()` (and on face-up permanent nodes when `entry.announced_costs.was_alternative_paid()`).
  - Zero new `TextTerm`, zero new columns, works identically across both `card_frames: false` and `card_frames: true`, visible to both players on the stack, zero facts added to ordinary casts.
  - Map `alternative_cost_paid => Term(TextTerm::CastWith)` in `policy_input/coverage.rs`.
- **`Observation` & wire JSON (`managym/src/agent/{observation,observation_json}.rs`, `src/python/bindings.rs`, `managym/__init__.pyi`):**
  - Add `#[serde(default)] pub alternative_cost_paid: bool` to `StackObjectData` and `WireStackObjectData` (omitted from JSON when `false`; absent means `false` on historical observations).
- **`Experience` & protocol schema (`managym/experience.py`, `managym/experience_projection.py`, `managym/src/experience.rs`, `protocol/experience-v1.schema.json`, `tests/public_api.json`):**
  - Add omit-empty `alternative_cost_paid: bool = Field(default=False, exclude_if=lambda value: not value)` on `StackEntryView` (mirroring `flash_cleanup_sacrifice`).
- **`text_observation` (`manabot/semantic/text_observation.py`, `tests/semantic/test_text_observation.py`):**
  - Append `"alternative cost paid"` to stack spell details when `item.alternative_cost_paid` is true.
- **`Academy` (`academy/ui/src/lib/{types.ts,board/view.ts,board/view.test.ts}`):**
  - Add optional `alternative_cost_paid?: boolean` to `StackEntryView` and `'alternative cost paid'` badge in `stackProvenance()`.
- **Docs (`managym/README.md`, `docs/engine.md`):**
  - Document `AnnouncedPrintedCost::Alternative` and `Condition::AlternativeCostPaid` alongside spell costs and `AnnouncedCosts`.

## Boundaries & security

- **Performance / allocation:** `size_of::<AnnouncedCosts>() == 8`, zero struct growth on `SpellOnStack` / `CastChoices`, zero heap allocation on ordinary casts, and `alternative_cost_entries` short-circuits when a spell has no printed alternatives and `board.static_kinds.spells_have_alternative` is false. No conformance or Academy fixture uses any of the 17 existing `AlternativeCost::Pay` cards (verified by repo scan), so all existing replay digests remain untouched.
- **Compatibility:** Append-only enum variants (`AnnouncedPrintedCost::Alternative`, `Condition::AlternativeCostPaid`) and omit-empty optional fields (`alternative_cost_paid`) keep 0.4.x patch-clean and historical snapshot/replay compatible.
- **Security:** No auth, secrets, outbound network calls, or untrusted input paths; `lf security-review` is not required.

## What goes

- **Deletions:** None (no legacy symbols, shims, or fixtures need removal).
- **Exclusions:** Do not add other STX Mastery cards or Staples 13 cards; do not alter `PaymentReceipt::without_mana` or Web-Slinging's `Toward::Alternative` semantics; do not touch frozen worlds or unrelated conformance receipts.

## Passes

### Pass 1 — Core retention, `Condition::AlternativeCostPaid`, and `stx.baleful_mastery` rules witnesses
- Implement `AnnouncedPrintedCost::Alternative`, slot-safe `AnnouncedCosts` helpers, `alternative_cost_entries` / `choose_alternative_entry` in `flow/play.rs`, and `Condition::AlternativeCostPaid` across `state/src/ability.rs`, `flow/statics.rs`, `flow/layers.rs`, `ability_description.rs`, `record_vocabulary.rs`, and `cards/tests/cards/observability.rs`.
- Add `stx.baleful_mastery` to `managym/cards/data/stx.json` and comprehensive directed tests in `managym/cards/tests/cards/stx.rs` + unit tests in `flow/play.rs`:
  - Alternative `{1}{B}` vs normal `{3}{B}` (creature & planeswalker targets, draw-before-exile order, MV=4 on stack).
  - Prompted alternative (with `{3}{B}` available) vs auto-settled alternative (with only `{1}{B}` available).
  - Reduced normal `{3}{B} -> {1}{B}` (no draw), reduced alternative `{1}{B} -> {B}` (draws), taxed alternative `{1}{B} -> {3}{B}` (draws).
  - Free cast grant (`NextSpellFree`), static `SpellsHaveAlternative` `{0}` grant, and Flashback permission (no draw; mutually exclusive with `{1}{B}`).
  - Spell copy of alternative cast (both copy and original draw) vs spell copy of normal cast (neither draws).
  - Bounce/recast fresh cast resets choice (second cast for `{3}{B}` does not draw).
  - All targets illegal on resolution (CR 608.2b: fizzles, opponent does not draw).
  - Both payment modes (`ManaPayment::Auto` and `ManaPayment::Manual`).
  - `AnnouncedCosts` slot-0 coexistence between `Alternative` and `additional_costs[0]`, `size_of == 8`, and unchanged `"kicked": false` legacy serialization on ordinary casts.
- **Verify (under both locks + `CARGO_BUILD_JOBS=1` + `perl -e 'alarm 290; exec @ARGV' --` after `--no-run`):**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test s_z -- baleful_mastery`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib -- alternative_cost_tests record_vocabulary`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test observability -- every_effect_variant_reaches_the_learning_tokens`

### Pass 2 — Shared consumer projections & snapshot/replay parity
- Wire `alternative_cost_paid` through `Observation`, `observation_json`, `PyStackObject`, `managym/__init__.pyi`, `Experience`, `experience_projection`, `protocol/experience-v1.schema.json`, `tests/public_api.json`, `text_observation.py`, and `academy/ui/src/lib/{types.ts,board/view.ts}`.
- Wire `PolicyInput` (`policy_input/mod.rs`, `policy_input/coverage.rs`) to emit `fact(TextTerm::CastWith, program(&AnnouncedPrintedCost::Alternative)?)` on stacked spells (and face-up permanent `SpellEntry`).
- Add tests covering:
  - Both `card_frames: false` and `card_frames: true` graph policy layouts distinguishing `{1}{B}` vs `{3}{B}` on the stack for both caster and opponent, plus `PolicyInput::admit()` and unchanged ordinary-cast facts.
  - `Observation` JSON omission on ordinary casts vs `alternative_cost_paid: true` on alternative casts, `text_observation`, `Experience` schema, and Academy `view.test.ts`.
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
- Update `managym/README.md` and `docs/engine.md`.
- Final verification gates (all native commands under both locks + `CARGO_BUILD_JOBS=1` + `perl -e 'alarm 290; exec @ARGV' --` for test runs):
  - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
  - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --lib printings::` and `--test catalog`
  - `cargo test --manifest-path managym/Cargo.toml --test rules_tests -- oracle_rulings mechanic_rulings cr_citations`
  - `uv run --no-sync python -m pytest tests/infra/test_check_scryfall.py tests/model/test_admission.py -q`
  - `uv run --no-sync python scripts/cards/coverage.py report --set cube-staples` (confirm `Baleful Mastery` Ready) and `uv run --no-project python scripts/card_tests.py`.
  - Bounded seeded QA covering both payment modes and bounded cost/allocation check on affected cast path.
