# Plan: Obeka, Splitter of Seconds (CR 500.10 Extra Upkeep-Only Beginning Phases)

## Outcome & demo

Admit `otj.obeka_splitter_of_seconds` (`Obeka, Splitter of Seconds`, `{1}{U}{B}{R}`, 2/5 Legendary Creature — Ogre Warlock, Menace, `"Whenever Obeka deals combat damage to a player, you get that many additional upkeep steps after this phase."`, Scryfall ID `03415c42-086e-4a2e-9be8-5cdcde83f134`, Oracle ID `1d15a06f-5471-48f2-8c4a-9b0886bef5af`), taking Outlaws of Thunder Junction (`otj`) to 275/275 (100% playable coverage).

Engine support implements CR 500.10 cleanly inside `managym`'s turn/phase state machine:
- Additional upkeep steps created "after this phase" execute as upkeep-only beginning phases (skipping untap and draw steps) after the current phase ends (after `EndOfCombat`), then resume the normal phase sequence (typically `PostcombatMain`, or an owed additional main / resumed phase).
- Multiple extra phases added to the same point in a turn obey LIFO order across both additional combat phases (CR 500.8) and upkeep-only beginning phases (CR 500.10), matching Obeka's 2024-04-12 Oracle ruling #5 in both creation orders.
- All 0.4.x public APIs, state digests, receipts, Academy fixtures, and existing card token streams remain bit-for-bit unchanged when no CR 500.10 phase is scheduled.

