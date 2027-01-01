# 5 Whys: Empty `PayOrNot` Action Space After Cast Zone Move (#1348 & Task 24d3a8)

## Incident Summary

- **What failed:** Casting a spell from a non-stack zone (graveyard, hand, exile, library) that reduced available mana upon moving to the stack (CR 601.2a) was still offered as a legal priority cast, then crashed during CR 601.2g-h payment with `AgentError("empty non-terminal action space: PayOrNot")` at `managym/src/flow/tick.rs:168`.
- **Two confirmed manifestations (same root cause):**
  1. **Issue #1348 (`TLA` Limited, seeds `780500` & `781501`, plus minimal repro):** Controlling 7 untapped lands (1 Mountain + 6 Forests), `Dragonfly Swarm` (power = noncreature, nonland cards in graveyard), and `Raucous Audience` (`{T}: Add {G}`, or `{G}{G}` if you control a creature with power 4+), with 4 noncreature, nonland cards in graveyard including `Fire Nation Attacks` (`Flashback {8}{R}`). Moving `Fire Nation Attacks` to the stack dropped `Dragonfly Swarm` from 4/3 to 3/3 and `Raucous Audience` from `{G}{G}` to `{G}` (8 mana available for `{8}{R}`).
  2. **Task `24d3a8` (`SOS` Sealed `game_seed=780738`, step 21 under `HeuristicPlayer`):** Controlling 4 untapped lands (2 Mountains + 2 Swamps) and `Rubble Rouser` (`{T}, Exile a card from your graveyard: Add {R}`), with `Tome Blast` (`Flashback {4}{R}`) as the sole card in graveyard. At step 20 `Rubble Rouser` counted `Tome Blast` as its own exile cost (5 mana). Moving `Tome Blast` to the stack emptied the graveyard, disabling `Rubble Rouser` (4 mana available for `{4}{R}`), crashing after `ChooseTarget` at step 21 with the identical `empty non-terminal action space: PayOrNot`.
- **Status:** Still open (kickoff complete; fix planned in `.lf/scratch/plan.md`, to ship in this branch).

## Causal Chain

