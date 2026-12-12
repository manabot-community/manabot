# Questions

## Concept review, 2026-12-12 (plan pass, no code yet)

Assumptions taken without an answer; all reversible, all crate-internal.

1. **No `CallerReservations` enum.** The plan now has a root walk (`reserve_mana_callers`) and a fork walk (`reserve_mana_upfronts`) sharing one per-decision helper. Assumed "fold the two caller walks into one" means one walk at the root and no overlapping ownership, not one function name.
2. **`ManaSpend(Resolution)` closes mana abilities on root and fork.** Today neither side closes for it; the original plan closed the fork only. Assumed finishing the rule on both sides is wanted over preserving the gap. Revert by dropping `Resolution` from both `mana_abilities_closed` and the root arm.
3. **A root `ManaUpfront`'s chosen sacrifice leaving `CoupledPayment::leaves`** is decided by demo test 4, not by argument. If the test moves, `leaves` readers ask the fork's upfront.