**Headless acceptance demo** (after native build under the required lock):
```bash
RUSTC_WRAPPER=sccache /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 \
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
| `AdditionalPhase` (`managym/src/flow/turn.rs`) | **survives** (new) | Enum `{ Combat(AdditionalCombat), Upkeep(u32) }`. Sole owner of LIFO inter-phase scheduling (CR 500.8 + CR 500.10) with run-length coalescing for consecutive `Upkeep(u32)` phases so large damage values stay O(1) memory/time. |
| `TurnState.upkeep_only_resume: Option<(u8, u8)>` | **survives** (new) | Sole marker for being inside a CR 500.10 upkeep-only beginning phase (`in_upkeep_only_phase() == upkeep_only_resume.is_some()`) and storing the `(phase, step)` to return to once the extra phase(s) finish, skipping `Draw`. Omitted from serde/hash when `None`. |
| `TurnState.regular_upkeep_skipped: bool` | **survives** (new) | Tracks whether the turn's regular upkeep was skipped before any upkeep actually began (CR 500.11), so `FirstOfTurn::Upkeep` (`!in_additional_upkeep`) is `false` on post-combat Obeka upkeeps after a normal upkeep, and `true` only if the normal upkeep was skipped. Omitted from serde/hash when `false` (zero digest change on normal turns). |
| `TurnState.additional_upkeep_steps: u32` & `additional_end_steps: u32` | **survives** | Kept for CR 500.9 same-phase repeated steps (Paradox Haze, Y'shtola Rhul), which execute inside the current phase before any queued `AdditionalPhase` runs. |
| `PlayerData.additional_upkeep_steps` / `PlayerView.additional_upkeep_steps` / `ScheduleView.additional_upkeep_steps` / `TextTerm::AdditionalUpkeepSteps` | **survives** (reused) | Already exist across `Observation`, `Experience`, `PolicyInput`, `text_observation.py`, and Academy (`types.ts`). Project `turn.total_additional_upkeep_steps()` (`additional_upkeep_steps + sum(Upkeep(n))`) with zero public schema changes. |

*Migration-only pieces:* None. No legacy deserialization shim or `MATCH_STATE_HASH_VERSION` bump is needed because `CanonicalTurn` keeps `additional_combats` identical when no `AdditionalPhase::Upkeep` is present and omits the new fields when empty/None/false.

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
- **Resolution (`managym/src/flow/resolution.rs`)**: evaluates `count` via existing `EffectValue` evaluator (clamping negative/0 to `0`, no-op on `0`). When `after_phase` is `true` and `step == AdditionalStep::Upkeep`, pushes `AdditionalPhase::Upkeep(n)` (coalescing into top `Upkeep` entry with `saturating_add`); when `after_phase` is `false`, adds `n` to `additional_steps_mut(step)` with `saturating_add`.
- **Step transitions (`turn.rs`, `tick.rs`, `play.rs`)**:
  - `StepKind::Upkeep`: (1) if `additional_upkeep_steps > 0`, repeat same-phase upkeep (CR 500.9, `in_additional_upkeep = true`); (2) else if `upkeep_only_resume.is_none()`, advance normally to `Draw`; (3) else (leaving upkeep-only beginning phase): if top of `additional_phases` is `Upkeep(_)`, pop 1 and stay at `(Beginning, Upkeep)` (`in_additional_upkeep = !regular_upkeep_skipped`); else if top is `Combat(c)` and `!(combat_followed_by_main && c.follows_main())`, pop `Combat(c)`, clear `upkeep_only_resume` & `in_additional_upkeep`, preserve `combat_followed_by_main |= c.followed_by_main`, jump to `(Combat, 0)`; else clear `upkeep_only_resume` & `in_additional_upkeep`, clear `combat_followed_by_main` (if owed) or `extra_main_resume` (if resuming it directly), and resume at `resume`.
  - `StepKind::EndOfCombat`: if top of `additional_phases` is `Upkeep(_)`, pop 1, clear `combat_attackers`, preserve `combat_followed_by_main` and `extra_main_resume`, set `upkeep_only_resume = Some(if combat_followed_by_main { (PostcombatMain, 0) } else { extra_main_resume.unwrap_or((PostcombatMain, 0)) })`, set `in_additional_upkeep = !regular_upkeep_skipped`, jump to `(Beginning, Upkeep)`. Otherwise existing combat-repeat / main / resume behavior.
  - `StepKind::Main` / `StepKind::PostcombatMain` / `StepKind::Draw`: handle top `AdditionalPhase::Upkeep(_)` analogously for general CR 500.10 completeness.
  - `start_cleanup()` and turn rollover (`StepKind::Untap`): clear `additional_phases`, `upkeep_only_resume`, `regular_upkeep_skipped`, `in_additional_upkeep`, `combat_followed_by_main`, `extra_main_resume`, `combat_attackers`. In `start_cleanup()`, only bump `phase_segments_completed` if the turn has not yet reached `PostcombatMain` (respecting `upkeep_only_resume`).
  - `advance_to_next_step()`: if `StepKind::Upkeep` is skipped while `!in_upkeep_only_phase() && !in_additional_upkeep`, mark `regular_upkeep_skipped = true`. In `on_step_start(StepKind::Upkeep)`, clear `regular_upkeep_skipped = false` (CR 500.11: an upkeep actually began).
  - `step_after_passes()` (`tick.rs`): when `skipped_step(position)` is `Some(_)`, clone `turn` and step via `advance_step()` until an unskipped step is found (avoids wrongly stepping a skipped upkeep-only phase into `Draw`).
  - `before_combat_damage_step()` (`turn.rs`) and `before_attackers_declared()` (`play.rs`): return `false` when inside an upkeep-only beginning phase that occurs after combat (`combat_phases > 0` or `upkeep_only_resume` is past `Combat`).
- **State hash (`managym/src/state/hash.rs`)**: `CanonicalTurn` emits `additional_combats` identically when no `Upkeep` phase is present (preserving all existing digests); when any `Upkeep` phase is present, emits an omitted-when-empty `additional_phases` slice in LIFO order; emits `upkeep_only_resume` (omit `None`) and `regular_upkeep_skipped` (omit `false`).
- **Equivalence / interchangeability (`managym/src/flow/interchangeable.rs`)**: update exhaustive `TurnState` destructuring for `additional_phases`, `upkeep_only_resume`, `regular_upkeep_skipped`.
- **Observation & Experience (`managym/src/agent/observation.rs`, `managym/src/flow/turn.rs` `schedule_with_actions`, `managym/src/decision_view.rs`, `managym/src/experience.rs`, `managym/experience.py`, `managym/experience_projection.py`, `manabot/semantic/text_observation.py`, `academy/ui/src/lib/types.ts`)**:
  - `PlayerData.additional_combats` = count of `AdditionalPhase::Combat` on active player.
  - `PlayerData.additional_upkeep_steps` and `ScheduleView.additional_upkeep_steps` = `turn.total_additional_upkeep_steps()`.
  - `ScheduleView.additional_combats` and `DecisionView.scheduled_combats()` iterate `turn.additional_combats().rev()`.
  - Zero schema change on `Observation`, `Experience`, `managym/__init__.pyi`, `text_observation.py`, or Academy.
- **PolicyInput & vocabulary (`managym/src/policy_input/runtime_facts.rs`, `managym/src/agent/ability_description.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/cards/tests/cards/observability.rs`, `managym/cards/tests/cards/definitions.rs`)**:
  - `runtime_facts.rs`: emit CR 500.9 `turn.additional_upkeep_steps` first (if > 0), then walk `turn.additional_phases.iter().rev()` in exact execution order, emitting run-length `TextTerm::AdditionalCombat` for combat runs and `TextTerm::AdditionalUpkeepSteps` for `Upkeep(n)` runs — bit-for-bit identical when no `Upkeep` phase exists, and distinguishes LIFO combat/upkeep orderings without adding new `TextTerm`s.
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

- **Scale / O(1) memory bound**: `AdditionalPhase::Upkeep(u32)` coalesces consecutive upkeep phases with `saturating_add`, so even extreme combat damage (e.g., 10^6) uses O(1) memory and O(1) hash/projection time instead of allocating millions of phase entries.
- **TurnState size & bench budgets**: Replacing `additional_combats: EcoVec<AdditionalCombat>` with `additional_phases: EcoVec<AdditionalPhase>` adds 0 bytes inline for the vector; `upkeep_only_resume: Option<(u8, u8)>` + `regular_upkeep_skipped: bool` fit in ≤4 bytes (check `size_of::<TurnState>()` and bench/stress tests remain within budget).
- **Host & build safety**: Serialize all Cargo/Maturin commands on this MacBook via `RUSTC_WRAPPER=sccache /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2`, run tests with `--test-threads 2` and bounded timeouts, use `uv run` for all Python commands, and use the local Scryfall snapshot `/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz` (no artificial load or stress burners).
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
- Refactor `TurnState` in `managym/src/flow/turn.rs` (`AdditionalPhase`, `upkeep_only_resume`, `regular_upkeep_skipped`, `next_step_position`, `advance_step_position`, `start_cleanup`, `before_combat_damage_step`, `schedule_with_actions`), `managym/src/flow/tick.rs` (`step_after_passes`, `advance_to_next_step`, `on_step_start`), `managym/src/flow/play.rs` (`before_attackers_declared`), `managym/src/state/hash.rs`, `managym/src/flow/interchangeable.rs`, `managym/src/agent/observation.rs`, `managym/src/decision_view.rs`, `managym/src/policy_input/runtime_facts.rs`.
- Update existing internal callers/tests of `turn.additional_combats` and add unit tests in `managym/src/flow/turn.rs`, `managym/src/policy_input/tests.rs`, and `managym/cards/tests/cards/observability.rs` covering:
  - Normal combat -> N upkeep-only beginning phases (no untap/draw) -> postcombat main;
  - LIFO interleaving with additional combat in both orders (Obeka then combat; combat then Obeka);
  - Interaction with `followed_by_main` (Waves of Aggression) and `after_main` (Full Throttle);
  - `EndTheTurn` / `start_cleanup` clearing pending upkeep phases;
  - Skipped regular upkeep vs normal upkeep for `FirstOfTurn::Upkeep` + Paradox Haze CR 500.9 repeat inside an upkeep-only phase;
  - `before_attackers_declared` / `before_combat_damage_step` returning `false` during post-combat upkeeps;
  - `step_after_passes` with skipped upkeep;
  - Exact `state_digest` stability when no upkeep phases are queued + distinct hashes and `PolicyInput` for opposite LIFO orderings.
- Verify: `cargo test -p managym --lib` and `cargo test -p managym-cards --test cards -- observability` (under `lockf` + `sccache`).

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
  `RUSTC_WRAPPER=sccache /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 uv run python scripts/build_managym_extension.py`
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
