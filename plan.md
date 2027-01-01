# Plan: Index Verified Life-Suffix Mana Taps (Fix #1361)

## Outcome & demo

- **Outcome:** Nightly Stress States passes `bro_painland_mana_suffix_payment` with work far below the 20,000-call ceiling, and `ManaPayment::Auto` taps one source per unpaid pip, using no life-suffix mode when suffix-free taps cover the cost and never using one where the same tap's suffix-free mode pays its assigned pip, across all 16 verified single-unit life-suffix mana cards (BRO painlands, all 10 Talismans, `Elves of Deep Shadow`, `Tarnished Citadel`, `Grove of the Burnwillows`).
- **Preference claim is bounded, not global:** two-pass Dinic does not minimize damage over every board (a hop-shortest augmenting path can add two life edges where a longer path adds one). Tests assert the two properties above plus exact counts on named boards; they do not assert brute-force minimum damage.
- **Root cause verified on `main` (`bfedd2e1b`):**
  - Reproduced locally to the exact integer: `bro_painland_mana_suffix_payment[16]/priority/search: calls 24191 exceeds 20000` (`plans=1298, states=17393, max_plan_calls=36`).
  - `fixed_fee_tap` in `managym/src/flow/mana/matcher.rs` rejects every mana activation with `life_delta != 0` or `facts.life == true`, so `SupplyIndex` omits every painland's colored mode and marks every painland class `incomplete = true`.
  - Consequently, every feasibility check (`can_cast`, `activation_is_legal`) and auto-payment witness (`indexed_plan` -> `projected_plan`) falls through to DFS `search_path`.
  - In `search_path`, `source.fixed` (`{C}`) is tried before `source.abilities` (colored painland taps), and `ManaActivation::is_bare_tap()` also rejects `life_delta != 0` (pushing `Pay(0)` + `Output` obligations per colored tap). As a result, casting 4-mana `Siege Rhino` (`{1}{W}{B}{G}`) in `ManaPayment::Auto` taps **all `N` painlands** (`N - 3` for `{C}` plus 3 for `{W}{B}{G}`): `step:cast` grows linearly in taps/plans (`23 -> 39 -> 71`) and superlinearly in calls (`178 -> 648 -> 1523`), pushing `priority/search` over 20,000 calls at `N = 16`.
- **Headless demo / acceptance check:**
  1. Release benchmark ceiling check:
     ```bash
     /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=2 cargo build --manifest-path managym/Cargo.toml --release --example bench_states --features benchmark
     uv run --no-project --python 3.13 python scripts/stress_states.py --states bro_painland_mana_suffix_payment
     ```
     Passes `1/1 ok` with `bro_painland_mana_suffix_payment[16]/priority/search` calls dropping from `24191` to `0` (or near-0, orders of magnitude below `20000`) and `step:cast` plans dropping from `71` to O(1) across sizes 4, 8, and 16.
  2. Debug Rust verification (with `resolve_payability` exact-search cross-checks active for `sources.len() <= 8`):
     ```bash
     /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=2 cargo nextest run --manifest-path managym/Cargo.toml --profile ci --ignore-default-filter -j 2 -E 'test(/mana|matcher|painland|talisman|grove|citadel|elves_of_deep_shadow|bro::/)'
     ```

## Noun inventory

