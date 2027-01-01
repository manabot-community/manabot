# Questions — Task 3d8dcd (issue #1361)

## Assumptions taken in concept review (reversible)

- **Auto's damage preference is bounded, not globally minimal.** Assumed acceptable: no life-suffix mode when suffix-free taps cover the cost, and none where the same tap's suffix-free mode pays its pip. Global minimum needs 0/1-cost augmentation; deferred.
- **`is_bare_tap()` widening waits for a measurement** (plan Pass 3). Assumed the issue is closed by the index alone.
- **Life-suffix identity is `facts.life`**, not `facts.life || life_delta != 0`. Assumed synthetic test activations can set the fact.

## Needs a person only if it happens

- Auto now taps different lands on painland/Talisman boards, so life totals after an Auto cast change. If `tests/model/test_pinned_pilot.py` diverges, re-recording (`scripts/pinned_pilot.py record`) is a declared break: stop and ask. Not yet run; no pinned deck is known to contain these cards.

- Put the real cast regression in mana/tests/manual_payment.rs to reuse payment_game and cast_only_card. The implement step limits verification to focused debug tests, leaving release stress and replay checks to review or CI.

- Used one exact witness for the Pass 3 probe. The release priority workload remains a separate check. Filed the two engine follow-ups without starting Runs because lf work create requires --run for --flow code.
