# Plan: Obeka, Splitter of Seconds (CR 500.10 Extra Upkeep-Only Beginning Phases)

## Outcome & demo

Admit `otj.obeka_splitter_of_seconds` (`Obeka, Splitter of Seconds`, `{1}{U}{B}{R}`, 2/5 Legendary Creature — Ogre Warlock, Menace, `"Whenever Obeka deals combat damage to a player, you get that many additional upkeep steps after this phase."`, Scryfall ID `03415c42-086e-4a2e-9be8-5cdcde83f134`, Oracle ID `1d15a06f-5471-48f2-8c4a-9b0886bef5af`), taking Outlaws of Thunder Junction (`otj`) to 275/275 (100% playable coverage).

Engine support implements CR 500.10 cleanly inside `managym`'s turn/phase state machine:
- Additional upkeep steps created "after this phase" execute as upkeep-only beginning phases (skipping untap and draw steps) after the current phase ends (after `EndOfCombat`), then resume the normal phase sequence (typically `PostcombatMain`, or an owed additional main / resumed phase).
- Multiple extra phases added to the same point in a turn obey LIFO order across both additional combat phases (CR 500.8) and upkeep-only beginning phases (CR 500.10), matching Obeka's 2024-04-12 Oracle ruling #5 in both creation orders.
- All 0.4.x public APIs, state digests, receipts, Academy fixtures, and existing card token streams remain bit-for-bit unchanged when no CR 500.10 phase is scheduled.

**Headless acceptance demo** (after native build under the required lock):
```bash
RUSTC_WRAPPER=sccache /usr/bin/lockf -k /tmp/manabot-native-build.lock /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 \
  cargo test --manifest-path managym/Cargo.toml -p managym-cards --test cards -- --test-threads 2 obeka
```
And end-to-end set/API/census verification:
```bash
uv run python scripts/cards/coverage.py
uv run python scripts/rulings_census.py --set otj
uv run python scripts/judge_qa_census.py check
uv run python scripts/public_api.py check
```
All commands exit 0 with `otj` at 275/275 (100%), all 5 Obeka Oracle rulings `tested`, CR 500.10 example #1 `tested`, and Cranial Insertion Q&As `4219#q9` and `4216#q15` `tested`.

---

## Noun inventory