1. **Why did `tick.rs:168` fail with `empty non-terminal action space: PayOrNot`?**
   `PendingChoice::Pay` (`CostComponent::Mana` via `take_announced_mana_actions` in `managym/src/flow/action.rs:3207`) produced zero actions because once the spell was on the stack (CR 601.2a), total available mana could no longer pay the locked cost (`{8}{R}` or `{4}{R}`).
   *(Note: Issue #1348's stack trace guess pointed at `mana_upfront_actions` / `decision.rs:4318`; in both reproduced cases the empty `PayOrNot` is emitted at `action.rs:3207` -> `compute_announced_mana_actions` for `PendingChoice::Pay`.)*

2. **Why was an unpayable cast offered at Priority in the first place?**
   At cast-offer time (`castable_mana_value` in `action.rs:2758` -> `probe_spell_cost` in `play.rs:2423`), the spell had not yet moved to the stack (`cast.origin.is_none()`). `probe_spell_cost` only forked through `payable_announced_cost` (CR 601.2a `announce_spell_on_stack`) when `spell_cost_reads_cast_move(player, object) == Some(true)`.

3. **Why did `spell_cost_reads_cast_move` return `None` in both #1348 and `24d3a8`?**
   `spell_cost_reads_cast_move` inspects only `CostModification` modifiers (`play_rules.spell_cost_modifiers`, `target_life_costs`, object statics, `player_spell_modifiers`). Neither board had any spell cost modifier — the zone-move dependency lived in **layer/payment board reads** (`board.reads.facts` and `board.arithmetic.reads.facts`):
   - In #1348, `Dragonfly Swarm`'s CDA already placed `FactMask::GRAVEYARD` into `board.reads.facts` and `board.arithmetic.reads.facts`, but `probe_spell_cost` never consulted `board.reads.facts | board.arithmetic.reads.facts` (only `payable_harmonize_cost` had a bespoke `FactMask::GRAVEYARD` check at `play.rs:2513`).
   - In `24d3a8`, `Rubble Rouser`'s mana ability had an `ExileFromGraveyard` cost, and `mana_parts_reads` (`managym/src/compiler/facts.rs:697`) never scanned `ability.costs` for `ExileFromGraveyard`, `Forage`, `CollectEvidence`, or `mana_exile`, so `FactMask::GRAVEYARD` wasn't even recorded for `Rubble Rouser`, `Molt Tender`, `Thornvault Forager`, or `Cryptex`.

4. **Why didn't existing debug assertions or catalog tests catch either gap?**
   - In `play.rs:2475`, the debug cross-check `debug_assert!(moves != Some(Some(false)) || cost == self.payable_announced_cost(...))` was gated on `moves == Some(Some(false))` — meaning it only ran when a cost modifier existed and claimed not to read the move. With zero cost modifiers (`moves == Some(None)`), the cross-check never executed.
   - In `managym/src/flow/mana/profile.rs:1170`, `catalog_payment_rules_report_graveyard_and_exile_reads()` scanned serialized JSON for exact strings `"Graveyard"` or `"Exile"`, which missed `"ExileFromGraveyard"`, `"Forage"`, and `"CollectEvidence"`.
   - No unit test or conformance probe checked that casting a card from graveyard/hand/exile/library under dynamic mana / zone-reading statics agrees with post-move affordability.

5. **Contradicting / clarifying evidence on CR 730.1 runtime rollback:**
   Silent runtime rollback on empty `PayOrNot` inside `tick()` would **not** prevent a broken cast offer from being re-offered identically on the very next priority window (creating zero-progress loops for RL/search/heuristics and masking offer-vs-payment drift). `managym`'s engine contract is that every action in `ActionSpace` is legally completable, and `AgentError("empty non-terminal action space: ...")` is the fail-loud invariant alarm when an offer leaks. Meanwhile, legitimate MTG pre-floating (`Raucous Audience` tapped at priority to float `{G}{G}` before casting `Fire Nation Attacks`) already works under `ManaFloats::All` (and `ManaFloats::Usable` when another spend is present) without any rollback.

## Concentric-Circles Prevention

### Ring 1 — Code & Type Invariants *(in this PR)*
1. **Unified CR 601.2a cast-move guard (`cast_move_observed` + `cast_move_facts`):** Check `(board.reads.facts | board.arithmetic.reads.facts).has(cast_move_facts(from))` alongside `spell_cost_reads_cast_move(player, object) == Some(true)` (and `from == Some(ZoneType::Battlefield)`), covering `Graveyard`/`Exile` (`FactMask::GRAVEYARD`), `Hand`/`Library` (`FactMask::HAND`), and `Stack` (`FactMask::STACK`) in one O(1) bitmask test.
2. **Single post-move fork at the top of castability (`castable_mana_value`) plus direct-caller guard (`probe_spell_cost`, `fixed_cast_price`):** Fork once via `fork_unobserved()` + `announce_spell_on_stack` so targets, modes, X, prohibitions, harmonize, and payment all evaluate on the exact CR 601.2a post-move state (with zero double-forking once `cast.origin.is_some()`). Collapse `payable_harmonize_cost`'s bespoke `FactMask::GRAVEYARD` check into the same rule.
3. **Complete `mana_parts_reads` and `StateReads::zone` (`managym/src/compiler/facts.rs`):** Record `FactMask::GRAVEYARD` for mana-ability `ExileFromGraveyard`, `Forage`, and `CollectEvidence` costs, scan `ability.mana_exile()` zones/predicates, and include `FactMask::HAND` for `ZoneType::Library` / `LibraryTop`.
4. **Catalog & debug-build invariants:**
   - Strengthen `catalog_payment_rules_report_graveyard_and_exile_reads` in `profile.rs` to catch `ExileFromGraveyard`, `Forage`, `CollectEvidence`, and `Hand`/`Library` reads across every card in the catalog.
   - Widen `probe_spell_cost`'s `debug_assert!` so debug builds cross-check in-place `cost == self.payable_announced_cost(...)` even when no cost modifier is present (whenever `cast.origin.is_none()` and `sacrifices.is_none()`).

### Ring 2 — Dynamic-Mana × Zone-Move Matrix Tests *(in this PR)*
Add focused Rust regression tests (plus verify the Python `#1348` and `24d3a8` repros):
- **Graveyard → Stack:**
  - `#1348`: `Dragonfly Swarm` + `Raucous Audience` + 7 lands + 4 graveyard spells (`Fire Nation Attacks` flashback) — unoffered under `ManaFloats::Off`; floating `{G}{G}` first under `ManaFloats::All` unlocks and completes the cast cleanly.
  - `24d3a8`: `Rubble Rouser` (`ExileFromGraveyard` mana ability) + 4 lands + `Tome Blast` flashback as sole graveyard card — unoffered; adding a second graveyard card makes it castable and completable.
  - `Molt Tender` / `Thornvault Forager` (`Forage`) / `Cryptex` (`CollectEvidence`) casting from graveyard when the cast card was needed for the graveyard cost.
  - Threshold / delirium / graveyard-count mana ability shrinking when casting from graveyard.
- **Hand → Stack:**
  - Hand-size CDA creature (e.g. `Maro` / hand-size P/T static) + `Raucous Audience` / power-based mana dork when casting the 4th card from hand drops power from 4 to 3.
  - Cost modifier / affinity reading hand size or creature power.
- **Exile → Stack & Library → Stack:**
  - Casting from exile with a play grant when an exile-reading static/mana ability changes across the move.
  - Casting from library top when a library-size-reading static/mana ability changes across the move.
- **Target / X / mode legality across move:**
  - Flashback spell targeting a creature with power ≥ 4 when `Dragonfly Swarm` drops from 4 to 3 (verifying `castable_mana_value` catches non-payment castability changes too).

### Ring 3 — One-Step Offer-Validity Conformance Probe *(follow-up engine Task)*
- Add a reusable engine conformance harness that, at sampled priority states across games, forks and steps every offered `CastSpell` (and `ActivateAbility`) action through its immediate choice / payment entry to assert no offered priority action ever lands on an empty non-terminal `ActionSpace` (or unexpected `AgentError`).

### Ring 4 — Multi-Set Native Rollout Soak *(follow-up engine Task)*
- Add a bounded multi-set (e.g. `TLA`, `SOS`, `TDM`, `FIN`, `BRO`, `LCI`) seeded `HeuristicPlayer` / native-rollout soak suite (e.g. CI/nightly or dedicated engine test target) catching rare cross-card interactions like 1-in-4,000 `SOS` sealed seed `780738` and 2-in-100 `TLA` Limited seeds before release.

## Verification

- Rust debug `cargo nextest` passes the Ring 1 catalog test, widened `debug_assert!` across existing payment/casting/card suites, and the full Ring 2 matrix.
- Rebuilt `managym` Python extension passes both the verbatim `#1348` Python repro (no `Fire Nation Attacks` flashback offer without pre-floating, no `PyAgentError`) and the `24d3a8` `SOS` sealed `game_seed=780738` `HeuristicPlayer` game to completion.
- Follow-up engine Tasks filed for Ring 3 and Ring 4.
