# Assumptions noted during headless kickoff

1. **Per-player battlefield token cap = 250 (`MAX_TOKENS_PER_PLAYER = 250`).**
   - Matches MTG Arena's production 250-token per-player limit, keeps games finishing naturally (no forced truncation/crash/false draw), and leaves all existing tests, replays, and `bench_states` (`max size = 64`) byte-for-byte unchanged.
   - Reversible: single constant at the `ProposedEvent::CreateTokens` choke point if a different ceiling is preferred later.
   - Passed over: (a) truncating/failing the game on token overflow (wastes winning eval deals), (b) drawing the game (falsely draws a won position), and (c) engine-level token aggregation (`Permanent.count`) (disproportionate rewrite across snapshots/replays/UI).

2. **Include the three observed `O(N^2)` wide-board fixes in the same change.**
   - Directly observed on MSH Deal 14 (`untap_all_permanents` 9.0 s at 4,095 tokens, `retain_payable_teamwork_taps`/`split_teamwork_taps` 2.2 s/step at 1,065 tokens, `interchangeable_with_any_permanent` `O(A * C)` pairs). Fixing them alongside the 250-token cap keeps even a capped 250-token board in the low-millisecond range with zero API/schema changes.
   - Excluded: `CoupledMemoTable` search caps (not implicated in MSH Deal 1/4/14 probes).
