# Plan: Fold `reserve_caller_payment_counters` into `reserve_mana_callers` and rename `SourceReservation::sacrifice()`

## Outcome & demo

- `PaymentModel` walks `suspended.decisions()` in one place (`Game::reserve_mana_callers`) with zero double-registration between saved `CoupledPayment.reservations` and simulated-board replays in `CoupledSearch::reserved_model` (which reads only in-flight mana activations through `Game::reserve_mana_upfronts`), so additive reservations (`SourceReservation::Counters` and any future additive reservation) cannot double-subtract.
- `SourceReservation::sacrifice()` is renamed to `SourceReservation::holds_in_place()` across its definition and all 5 call sites in `managym/src/flow/mana.rs`, matching its actual "permanent must stay on the battlefield until the reserved cost commits" semantics.

**Demo (headless acceptance check):**

```bash
CARGO_BUILD_JOBS=2 cargo nextest run --manifest-path managym/Cargo.toml -p managym-engine --lib --test-threads 2 flow::mana::
```

New regression tests under `flow::mana::tests::manual_payment::coupled_boards` prove:
1. A coupled board with a counter-reserving outer caller (`Decision::Payment` and `Decision::ManaSpend(Announced)`) underneath a suspended `Decision::ManaUpfront` subtracts the reserved counter once (not twice) both before and after `complete_upfront`, keeping a counter-removing mana ability that needs the remaining counter legal.
2. A coupled board with `Decision::ManaSpend(Announced)` after mana abilities have closed (`CostStage::Costs`) still keeps mana abilities closed inside `CoupledSearch::reserved_model`.
3. A suspended `Decision::ManaUpfront` with `activation.remove_counters` and `activation.sacrificed()` does not leak into `coupled.reservations` and does not double-subtract.
4. A tapped-return payment (`CoupledPayment.tapped_return`, web-slinging) over a suspended `Decision::ManaUpfront` whose chosen sacrifice is the only tapped creature is still unpayable, before and after `complete_upfront` (see "Second reader of saved reservations").
5. For each closed-stage caller (`PendingChoice::Pay`, `Decision::ManaSpend(Announced)`, `Decision::Payment`, `Decision::ManaSpend(Resolution)`), the root model from `payment_model_with_help` and the fork model from `CoupledSearch::reserved_model` both have mana abilities closed.

## Source of truth & affected surfaces

