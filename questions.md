# Assumptions noted during headless kickoff

1. **Per-player battlefield token cap = 250 (`TOKEN_CREATION_LIMIT = 250`).**
   - Matches MTG Arena's production 250-token per-player limit, keeps games finishing naturally (no forced truncation/crash/false draw), and leaves all existing tests, replays, and `bench_states` (`max size = 64`) byte-for-byte unchanged.
   - Reversible: single constant at the `ProposedEvent::CreateTokens` choke point if a different ceiling is preferred later.
   - Passed over: (a) truncating/failing the game on token overflow (wastes winning eval deals), (b) drawing the game (falsely draws a won position), and (c) engine-level token aggregation (`Permanent.count`) (disproportionate rewrite across snapshots/replays/UI).

2. **Include the three observed `O(N^2)` wide-board fixes in the same change.**
   - Directly observed on MSH Deal 14 (`untap_all_permanents` 9.0 s at 4,095 tokens, `retain_payable_teamwork_taps`/`split_teamwork_taps` 2.2 s/step at 1,065 tokens, `interchangeable_with_any_permanent` `O(A * C)` pairs). Fixing them alongside the 250-token cap keeps even a capped 250-token board in the low-millisecond range with zero API/schema changes.
   - Excluded: `CoupledMemoTable` search caps (not implicated in MSH Deal 1/4/14 probes).

3. **Concept review: the token creation limit is the engine's first intentional departure from Oracle text.**
   - The engine guide says to model rules after the CR, and outcomes are judged from CR/Oracle. The CR has no token limit; `{1}{G}{G}{G}: create X Squirrels` at 250 will create none.
   - Proceeding with the limit because the alternatives are worse here: a draw is not CR 104.4b (the activation is voluntary) and eval replays failed games under the same key; counted token stacks are the exact fix but rewrite snapshots, replays and UI.
   - Hard to undo once used: a replay recorded from a game that reached the limit only reproduces under the same limit. Changing 250 later needs the value carried in the replay or those replays failing closed.
   - Named `TOKEN_CREATION_LIMIT` (not "max tokens per player"): control changes and spell copies are not limited, so "a player controls at most 250" would be a false invariant.
   - Not verified here: that MTG Arena's limit is exactly 250 per player. The number is the plan's; any value near it bounds memory equally.

4. **Pass 2 uses the MSH cohort in `examples/bench_states/msh.rs` and debug measurements.** The harness caps explicit sizes at 64, so only `token-swarm` accepts up to 250. Both decline steps took under 5 ms in debug at the limit, so leave interchangeability unchanged. Release checks belong to review or CI under the implement instructions.
5. **Check a free Teamwork payment once.** The baseline recorded 503 layer builds when picking a contributor at 250. Debug verification repeats the payment on a board fork for each equivalent contributor. When all candidates tap free and have enough positive power, a single completion check covers any first choice. Keep per-class verification for mixed payments.

6. **Compression.** Keep the 250 limit and the existing benchmark checkpoints. Use the shared Mountain and Lightning Bolt to hold priority if the same steps remain measurable. The Teamwork caller already filters out every first tap that strands the power cost, so independent free taps need only one mana check.