| Noun | Disposition | Distinct behavior / notes |
| --- | --- | --- |
| `TapSupply.life_suffix: Units` | **survives** (new field on existing `TapSupply`) | Holds single-unit, fee-free, `life_cost == 0`, `graveyard_exile == 0`, verified (`!unverified_suffix`) life-suffix tap outputs separately from `free` so (1) `plan()` prefers zero-damage/zero-suffix `free` taps first in Pass 1 and only uses `life_suffix` in Pass 2, and (2) `uses_life` queries treat non-empty `life_suffix` as incomplete and fall back to exact search. |
| `SupplyIndex.has_life_suffix: bool` | **deleted** (concept review) | Pass 2 of `plan()` runs only after Pass 1 leaves pips unpaid, and then scans O(distinct land kinds) classes for a non-empty `life_suffix`. Feasibility (`covers_mode`) reads `life_suffix` through `TapSupply::pays`. No cached flag, so `without_tap` maintains nothing new. |
| `Demand.uses_life: bool` | **survives** (new field on existing `Demand`) | True iff the demand consumes payer life (`Obligation::PayLife` with `amount > 0`, `life_eligible > 0`, or `Obligation::Output` with `life_cost.amount > 0`). Gates whether `TapSupply.life_suffix` may satisfy pips or forces `incomplete` fallback to exact search. |
| `has_life_suffix(ability)` | **deleted** (concept review) | `Game::payment_sources` already sets `facts.life` for every non-inert suffix, so the matcher reads `ability.facts.life` directly. Synthetic test `ManaActivation`s with `life_delta != 0` set `facts.life` in their builder; a `debug_assert!(ability.life_delta == 0 \|\| ability.facts.life)` in `TapSupply::from_source` keeps the two from drifting. No predicate shaped around fixtures. |
| `ManaActivation::is_bare_tap()` | **unchanged unless measured** (Pass 3) | The index takes the failing state to 0 `search_path` calls, so that state cannot show what widening buys. Widen only if Pass 3's measurement of a life-demand board shows exact search over the ceiling; otherwise leave the method alone. |
| `stress_states.json` `known_heavy` entry for `bro_painland_mana_suffix_payment` | **deleted** (rejected proposal) | Do not raise or special-case the ceiling; fix the solver and auto-tapper instead. |
| `5whys-issue-1361.md` | **survives** (task deliverable in `.lf/scratch/`) | Concentric-rings 5 Whys incident note required by Task `3d8dcd`. |

No migration-only pieces. No public API, wire format, observation, or replay schema changes.

## Source of truth & affected surfaces

- **Canonical source of truth:**
  - `Game::payment_sources` (`managym/src/flow/mana.rs`) computes `ManaActivation.life_delta` via `mana_suffix_life_delta`, sets `facts.life`, and sets `facts.unverified_suffix` when the suffix cannot be reduced to a pure life/history write.
  - `BoardArithmeticProfile::activation_mutates` (`managym/src/flow/mana/profile.rs`) routes any board where life, life-change history, stateful triggers, or damage/life replacements interact with `facts.life` to `CoupledPayment`. `SupplyIndex` only ever runs on independent projections (either `model.coupled.is_none()` or `coupled.rs` after stripping `PaymentCoupling::Mutator` abilities).
- **Affected consumers:**
  - `managym/src/flow/mana/matcher.rs`: `Units::is_empty`, `TapSupply`, `fixed_fee_tap`, `SupplyIndex` (`build`, `exile_capacity`, `plan`, `incomplete`, `covers_mode`), `Demand::new`.
  - `managym/src/flow/mana.rs`: untouched in Passes 1–2; `ManaActivation::is_bare_tap` and its single caller in `PaymentModel::search_path` only if Pass 3 proceeds.
  - `managym/src/flow/mana/autotapper.rs` module doc: it owns preference among *fixed* sources only. Add one sentence naming `SupplyIndex::plan` as the owner of suffix-free-before-life-suffix order for activated taps, so Auto preference has two named owners with disjoint domains rather than an unlisted second one.
  - Shipping docs updated ahead of implementation (`write-docs`):
    - `managym/README.md` (`### Automatic source preference`): documents `mana_payment="auto"` two-pass suffix-free-before-life-suffix selection on verified single-unit life-suffix taps with a `Siege Rhino` painland example, bounded preference claim, and fallback boundaries.
    - `docs/engine.md` (`**Payment solver boundary.**`): documents `SupplyIndex` life-suffix indexing and the disjoint ownership between `autotapper` (fixed sources) and `SupplyIndex::plan` (activated taps).
  - Downstream callers automatically benefiting with zero signature changes: `PaymentModel::indexed_plan`, `PaymentProblem::match_demand` / `independent` / `activation_is_legal`, `CoupledPayment::pure_finish` / split matcher, `Game::automatic_payment_action` (`next_auto_step`, `ManaChoice` auto-mode).
