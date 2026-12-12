# Questions

## Concept review, 2026-12-12 (plan pass, no code yet)

Assumptions taken without an answer; all reversible, all crate-internal.

1. **No `CallerReservations` enum.** The plan now has a root walk (`reserve_mana_callers`) and a fork walk (`reserve_mana_upfronts`) sharing one per-decision helper. Assumed "fold the two caller walks into one" means one walk at the root and no overlapping ownership, not one function name.
2. **`ManaSpend(Resolution)` closes mana abilities on root and fork.** Today neither side closes for it; the original plan closed the fork only. Assumed finishing the rule on both sides is wanted over preserving the gap. Revert by dropping `Resolution` from both `mana_abilities_closed` and the root arm.
3. **A root `ManaUpfront`'s chosen sacrifice leaving `CoupledPayment::leaves`** is decided by demo test 4, not by argument. If the test moves, `leaves` readers ask the fork's upfront.

## Implementation, 2026-12-12

- Put the focused witnesses in `managym/src/flow/mana/coupled/reservations.rs`, beside the private search code, so they can inspect fork models and commit the real upfront transition without widening visibility.
- Use the same upfront reservation walk for the fork model and for return/graveyard eligibility. The eligibility checks read held departures from the current board, including the activation's own departure cost.
- Announced payments reserve costs across players and close mana abilities only for the payer, matching the fork's closed-stage query.

## Compression

Keep live upfront departures cached once per tapped-return scan. The shared predicate reads saved reservations in place so it needs no extra collection for them.
