# Plan: Fold `reserve_caller_payment_counters` into `reserve_mana_callers` and rename `SourceReservation::sacrifice()`

## Outcome & demo

- `PaymentModel` walks `suspended.decisions()` in one place (`Game::reserve_mana_callers`) with zero double-registration between saved `CoupledPayment.reservations` and simulated-board replays in `CoupledSearch::reserved_model`, so additive reservations (`SourceReservation::Counters` and any future additive reservation) cannot double-subtract.
- `SourceReservation::sacrifice()` is renamed to `SourceReservation::holds_in_place()` across its definition and all 5 call sites in `managym/src/flow/mana.rs`, matching its actual "permanent must stay on the battlefield until the reserved cost commits" semantics.

**Demo (headless acceptance check):**

```bash
CARGO_BUILD_JOBS=2 cargo nextest run --manifest-path managym/Cargo.toml -p managym-engine --lib --test-threads 2 flow::mana::
```

New regression tests under `flow::mana::tests::manual_payment::coupled_boards` prove:
1. A coupled board with a counter-reserving outer caller (`Decision::Payment` and `Decision::ManaSpend(Announced)`) underneath a suspended `Decision::ManaUpfront` subtracts the reserved counter once (not twice) both before and after `complete_upfront`, keeping a counter-removing mana ability that needs the remaining counter legal.
2. A coupled board with `Decision::ManaSpend(Announced)` after mana abilities have closed (`CostStage::Costs`) still keeps mana abilities closed inside `CoupledSearch::reserved_model`.
3. A suspended `Decision::ManaUpfront` with `activation.remove_counters` and `activation.sacrificed()` does not leak into `coupled.reservations` and does not double-subtract.

## Source of truth & affected surfaces

