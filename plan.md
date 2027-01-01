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
| `cast_move_facts(from) -> FactMask` | **collapsed** into `FactMask::zone_move(from, to)` | The move is a *write*, and `TrackedState::move_object` (`game.rs:2901-2917`) already computes its mask inline (`HAND` for `Hand`/`Library`, `GRAVEYARD` for `Graveyard`/`Exile`). Extract that expression into one `FactMask::zone_move(from: Option<ZoneType>, to: ZoneType)` and call it from `move_object` (behavior-neutral) and from the cast guard as `FactMask::zone_move(from, Stack) \| FactMask::STACK`. No second table that "mirrors" the first. |
| `Game::cast_move_observed(player, object) -> bool` | **survives** (new, private to the owner below) | Reads-vs-write test for the CR 601.2a move: `false` if already on `Stack`; `true` if `from == Some(Battlefield)`, or `(board.reads.facts \| board.arithmetic.reads.facts).has(zone_move(from, Stack) \| STACK)`, or `spell_cost_reads_cast_move(player, object) == Some(true)`. Called from exactly one place. |
| `Game::announced_cast(player, object, cast) -> Announced<'_>` | **survives** (new, the single owner) | The one place that answers "on which state is this cast judged?" (CR 601.2a). Returns the game in place when `cast.origin.is_some()` or `!cast_move_observed`, a `fork_unobserved()` + `announce_spell_on_stack` fork (with the stack `ObjectId` and announced `CastChoices`) otherwise, and `None` when the announcement fails. `castable_mana_value`, `probe_spell_cost`, `fixed_cast_price` and `payable_cast_branch` all ask it; none repeats `cast.origin.is_none() && cast_move_observed(..)`. |
| `Game::spell_cost_reads_cast_move` | **survives** | Distinct behavior: it is the only reader of modifiers that never reach `LayerBoard` reads — the spell's own statics (`functioning_object_statics(object)`) and `NextSpellCost` player effects. For board-sourced modifiers it is now redundant with the board mask (see Deferred findings 1). Called only inside `cast_move_observed`. |
| `Game::payable_announced_cost` | **survives** (debug oracle only) | Always-fork pricing, kept as the right-hand side of the `debug_assert!` cross-check. Production paths fork through `announced_cast`; nothing else calls this. |
| `payable_harmonize_cost`'s inline `FactMask::GRAVEYARD` check | **collapsed** into `cast_move_observed` | Handled upfront in `probe_spell_cost` (before dispatching to `payable_harmonize_cost`) and `castable_mana_value`, eliminating duplicate graveyard-read logic. |
| `mana_parts_reads` (`compiler/facts.rs`) | **survives** (widened) | Today it reads the condition, tap, sacrifice, cost modifiers and output, and never looks at `ability.costs`. Add `StateReads::payment_cost(&PaymentCost)` as an **exhaustive `match` with no `_` arm** and fold every entry of `ability.costs` through it: graveyard/exile-paying variants record `GRAVEYARD`, hand-paying variants (`Discard`, `DiscardMatching`, `Reveal`, `ExileFromHand`) record `HAND`, `All`/`AnyOf` recurse, selectors go through `StateReads::selector`. A new cost variant then fails to compile until its reads are declared. Fixes `Rubble Rouser`, `Molt Tender`, `Thornvault Forager`, and `Cryptex`. |
| `StateReads::zone` & `LibraryTop` (`compiler/facts.rs`) | **survives** (widened) | Map `ZoneType::Library` and `LibraryTop`/`LibraryTopOf` to `FactMask::HAND`, matching `TrackedState::move_object` and `PlayerQuantity::CardsInLibrary`. |
| `legal_spell_targets` self-exclusion (`play.rs:6867`) | **survives** (widened) | Exclude `Target::GraveyardCard(object)` and `Target::ExiledCard(object)` alongside `Target::StackSpell(object)` so pre-move target checks never treat the casting card itself as a legal graveyard/exile target. |
| `catalog_payment_rules_report_graveyard_and_exile_reads` string list (`profile.rs:1170`) | **survives unchanged** | It greps serialized JSON for `"Graveyard"`/`"Exile"`; that spelling match is what missed `ExileFromGraveyard`. Do not grow the string list: the exhaustive `payment_cost` match covers costs at compile time and the widened `debug_assert!` covers behavior. Replacing the grep with a `Walk` visitor is Deferred finding 3. |
| CR 730.1 runtime rollback on empty `PayOrNot` | **deleted / rejected** | Silent rollback after offering an unpayable cast creates zero-progress loops (the same broken `CastSpell` stays in `Priority`) and hides offer/payment drift. `managym` preserves the strict invariant that every offered `ActionSpace` action is completable and fails loud with `AgentError` if violated. |
| Migration-only pieces | *None* | No snapshot, schema, wire-format, or public API changes; stays patch-clean for `0.4.2`. |

## Source of truth & affected surfaces