- **Absent / error / fallback semantics:**
  - `ability.facts.unverified_suffix == true` or `ability.life_cost > 0` or multi-unit output (`Ancient Tomb`, `The Great Henge`) or `graveyard_exile > 0` with `facts.life` or `cost.mana_value > 0` with `facts.life`: stays `supply.incomplete = true` -> exact search.
  - `demand.uses_life == true`: `life_suffix` is excluded from `Flow`; if `free` covers `demand`, returns `Some(true)`; if `free` fails (including `demand.budget.is_none()`, e.g., low life that a `+life` tap could rescue), any available class with non-empty `life_suffix` sets `incomplete = true` and returns `None` -> exact search.
  - `demand.uses_life == false`: `CostBudget::activate(0, life_delta)` always succeeds (CR 119.4 / 601.2g; life can drop to 0 or below during casting). `SupplyIndex` returns definitive `Some(true)` / `Some(false)` when no other incomplete supply exists.
  - `SupplyIndex::plan()` Pass 1 uses `free` + `graveyard`; Pass 2 adds `life_suffix` edges only for pips not already paid by `free` on the same tap class nodes (guaranteed to originate from `SOURCE`, never `ExileCapacity::Before`, because `exile_capacity` passes `allow_life_suffix` into `tap.pays` so any `graveyard` + `life_suffix` overlap uses `ExileCapacity::After`). Realization prefers `source.fixed` -> `free` ability -> `life_suffix` ability -> `graveyard` ability.

## Boundaries & security

- **Latency / scale:** `SupplyIndex` groups interchangeable painlands into O(distinct land kinds) classes (3 classes for `bro_painland_mana_suffix_payment` regardless of `N`), so feasibility and auto-tap witnesses run in O(1) graph size with 0 `search_path` calls as `N` scales (4, 8, 16, 32+). Boards whose demand uses life still fall back to exact search and keep today's growth; Pass 3 measures that.
- **Correctness invariants:**
  - Debug builds verify `SupplyIndex` against exact `PaymentModel::search` on every board with `<= 8` sources (`problem.rs:resolve_payability`) and verify `without_tap` incremental updates (`mana.rs:ScannedSources::without_tap`).
  - Filter dominance in `TapSupply::from_source` checks `supply.free` only (a painland tap never claims to dominate a zero-damage mana filter).
- **Security review:** Not needed. Pure deterministic game-rules solver change; no auth, secrets, outbound data, or untrusted input surfaces.

## What goes

- **Deleted:** None (all changes reshape existing `TapSupply`, `SupplyIndex`, and `Demand` in place).
- **Explicit exclusions:**
  - Do not alter `managym/perf/stress_states.json` ceilings or `known_heavy`.
  - Do not change `CoupledPayment` rules or `PaymentMask` sensitivity (coupled life-reader/replacement boards continue using native transitions).
  - Do not change multi-mana life-suffix sources (`Ancient Tomb`, `The Great Henge`) to split bundles in `SupplyIndex`; they stay `incomplete` in `SupplyIndex`.
  - Broad PR-CI gating of newly added `bench_states` states (Ring 3 guardrail) is out of scope for this bugfix PR and will be filed as a follow-up `code` Task under `engine` during the 5 Whys pass.

## Passes

### Pass 1 — Index `life_suffix` in `SupplyIndex` (proves the plan)
- First add the real-card regression in `managym/src/flow/mana/tests.rs`: 16 painlands, `Siege Rhino`, `ManaPayment::Auto` → exactly 4 lands tapped, 3 damage, 12 untapped. Confirm it fails on the unmodified solver; this is the player-visible half of the outcome and the check on the "taps all N" root-cause claim.
- Implement `TapSupply.life_suffix`, `Demand.uses_life`, Pass 1/Pass 2 `SupplyIndex::plan()`, `TapSupply::pays(pip, allow_life_suffix)`, and `incomplete(uses_life, ...)` in `managym/src/flow/mana/matcher.rs`. Read `ability.facts.life` directly; no `has_life_suffix` predicate and no `SupplyIndex.has_life_suffix` flag.
- Rebuild release `bench_states` and run `scripts/stress_states.py --states bro_painland_mana_suffix_payment` (plus `workshop-fast-mana` and `--sentinels`) to verify the failure is gone and `step:cast` stays O(1) across sizes 4, 8, 16.
- Run debug `cargo nextest` across `mana` and `cards` tests (including `resolve_payability` debug cross-checks).
- Replay exposure: run `uv run python -m pytest tests/academy/test_citadel_payment_recovery.py tests/model/test_pinned_pilot.py -q` and the tactics position check covering `manabot/tactics/positions/mana/use_the_sunbaked_source_exactly_once.json`. A `pinned_pilot` divergence is a declared break a person decides: stop and record it in `.lf/scratch/questions.md`, do not run `pinned_pilot.py record`.

