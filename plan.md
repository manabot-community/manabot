# Fix empty `PayOrNot` action space when moving a cast spell shrinks available mana (#1348)

## Outcome & demo

Casting a spell whose CR 601.2a move to the stack reduces available mana, disables a mana-ability cost, or invalidates targets/modes/costs is never offered as a legal cast without pre-floating mana, and never crashes with `AgentError("empty non-terminal action space: PayOrNot")`. Pre-floating mana before casting (e.g. tapping `Raucous Audience` for `{G}{G}` under `ManaFloats::All`) still allows casting the spell cleanly. This also resolves the shared root cause of Task `24d3a8` (`SOS` sealed `game_seed=780738`: `Rubble Rouser` + `Tome Blast` flashback).

**Headless acceptance checks:**
1. Rust debug tests (under build lock):
   ```bash
   /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=2 cargo test --no-run -p managym-engine --lib && \
   perl -e 'alarm 285; exec @ARGV' -- cargo nextest run --profile ci --ignore-default-filter -j 2 -p managym-engine --lib -E 'test(cast_move) | test(catalog_payment_rules)'
   ```
2. Verbatim Python `#1348` repro (with rebuilt `managym/_managym*.so`): `Fire Nation Attacks` flashback is not offered under default `ManaFloats::Off` (no `PyAgentError`), and succeeds after pre-floating `{G}{G}` under `ManaFloats::All`.
3. `24d3a8` probe (`SOS` sealed `game_seed=780738` with `HeuristicPlayer(max_actions=64)`): completes cleanly past step 21 without `PyAgentError: empty non-terminal action space: PayOrNot`.

## Noun inventory

| Noun | Disposition | Notes |
|---|---|---|
| `cast_move_facts(from: Option<ZoneType>) -> FactMask` | **survives** (new helper) | Single mapping from a spell's origin zone to the `FactMask` bits mutated by `announce_spell_on_stack`: `STACK` always, `HAND` for `Hand`/`Library`, `GRAVEYARD` for `Graveyard`/`Exile`. Mirrors `TrackedState::move_object` (`game.rs:2901`). |
| `Game::cast_move_observed(player, object) -> bool` | **survives** (new helper) | Single O(1) fast-path guard deciding whether a pre-move spell needs a CR 601.2a `announce_spell_on_stack` fork: `false` if already on `Stack`; `true` if `from == Some(Battlefield)`, or `(board.reads.facts \| board.arithmetic.reads.facts).has(cast_move_facts(from))`, or `spell_cost_reads_cast_move(player, object) == Some(true)`. |
| `Game::spell_cost_reads_cast_move` | **survives** | Still needed for cost modifiers on the spell itself (`functioning_object_statics(object)`) and `NextSpellCost` effects, which are not battlefield layer statics. Called only inside `cast_move_observed`. |
| `Game::payable_announced_cost` | **survives** | Existing CR 601.2a `fork_unobserved()` + `announce_spell_on_stack` probe for direct `probe_spell_cost` callers. |
| `payable_harmonize_cost`'s inline `FactMask::GRAVEYARD` check | **collapsed** into `cast_move_observed` | Handled upfront in `probe_spell_cost` (before dispatching to `payable_harmonize_cost`) and `castable_mana_value`, eliminating duplicate graveyard-read logic. |
| `mana_parts_reads` (`compiler/facts.rs`) | **survives** (widened) | Must record `FactMask::GRAVEYARD` for mana-ability costs `ExileFromGraveyard`, `Forage`, `CollectEvidence`, and scan `ability.mana_exile()` clause zones/predicates (plus `Hand` for hand-discard/exile costs if present). Fixes `Rubble Rouser`, `Molt Tender`, `Thornvault Forager`, and `Cryptex`. |
| `StateReads::zone` & `LibraryTop` (`compiler/facts.rs`) | **survives** (widened) | Map `ZoneType::Library` and `LibraryTop`/`LibraryTopOf` to `FactMask::HAND`, matching `TrackedState::move_object` and `PlayerQuantity::CardsInLibrary`. |
| `legal_spell_targets` self-exclusion (`play.rs:6867`) | **survives** (widened) | Exclude `Target::GraveyardCard(object)` and `Target::ExiledCard(object)` alongside `Target::StackSpell(object)` so pre-move target checks never treat the casting card itself as a legal graveyard/exile target. |
| CR 730.1 runtime rollback on empty `PayOrNot` | **deleted / rejected** | Silent rollback after offering an unpayable cast creates zero-progress loops (the same broken `CastSpell` stays in `Priority`) and hides offer/payment drift. `managym` preserves the strict invariant that every offered `ActionSpace` action is completable and fails loud with `AgentError` if violated. |
| Migration-only pieces | *None* | No snapshot, schema, wire-format, or public API changes; stays patch-clean for `0.4.2`. |

