# Open assumptions recorded during headless kickoff (`f6d22a`)

1. **Collect-evidence phase lives inside `Decision::ManaUpfront` (after `mana_cost == 0`) rather than inside `complete_mana_upfront`'s `costs` `Frame`.**
   - Reversible if we ever unify all upfront graveyard exiles later, but required here because `CoupledSearch` simulates `Decision::ManaUpfront` directly (whereas `Decision::Payment`/`SelectObjects` bail out of coupled search) and live card selection must filter against outer payment obligations.
2. **All `CollectEvidence` mana abilities route through `CoupledPayment` via `ActivationFacts::collect_evidence` + dominance-pruned MV/class branching rather than extending `matcher.rs`'s bipartite max-flow.**
   - Disjoint MV subset-sum packing cannot be represented in unit-weight network flow, and `Cryptex` already forces `CoupledPayment` via its `PutCounters` `mana_suffix`. Dominance pruning caps branching for `CollectEvidence(3)` to at most 3 MV classes per step regardless of graveyard size, with zero cost on boards without collect-evidence mana abilities.
3. **`Molt Tender`'s existing `graveyard_exile` execution path (`Effect::select_cards` in `complete_mana_upfront`) is left untouched.**
   - Avoids widening scope or altering `Molt Tender`'s existing action spaces/replays while still preventing double-spending between `Cryptex` and `Molt Tender` via `reserved_graveyard_exiles()` and `CoupledSearch::reserved_model`.
4. **In `ManaPayment::Auto`, once a player selects enough graveyard cards to reach `evidence_value >= min_value`, `Auto` auto-clicks `PayCost` (matching `Decision::Payment(CostComponent::CollectEvidence)`), while `Manual` mode continues offering both extra graveyard `SelectCard`s and `PayCost`.**
   - Reversible in a 2-line order change in `Game::automatic_payment_action` if interactive `Auto` mode should instead pause for optional overshoot.