### Pass 2 — Matrix regression tests, catalog invariant & 5 Whys guardrails
- Add parity tests in `managym/src/flow/mana/matcher/tests.rs` covering `{life_delta < 0, == 0, > 0} × {no life cost, PayLife, Phyrexian/K'rrik, low life (0/1/2), pinned activation, graveyard exile overlap, filter dominance}`: feasibility equals brute force exactly; witnesses satisfy the bounded preference claim (no life-suffix mode when suffix-free taps cover the cost; none where the same tap's suffix-free mode pays the assigned pip).
- Catalog invariant extending `registered_mana_activations_consume_finite_payment_resources` (or a sibling): every uncoupled single-unit verified life-suffix card, derived from the catalog rather than a hardcoded list of 16, is answered by `SupplyIndex` without DFS when no life cost is owed.
- Write `.lf/scratch/5whys-issue-1361.md` covering Rings 1–4; file follow-up `code` Task(s) under `engine` via `lf work create --parent engine` for Ring 3–4 guardrails that do not belong in this PR (e.g., running `stress_states.py` on newly added/edited `bench_states` states in PR CI).
- Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets`, targeted `cargo nextest`, and re-run `scripts/stress_states.py --states bro_painland_mana_suffix_payment` and `--sentinels`.

### Pass 3 — Measure exact search under a life demand; widen `is_bare_tap()` only if it fails
- With Passes 1–2 in place, measure one board the index cannot answer: 16 painlands plus a cost that uses life (a Phyrexian pip or `PayLife`), reporting `search_path` calls at sizes 4, 8, 16 from a debug test counter or a local `bench_states` run (no new committed stress state unless it fails).
- Under the 20,000-call ceiling at 16: leave `is_bare_tap()` alone and note the number under `## Deferred findings`.
- Over the ceiling: widen `is_bare_tap()` as originally planned (inline `LifeCost::permits` and `life.activate`), add the exact-search witness parity test with painlands + `PayLife` / `Mana Confluence`, and commit the measured board as a stress state.

## Review targets

- `Siege Rhino` on 16 painlands under `ManaPayment::Auto` taps exactly 4 lands for 3 damage, and the same test fails on the pre-change solver.
- `scripts/stress_states.py --states bro_painland_mana_suffix_payment` passes with `priority/search` calls orders of magnitude under 20,000 and flat across sizes 4, 8, 16.
- `matcher.rs` contains no `has_life_suffix` predicate or `SupplyIndex` flag; life-suffix identity comes from `facts.life` alone, with the debug assertion tying `life_delta` to it.
- `managym/perf/stress_states.json` ceilings and `known_heavy` are untouched.
- Pinned pilot, Citadel recovery, and the Sunbaked tactics position pass unchanged, or the divergence is recorded in `questions.md` for a person.
- `is_bare_tap()` is unchanged unless Pass 3's number is reported alongside the change.

## Deferred findings

- **Globally minimal damage.** Replacing Pass 2's Dinic augmentation with 0/1-cost shortest paths would make Auto damage-minimal on every board. Cost: a second augmentation routine in `Flow` plus brute-force damage parity tests. No known real board hits the gap; file only if one appears.
- **Life demands stay on exact search.** A board with many painlands and a Phyrexian or `PayLife` cost keeps today's DFS growth. Pass 3 measures it; indexing it needs an ordered life budget a single flow node cannot express (see the `has_output && life_eligible != 0` bail in `Demand::new`).
- **`graveyard` and `life_suffix` are both "units priced in a `CostBudget` resource".** One priced-units type could hold both. Speculative until a third priced resource appears.
- **PR-CI gating of new `bench_states` states** stays a follow-up Task filed during the 5 Whys pass.
