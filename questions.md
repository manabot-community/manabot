# MTG-765 kickoff notes (headless)

## Assumption taken

- **No speculative code changes; recommend closing `MTG-765` as already resolved by `fe7c4155a` (`MTG-770`).**
  - Reproducing on freshly synced `main` (`b094b5ad5`) with debug assertions enabled gave `314 ms` (128 commands, 0 failures) and `434 ms` (terminal at 226/256 commands, 5 Krenko activations, 0 failures) on `semantic_conformance coverage --cards m13.krenko_mob_boss --seed 24301`, and `0.42 s` total on `m13::krenko_doubles_a_wide_goblin_board_within_the_case_budget` (500→999 tokens + 499-attacker decline).
  - Commit `fe7c4155a`'s `.lf/scratch/plan.md` explicitly noted that it resolved `MTG-765`, and both `managym/cards/tests/cards/m13.rs` and `.github/workflows/ci.yml` already enforce the regression gate.
  - **Passed over:** refactoring `declined_interchangeable_attacker` (`managym/src/flow/interchangeable.rs`) or decoupling `pending_triggers_mut()` / `next_trigger_id()` from `TrackedState::writes` (`managym/src/flow/game.rs`). Neither is backed by a failing or slow bounded Krenko fixture on `main` (total wide-board test runtime is 0.42 s vs 30 s budget), and modifying them without profiling justification would violate the instruction against speculative optimizations.
