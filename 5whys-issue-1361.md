# #1361 — Stress States on BRO painlands

Nightly on bfedd2e1b failed one of 1,255 states. The 16-land priority/search cell took 24,191 calls against 20,000. The plan records an exact local reproduction (1,298 plans, 17,393 states, at most 36 calls per plan). Auto players also lost access to twelve extra lands for the turn. The real Siege Rhino regression went from 16 taps to four taps and three damage in bdd3a1873. Release work counts await review.

## Why the cost grew

1. The priority workload accumulated many small searches. Its largest individual plan took 36 calls. A single runaway search would not explain the total.
2. Repeated feasibility and witness queries entered exact search because the index could neither prove the colored demand nor rule it out.
3. The matcher treated every life write as incomplete, even after the board profile had proved it independent and the demand spent no life. This included opponent gain with zero payer delta.
4. Exact search tried fixed colorless taps before activated colors and accepted the first legal witness. Surplus generic production stays legal. A legality check alone admits all 16 taps for four pips.
5. The PR workflow runs the sentinel subset in managym/perf/stress_states.json. BRO painlands were outside those nine names. The nightly run exercised the larger board.

## Prevention and verification

- Ring 1, implemented in bdd3a1873. Share one tap capacity between free and verified life-changing outputs. Match painless modes first, then augment. Keep life obligations on ordered search when needed. This bounds taps for the single-unit cast without promising global damage minimization.
- Ring 2, this change. Compare tiny mixed boards with exhaustive spends, replay witnesses, and check low life, pinned modes, alternate pip payments, filters and shared exile. Keep the 16-land game assertion for the visible consequence.
- Ring 3, this change. Scan registered suffixes on plain boards and require indexed witnesses for verified single-unit taps. Follow-up 9141ae covers PR selection of changed benchmark scenarios. Verify a non-sentinel change runs against unchanged ceilings.
- Ring 4, follow-up f663f9. Seed bounded rollouts with redundant mana and shrink excess-tap witnesses. Require the old 16-land failure as a control. A rules oracle can confirm legality but cannot reject a legal surplus tap.

Before landing, run the release BRO state and compare calls at 4, 8 and 16, then run sentinels and replay checks. Include Fixes #1361 and the capacity, exhaustive and catalog guards in the PR description.
