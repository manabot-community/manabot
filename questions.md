# Open assumptions recorded during headless kickoff (`f6d22a`)

1. **Collect-evidence phase lives inside `Decision::ManaUpfront` (after `mana_cost == 0`) rather than inside `complete_mana_upfront`'s `costs` `Frame`.**
   - Reversible if we ever unify all upfront graveyard exiles later, but required here because `CoupledSearch` simulates `Decision::ManaUpfront` directly (whereas `Decision::Payment`/`SelectObjects` bail out of coupled search) and live card selection must filter against outer payment obligations.
2. **All `CollectEvidence` mana abilities route through `CoupledPayment` via `ActivationFacts::collect_evidence` + dominance-pruned MV/class branching rather than extending `matcher.rs`'s bipartite max-flow.**
   - Disjoint MV subset-sum packing cannot be represented in unit-weight network flow, and `Cryptex` already forces `CoupledPayment` via its `PutCounters` `mana_suffix`. Dominance pruning caps branching for `CollectEvidence(3)` to at most 3 MV classes per step regardless of graveyard size, with zero cost on boards without collect-evidence mana abilities.
3. **`Molt Tender`'s existing `graveyard_exile` execution path (`Effect::select_cards` in `complete_mana_upfront`) is left untouched.**
   - Avoids widening scope or altering `Molt Tender`'s existing action spaces/replays while still preventing double-spending between `Cryptex` and `Molt Tender` via `reserved_graveyard_exiles()` and `CoupledSearch::reserved_model`.
4. **In `ManaPayment::Auto`, once a player selects enough graveyard cards to reach `evidence_value >= min_value`, `Auto` auto-clicks `PayCost` (matching `Decision::Payment(CostComponent::CollectEvidence)`), while `Manual` mode continues offering both extra graveyard `SelectCard`s and `PayCost`.**
   - Reversible in a 2-line order change in `Game::automatic_payment_action` if interactive `Auto` mode should instead pause for optional overshoot.
5. **Evidence is chosen after the mana fee, not with the tap/sacrifice choices before it (concept review).**
   - Keeps every legal pick (a card a fee-funding mana ability just put in the graveyard) at the price of re-suspending `Decision::ManaUpfront` after `SpendCompletion::Upfront`. Changing the order later only reshapes replays of fee-bearing collect-evidence mana abilities, which no printed card has (Cryptex's fee is zero unless a cost modifier adds one).
6. **`ManaUpfrontActivation` gains exactly one serialized key, `collect_evidence` (concept review).**
   - The running total is derived from the receipt and no "finished" flag is stored. A key shipped on `0.4.x` stays until `0.5.0`, so the smaller shape is the one to freeze; adding a stored total later is an append, removing one is not.

7. Omitted the proposed pure Obligation variant. ActivationFacts routes the board and suspended caller through CoupledPayment, which strips the native prefix, and pure_finish removes mutating sources. No pure consumer needs to price evidence.
8. When a board reads the graveyard or an outer predicate distinguishes cards, probe individual cards to preserve identity. The ordinary case prunes by mana value. Revisit only with a measured slow fixture.
9. Use the extension helper with the debug Maturin profile for this pass to respect the implement restriction on release builds.
10. Keep the three unrelated SLD/PWCS memberships that the older local bulk snapshot would delete from cn2.tsv and eoe.tsv.
