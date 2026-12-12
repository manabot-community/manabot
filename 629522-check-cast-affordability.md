# Check cast affordability against the announced board

Priority must offer a spell only when the payer can afford it after the card moves to the stack. The incidents in Work `e2f657` showed that a fixed casting cost can become unaffordable when the move changes the board. Moving Recursive Recruitment from the graveyard reduced Tarmogoyf's power and Loot, the Nexus's mana output by one. The repair adds zone dependencies to the affordability fast path. A test can detect a missed dependency by comparing that path with a fork that always moves the card first.

## Acceptance

- Use two deterministic fixtures with a one-mana swing, each tested at one mana short and exactly funded after announcement. Reuse the Recursive Recruitment flashback position in `managym/src/flow/mana/tests/manual_payment.rs`. Add a hand-size position. Maro and Loot are one option if Maro's power drops into a tie when the spell leaves the hand.
- At each of the four boundaries, compare ordinary preflight with the cost on a fork that has already announced the spell. The one-mana-short cases must be absent from priority. The exactly funded cases must remain available. Check that probing preserves the live spell's zone and mana pool.
- Temporarily bypass recognition of the graveyard and hand dependencies independently and observe a mismatch for each one-mana-short case before payment starts. Restore the checks and run the focused Rust tests using the repository's build and test concurrency limits.

## Implementation

Reuse `Game::payable_spell_cost` and the post-announcement pricing path in `managym/src/flow/play.rs`. `payable_announced_cost` already forks with `fork_unobserved`, calls `announce_spell_on_stack`, and prices the resulting spell. Put the comparison in test code with access to that path. If a fixture exposes a missing dependency, fix the shared arithmetic profile. Keep production payment and replay interfaces as they are and avoid extra forks during play. The two existing incident regressions still verify activation cost order and the recorded flashback command after cold restore.