### Root cause
`CoupledPayment.reservations` and `CoupledSearch::reserved_model` had overlapping ownership of `suspended.decisions()`:
- `payment_model_with_help` walked `suspended.decisions()` via both `reserve_caller_payment_counters` and `reserve_mana_callers`. Both pushed outer-caller reservations (and `ManaUpfront`'s `activation.sacrificed()`) into `coupled.reservations` via `model.reserve(...)`.
- `CoupledSearch::reserved_model` then replayed all of `self.payment.reservations` AND called `game.reserve_mana_callers(self.payment.player, &mut model)` on the simulated fork, whose `suspended_decision` still contained those same outer callers (until popped or cleared) as well as any live `ManaUpfront`.
- Boolean reservations happened to be idempotent under replay; `SourceReservation::Counters` (`cost.available -= amount`) was additive, forcing PR #1065 (`00ead7684`) to split a parallel `reserve_caller_payment_counters` walk.

### Chosen mechanism
Two lifetimes, two entry points, no mode flag. A caller's hold is either fixed for the whole search or read from each board; the function name says which.

1. **Root callers** (`Decision::Payment`, `Decision::Behold`, `Decision::ManaSpend { completion: Announced | Resolution }`) — never created, mutated, or committed during `CoupledSearch`. They stay on a fork's `suspended_decision` until popped or cleared (`coupled.rs:425-433`, `:814`, `:852`), which is why a fork must not read them again.
   - `Game::reserve_mana_callers(&self, player, model)` is the one root walk over `suspended.decisions()`, called only from `payment_model_with_help`. Its outer-caller arms persist into `coupled.reservations` via `model.reserve(...)`; `reserve_announced_counters` folds into `reserve_announced_payment`.
   - `Decision::Payment(progress)` and `Decision::ManaSpend { completion: Resolution(progress) }` are one payment one step apart and share one arm body. Receipt counters are reserved for every such caller (as `reserve_caller_payment_counters` does today, and for `Decision::Behold`); only the `close_mana_abilities` call stays behind `progress.player == player && !progress.mana_abilities_open()`. Do not move the counter reservation under that guard.
   - **Closed stage (CR 601.2g→h) is a root fact.** `Game::mana_abilities_closed` (`mana.rs:4247`, sole caller `coupled.rs:945`) gains `Decision::ManaSpend { player: spender, completion: Announced(payment) | Resolution(progress) }`, so the fork closes for exactly the decisions the root walk closes for. Today neither side closes for `Resolution`; closing on both is the rule finished, closing on the fork alone would be a new root/fork split. Demo test 5 pins the parity.
   - A fork that has popped `ManaSpend(Announced)` now stays closed (today the fork walk stops closing once the decision is gone). That is intended: 601.2h does not reopen.
   - The fork's close passes `awaiting_return = !tapped_return_holds(fork)`, while `reserve_announced_payment` passed `awaiting_return_needs_tap(player, payment)` on the fork. At `ManaSpend(Announced)` the root model is built by `payment_model` with `tapped_return: None` (`paying()` is `None`), so the fork's value is `false`. `Game::finish_mana_payment` (`payment.rs:3471`) refuses to start the spend while a tapped return is awaited and spending mana taps nothing, so the dropped value is also `false`; assert that in the test for scenario 2 rather than assuming it.

2. **In-flight mana activations** (`Decision::ManaUpfront`, including one inside `SpendCompletion::Upfront`, which `suspended.decisions()` already yields) — created, mutated, and committed to the board during `CoupledSearch`.
   - One per-decision helper `Game::reserve_mana_upfront(&self, permanent, activation, sacrifice_remaining, reserve: impl FnMut(SourceReservation))`, always wired to `|r| model.reserve_source(r)`. It never receives `&mut PaymentModel`, so no `ManaUpfront` hold can reach `coupled.reservations`.
   - `reserve_mana_callers` calls it from its `ManaUpfront` arm (root). `Game::reserve_mana_upfronts(&self, model)` is the fork entry: the same walk filtered to `ManaUpfront`, calling the same helper. `CoupledSearch::reserved_model` calls only this. No `CallerReservations` enum: a two-value scope whose values select disjoint arms is two functions.

### Second reader of saved reservations
`coupled.reservations` is not only replayed into models. `CoupledPayment::leaves` (`coupled.rs:259`) reads it to exclude promised-away permanents from tapped-return candidates (`tapped_return_holds` `:273`, `tapped_return_reachable` `:679`), and `graveyard_source_reps` (`:156`) reads it to keep reserved permanents out of interchangeable folds. Today `activation.sacrificed()` of a root `ManaUpfront` is saved (`mana.rs:4294`), so `leaves(chosen)` is true while the chosen permanent is still on the fork's battlefield. Routing it through `reserve_source` makes `leaves(chosen)` false until `complete_upfront` removes the permanent.

Demo test 4 decides this. If the answer moves, keep the hold live rather than re-saving it: `CoupledSearch` asks the fork's `ManaUpfront` (`activation.sacrificed()` and `source_departure`) wherever it asks `payment.leaves(id)` with a fork in hand. `source_departure` of a root upfront is already absent from `leaves` today, so this closes that gap too. If the answer does not move, leave `leaves` alone and keep the test as the witness.

*Alternatives passed over:*
- Keeping outer callers on `fork.state.suspended_decision` instead of `coupled.reservations`: fails because `CoupledSearch::expand` rejects non-mana top decisions, `PaymentCandidate::Spend` must pop `ManaSpend` before evaluating trailing obligations, and `CoupledPayment::leaves` / `graveyard_source_reps` read `self.reservations`.
- Rewriting `ManaUpfront.frame.completion` to strip outer callers from forks: invasive tree rewriting and still fails before `PaymentCandidate::Spend` pops `ManaSpend`.

### Affected surfaces (all crate-internal to `managym-engine`)
- `managym/src/flow/mana.rs`:
  - `SourceReservation::sacrifice` → `SourceReservation::holds_in_place` + 5 call sites (`:2301`, `:2304`, `:2319`, `:2324`, `:4962`).
  - `Game::reserve_mana_callers` (root walk), `Game::reserve_mana_upfronts` (`pub(super)`, fork walk), `Game::reserve_mana_upfront` (per-decision helper).
  - Fold `reserve_announced_counters` into `reserve_announced_payment`; remove the separate call in `payment_model_with_help` (`:4217`) and remove `reserve_caller_payment_counters` (`:4219`, `:4822-4843`).
  - Extend `Game::mana_abilities_closed` (`:4247-4258`) for `Decision::ManaSpend(Announced | Resolution)`; the root walk closes for `ManaSpend(Resolution)` in the same arm as `Decision::Payment`.
- `managym/src/flow/mana/coupled.rs`:
  - `CoupledSearch::reserved_model` (`:942`): call `game.reserve_mana_upfronts(&mut model)`.
  - `CoupledPayment::leaves` readers (`:273`, `:679`) only if demo test 4 moves.
- `managym/src/flow/mana/tests/manual_payment/coupled_boards.rs`:
  - Add focused regression tests for the five scenarios in Outcome & demo.

No public API, Python binding, serialized schema, wire format, observation, or doc contract changes.

## Boundaries & security

- **Performance:** Strictly fewer passes over `suspended.decisions()` (`payment_model_with_help` walks once instead of twice; `CoupledSearch::reserved_model` skips outer-caller work on every simulated board, including the `awaiting_return_needs_tap` candidate scan it ran per board under `ManaSpend(Announced)`). Zero added allocations or struct size growth (`size_of::<Game>()` unchanged).
- **Security:** Internal rules/payment refactor only; no auth, secrets, outbound data, or untrusted input boundaries touched. `lf security-review` is not needed.

## What goes

- `Game::reserve_caller_payment_counters` (`managym/src/flow/mana.rs:4820-4843`) — folded into `Game::reserve_mana_callers`.
- Direct `self.reserve_announced_counters(payment, &mut model)` call in `payment_model_with_help` (`managym/src/flow/mana.rs:4217`) — folded into `Game::reserve_announced_payment`.
- `SourceReservation::sacrifice` (`managym/src/flow/mana.rs:1199`) — renamed to `SourceReservation::holds_in_place`.
- `model.reserve(...)` leak for `activation.sacrificed()` (`managym/src/flow/mana.rs:4294`) — routed through `reserve_mana_upfront` (`model.reserve_source`).

Excluded: no changes to `PaymentModel::reserve_mana_activation` behavior for `exact_payable`, no changes to `PaymentReceipt`, `CostStage`, scene projection, or Academy UI.

## Review targets

None open. Built review of `154933533` (2026-12-12): all five demo scenarios met by `flow::mana::coupled::reservations`; run with `cargo test` here because this host has no `cargo nextest`.

## Deferred findings

For `ship-review`:

1. **Fold `CoupledPayment::leaves` and `upfront_departures` (this work, ~10 lines, `mana/coupled.rs`).** `tapped_return_holds` and `tapped_return_reachable` each write `!self.leaves(id) && !departing.contains(&id)`. Both `leaves` callers hold a game, so one method taking the game can return saved plus live departures. Behavior is correct today.
2. **Closed-stage predicate has two spellings (separate outcome, ~half a day).** `mana_abilities_closed` and the closing arms of `reserve_mana_callers` / `reserve_announced_payment` list the same decisions; scenario 5 pins parity. One close behind `mana_abilities_closed(player)` needs a single owner for "awaiting a tapped return", which reaches `mana/help.rs`.
3. **Note:** `graveyard_source_reps` reads `upfront_departures(self.game)` (root, not fork). Matches main's behavior and can only over-exclude.
4. **Behavior notes for the PR body:** `ManaSpend(Resolution)` now closes mana abilities on root and fork; an announced payment closes only for its payer (main closed for whoever asked the model); a fork that pops `ManaSpend(Announced)` stays closed.

## Passes

- Implemented in `154933533`. Five reservation witnesses in `managym/src/flow/mana/coupled/reservations.rs` and the existing manual counter-payment test pass. Eligibility reads live upfront departures through the shared reservation walk. Full engine, Python binding, and verifier checks are deferred to pre-PR validation and CI.
