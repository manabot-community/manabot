# Plan: Index Verified Life-Suffix Mana Taps (Fix #1361)

## Outcome & demo

- **Outcome:** Nightly Stress States passes `bro_painland_mana_suffix_payment` with work far below the 20,000-call ceiling, and `ManaPayment::Auto` taps only the lands a spell needs (avoiding unnecessary painland damage and Grove opponent life gain) across all 16 verified single-unit life-suffix mana cards (BRO painlands, all 10 Talismans, `Elves of Deep Shadow`, `Tarnished Citadel`, `Grove of the Burnwillows`).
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
| `SupplyIndex.has_life_suffix: bool` | **survives** (new field on existing `SupplyIndex`, parallel to `has_graveyard_supply`) | O(1) guard skipping Pass 2 in `SupplyIndex::plan()` on the common case with no life-suffix taps; maintained by `SupplyIndex::without_tap()`. |
| `Demand.uses_life: bool` | **survives** (new field on existing `Demand`) | True iff the demand consumes payer life (`Obligation::PayLife` with `amount > 0`, `life_eligible > 0`, or `Obligation::Output` with `life_cost.amount > 0`). Gates whether `TapSupply.life_suffix` may satisfy pips or forces `incomplete` fallback to exact search. |
| `has_life_suffix(ability)` | **collapsed** (small private predicate in `matcher.rs`) | `ability.facts.life \|\| ability.life_delta != 0` — handles both engine-scanned abilities (where `facts.life` is set, including `Grove of the Burnwillows` with `life_delta == 0`) and synthetic unit-test `ManaActivation`s that set `life_delta` directly. |
| `ManaActivation::is_bare_tap()` | **survives** (existing method widened) | Drops the `life_cost == 0 && life_delta == 0` exclusion; applies `LifeCost::from(ability.life_cost).permits(self.life_colors)` and `life.activate(ability.life_cost, ability.life_delta)` inline in `search_path`, preserving exact DFS witness order while removing 3x redundant calls and intermediate `Obligation::Output` states when exact search runs on life-cost/life-suffix taps. |
| `stress_states.json` `known_heavy` entry for `bro_painland_mana_suffix_payment` | **deleted** (rejected proposal) | Do not raise or special-case the ceiling; fix the solver and auto-tapper instead. |
| `5whys-issue-1361.md` | **survives** (task deliverable in `.lf/scratch/`) | Concentric-rings 5 Whys incident note required by Task `3d8dcd`. |

No migration-only pieces. No public API, wire format, observation, or replay schema changes.

## Source of truth & affected surfaces

- **Canonical source of truth:**
  - `Game::payment_sources` (`managym/src/flow/mana.rs`) computes `ManaActivation.life_delta` via `mana_suffix_life_delta`, sets `facts.life`, and sets `facts.unverified_suffix` when the suffix cannot be reduced to a pure life/history write.
  - `BoardArithmeticProfile::activation_mutates` (`managym/src/flow/mana/profile.rs`) routes any board where life, life-change history, stateful triggers, or damage/life replacements interact with `facts.life` to `CoupledPayment`. `SupplyIndex` only ever runs on independent projections (either `model.coupled.is_none()` or `coupled.rs` after stripping `PaymentCoupling::Mutator` abilities).
- **Affected consumers:**
  - `managym/src/flow/mana/matcher.rs`: `Units::is_empty`, `TapSupply`, `fixed_fee_tap`, `SupplyIndex` (`build`, `without_tap`, `exile_capacity`, `plan`, `incomplete`, `covers_mode`), `Demand::new`.
  - `managym/src/flow/mana.rs`: `ManaActivation::is_bare_tap` and its single caller in `PaymentModel::search_path`.
  - Downstream callers automatically benefiting with zero signature changes: `PaymentModel::indexed_plan`, `PaymentProblem::match_demand` / `independent` / `activation_is_legal`, `CoupledPayment::pure_finish` / split matcher, `Game::automatic_payment_action` (`next_auto_step`, `ManaChoice` auto-mode).
- **Absent / error / fallback semantics:**
  - `ability.facts.unverified_suffix == true` or `ability.life_cost > 0` or multi-unit output (`Ancient Tomb`, `The Great Henge`) or `graveyard_exile > 0` with `has_life_suffix` or `cost.mana_value > 0` with `has_life_suffix`: stays `supply.incomplete = true` -> exact search.
  - `demand.uses_life == true`: `life_suffix` is excluded from `Flow`; if `free` covers `demand`, returns `Some(true)`; if `free` fails (including `demand.budget.is_none()`, e.g., low life that a `+life` tap could rescue), any available class with non-empty `life_suffix` sets `incomplete = true` and returns `None` -> exact search.
  - `demand.uses_life == false`: `CostBudget::activate(0, life_delta)` always succeeds (CR 119.4 / 601.2g; life can drop to 0 or below during casting). `SupplyIndex` returns definitive `Some(true)` / `Some(false)` when no other incomplete supply exists.
  - `SupplyIndex::plan()` Pass 1 uses `free` + `graveyard`; Pass 2 adds `life_suffix` edges only for pips not already paid by `free` on the same tap class nodes (guaranteed to originate from `SOURCE`, never `ExileCapacity::Before`, because `exile_capacity` passes `allow_life_suffix` into `tap.pays` so any `graveyard` + `life_suffix` overlap uses `ExileCapacity::After`). Realization prefers `source.fixed` -> `free` ability -> `life_suffix` ability -> `graveyard` ability.

