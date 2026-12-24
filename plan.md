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

- **Outcome:** MSH (and all sets with token doublers such as `The Unbeatable Squirrel Girl`, `Krenko, Mob Boss`, `Council of Reeds`, `Doubling Season`, `Multiversal Incursion`) cannot explode memory or hang `VectorEnv::step_outcomes -> Game::finish_published_choice`. A token creation stops once its controller controls `250` tokens (`TOKEN_CREATION_LIMIT`, after MTG Arena's limit). This is a limit on *creation*, not an invariant on control: control changes and permanent-spell copies (CR 608.3f) do not pass through `CreateTokens` and may carry a player past 250; both add at most a bounded number of objects per command, so memory stays bounded. Wide-board untap and Teamwork tap-retention stay linear (`O(N)`). The limit is the engine's one intentional departure from Oracle text and is documented as such (see Docs below).
- **Headless demo / acceptance check:**
  1. New Rust regression test in `managym` activates `The Unbeatable Squirrel Girl`'s `I LOVE Squirrels!` ability 30+ times (enough for `2^30` tokens uncapped), advances across Untap, casts a Teamwork spell (`Go Nuts!`), and declares/declines attackers and blockers:
     - Token count controlled by seat 0 stays `<= 250`.
     - `GameState::objects` length is unchanged by an activation at the limit. Tests assert structure (object counts, which permanents untapped), never wall-clock time; speed is measured by the `bench_states` state below.
  2. Run:
     ```sh
     /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=2 cargo test --manifest-path managym/Cargo.toml --no-run -p managym-engine -p managym-cards
     perl -e 'alarm 285; exec @ARGV' -- cargo nextest run --manifest-path managym/Cargo.toml --profile ci --test-threads 2 --ignore-default-filter -E 'test(squirrel_girl) | test(token_cap) | test(untap) | test(teamwork) | test(interchangeable)'
     ```
  3. Full validation before publish: `cargo nextest run --profile ci --ignore-default-filter`, `cargo check -p managym --features python`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets`, and a multi-seed MSH Deal 1/4/14 sweep finishing with peak RSS `< 300 MiB` and max step latency `< 50 ms`.

## Source of truth & affected surfaces

- **Canonical token creation choke point:** `ProposedEvent::CreateTokens` expansion in `managym/src/flow/proposed_event.rs` (`resolve_batch` around line 2573 + `allocate_tokens` around line 4064). Every gameplay token creation path (`Effect::CreateToken`, `Effect::CreateTokenCopy`, `Effect::Endure`, `Investigate`, `Game::create_token*`, triggers, and `AddTokens`/`MultiplyTokens`/`ReplaceTokenCreation` replacements) goes through this single site.
  - Define `pub const TOKEN_CREATION_LIMIT: usize = 250;` in `managym/src/flow/proposed_event.rs` (re-exporting/referencing from tests). Its doc comment says plainly that the CR has no such limit and why the engine has one (2^k physical token objects), and points at `docs/engine.md#token-creation-limit`.
  - Replacements (`MultiplyTokens`, `AddTokens`, `ReplaceTokenCreation`) still run before expansion using saturating arithmetic (`i32::saturating_mul` / `saturating_add`), preserving replacement-choice order and all existing replacement tests.
  - At expansion time, compute the controller's current token count:
    `existing` = battlefield objects controlled by `effective_controller` with `ObjectKind::Token` (via `self.state.zones.battlefield_objects(effective_controller)`, which includes phased-out tokens), plus `queued` = already-expanded `ProposedEvent::ZoneMove { to: ZoneType::Battlefield, .. }` token entries in `batch.events` for `effective_controller`.
  - Compute `remaining = TOKEN_CREATION_LIMIT.saturating_sub(existing + queued)`. Allocate `min(primary, remaining)` primary tokens, decrement `remaining`, then allocate `min(extra, remaining)` for each `(source, extra)` in `added`.
  - When `remaining == 0`, `entries` is empty and the `CreateTokens` event expands to zero `ZoneMove`s (matching CR 608.2b / MTG Arena "do as much as you can"; `frame.created` receives only the tokens actually created).
- **Wide-board linear-time fixes:**
  - `managym/src/flow/zones.rs`:
    - `untap_permanent`: fast-return `false` if `!self.state.permanents[permanent_id].as_ref().is_some_and(|p| p.tapped)` before calling `cant_become_untapped`.
    - `untap_all_permanents`: filter `iter_battlefield_permanents(player)` by `tapped && !self.doesnt_untap(id) && !self.cant_become_untapped(id)` against the single pre-untap `LayerBoard`, then call an internal `untap_permitted_permanent(id)` helper (shared with `untap_permanent` after its restriction check) so `LayerBoard` is not rebuilt on each permanent.
  - `managym/src/flow/mana.rs`:
    - Index `model.sources` by `PermanentId` once (`FastHashMap<PermanentId, usize>`) inside `split_teamwork_taps` and `retain_payable_teamwork_taps` (and precompute the set of permanents referenced by `chosen_tap_uses`) so `tap_competes`, `same_role`, and `SourceClassCache` lookups are `O(1)` per creature instead of `O(M)` linear scans.
  - `managym/src/flow/interchangeable.rs` (**conditional — see Pass 2; skip unless measured over budget at the limit**):
    - Rewrite `interchangeable_with_any_permanent` to avoid materializing `O(A * C)` `pairs`. Watch each unique anchor and matching-fingerprint candidate object once (`O(A + C)` in `WatchList`), run `ReferenceCensus::run` once, keep at most two distinct unnamed anchors per equivalence class within each fingerprint bucket (so a candidate equal to `anchor_0` can still match `anchor_1`), and test each unnamed candidate against its bucket's class representatives in `O(A + C)` time and memory.
- **Docs:** Updated `docs/engine.md` (`#### Token creation limit` under `### Where the engine departs from the rules`, linked from `### Objects`) — placed there rather than mid-paragraph inside the `MATCH_STATE_HASH_VERSION` changelog where the mandatory-loop watch is described, while referencing the mandatory-loop draw alongside it. Covers the 250-token per-player creation cap with a concrete Squirrel Girl example, counting entry controller's battlefield tokens including phased-out and same-batch queued entries, replacement/follow-up behavior, why control changes and CR 608.3f spell copies are not limited, and replay reproducibility. No `AGENTS.md` prose.
- **Benchmark:** add one `bench_states` state (`token-swarm`, `State::sized(.., &[64, 250])`): N Squirrel tokens per side with The Unbeatable Squirrel Girl and `Go Nuts!`, checkpoints at untap, Teamwork payment and declare-attackers decline. 250 is now the widest token board a creation can build, so this state is the worst case worth timing. `bench_states` is not the pinned Engine Budget reference; no `engine_budget.py record`.
- **Consumers & compatibility:**
  - `GameState` layout, snapshot JSON, `state_digest`, `Observation`, `PolicyInput`, `Experience`, Python bindings, and `manabot` eval code require **no** schema or API changes.
  - All existing `bench_states` (`sizes 1..=64`), conformance traces, Academy fixtures, and `main` replays have `<= 64` tokens per player and produce byte-for-byte identical hashes and digests.
  - Rebuild `managym/_managym*.so` if Python tests/eval checks are run locally; no Python changes are required.

## Boundaries & security

- **Scale limits:**
  - Creation limited to 250 battlefield tokens per entry controller (control changes and permanent-spell copies can exceed this), capping `GameState::objects` growth on repeated token-doubling activations to `0` new objects once at cap.
  - Single-step latency at 250 tokens per side across untap, Teamwork payment, and combat declarations stays `< 50 ms` in release, read from the `token-swarm` `bench_states` state (one budget; the earlier `< 10 ms` figure is dropped).
  - Eval worker memory stays in the normal ~200–300 MiB RSS range instead of growing to 39.5 GiB.
- **Security:** Pure local rules-engine change; no auth, secrets, network/outbound data, or new untrusted input surfaces. `lf security-review` is not needed.

## What goes

- **Deleted:** No files, public symbols, tests, or fixtures are deleted. The `pairs` vector in `interchangeable_with_any_permanent` stays unless Pass 2 measures it over budget.
- **Exclusions:**
  - No `CoupledMemoTable` budget/cap changes (probes confirmed Deal 1/4/14 do not hang in coupled mana search).
  - No engine token-aggregation/stacking (`Permanent.count`) rewrite (high complexity, breaks snapshots/replays/UI; unnecessary once per-player tokens are capped at 250).
  - No `ObservationCapacity` / `AgentError` / `GameOutcome::Draw` forced termination on token creation (would needlessly truncate or draw winning games instead of letting them finish cleanly like MTG Arena).

## Passes

1. **Pass 1 complete** in `23d02874d`. Creation stops at 250 tokens per entry controller after replacements, counting phased-out tokens and queued entries across the whole batch (a resumed choice restarts at member zero). All 7 focused engine and 12 card tests passed, including 30 paid Squirrel Girl activations without object growth at the cap. Defer broad suites and release validation to pre-PR/CI.

2. **Pass 2 complete** in `7a3318c57` (benchmark), `5bdeef4b9` (simultaneous untap), `d98f888e6` (guide), and `c73d77ef8` (Teamwork). All 10 untap and 37 Teamwork tests passed. Debug `bench_states token-swarm --layers step` preserved digest `831942ff8b3a` at 64 and 250 per seat. At 250, untap fell from 270 boards / 68.6 ms to 18 / 10.6 ms and Teamwork from 503 / 163.8 ms to 5 / 3.7 ms. Declines stayed under 9 ms so leave interchangeability unchanged. Five vector checkpoints passed at 250 (84.4 MiB peak process RSS). See `.lf/scratch/{before,after,vector}-swarm.jsonl`. Review/CI still owns full suites, release timing and MSH deals 1/4/14 held-out eval.

3. **Compression complete** in `a4c2e216d`. Reuse the power check in `crew_candidates` for free Teamwork taps, including zero power. Restored the untap contract, shortened the token limit guide, and reduced fixtures. 46 focused tests passed. The shared Bolt and Mountain held priority without the redundant Shock and second Mountain. All 12 debug step rows (64 and 250) match the prior work counters except for one fewer source plan per board, so the digest is now `a483860972cb`. At 250 the slowest step median was untap at 6.37 ms. Five vector checkpoints passed at 250 (84.7 MiB peak RSS). Results in `.lf/scratch/compressed-{swarm,vector-swarm}.jsonl`. The other three fixtures sharing the Teamwork casting helper passed at size 4.

## Deferred findings

From the built concept review (pass 1; no finding met the Review targets bar, 281 focused tests passed). For `ship-review`:

- `TeamworkSources.positions` assumes one `ManaSource` per permanent (true where the payment model builds sources today). Note only.
- A person confirms the limit as a departure from Oracle text, and that the value is not carried in replays (`questions.md` 3). MTG Arena's 250 is recalled, not sourced.
- Still owed by CI/review: full nextest suite, clippy, fmt, `cargo check -p managym --features python`, release `bench_states token-swarm`, MSH deals 1/4/14 eval sweep.

## Open for a person

- The creation limit makes a card do less than its Oracle text. Recorded in `.lf/scratch/questions.md` (3); the plan proceeds with the limit.