### Root cause
`CoupledPayment.reservations` and `CoupledSearch::reserved_model` had overlapping ownership of `suspended.decisions()`:
- `payment_model_with_help` walked `suspended.decisions()` via both `reserve_caller_payment_counters` and `reserve_mana_callers`. Both pushed outer-caller reservations (and `ManaUpfront`'s `activation.sacrificed()`) into `coupled.reservations` via `model.reserve(...)`.
- `CoupledSearch::reserved_model` then replayed all of `self.payment.reservations` AND called `game.reserve_mana_callers(self.payment.player, &mut model)` on the simulated fork, whose `suspended_decision` still contained those same outer callers (until popped or cleared) as well as any live `ManaUpfront`.
- Boolean reservations happened to be idempotent under replay; `SourceReservation::Counters` (`cost.available -= amount`) was additive, forcing PR #1065 (`00ead7684`) to split a parallel `reserve_caller_payment_counters` walk.

### Chosen mechanism
Partition caller reservations cleanly by lifecycle inside one `Game::reserve_mana_callers(&self, player: PlayerId, model: &mut PaymentModel, scope: CallerReservations)` walk (`enum CallerReservations { All, UpfrontOnly }`):

1. **Static outer callers** (`Decision::Payment`, `Decision::Behold`, `Decision::ManaSpend { completion: Announced | Resolution }`) — never created, mutated, or committed during `CoupledSearch`, and stripped/popped from simulated forks (`coupled.rs:433`, `:814`, `:852`).
   - Visited **only** when `scope == CallerReservations::All` (initial `payment_model_with_help`).
   - Persisted into `coupled.reservations` via `model.reserve(...)` (including `reserve_announced_counters`, folded directly into `reserve_announced_payment`).
   - Never revisited by `CoupledSearch::reserved_model` (`CallerReservations::UpfrontOnly`), making double-registration of any current or future outer reservation structurally impossible.
   - Because `CoupledSearch::reserved_model` skips `Decision::ManaSpend` under `UpfrontOnly`, extend `Game::mana_abilities_closed` (`mana.rs:4247`, whose sole caller is `coupled.rs:945`) to also check `Decision::ManaSpend { player: spender, completion: Announced(payment) | Resolution(progress) }` so closed-stage announced/resolution spends keep closing mana abilities in coupled search.

2. **Live in-flight mana activations** (`Decision::ManaUpfront`, including one wrapped inside `SpendCompletion::Upfront` which `suspended.decisions()` already yields) — created, mutated, and committed to the board during `CoupledSearch`.
   - Visited for both `All` and `UpfrontOnly` via a helper `Game::reserve_mana_upfront(&self, permanent, activation, sacrifice_remaining, reserve: impl FnMut(SourceReservation))` wired strictly to `|r| model.reserve_source(r)`.
   - Because `reserve_mana_upfront` does not receive `&mut PaymentModel`, it is compile-time impossible for any `ManaUpfront` reservation (now or future) to call `model.reserve(...)` and leak into `coupled.reservations`. This also fixes `activation.sacrificed()` (`mana.rs:4294`), which previously pushed into `coupled.reservations` via `model.reserve(...)`.

*Alternatives passed over:*
- Keeping outer callers on `fork.state.suspended_decision` instead of `coupled.reservations`: fails because `CoupledSearch::expand` rejects non-mana top decisions, `PaymentCandidate::Spend` must pop `ManaSpend` before evaluating trailing obligations, and `CoupledPayment::leaves` / `graveyard_source_reps` read `self.reservations`.
- Rewriting `ManaUpfront.frame.completion` to strip outer callers from forks: invasive tree rewriting and still fails before `PaymentCandidate::Spend` pops `ManaSpend`.

### Affected surfaces (all crate-internal to `managym-engine`)
- `managym/src/flow/mana.rs`:
  - `SourceReservation::sacrifice` → `SourceReservation::holds_in_place` + 5 call sites (`:2301`, `:2304`, `:2319`, `:2324`, `:4962`).
  - `CallerReservations` enum (`pub(super)`), `Game::reserve_mana_callers`, `Game::reserve_mana_upfront`.
  - Fold `reserve_announced_counters` into `reserve_announced_payment`; remove the separate call in `payment_model_with_help` (`:4217`) and remove `reserve_caller_payment_counters` (`:4219`, `:4822-4843`).
  - Extend `Game::mana_abilities_closed` (`:4247-4258`) for `Decision::ManaSpend(Announced | Resolution)`.
- `managym/src/flow/mana/coupled.rs`:
  - `CoupledSearch::reserved_model` (`:942`): call `game.reserve_mana_callers(self.payment.player, &mut model, CallerReservations::UpfrontOnly)`.
- `managym/src/flow/mana/tests/manual_payment/coupled_boards.rs`:
  - Add focused regression tests for the three scenarios in Outcome & demo.

No public API, Python binding, serialized schema, wire format, observation, or doc contract changes.

## Boundaries & security

- **Performance:** Strictly fewer passes over `suspended.decisions()` (`payment_model_with_help` walks once instead of twice; `CoupledSearch::reserved_model` skips outer-caller work on every simulated board). Zero added allocations or struct size growth (`size_of::<Game>()` unchanged).
- **Security:** Internal rules/payment refactor only; no auth, secrets, outbound data, or untrusted input boundaries touched. `lf security-review` is not needed.

## What goes

- `Game::reserve_caller_payment_counters` (`managym/src/flow/mana.rs:4820-4843`) — folded into `Game::reserve_mana_callers`.
- Direct `self.reserve_announced_counters(payment, &mut model)` call in `payment_model_with_help` (`managym/src/flow/mana.rs:4217`) — folded into `Game::reserve_announced_payment`.
- `SourceReservation::sacrifice` (`managym/src/flow/mana.rs:1199`) — renamed to `SourceReservation::holds_in_place`.
- `model.reserve(...)` leak for `activation.sacrificed()` (`managym/src/flow/mana.rs:4294`) — routed through `reserve_mana_upfront` (`model.reserve_source`).

Excluded: no changes to `PaymentModel::reserve_mana_activation` behavior for `exact_payable`, no changes to `PaymentReceipt`, `CostStage`, scene projection, or Academy UI.

## Passes

Single coherent pass:
1. Refactor `managym/src/flow/mana.rs` and `managym/src/flow/mana/coupled.rs`:
   - Rename `SourceReservation::sacrifice()` → `SourceReservation::holds_in_place()` and update all 5 call sites.
   - Introduce `CallerReservations::{All, UpfrontOnly}` and `Game::reserve_mana_upfront`; fold `reserve_announced_counters` into `reserve_announced_payment` and `reserve_caller_payment_counters` into `reserve_mana_callers`; delete `reserve_caller_payment_counters`.
   - Extend `Game::mana_abilities_closed` to cover `Decision::ManaSpend(Announced | Resolution)`.
   - Update `CoupledSearch::reserved_model` to pass `CallerReservations::UpfrontOnly`.
2. Add the 3 coupled-board regression tests in `managym/src/flow/mana/tests/manual_payment/coupled_boards.rs`.
3. Verify:
   - `CARGO_BUILD_JOBS=2 cargo nextest run --manifest-path managym/Cargo.toml -p managym-engine --lib --test-threads 2 flow::mana::`
   - `CARGO_BUILD_JOBS=2 cargo check --manifest-path managym/Cargo.toml -p managym --features python`
   - `CARGO_BUILD_JOBS=2 cargo nextest run --manifest-path managym/Cargo.toml --profile ci --ignore-default-filter --test-threads 2 -p managym-engine` (plus `uv run --no-sync python scripts/verify_plan.py run --base HEAD` to match CI selection).
