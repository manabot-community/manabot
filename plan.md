# Fix MSH `Game::finish_published_choice` runaway memory/quicksort hang

## Root cause (verified by probes)

Local probes against the MSH held-out corpus (`experiments/data/msh/pools-v1/corpus.json`, deals 1/4/14 = seeds 97001/97004/97014) and `sample` profiling isolated two compounding defects inside `Game::finish_published_choice`:

1. **Unbounded exponential token doubling (`ProposedEvent::CreateTokens` / `allocate_tokens`).**
   - Deal 14 (`seed 97014`; also Deals 3 and 7) contains **The Unbeatable Squirrel Girl** (`{1}{G}{G}{G}: Create X 1/1 green Squirrel creature tokens, where X is the number of Squirrels you control`, no tap cost) alongside 17 lands + 3 `Undercover Skrull`s (plus `Multiversal Incursion`).
   - Each activation doubles the controlled Squirrel count (`2^k`). In Deal 14 (`ps=0` random probe), Squirrels jumped `32 -> 64 -> 264 -> 1,065` across three turns; ~20–24 activations (~6–10 turns of a policy activating the ability instead of swinging) produce `1M–16.7M` tokens (~39.5 GiB across `GameState::objects`, `permanents`, `ZoneManager`, `EventBatch`, `ActionSpace`, and `ReferenceCensus::by_object` sorting via `slice::sort::unstable::quicksort`).
   - Existing guards never fire: `PolicyInput` folds identical tokens into one node (`count += node.count`), so `ObservationCapacity` never trips; voluntary activations clear `MandatoryLoopWatch`; and 24 activations stay far below `max_commands = 10_000`.
   - Deals 1 and 4 contain no exponential cards and finished 192 mixed heuristic/random probe games cleanly (<2 ms/step); they appeared in the stalled worker log because `manabot/eval/vector.py` steps all active legs together in one `RecordedVectorEnv::step_outcomes` call.

2. **Three `O(N^2)` bottlenecks on wide token boards inside `Game::finish_published_choice`:**
   - **`untap_all_permanents` / `untap_permanent` (`managym/src/flow/zones.rs:481, 926`):** `untap_all_permanents` collects untapped permanents too and calls `untap_permanent` per permanent; each `self.state.untap(id)` invalidates `LayerBoard`, causing the next `cant_become_untapped(id)` to rebuild `LayerBoard` over all `N` permanents (measured **9.0 s** for one `PriorityPassPriority` step at `N = 4,095` Squirrels). CR 502.3 untaps simultaneously, so checking `tapped && !doesnt_untap && !cant_become_untapped` before mutating is both rules-exact and `O(N)`.
   - **`retain_payable_teamwork_taps` & `split_teamwork_taps` (`managym/src/flow/mana.rs:4985, 5184`):** `model.tap_competes` and `model.sources.iter().position(...)` linearly scan `model.sources` for every untapped creature/candidate (`O(N * M)`; measured **2.2 s/step** at `N = 1,065` Squirrels casting `Go Nuts!`).
   - **`interchangeable_with_any_permanent` (`managym/src/flow/interchangeable.rs:3193`):** materializes `pairs: Vec<(usize, usize, PermanentId, ObjectId)>` of all `(candidate, anchor)` pairs sharing a fingerprint (`O(A * C)` memory and time) before running `ReferenceCensus::run` (`by_object.sort_unstable()`).

## Outcome & demo