| Noun | Disposition | Reason / target |
|---|---|---|
| `Effect::AdditionalStep` (`managym/state/src/ability.rs`) | **survives** (reshaped) | Gains omitted-by-default `count: EffectValue` (`#[author(default = EffectValue::Fixed(1))]`, `#[serde(skip_serializing_if = "is_fixed_one")]`) and `after_phase: bool` (`#[author(default = false)]`, `#[serde(default, skip_serializing_if = "std::ops::Not::not")]`). Existing CR 500.9 cards (`tsp.paradox_haze`, `fin.yshtola_rhul`) keep identical JSON and token streams. |
| `Effect::AdditionalUpkeepPhases` (hypothetical new variant) | **collapsed** | Collapsed into `Effect::AdditionalStep { step: Upkeep, count, after_phase: true }` per `managym/cards/AGENTS.md` (verbs over `EffectValue`, no `<Verb><Object>` variants; mirrors earlier `AdditionalEndStep` -> `AdditionalStep` collapse). |
| `TurnState.additional_combats: EcoVec<AdditionalCombat>` | **collapsed** | Replaced by `TurnState.additional_phases: EcoVec<AdditionalPhase>` so CR 500.8 combats and CR 500.10 upkeep-only beginning phases share one LIFO stack. |
| `AdditionalPhase` (`managym/src/flow/turn.rs`) | **survives** (new) | `#[serde(untagged)]` enum `{ Combat(AdditionalCombat), UpkeepOnly { upkeep_only: u32 } }`. Sole owner of LIFO inter-phase scheduling (CR 500.8 + CR 500.10). `UpkeepOnly` is that many beginning phases in which only the upkeep step occurs; "upkeep" alone is not a phase, and the name leaves room for a full additional beginning phase (Sphinx of the Second Sun, Shadow of the Second Sun — not in the catalog, not built here). Adjacent `UpkeepOnly` entries coalesce with `saturating_add`. |
| `TurnState.upkeep_only_resume: Option<(u8, u8)>` (planned, never built) | **collapsed** | A stored resume position is a second copy of what `combat_followed_by_main` + `extra_main_resume` + the top of `additional_phases` already decide at a phase's end, and needs a hand-copied three-way continuation in the `Upkeep` arm. Replaced by `upkeep_only_after`. |
| `TurnState.upkeep_only_after: Option<PhaseKind>` | **survives** (new) | The phase the current upkeep-only beginning phase was inserted after (CR 500.10). Sole marker for the detour (`is_some()`); leaving it runs that phase's ordinary exit, so nothing about "where next" is stored. Read through `TurnState::phase_in_sequence()` (the followed phase during a detour, else `current_phase_kind()`) by every reader that asks how far the turn has progressed. Omitted from serde/hash when `None`. |
| `TurnState.regular_upkeep_skipped: bool` (planned, never built) | **deleted** | A third spelling of "how many upkeeps began this turn" beside `in_additional_upkeep`; its siblings are begun-counters in `PlayerTurnHistory` (`combat_phases`, `end_steps`, `postcombat_mains`). It only matters when the regular upkeep is skipped *and* Obeka connects *and* `FirstOfTurn::Upkeep` is read (`tsp.paradox_haze` alone); no catalog card skips an upkeep. Every upkeep-only phase sets `in_additional_upkeep = true`. The CR 500.11 answer is a `history.upkeeps` counter at the `0.5.0` hash bump (see Deferred findings). |
| `TurnState.in_additional_upkeep: bool` | **survives** | "The current upkeep is not the turn's first": set for CR 500.9 repeats and for every upkeep-only phase. |
| `TurnState.additional_upkeep_steps: u32` & `additional_end_steps: u32` | **survives** | Kept for CR 500.9 same-phase repeated steps (Paradox Haze, Y'shtola Rhul), which execute inside the current phase before any queued `AdditionalPhase` runs. |
| `PlayerData.additional_upkeep_steps` / `PlayerView.additional_upkeep_steps` / `ScheduleView.additional_upkeep_steps` / `TextTerm::AdditionalUpkeepSteps` | **survives** (reused) | Already exist across `Observation`, `Experience`, `PolicyInput`, `text_observation.py`, and Academy (`types.ts`). Project `turn.total_additional_upkeep_steps()` (`additional_upkeep_steps` + every queued `UpkeepOnly` count) with zero public schema changes. |

*Migration-only pieces:* None. No legacy deserialization shim or `MATCH_STATE_HASH_VERSION` bump is needed because `CanonicalTurn` keeps `additional_combats` identical when no `AdditionalPhase::UpkeepOnly` is present and omits `upkeep_only_after` when `None`.

*Passed-over alternative:* Keeping `additional_combats: EcoVec<AdditionalCombat>` separate from an `additional_upkeep_phases: u32` counter fails Obeka Ruling #5 (cannot represent LIFO ordering when combat phases and upkeep-only beginning phases are added in the same combat phase in either order). Adding a second ordering vector would duplicate state across two containers.

---

## Source of truth & affected surfaces

**Canonical rules & state source of truth:**
- Card AST: `Effect::AdditionalStep { step, count, after_phase }` in `managym/state/src/ability.rs`.
  - `direct_reads()` MUST return `ContextMask::value(count)` so `TriggeringAmount` is captured onto stack triggers.
  - `find_value()` MUST visit `count`.
- Card catalog: `otj.obeka_splitter_of_seconds` in `managym/cards/data/otj.json` (sorted between `otj.oasis_gardener` and `otj.oko_the_ringleader`), with `DealsCombatDamage { subject: This, to: AnyPlayer, per: Object }` triggering `AdditionalStep { step: Upkeep, count: TriggeringAmount, after_phase: true }`.
- Turn state machine: `managym/src/flow/turn.rs` (`TurnState`, `AdditionalPhase`, `next_step_position`, `advance_step_position`, `start_cleanup`, `before_combat_damage_step`, `first_of_turn`, `schedule_with_actions`) and `managym/src/flow/tick.rs` (`step_after_passes`, `advance_to_next_step`, `on_step_start`), `managym/src/flow/play.rs` (`before_attackers_declared`), `managym/src/flow/resolution.rs`, `managym/src/flow/game.rs`.

**Every consumer & absent/error semantics:**
- **Resolution (`managym/src/flow/resolution.rs`)**: evaluates `count` via existing `EffectValue` evaluator (clamping negative/0 to `0`, no-op on `0`). When `after_phase` is `true` and `step == AdditionalStep::Upkeep`, pushes `AdditionalPhase::UpkeepOnly` (coalescing into top `Upkeep` entry with `saturating_add`); when `after_phase` is `false`, adds `n` to `additional_steps_mut(step)` with `saturating_add`.
- **Step transitions (`turn.rs`, `tick.rs`, `play.rs`)**:
  - **One rule, in `advance_step_position` / `next_step_position`:** an upkeep-only beginning phase is a detour between a phase's last step and that phase's ordinary exit. The exit logic that exists today (combat repeat, `follows_main`, `combat_followed_by_main`, `extra_main_resume`, `position_after`) runs exactly once, after the detour, from the followed phase's last step. No continuation branch is written a second time.
    - *Enter* — ending the last step of a phase (`Draw`, `Main`, `EndOfCombat`, `PostcombatMain`) with `AdditionalPhase::UpkeepOnly` on top: pop one, set `upkeep_only_after = Some(that phase)`, set `in_additional_upkeep = true`, go to `(Beginning, Upkeep)`. The turn-rollover block keys on `started == Untap` and is never reached. Obeka only reaches this at `EndOfCombat`; the other three cost nothing extra because they share the check, and get one unit test each, not card tests.
    - *Stay* — ending `Upkeep` with `additional_upkeep_steps > 0` repeats the step as today (CR 500.9, checked first); else with `upkeep_only_after.is_some()` and `UpkeepOnly` on top, pop one and stay at `(Beginning, Upkeep)`.
    - *Leave* — otherwise with `upkeep_only_after = Some(phase)`: take it, clear `in_additional_upkeep`, and compute the next position as if the turn stood at `phase`'s last step. A `Combat` pushed during the detour, an owed additional main, and the resume position all fall out of the existing code. `next_step_position` takes the position to exit from so `step_after_passes` shares it.
    - `combat_attackers`, `combat_followed_by_main` and `extra_main_resume` are untouched during the detour; the deferred `EndOfCombat` exit clears them as it does today. `end_control_interval(EndOfCombat)` still runs when the real end of combat step ends.
  - **Turn-progress readers use `phase_in_sequence()`**, not `current_phase_kind()`: `start_cleanup()` (`< PostcombatMain` segment bump), `before_attackers_declared()` (`play.rs`; after combat the answer is `false`), `before_combat_damage_step()` (`false` once `phase_in_sequence() > Combat` or during a detour after combat). Rules questions about the current phase (`can_cast_sorceries`, `first_draw_in_draw_step`, step triggers) keep reading the real position: the detour *is* a beginning phase.
  - `start_cleanup()` and turn rollover: clear `additional_phases`, `upkeep_only_after`, `in_additional_upkeep`, and the existing combat/main fields.
  - `step_after_passes()` (`tick.rs`, feeds `PolicyInput.step_after_passes`): reads the shared `next_step_position`, so it answers `Upkeep` at end of combat with a phase queued and `PostcombatMain` (never `Draw`) from the last upkeep-only phase. When the next position is itself skipped inside a detour, step a cloned `TurnState` instead of `position_after` (engine fixtures can skip upkeep; no catalog card does).
- **State hash (`managym/src/state/hash.rs`)**: one emission mode. `CanonicalTurn.additional_combats` becomes `&[AdditionalPhase]` under the same key; the untagged enum serializes `Combat(c)` as the bare `AdditionalCombat` it always was and `UpkeepOnly` as `{"upkeep_only": n}`, so every digest without an upkeep-only phase is byte-identical and order is preserved when one exists. No conditional switch between two shapes. Emits `upkeep_only_after` (omit `None`). Prove it with the existing `managym/tests/match_state_hash_tests.rs` fixtures unchanged; if the hash serializer cannot take an untagged enum, fall back to the two-shape emission and say so in `.lf/scratch/questions.md`.
- **Equivalence / interchangeability (`managym/src/flow/interchangeable.rs`)**: update exhaustive `TurnState` destructuring for `additional_phases` and `upkeep_only_after`.
- **Observation & Experience (`managym/src/agent/observation.rs`, `managym/src/flow/turn.rs` `schedule_with_actions`, `managym/src/decision_view.rs`, `managym/src/experience.rs`, `managym/experience.py`, `managym/experience_projection.py`, `manabot/semantic/text_observation.py`, `academy/ui/src/lib/types.ts`)**:
  - `PlayerData.additional_combats` = count of `AdditionalPhase::Combat` on active player.
  - `PlayerData.additional_upkeep_steps` and `ScheduleView.additional_upkeep_steps` = `turn.total_additional_upkeep_steps()`.
  - `ScheduleView.additional_combats` and `DecisionView.scheduled_combats()` iterate `turn.additional_combats().rev()`.
  - Zero schema change on `Observation`, `Experience`, `managym/__init__.pyi`, `text_observation.py`, or Academy.
- **PolicyInput & vocabulary (`managym/src/policy_input/runtime_facts.rs`, `managym/src/agent/ability_description.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/cards/tests/cards/observability.rs`, `managym/cards/tests/cards/definitions.rs`)**:
  - `runtime_facts.rs`: emit CR 500.9 `turn.additional_upkeep_steps` first (if > 0), then walk `turn.additional_phases.iter().rev()` in exact execution order, emitting run-length `TextTerm::AdditionalCombat` for combat runs and `TextTerm::AdditionalUpkeepSteps` for `UpkeepOnly` runs — bit-for-bit identical when no `UpkeepOnly` phase exists, and distinguishes LIFO combat/upkeep orderings without adding new `TextTerm`s.
  - `ability_description.rs`: describe `AdditionalStep { step, count, after_phase }` accurately for both CR 500.9 (`"There is an additional upkeep step after this step"`) and CR 500.10 (`"You get {count} additional upkeep step(s) after this phase"`).
  - `observability.rs`: update exhaustive `TurnState` destructuring and `Effect::AdditionalStep` witness; verify hidden-info/viewer parity and `PolicyInput` distinction for Obeka's scheduled phases and LIFO combat/upkeep orderings.
- **Card metadata & test ledgers**:
  - `managym/cards/data/otj.json` (formatted with `MANAGYM_CARDS_FORMAT=write`)
  - `managym/cards/src/printings/*.tsv` (via `scripts/cards/refresh_printings.py`)
  - `managym/tests/fixtures/scryfall_cards/*.jsonl` (via `scripts/refresh_card_fixture.py --bulk ...`)
  - `managym/tests/fixtures/oracle_rulings/otj.jsonl` (all 5 Obeka rulings `tested`)
  - `managym/tests/fixtures/cr_examples.jsonl` (flip CR `500.10` #1 to `tested`)
  - `managym/tests/fixtures/judge_qa.jsonl` (add `4219#q9` and `4216#q15` as `tested`)
  - `managym/cards/tests/cards/otj.rs` + updated internal `additional_combats` accesses in existing Rust tests and `managym/examples/bench_states/otj_instants.rs`.

---

## Boundaries & security

- **Scale / O(1) memory bound**: `AdditionalPhase::UpkeepOnly` coalesces consecutive upkeep phases with `saturating_add`, so even extreme combat damage (e.g., 10^6) uses O(1) memory and O(1) hash/projection time instead of allocating millions of phase entries.
- **TurnState size & bench budgets**: Replacing `additional_combats: EcoVec<AdditionalCombat>` with `additional_phases: EcoVec<AdditionalPhase>` adds 0 bytes inline for the vector; `upkeep_only_after: Option<PhaseKind>` fits in 1 byte (check `size_of::<TurnState>()` and bench/stress tests remain within budget).
- **Host & build safety**: Serialize all Cargo/Maturin commands on this MacBook via `RUSTC_WRAPPER=sccache /usr/bin/lockf -k /tmp/manabot-native-build.lock /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2`, run tests with `--test-threads 2` and bounded timeouts, use `uv run` for all Python commands, and use the local Scryfall snapshot `/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz` (no artificial load or stress burners).
- **Security review**: Not needed — no auth, secrets, outbound data, or untrusted external inputs are introduced.

---

## What goes

- `TurnState.additional_combats: EcoVec<AdditionalCombat>` field (replaced by `TurnState.additional_phases: EcoVec<AdditionalPhase>` and helper methods `additional_combats()`, `push_additional_combat()`, `push_additional_upkeep_phases()`, `total_additional_upkeep_steps()`).
- Existing direct field accesses to `.additional_combats` in internal Rust tests (`managym/cards/tests/cards/*.rs`, `managym/src/flow/*.rs`, `managym/src/policy_input/tests.rs`, `managym/examples/bench_states/otj_instants.rs`) are updated in the same change to use the new `TurnState` API.
- **Exclusions**: Do not bump `MATCH_STATE_HASH_VERSION`, do not widen `PUBLIC_MODULES` or `managym/__init__.pyi`, do not modify unrelated cards' JSON or Academy fixtures, and do not touch `manabot` training recipes.

---

## Passes

### Pass 1 — Core turn/phase engine, AST, and observability parity (riskiest slice first)
Proves the unified `AdditionalPhase` LIFO state machine, `Effect::AdditionalStep` extension, hash/digest backward compatibility, and `PolicyInput`/`Observation`/`ScheduleView` parity before admitting the card.
- Update `Effect::AdditionalStep` in `managym/state/src/ability.rs` (`count`, `after_phase`, `direct_reads`, `find_value`), `managym/src/flow/resolution.rs`, `managym/src/flow/game.rs`, `managym/src/agent/ability_description.rs`, `managym/cards/tests/cards/definitions.rs`.
- Refactor `TurnState` in `managym/src/flow/turn.rs` (`AdditionalPhase`, `upkeep_only_after`, `phase_in_sequence`, `next_step_position`, `advance_step_position`, `start_cleanup`, `before_combat_damage_step`, `schedule_with_actions`), `managym/src/flow/tick.rs` (`step_after_passes`, `advance_to_next_step`, `on_step_start`), `managym/src/flow/play.rs` (`before_attackers_declared`), `managym/src/state/hash.rs`, `managym/src/flow/interchangeable.rs`, `managym/src/agent/observation.rs`, `managym/src/decision_view.rs`, `managym/src/policy_input/runtime_facts.rs`.
- Update existing internal callers/tests of `turn.additional_combats` and add unit tests in `managym/src/flow/turn.rs`, `managym/src/policy_input/tests.rs`, and `managym/cards/tests/cards/observability.rs` covering:
  - Normal combat -> N upkeep-only beginning phases (no untap/draw) -> postcombat main;
  - LIFO interleaving with additional combat in both orders (Obeka then combat; combat then Obeka);
  - Interaction with `followed_by_main` (Waves of Aggression) and `after_main` (Full Throttle);
  - `EndTheTurn` / `start_cleanup` clearing pending upkeep phases;
  - `FirstOfTurn::Upkeep` is `false` in every upkeep-only phase; a CR 500.9 `additional_upkeep_steps` repeat inside one runs before the next phase is popped;
  - An `UpkeepOnly` entry on top at the end of `Draw`, `Main` and `PostcombatMain` detours and returns to that phase's ordinary exit (one unit test each);
  - `{ step: End, after_phase: true }` is rejected by the catalog definition check in `managym/cards/tests/cards/definitions.rs` (no card needs an end-step-only ending phase; resolution must not quietly treat it as CR 500.9);
  - `before_attackers_declared` / `before_combat_damage_step` returning `false` during post-combat upkeeps;
  - `step_after_passes` with skipped upkeep;
  - Exact `state_digest` stability when no upkeep phases are queued + distinct hashes and `PolicyInput` for opposite LIFO orderings.
- Verify: `cargo test -p managym --lib` and `cargo test -p managym-cards --test cards -- observability` (under both locks + `sccache`; `managym/AGENTS.md` names `/tmp/manabot-native-build.lock`, the Task brief `/tmp/manabot-local-native.lock`, so hold both, always in that order).

### Pass 2 — Admit `otj.obeka_splitter_of_seconds`, rulings, CR/Judge Q&A, and card tests
- Add `otj.obeka_splitter_of_seconds` to `managym/cards/data/otj.json` and format via `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog`.
- Write comprehensive card & interaction tests in `managym/cards/tests/cards/otj.rs`:
  - Positive: unblocked Obeka (power 2) deals 2 combat damage -> after End of Combat, runs 2 upkeep-only beginning phases (no untap, no draw), triggers "at the beginning of your upkeep" abilities twice (e.g. a real catalog upkeep trigger), then proceeds to Postcombat Main (covers Rulings #1–#4, CR 500.10 #1, Judge Q&A `4219#q9`).
  - Multiple triggers / scaling: pumped Obeka or Double Strike deals combat damage twice -> stacks all additional upkeep steps (e.g. 2 + 2 = 4 upkeeps).
  - Negative: blocked / prevented / 0 combat damage deals 0 to player -> 0 additional upkeep steps; noncombat damage from Obeka does not trigger.
  - LIFO interaction (Ruling #5): Obeka deals 2 damage during combat damage, then `Great Train Heist` (first mode) resolves during End of Combat -> additional combat runs FIRST, then the 2 additional upkeep steps (and reverse order: combat added before Obeka -> upkeeps run first, then combat).
  - Delayed trigger interaction (Judge Q&A `4216#q15`): `Mishra's Bauble` activated on previous turn triggers once at the regular upkeep and does NOT trigger again during Obeka's post-combat extra upkeeps.
  - `Paradox Haze` interaction: does not re-trigger during Obeka's post-combat upkeeps after the turn's regular upkeep already occurred.
  - `Observation` / `ScheduleView` / `PolicyInput` / hidden-info & cold replay parity on an Obeka turn.
- Update `managym/tests/fixtures/oracle_rulings/otj.jsonl` (all 5 Obeka rulings), `managym/tests/fixtures/cr_examples.jsonl` (`500.10` #1), and `managym/tests/fixtures/judge_qa.jsonl` (`4219#q9`, `4216#q15`).

### Pass 3 — Extension rebuild, printings/fixtures refresh, and full verification gates
- Sync Python env (`uv sync` if needed) and rebuild native extension:
  `RUSTC_WRAPPER=sccache /usr/bin/lockf -k /tmp/manabot-native-build.lock /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 uv run python scripts/build_managym_extension.py`
- Refresh printings and card fixture offline using the local snapshot:
  - `uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  - `uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
- Run all verification gates sequentially:
  - `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets`
  - `cargo nextest run --profile ci --ignore-default-filter` (pre-built under `lockf` + `sccache`, run with bounded threads/timeout)
  - `uv run python scripts/cards/coverage.py` (confirm OTJ 275/275 = 100%)
  - `uv run python scripts/rulings_census.py --set otj`
  - `uv run python scripts/judge_qa_census.py check`
  - `uv run python scripts/public_api.py check`
  - Targeted Python QA via `uv run python -m pytest` (managym replay/observation/text_observation/academy schema conformance)
  - Verify `bench_steps` / `bench_states` compile and stay within budget (`cargo check --manifest-path managym/Cargo.toml --examples`).

---

## Review targets

Concept review of the plan (no code yet). The next review marks each met or unmet.

1. Leaving an upkeep-only phase has no continuation branch of its own: `turn.rs` decides "what follows this combat" in one place, reached from `EndOfCombat` and from the last upkeep-only phase alike. Evidence: both Ruling #5 orders and the Waves of Aggression case pass with no `Combat`/`extra_main_resume` handling inside the `Upkeep` arm.
2. `TurnState` gains exactly two fields for this work: `additional_phases` (replacing `additional_combats`) and `upkeep_only_after`. No stored resume position, no `regular_upkeep_skipped`.
3. Every `state_digest` in `managym/tests/match_state_hash_tests.rs` and the Academy fixtures is unchanged, with one emission shape in `CanonicalTurn`.
4. From the viewer's seat, two successive priority decisions tell the detour from a regular upkeep using existing facts only: `PolicyInput.step_after_passes` is `Upkeep` at end of combat, then `PostcombatMain` (not `Draw`) in the last upkeep-only phase, and `AdditionalUpkeepSteps` counts down. No new observation field.
5. `before_attackers_declared()` and `before_combat_damage_step()` are `false` in a post-combat upkeep-only phase, through `phase_in_sequence()`.
6. `{ step: End, after_phase: true }` cannot be authored.

## Deferred findings

For `ship-review`; none blocks this Task.

- **`history.upkeeps` at `0.5.0`** (separate outcome, small: one counter, one hash bump). `FirstOfTurn::Upkeep` reads a bool while `CombatPhase` and `EndStep` read begun-counters. Counting upkeeps in `on_step_start` deletes `in_additional_upkeep` and makes "regular upkeep skipped, then Obeka, then Paradox Haze" correct under CR 500.11. It changes every turn's digest, so it waits for the minor cut. Until then that one interaction (needs an upkeep-skip card the catalog lacks) treats the first upkeep-only phase as not-first.
- **Full additional beginning phases** (separate outcome). Sphinx of the Second Sun, Shadow of the Second Sun and Temple of Atropos add a beginning phase with all three steps after the postcombat main. They would be a third `AdditionalPhase` variant on the same stack and the same detour; nothing is built for them here.
- **`ScheduleView` drops interleave order** (note). Experience and Academy show combats and the upkeep count separately; only `PolicyInput` keeps the LIFO order between them. Fine while one card makes these phases.
- **"After this phase" during the ending phase** (note, unreachable). `start_cleanup()` clears the stack before the phase ends, so such an effect adds nothing.
- **Two lock names** (challenge to a recorded constraint). The Task brief and `managym/AGENTS.md` disagree; this plan holds both. One of them should go.
- **Ships once:** `{"upkeep_only": n}` inside `additional_combats` becomes the digest shape for states holding an upkeep-only phase. Changing it later needs a hash version bump.

---

## Docs

- `docs/engine.md` (`### Additional steps and upkeep-only phases` and `### Runtime facts, history gating and coverage`)
- `managym/README.md` (`### Additional upkeep steps after combat`)