- **Canonical source of truth for zone-move sensitivity:**
  - `StateReads` / `FactMask` in [facts.rs](file:///Users/jack/.lf/workspaces/manabot-c912e343/0d0113-fix-empty-payornot/managym/src/compiler/facts.rs) aggregated into `LayerBoard.reads` and `LayerBoard.arithmetic.reads` ([statics.rs](file:///Users/jack/.lf/workspaces/manabot-c912e343/0d0113-fix-empty-payornot/managym/src/flow/statics.rs#L1451-L1478)).
  - `CostModification::reads_cast_move` in [cost_modification.rs](file:///Users/jack/.lf/workspaces/manabot-c912e343/0d0113-fix-empty-payornot/managym/state/src/cost_modification.rs#L146-L153).
- **Affected consumers (each asks `announced_cast` once; none re-derives the guard):**
  1. `Game::castable_mana_value` ([action.rs](file:///Users/jack/.lf/workspaces/manabot-c912e343/0d0113-fix-empty-payornot/managym/src/flow/action.rs#L2758-L2790)) — serves Priority offers (`priority_play_routes`, `action.rs:2688`) and Resolution cast offers (`resolution_cast_candidates`, `decision.rs:7191`). After the pre-move `cast_source_prohibited` and `aftermath_prohibits` checks it takes `announced_cast` and runs `free_cast_offered` / `check_cast_prohibitions` / `cast_branch_cost` on the returned state. On a fork the `prohibitions` slice comes from the fork's own `LayerBoard`, not the caller's pre-move window. Everything below sees `cast.origin.is_some()` and stays in place, so a candidate forks at most once.
  2. `Game::probe_spell_cost` ([play.rs](file:///Users/jack/.lf/workspaces/manabot-c912e343/0d0113-fix-empty-payornot/managym/src/flow/play.rs#L2419-L2478)) — direct callers (`can_pay_cast`, `legal_x_values`, autotapper `mana.rs:10469`, unit tests). Takes `announced_cast` as its first statement, before the harmonize, emerge and mode dispatch, replacing the `moves == Some(Some(true))` branch.
  3. `Game::payable_cast_branch` ([play.rs](file:///Users/jack/.lf/workspaces/manabot-c912e343/0d0113-fix-empty-payornot/managym/src/flow/play.rs#L3730)) — `priced_by_mode` holds only when `announced_cast` stays in place.
  4. `Game::fixed_cast_price` ([play.rs](file:///Users/jack/.lf/workspaces/manabot-c912e343/0d0113-fix-empty-payornot/managym/src/flow/play.rs#L3487-L3518)) — quotes `effective_spell_cost` on the `announced_cast` state so the priority price matches CR 601.2f.
- **Absent / error states:**
  - If `announce_spell_on_stack` fails on the probe fork, `castable_mana_value` / `payable_announced_cost` returns `None` (spell not offered).
  - If an empty non-terminal `ActionSpace` is still somehow reached at runtime, `tick.rs:168` continues to return `Err(AgentError("empty non-terminal action space: ..."))` rather than panicking or looping.

## Boundaries & security

- **Performance budget:** On boards whose reads miss the move's write mask, `cast_move_observed` is one cached `LayerBoard` bitmask check plus the existing `spell_cost_reads_cast_move` fast path — zero `Game` forks. Otherwise `castable_mana_value` forks **at most once** per candidate spell. The mask is coarser than "zone-reading rule" suggests: `layers.rs:1705-1716` sets `FactMask::HAND` for any resolved continuous effect outside five listed modifications (a control change, a land-type change), and `StateReads::include_card_pt` sets every revision bit. On such boards every hand cast forks the whole `Game` on each priority offer. Measure it rather than assume it: Pass 1 records forks per `castable_mana_value` call on a `bench_steps` run and checks `scripts/engine_budget.py`; if the budget moves, narrow the board bits (the widened `debug_assert!` proves any narrowing safe) before touching the rule.
- **Debug-build cross-check budget:** Widening `probe_spell_cost`'s `debug_assert!` to run whenever `cast.origin.is_none() && sacrifices.is_none()` adds one `fork_unobserved()` per unflagged pre-move `probe_spell_cost` in debug builds only. Verify during Pass 1 that debug `cargo nextest` stays well within the 285s test budget (especially `search_tests` / `interchangeable`); if any hot debug loop regresses badly, scope the `debug_assert!` to `castable_mana_value` (once per offer) rather than inner loops while keeping the full cross-check invariant.
- **Patch compatibility:** Zero changes to `PUBLIC_MODULES`, serialized snapshot/replay formats, `Observation`, `PolicyInput`, or `CardDefId` contracts — safe for `0.4.2`.
- **Security:** Pure deterministic rules engine logic with no auth, secrets, outbound network, or untrusted external input; `lf security-review` is not needed.

## What goes

- **Deleted / collapsed in this change:**
  - Bespoke `board.arithmetic.reads.facts.has(FactMask::GRAVEYARD)` check inside `payable_harmonize_cost` (`play.rs:2511-2516`) — subsumed by `announced_cast` at the top of `probe_spell_cost`.
  - The inline `hand`/`graveyard` mask expression in `TrackedState::move_object` (`game.rs:2901-2917`) — replaced by a call to `FactMask::zone_move`.
  - The `moves == Some(Some(true))` fork branch in `probe_spell_cost` and the `spell_cost_reads_cast_move(..) != Some(true)` guard in `payable_cast_branch` — both become `announced_cast`.
  - Narrow `moves != Some(Some(false))` guard on `probe_spell_cost`'s `debug_assert!` (`play.rs:2475-2479`) — replaced by unconditional pre-move cross-check (when `cast.origin.is_none() && sacrifices.is_none()`).
- **Exclusions (not in this PR; file as follow-up engine Tasks per steer):**
  - Ring 3: one-step offer-validity conformance probe across priority actions.
  - Ring 4: multi-set native rollout soak suite (`TLA`, `SOS`, `TDM`, `FIN`, etc.).
  - Changing `ManaFloats::Usable` semantics to speculatively pre-float mana when no spell is directly castable (existing contract keeps `ManaFloats::All` for unrestricted priority floating).

## Passes

### Pass 1 — Ring 1 core invariant & catalog reads (proves #1348 and `24d3a8` both fixed)
1. Update `managym/src/compiler/facts.rs`:
   - Add `StateReads::payment_cost` (exhaustive `match` over `PaymentCost`, no `_` arm) and fold `ability.costs` through it in `mana_parts_reads`.
   - Add `FactMask::zone_move(from, to)` and call it from `TrackedState::move_object` (`game.rs`).
   - Map `ZoneType::Library` and `LibraryTop`/`LibraryTopOf` to `FactMask::HAND` in `StateReads`.
2. Leave `catalog_payment_rules_report_graveyard_and_exile_reads` as it is and confirm it still passes; add one directed assertion that `mana_ability_reads` reports `GRAVEYARD` for `Rubble Rouser`, `Molt Tender`, `Thornvault Forager` and `Cryptex`.
3. Add `Game::announced_cast` (with private `cast_move_observed`) in `managym/src/flow/play.rs`; route `castable_mana_value` (`action.rs`), `probe_spell_cost`, `payable_cast_branch`, and `fixed_cast_price` (`play.rs`) through it; collapse `payable_harmonize_cost`'s custom graveyard check; widen `legal_spell_targets` self-exclusion and `probe_spell_cost`'s `debug_assert!`.
4. Run debug `cargo nextest` on `managym-engine` payment/casting/profile tests to verify the widened `debug_assert!` and catalog test pass with no regressions or timeout issues.
5. Count forks per `castable_mana_value` call on a local sequential `bench_steps` run (`CARGO_BUILD_JOBS=2`, `/usr/bin/time -l`) and run `scripts/engine_budget.py`; record the numbers for the PR.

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

## Docs

- [managym/README.md](file:///Users/jack/.lf/workspaces/manabot-c912e343/0d0113-fix-empty-payornot/managym/README.md): updated the CR 601.2a spell-announcement affordability description (replacing the narrower cost-reduction-only statement with board rules, mana-ability outputs/costs, and spell cost modifiers) and added the `Dragonfly Swarm` + `Raucous Audience` + `Fire Nation Attacks` pre-floating example under `Mana taps at priority and during payment`.

## Deferred findings

For `ship-review`. None blocks the outcome.

1. **Two analyzers answer "what does a cost modifier read".** `CostModification::reads_cast_move` with `value_reads_zones` / `condition_reads_zones` (`state/src/cost_modification.rs:146`) is zone-exact; `StateReads::cost_modification` (`compiler/facts.rs:286`) is revision-coarse. Once the board mask joins the guard with `||`, the exact analyzer only adds cases for modifiers that never reach the board (the spell's own statics, `NextSpellCost` effects). Collapsing to one means computing `StateReads` for those off-board modifiers and deleting `reads_cast_move`, its helpers and `SpellCostRecord::ReadsCastMove`. Separate outcome, about a day; check whether `SpellCostRecord` bits are serialized before removing one on the `0.4.x` line.
2. **`ManaFloats::Off` drops a legal line.** With the fix, Fire Nation Attacks is not castable by default even though tapping Raucous Audience first and then casting is legal play. "Payable before the move, unpayable after" is exactly the signal that pre-floating matters, so `ManaFloats::Usable` could offer the float from it. Recorded direction excludes changing `Usable` here; separate outcome against the GOAL's "complete legal choices".
3. **The catalog test matches spellings.** `mentions_zone` walks `serde_json::to_value` output, which `managym/AGENTS.md` rules out in favor of `Walk`/`Visitor`. Rewriting it as a visitor over typed zones is a separate small outcome.
4. **Fail-loud on a leaked offer is kept.** The Task text asked to check CR rollback handling; it was checked and rejected with reasons in the inventory. A residual leak still ends a training game with `AgentError`; Ring 3's conformance probe is the guard. No change.
5. *(note)* The probe and the real cast must stay the same code path after announcement. If `check_cast_prohibitions` is not re-run post-move in the real flow, the probe should not invent a stricter rule; verify while wiring consumer 1.

