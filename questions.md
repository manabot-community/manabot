# Headless Kickoff Assumptions (`b6fd14`)

- **Harness integration over new CLI/CI job:** Wired the priority-offer probe into `managym/src/conformance/bounded.rs` (`run_case`) instead of adding a new `semantic_conformance` subcommand or CI job. This automatically covers `fuzz` (32 cases × 512 commands in CI), `coverage` (`jou`, canary, changed cards, nightly), and `FailureReceipt` replay without bumping `FAILURE_SCHEMA_VERSION` (`3`) or touching `.github/workflows/ci.yml`.
- **Included `Action::ActivateCardAbility`:** Matched `Action::CastSpell | Action::ActivateAbility | Action::ActivateCardAbility` at priority states since `ActivateCardAbility` shares the same activation `PendingChoice` pipeline and catches off-battlefield activation bugs at negligible cost.

# Concept review (plan pass) assumptions

All reversible; changed in `plan.md` without waiting for an answer.

- **Walk stops at the next `Priority` space, not on a stage predicate.** The kickoff predicate matched `RootCompletion` and `Decision` variants inside `conformance/` and already missed `Decision::Behold`. Cost: an auto-passed cast is followed into its resolution choices, bounded by `MAX_FOLLOW_UP_CHOICES = 16`.
- **No per-case fork budget.** "Bound forks per fixture" is met by a derived bound, `(max_commands / 16 + 2) × MAX_PRIORITY_OFFER_FORKS_PER_SAMPLE` (4), so late-game samples are probed as often as early ones. Pass 1 timing can lower the per-sample number.
- **Fixtures are shared, not rebuilt.** The `#1348` and `780738` boards come from `flow/mana/tests/manual_payment/coupled_boards.rs` via `pub(crate)` test helpers; `managym` still does not depend on `manabot`'s Python sealed builder, and full sealed rollouts stay in Ring 4 (`3bf0de`).
- **Forged-offer error text follows the engine.** If the forged flashback cast is now rejected before `PayOrNot`, the test asserts that error instead.

# Implementation assumptions

- Use the README's "after N commands" in the error. The receipt's step remains zero-based.
- Remember the last priority sample's command count so a deferred sample at the end of a tape also satisfies the final boundary without forking twice.
- Keep the Rubble Rouser fixture's spare Mountain as a separate move so the original test still checks the transition on the same board.

# Compression assumptions

- Preserve the exact schema-v3 replay error string as the diagnostic contract. Keep choices as Actions until an error needs stable card keys. No caller consumes a separate failure struct.
- Treat a priority space with zero eligible offers as a completed sample. Only a non-priority state defers the check.

# QA assumptions

- Left the probe bounds and product code alone: the two probe-only timeouts (transmogrant_altar, bolgs_company) are solver cost, filed as bce69c. Whether they fail CI's nightly is unmeasured.