## Source of truth & affected surfaces

- **Canonical source of truth for zone-move sensitivity:**
  - `StateReads` / `FactMask` in [facts.rs](file:///Users/jack/.lf/workspaces/manabot-c912e343/0d0113-fix-empty-payornot/managym/src/compiler/facts.rs) aggregated into `LayerBoard.reads` and `LayerBoard.arithmetic.reads` ([statics.rs](file:///Users/jack/.lf/workspaces/manabot-c912e343/0d0113-fix-empty-payornot/managym/src/flow/statics.rs#L1451-L1478)).
  - `CostModification::reads_cast_move` in [cost_modification.rs](file:///Users/jack/.lf/workspaces/manabot-c912e343/0d0113-fix-empty-payornot/managym/state/src/cost_modification.rs#L146-L153).
- **Affected consumers (all pre-move castability and pricing entry points):**
  1. `Game::castable_mana_value` ([action.rs](file:///Users/jack/.lf/workspaces/manabot-c912e343/0d0113-fix-empty-payornot/managym/src/flow/action.rs#L2758-L2790)) — serves both Priority offers (`priority_play_routes`, `action.rs:2688`) and Resolution cast offers (`resolution_cast_candidates`, `decision.rs:7191`). After pre-move `cast_source_prohibited` and `aftermath_prohibits`, if `cast.origin.is_none() && self.cast_move_observed(player, object)`, forks once via `fork_unobserved()` + `announce_spell_on_stack`, refreshes post-move `cast_prohibitions`, and runs `free_cast_offered` / `check_cast_prohibitions` / `cast_branch_cost` on the post-move state.
  2. `Game::probe_spell_cost` ([play.rs](file:///Users/jack/.lf/workspaces/manabot-c912e343/0d0113-fix-empty-payornot/managym/src/flow/play.rs#L2423-L2482)) — serves direct callers (`can_pay_cast`, `legal_x_values`, autotapper `mana.rs:10469`, unit tests). Checks `cast.origin.is_none() && self.cast_move_observed(player, object)` **before** `payable_harmonize_cost` and `emerge`/`mode` probing so direct callers also fork once and never double-fork when called from `castable_mana_value`.
  3. `Game::payable_cast_branch` ([play.rs](file:///Users/jack/.lf/workspaces/manabot-c912e343/0d0113-fix-empty-payornot/managym/src/flow/play.rs#L3730)) — replace `self.spell_cost_reads_cast_move(player, object) != Some(true)` with `cast.origin.is_some() || !self.cast_move_observed(player, object)`.
  4. `Game::fixed_cast_price` ([play.rs](file:///Users/jack/.lf/workspaces/manabot-c912e343/0d0113-fix-empty-payornot/managym/src/flow/play.rs#L3487-L3518)) — when `cast.origin.is_none() && self.cast_move_observed(player, object)`, quote on the `announce_spell_on_stack` fork so priority UI/observation price quotes match CR 601.2f.
  5. `catalog_payment_rules_report_graveyard_and_exile_reads` ([profile.rs](file:///Users/jack/.lf/workspaces/manabot-c912e343/0d0113-fix-empty-payornot/managym/src/flow/mana/profile.rs#L1170-L1242)) — extend `mentions_zone` to flag `ExileFromGraveyard`, `Forage`, `CollectEvidence`, and `Hand`/`Library` reads on payment rules across the entire card catalog.
- **Absent / error states:**
  - If `announce_spell_on_stack` fails on the probe fork, `castable_mana_value` / `payable_announced_cost` returns `None` (spell not offered).
  - If an empty non-terminal `ActionSpace` is still somehow reached at runtime, `tick.rs:168` continues to return `Err(AgentError("empty non-terminal action space: ..."))` rather than panicking or looping.

## Boundaries & security

- **Performance budget:** On ordinary boards (no zone-reading statics/CDAs/mana abilities and no move-reading cost modifiers), `cast_move_observed` is a single cached `LayerBoard` bitmask check + existing `spell_cost_reads_cast_move` fast path — zero `Game` forks. On boards with a zone-reading rule, `castable_mana_value` forks **at most once** per candidate spell instead of per X/mode/alternative/harmonize branch.
- **Debug-build cross-check budget:** Widening `probe_spell_cost`'s `debug_assert!` to run whenever `cast.origin.is_none() && sacrifices.is_none()` adds one `fork_unobserved()` per unflagged pre-move `probe_spell_cost` in debug builds only. Verify during Pass 1 that debug `cargo nextest` stays well within the 285s test budget (especially `search_tests` / `interchangeable`); if any hot debug loop regresses badly, scope the `debug_assert!` to `castable_mana_value` (once per offer) rather than inner loops while keeping the full cross-check invariant.
- **Patch compatibility:** Zero changes to `PUBLIC_MODULES`, serialized snapshot/replay formats, `Observation`, `PolicyInput`, or `CardDefId` contracts — safe for `0.4.2`.
- **Security:** Pure deterministic rules engine logic with no auth, secrets, outbound network, or untrusted external input; `lf security-review` is not needed.

## What goes

- **Deleted / collapsed in this change:**
  - Bespoke `board.arithmetic.reads.facts.has(FactMask::GRAVEYARD)` check inside `payable_harmonize_cost` (`play.rs:2511-2516`) — subsumed by `cast_move_observed` in `probe_spell_cost`.
  - Narrow `moves != Some(Some(false))` guard on `probe_spell_cost`'s `debug_assert!` (`play.rs:2475-2479`) — replaced by unconditional pre-move cross-check (when `cast.origin.is_none() && sacrifices.is_none()`).
- **Exclusions (not in this PR; file as follow-up engine Tasks per steer):**
  - Ring 3: one-step offer-validity conformance probe across priority actions.
  - Ring 4: multi-set native rollout soak suite (`TLA`, `SOS`, `TDM`, `FIN`, etc.).
  - Changing `ManaFloats::Usable` semantics to speculatively pre-float mana when no spell is directly castable (existing contract keeps `ManaFloats::All` for unrestricted priority floating).

## Passes

### Pass 1 — Ring 1 core invariant & catalog reads (proves #1348 and `24d3a8` both fixed)
1. Update `managym/src/compiler/facts.rs`:
   - Include `FactMask::GRAVEYARD` in `mana_parts_reads` for `has_graveyard_exile_cost()`, `has_collect_evidence_cost()`, and `has_forage_cost()`, and scan `ability.mana_exile()` zones/predicates (plus hand-cost check).
   - Map `ZoneType::Library` and `LibraryTop`/`LibraryTopOf` to `FactMask::HAND` in `StateReads`.
2. Strengthen `catalog_payment_rules_report_graveyard_and_exile_reads` in `managym/src/flow/mana/profile.rs` to catch `ExileFromGraveyard`, `Forage`, `CollectEvidence`, and `Hand`/`Library` reads across the catalog.
3. Add `cast_move_facts` and `Game::cast_move_observed` in `managym/src/flow/play.rs`; wire into `castable_mana_value` (`action.rs`), `probe_spell_cost`, `payable_cast_branch`, and `fixed_cast_price` (`play.rs`); collapse `payable_harmonize_cost`'s custom graveyard check; widen `legal_spell_targets` self-exclusion and `probe_spell_cost`'s `debug_assert!`.
4. Run debug `cargo nextest` on `managym-engine` payment/casting/profile tests to verify the widened `debug_assert!` and catalog test pass with no regressions or timeout issues.

### Pass 2 — Ring 2 matrix tests, Python verification & Ring 3–4 follow-up Tasks
1. Add Rust regression tests covering the dynamic-mana × zone-move matrix:
   - `#1348` (`Dragonfly Swarm` + `Raucous Audience` + `Fire Nation Attacks` flashback, both `ManaFloats::Off` unoffered and `ManaFloats::All` pre-float succeeds).
   - `24d3a8` (`Rubble Rouser` + `Tome Blast` flashback as sole graveyard card vs 2+ graveyard cards).
   - `Molt Tender`, `Thornvault Forager` (`Forage`), `Cryptex` (`CollectEvidence`) casting from graveyard.
   - Hand-size CDA / static + power-dependent mana dork (`Hand -> Stack`).
   - Exile-reading and library-reading mana/static (`Exile -> Stack`, `Library -> Stack`).
   - Target legality shrinking across move (flashback spell targeting power ≥ 4 creature when `Dragonfly Swarm` drops 4 → 3).
2. Rebuild `managym/_managym*.so` via `scripts/build_managym_extension.py` (under `/usr/bin/lockf`) and verify both the verbatim Python `#1348` repro and `24d3a8` (`SOS` sealed `game_seed=780738`, `HeuristicPlayer(max_actions=64)`).
3. Run debug `cargo nextest` on affected engine + `tla` + `sos` card suites, `cargo fmt --all -- --check`, and `cargo clippy --workspace --all-targets`.
4. File two follow-up engine Tasks via `lf work create` for Ring 3 (one-step offer-validity conformance probe) and Ring 4 (multi-set native rollout soak), and record the `24d3a8` finding and Ring 1–4 guardrail summary for the PR.