- **Outcome:** MSH (and all sets with token doublers such as `The Unbeatable Squirrel Girl`, `Krenko, Mob Boss`, `Council of Reeds`, `Doubling Season`, `Multiversal Incursion`) cannot explode memory or hang `VectorEnv::step_outcomes -> Game::finish_published_choice`. Each player can control at most `250` tokens on the battlefield (matching MTG Arena's 250-token limit), and wide-board untap, Teamwork tap-retention, and combat-decline equivalence checks stay linear (`O(N)`).
- **Headless demo / acceptance check:**
  1. New Rust regression test in `managym` activates `The Unbeatable Squirrel Girl`'s `I LOVE Squirrels!` ability 30+ times (enough for `2^30` tokens uncapped), advances across Untap, casts a Teamwork spell (`Go Nuts!`), and declares/declines attackers and blockers:
     - Token count controlled by seat 0 stays `<= 250`.
     - Zero extra `Object`s allocated once at cap; entire test completes in `< 1 s` with bounded memory.
  2. Run:
     ```sh
     /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=2 cargo test --manifest-path managym/Cargo.toml --no-run -p managym-engine -p managym-cards
     perl -e 'alarm 285; exec @ARGV' -- cargo nextest run --manifest-path managym/Cargo.toml --profile ci --test-threads 2 --ignore-default-filter -E 'test(squirrel_girl) | test(token_cap) | test(untap) | test(teamwork) | test(interchangeable)'
     ```
  3. Full validation before publish: `cargo nextest run --profile ci --ignore-default-filter`, `cargo check -p managym --features python`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets`, and a multi-seed MSH Deal 1/4/14 sweep finishing with peak RSS `< 300 MiB` and max step latency `< 50 ms`.

## Source of truth & affected surfaces

- **Canonical token creation choke point:** `ProposedEvent::CreateTokens` expansion in `managym/src/flow/proposed_event.rs` (`resolve_batch` around line 2573 + `allocate_tokens` around line 4064). Every gameplay token creation path (`Effect::CreateToken`, `Effect::CreateTokenCopy`, `Effect::Endure`, `Investigate`, `Game::create_token*`, triggers, and `AddTokens`/`MultiplyTokens`/`ReplaceTokenCreation` replacements) goes through this single site.
  - Define `pub const MAX_TOKENS_PER_PLAYER: usize = 250;` in `managym/src/flow/proposed_event.rs` (re-exporting/referencing from tests).
  - Replacements (`MultiplyTokens`, `AddTokens`, `ReplaceTokenCreation`) still run before expansion using saturating arithmetic (`i32::saturating_mul` / `saturating_add`), preserving replacement-choice order and all existing replacement tests.
  - At expansion time, compute the controller's current token count:
    `existing` = battlefield objects controlled by `effective_controller` with `ObjectKind::Token` (via `self.state.zones.battlefield_objects(effective_controller)`, which includes phased-out tokens), plus `queued` = already-expanded `ProposedEvent::ZoneMove { to: ZoneType::Battlefield, .. }` token entries in `batch.events` for `effective_controller`.
  - Compute `remaining = MAX_TOKENS_PER_PLAYER.saturating_sub(existing + queued)`. Allocate `min(primary, remaining)` primary tokens, decrement `remaining`, then allocate `min(extra, remaining)` for each `(source, extra)` in `added`.
  - When `remaining == 0`, `entries` is empty and the `CreateTokens` event expands to zero `ZoneMove`s (matching CR 608.2b / MTG Arena "do as much as you can"; `frame.created` receives only the tokens actually created).
- **Wide-board linear-time fixes:**
  - `managym/src/flow/zones.rs`:
    - `untap_permanent`: fast-return `false` if `!self.state.permanents[permanent_id].as_ref().is_some_and(|p| p.tapped)` before calling `cant_become_untapped`.
    - `untap_all_permanents`: filter `iter_battlefield_permanents(player)` by `tapped && !self.doesnt_untap(id) && !self.cant_become_untapped(id)` against the single pre-untap `LayerBoard`, then call an internal `untap_permitted_permanent(id)` helper (shared with `untap_permanent` after its restriction check) so `LayerBoard` is not rebuilt on each permanent.
  - `managym/src/flow/mana.rs`:
    - Index `model.sources` by `PermanentId` once (`FastHashMap<PermanentId, usize>`) inside `split_teamwork_taps` and `retain_payable_teamwork_taps` (and precompute the set of permanents referenced by `chosen_tap_uses`) so `tap_competes`, `same_role`, and `SourceClassCache` lookups are `O(1)` per creature instead of `O(M)` linear scans.
  - `managym/src/flow/interchangeable.rs`:
    - Rewrite `interchangeable_with_any_permanent` to avoid materializing `O(A * C)` `pairs`. Watch each unique anchor and matching-fingerprint candidate object once (`O(A + C)` in `WatchList`), run `ReferenceCensus::run` once, keep at most two distinct unnamed anchors per equivalence class within each fingerprint bucket (so a candidate equal to `anchor_0` can still match `anchor_1`), and test each unnamed candidate against its bucket's class representatives in `O(A + C)` time and memory.
- **Consumers & compatibility:**
  - `GameState` layout, snapshot JSON, `state_digest`, `Observation`, `PolicyInput`, `Experience`, Python bindings, and `manabot` eval code require **no** schema or API changes.
  - All existing `bench_states` (`sizes 1..=64`), conformance traces, Academy fixtures, and `main` replays have `<= 64` tokens per player and produce byte-for-byte identical hashes and digests.
  - Rebuild `managym/_managym*.so` if Python tests/eval checks are run locally; no Python changes are required.

## Boundaries & security

- **Scale limits:**
  - Battlefield tokens per player strictly bounded to `<= 250` (`<= 500` total across both seats), capping `GameState::objects` growth on repeated token-doubling activations to `0` new objects once at cap.
  - Single-step latency at 250 tokens across untap, Teamwork payment, and combat declarations stays `< 10 ms` (linear `O(N)` instead of multi-second `O(N^2)`).
  - Eval worker memory stays in the normal ~200–300 MiB RSS range instead of growing to 39.5 GiB.
- **Security:** Pure local rules-engine change; no auth, secrets, network/outbound data, or new untrusted input surfaces. `lf security-review` is not needed.

## What goes

- **Deleted:** No files, public symbols, tests, or fixtures are deleted. The obsolete `O(A * C)` `pairs` vector in `interchangeable_with_any_permanent` is replaced in place.
- **Exclusions:**
  - No `CoupledMemoTable` budget/cap changes (probes confirmed Deal 1/4/14 do not hang in coupled mana search).
  - No engine token-aggregation/stacking (`Permanent.count`) rewrite (high complexity, breaks snapshots/replays/UI; unnecessary once per-player tokens are capped at 250).
  - No `ObservationCapacity` / `AgentError` / `GameOutcome::Draw` forced termination on token creation (would needlessly truncate or draw winning games instead of letting them finish cleanly like MTG Arena).

## Passes

1. **Pass 1 — Per-player battlefield token cap at `ProposedEvent::CreateTokens` expansion (risk-first pass).**
   - Add `MAX_TOKENS_PER_PLAYER: usize = 250` and cap primary + `added` allocations against existing battlefield tokens (including phased-out) plus already-queued token entries in the same `EventBatch` in `managym/src/flow/proposed_event.rs`.
   - Ensure `entry.controller.unwrap_or(*controller)` is used as the controlled-by seat, and verify zero-allocation behavior when at cap (no `ZoneMove`s, no ETB triggers, no extra `Object`s).
   - Add focused unit/card tests covering:
     - `The Unbeatable Squirrel Girl` activated 30 times stays at exactly 250 Squirrel tokens and allocates 0 new objects once capped.
     - Partial cap boundary (e.g. 245 existing + create 20 -> 250 total, `frame.created` has 5; primary + `AddTokens` replacement splits remaining budget cleanly; multi-`CreateTokens` batch like `Multiversal Incursion` respects cumulative cap across the batch).
     - Opponent's 250-token cap is independent per player (`250` each).
   - Verify all existing token/replacement/MSH/cube tests pass with zero digest or behavior regressions.

2. **Pass 2 — Linearize wide-board untap, Teamwork tap-retention, and `interchangeable_with_any_permanent`, then run full validation.**
   - `managym/src/flow/zones.rs`: short-circuit untapped permanents in `untap_permanent` and pre-check `tapped && !doesnt_untap && !cant_become_untapped` once before the untap loop in `untap_all_permanents` (preserving stun-counter and `WhileSourceTapped` semantics).
   - `managym/src/flow/mana.rs`: build per-call `PermanentId -> usize` source index (and chosen-tap set) in `split_teamwork_taps` and `retain_payable_teamwork_taps` to remove `O(N * M)` scans.
   - `managym/src/flow/interchangeable.rs`: replace `O(A * C)` pair materialization in `interchangeable_with_any_permanent` with `O(A + C)` per-fingerprint equivalence-class checking (retaining up to two distinct anchors per class so `anchor != cand` stays exact).
   - Add regression tests for:
     - Simultaneous untap of 250 tapped tokens (verifying stun counters, `CantUntap`, and `WhileSourceTapped` behavior remain exact and fast).
     - `Go Nuts!` Teamwork tap selection with 250 Squirrel tokens.
     - `interchangeable_with_any_permanent` with 250 identical anchors and 250 candidates (including self-exclusion when a single anchor equals the candidate vs. two identical anchors).
   - Run full foreground validation: `cargo nextest run --profile ci --ignore-default-filter`, `cargo check -p managym --features python`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets`, and verify MSH Deal 1/4/14 multi-seed sweep completes cleanly with bounded RSS and step latency.