## Boundaries & security

- **Latency / scale:** `SupplyIndex` groups interchangeable painlands into O(distinct land kinds) classes (3 classes for `bro_painland_mana_suffix_payment` regardless of `N`), so feasibility and auto-tap witnesses run in O(1) graph size with 0 `search_path` calls as `N` scales (4, 8, 16, 32+). `is_bare_tap()` removes 2–3 recursive calls per life-suffix/life-cost activation when exact search does run.
- **Correctness invariants:**
  - Debug builds verify `SupplyIndex` against exact `PaymentModel::search` on every board with `<= 8` sources (`problem.rs:resolve_payability`) and verify `without_tap` incremental updates (`mana.rs:ScannedSources::without_tap`).
  - Filter dominance in `TapSupply::from_source` checks `supply.free` only (a painland tap never claims to dominate a zero-damage mana filter).
- **Security review:** Not needed. Pure deterministic game-rules solver change; no auth, secrets, outbound data, or untrusted input surfaces.

## What goes

- **Deleted:** None (all changes reshape existing `TapSupply`, `SupplyIndex`, `Demand`, and `is_bare_tap()` in place).
- **Explicit exclusions:**
  - Do not alter `managym/perf/stress_states.json` ceilings or `known_heavy`.
  - Do not change `CoupledPayment` rules or `PaymentMask` sensitivity (coupled life-reader/replacement boards continue using native transitions).
  - Do not change multi-mana life-suffix sources (`Ancient Tomb`, `The Great Henge`) to split bundles in `SupplyIndex`; they stay `incomplete` in `SupplyIndex` and benefit from `is_bare_tap()`.
  - Broad PR-CI gating of newly added `bench_states` states (Ring 3 guardrail) is out of scope for this bugfix PR and will be filed as a follow-up `code` Task under `engine` during the 5 Whys pass.

## Passes

### Pass 1 — Index `life_suffix` in `SupplyIndex` & widen `is_bare_tap()` (proves the plan)
- Implement `TapSupply.life_suffix`, `SupplyIndex.has_life_suffix`, `Demand.uses_life`, Pass 1/Pass 2 `SupplyIndex::plan()`, `TapSupply::pays(pip, allow_life_suffix)`, and `incomplete(uses_life, ...)` in `managym/src/flow/mana/matcher.rs` (plus `without_tap` maintenance).
- Widen `ManaActivation::is_bare_tap()` and its caller in `managym/src/flow/mana.rs` to apply `life_cost` and `life_delta` inline while keeping exact witness parity.
- Rebuild release `bench_states` and run `scripts/stress_states.py --states bro_painland_mana_suffix_payment` (plus `workshop-fast-mana` and `--sentinels`) to verify the failure is gone and `step:cast` stays O(1) across sizes 4, 8, 16.
- Run debug `cargo nextest` across `mana` and `cards` tests (including `resolve_payability` debug cross-checks) to prove zero regressions across all existing painland, Talisman, Citadel, Grove, and Elves of Deep Shadow tests.

### Pass 2 — Matrix regression tests, catalog invariant & 5 Whys guardrails
- Add exhaustive brute-force parity tests in `managym/src/flow/mana/matcher/tests.rs` covering `{life_delta < 0, == 0, > 0} × {no life cost, PayLife, Phyrexian/K'rrik, low life (0/1/2), pinned activation, graveyard exile overlap, filter dominance}` plus `SupplyIndex::plan()` tests proving zero avoidable painland taps and 4-tap Siege Rhino witnesses on 16 painlands.
- Add real-card integration/regression tests in `managym/src/flow/mana/tests.rs` and/or `managym/src/flow/mana/tests/manual_payment/coupled_boards.rs`:
  - 16-painland `Siege Rhino` in `ManaPayment::Auto` taps only 4 lands (1 `{C}` + 3 colored, 3 damage, 0 DFS calls).
  - Catalog Ring 2/3 invariant extending `registered_mana_activations_consume_finite_payment_resources` (or a sibling test) verifying every uncoupled single-unit verified life-suffix card in the catalog is answered by `SupplyIndex` without falling back to DFS when no life cost is owed.
  - Exact-search `is_bare_tap()` parity test with painlands + `PayLife` / `Mana Confluence`.
- Write `.lf/scratch/5whys-issue-1361.md` covering Rings 1–4; file follow-up `code` Task(s) under `engine` via `lf work create --parent engine` for Ring 3–4 guardrails that do not belong in this PR (e.g., running `stress_states.py` on newly added/edited `bench_states` states in PR CI).
- Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets`, targeted `cargo nextest`, and re-run `scripts/stress_states.py --states bro_painland_mana_suffix_payment` and `--sentinels`.
