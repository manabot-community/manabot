# Plan: Sampled priority-offer conformance probe (Ring 3 of `0d0113`)

## Outcome & demo

At sampled priority states, the conformance harness forks each offered `CastSpell`, `ActivateAbility`, and `ActivateCardAbility` (within a per-fixture fork bound) using `Game::fork_unobserved`, steps it through immediate choices (`PendingChoice` pre-payment pipeline) and payment entry plus its first payment decisions (`PendingChoice::Pay`, cost-commit `RootCompletion`, and payment/mana `Decision` frames), and fails immediately on any `AgentError` or empty/missing non-terminal `ActionSpace`. The original `Game` is preserved bit-for-bit, and failures report `seed`, `step`, the offered `action`, and the follow-up `choice_prefix` (encoded with `CardKeys` for replay).

**Headless acceptance check:**
```bash
/usr/bin/lockf -k /tmp/manabot-native-build.lock env RUSTC_WRAPPER=/opt/homebrew/bin/sccache CARGO_BUILD_JOBS=2 \
  cargo test --manifest-path managym/Cargo.toml -p managym-engine -p managym --test semantic_conformance_tests --no-run && \
/usr/bin/lockf -k /tmp/manabot-native-build.lock env RUSTC_WRAPPER=/opt/homebrew/bin/sccache CARGO_BUILD_JOBS=2 \
  perl -e 'alarm 285; exec @ARGV' -- \
  cargo nextest run --manifest-path managym/Cargo.toml -p managym-engine -p managym -j 2 \
    --test semantic_conformance_tests -E 'test(priority_offers) | test(differential_checks_sample_each_fuzz_orientation) | test(priority_offer_probe)'
```
Plus the CI fuzz command with debug timing measurement:
```bash
/usr/bin/lockf -k /tmp/manabot-native-build.lock env RUSTC_WRAPPER=/opt/homebrew/bin/sccache CARGO_BUILD_JOBS=2 \
  perl -e 'alarm 285; exec @ARGV' -- /usr/bin/time -p \
  cargo run --locked --manifest-path managym/Cargo.toml --bin semantic_conformance -- \
    fuzz --root conformance/semantic-kernel-w17-v6 --seed 24301 --cases 32 --max-commands 512 \
    --failure-dir target/semantic-conformance/failures
```
Acceptance criteria:
- `#1348` Dragonfly Swarm (`Raucous Audience` + `Fire Nation Attacks`) and SOS `780738` Rubble Rouser (`Tome Blast`) fixtures pass in unpayable, `mana_floats`, and payable-control variants with nonzero `forks` / `payment_entries` / `payment_decisions` on payable controls and unchanged pre/post `checkpoint(&game)`.
- Forged-offer negative controls on both `#1348` and SOS `780738` (injecting the unpayable flashback `Action::CastSpell` via `game.action_space_mut()`) fail with `PriorityOfferFailure` reporting `seed`, `step`, `action`, `choice_prefix` (empty for `Fire Nation Attacks`, containing `ChooseTarget` for `Tome Blast`), and `"empty non-terminal action space: PayOrNot"`, while preserving the original game.
- Bounded `semantic_conformance fuzz` (32 cases × 512 commands) and `coverage --sets jou` pass in debug within CI runtime budgets, and a failed priority-offer probe persists and reproduces identically through `FailureReceipt` / `replay_failure_with`.

## Noun inventory

| Noun | Disposition | Role / reason |
| --- | --- | --- |
| `check_priority_offers` (`conformance/priority_offers.rs`) | survives | Core bounded one-step probe over `&Game` at a priority state; takes `(game, seed, step, max_forks)` directly. |
| `PriorityOfferCounts` (`conformance/priority_offers.rs`) | survives | Nonzero execution counters (`offers_seen`, `forks`, `immediate_choices`, `payment_entries`, `payment_decisions`) so tests distinguish real exercise from vacuous 0-fork passes. |
| `PriorityOfferFailure` (`conformance/priority_offers.rs`) | survives | Structured replay diagnostic (`seed`, `step`, `offer_index`, `action`, `choice_prefix`, `error`) with `Display` formatting for `FailureReceipt.error`. |
| `ProbeConfig` / `ProbeRunner` / `ProbeBudget` | collapsed | Replaced by plain arguments (`seed`, `step`, `max_forks`) and module constants (`MAX_PRIORITY_OFFER_FORKS_PER_CASE`, `MAX_PRIORITY_OFFER_FORKS_PER_SAMPLE`, `MAX_IMMEDIATE_CHOICE_STEPS`, `MAX_PAYMENT_DECISIONS`). |
| `Game::fork_unobserved` (`flow/game.rs`) | survives | Existing rules-probe fork primitive; drops coverage/stats/viewer sinks so probing cannot mutate or pollute the original game. |
| `bounded::run_case` (`conformance/bounded.rs`) | survives | Shared runner for `fuzz`, `coverage`, and `replay`; tracks per-case `remaining_offer_forks` and `priority_probe_due` so sampled intervals landing off-priority (including `commands == 0` during opening mulligans) probe the next `Priority` state while keeping `probe_samples` and `FailureReceipt` (`schema_version = 3`) unchanged. |
| `FailureReceipt` (`conformance/bounded.rs`) | survives | Existing `schema_version = 3` replay receipt; carries `PriorityOfferFailure` in `error` and reproduces the exact pre-fork priority state via `action_tape`. |
| `check_sampled_proposals` (`conformance/differential/proposals.rs`) | survives | Existing no-op / replacement differential probe; kept separate from priority-offer probing. |
| Separate CLI subcommand / CI job / receipt schema | deleted | Not created; existing `fuzz`, `coverage`, `replay`, and `semantic-conformance` CI job run the probe with zero schema or workflow churn. |

Migration-only pieces: none (internal to `managym-engine`; no public API, snapshot, or wire-format change; patch-clean for `0.4.2`).

## Source of truth & affected surfaces

- **Canonical probe:** `managym/src/conformance/priority_offers.rs` (internal `pub(in crate::conformance)`), using `Game::action_space()`, `Game::fork_unobserved()`, `Game::step()`, `Game::pending_choice`, `Game::state.suspended_decision`, and `CardKeys::new(default_content_pack())` for canonical action encoding.
- **Eligible offers:** `Action::CastSpell { .. } | Action::ActivateAbility { .. } | Action::ActivateCardAbility { .. }` when `space.kind == ActionSpaceKind::Priority`.
- **Stage predicates (derived directly from engine state):**
  - Immediate choices: `matches!(fork.pending_choice.as_ref(), Some(c) if !matches!(c, PendingChoice::Pay { .. }))`.
  - Payment phase:
    ```rust
    matches!(fork.pending_choice, Some(PendingChoice::Pay { .. }))
        || fork.state.suspended_decision.as_ref().is_some_and(|s| {
            matches!(
                s.execution.root,
                RootCompletion::CostStep { .. }
                    | RootCompletion::Paid { .. }
                    | RootCompletion::Activated { .. }
            ) || s.decisions().any(|d| {
                matches!(
                    d,
                    Decision::Payment(_)
                        | Decision::ManaSpend { .. }
                        | Decision::ManaUpfront { .. }
                        | Decision::ManaChoice { .. }
                )
            })
        })
    ```
    Covers `PendingChoice::Pay`, manual mana activations (`ManaUpfront` / `ManaChoice` / `ManaSpend`), resolution payments (`Decision::Payment`), and replacement/selection suspensions inside cost commits (`RootCompletion::CostStep | Paid | Activated` or caller chain via `SuspendedResolution::decisions()`).
  - Exited early (free / auto-paid / instant mana ability, or cast trigger after payment completes): `!is_immediate_choice && !is_payment_phase` after `fork.step(...)` — verify non-terminal `action_space()` is `Some` and non-empty, then stop immediately so the probe never plays out unrelated post-cast turns.
- **Deterministic choice walk & `choice_prefix`:**
  - When eligible offers exceed `max_forks`, select a deterministic seeded subset of length `max_forks` via `ChaCha8Rng::seed_from_u64(seed)` (`rand::seq::index::sample` sorted in ascending offer order).
  - Each forked offer seeds `offer_rng = ChaCha8Rng::seed_from_u64(mix_seed(seed, offer_index as u64))`.
  - Before each follow-up `fork.step(choice_idx)`: verify `!fork.is_game_over()`, require `Some(space)` with `!space.actions.is_empty()` (failing immediately on `None` or empty), pick `choice_idx = offer_rng.gen_range(0..space.actions.len())`, encode `space.actions[choice_idx]` with `CardKeys` and push onto `choice_prefix` *before* calling `fork.step(choice_idx)` so any `AgentError` reports the exact choice that triggered it.
- **Consumers:**
  1. `managym/src/conformance/bounded.rs` (`run_case` -> `fuzz`, `coverage`, `replay_failure_receipt`).
  2. Unit tests in `managym/src/conformance/priority_offers.rs` and `managym/src/conformance/bounded.rs`.
  3. Integration tests in `managym/tests/semantic_conformance_tests.rs` (`differential_checks_sample_each_fuzz_orientation`).
  4. CI `semantic-conformance` job (`.github/workflows/ci.yml`) and nightly `ability-coverage-nightly.yml` (automatically via `fuzz` and `coverage`, no YAML edits needed).
- **Absent / error states:**
  - Non-priority `ActionSpace`, `GameOver`, or `max_forks == 0`: returns `Ok(PriorityOfferCounts::default())` (no-op).
  - `fork.step(...) -> Err(AgentError)`: fails immediately with `PriorityOfferFailure` (includes `AgentError("empty non-terminal action space: ...")` raised by `Game::tick()`).
  - Non-terminal `fork.action_space()` is `None` or `actions.is_empty()`: fails immediately with `PriorityOfferFailure`.
  - `bounded::run_case`: failure writes `FailureReceipt` to `failure_directory` and reproduces identically under `semantic_conformance replay <receipt.json>`.
- **Unaffected surfaces:** `conformance/semantic-kernel-w17-v6/evidence.json` (`check_root` uses `generate_case`, not `run_case`), Python `PUBLIC_MODULES`, snapshot/replay digests, `card_frames`, and release `Engine Budget` / `Stress States` benchmarks.

## Boundaries & security

- **Fork & step bounds (initial defaults, verified against debug timing in Pass 1):**
  - `MAX_PRIORITY_OFFER_FORKS_PER_SAMPLE = 8` (deterministic seeded subset when a priority state has more than 8 eligible offers).
  - `MAX_PRIORITY_OFFER_FORKS_PER_CASE = 32` (caps total forks across a 128–512 command fixture in `fuzz` and `coverage`).
  - `MAX_IMMEDIATE_CHOICE_STEPS = 32` per fork.
  - `MAX_PAYMENT_DECISIONS = 8` per fork (covers multi-component costs like sacrifice + mana and mana-ability `ManaUpfront`/`ManaChoice`/`ManaSpend` without looping across wide land boards).
- **Runtime target:** `semantic_conformance_tests` stays well under 5 minutes local, and `semantic_conformance fuzz --cases 32 --max-commands 512` plus `coverage --sets jou` add minimal debug overhead suitable for the existing `semantic-conformance` CI job (measured with `/usr/bin/time -p` in Pass 1; tune per-case/per-sample fork caps if overhead is material).
- **Security:** Pure deterministic in-process Rust test/conformance harness over local fixtures; no auth, secrets, network I/O, or untrusted input. `lf security-review` not needed.

## What goes

- No existing files, symbols, tests, or fixtures are deleted.
- **Exclusions:**
  - Do not modify `conformance/semantic-kernel-w17-v6/evidence.json` or `manifest.json`.
  - Do not add a multi-set Limited heuristic rollout soak (that is Ring 4, Task `3bf0de`).
  - Do not change Python bindings, `PUBLIC_MODULES`, or `FailureReceipt` schema version (`3`).

## Passes

### Pass 1: Build `priority_offers` probe, wire into `bounded::run_case`, and validate on CI fuzz/coverage + runtime measurement
- Add `managym/src/conformance/priority_offers.rs` with `PriorityOfferCounts`, `PriorityOfferFailure`, `check_priority_offers`, and `CardKeys`-based action encoding, and declare `mod priority_offers;` in `managym/src/conformance.rs`.
- Wire `check_priority_offers` into `managym/src/conformance/bounded.rs` (`run_case`) with `remaining_offer_forks` (`MAX_PRIORITY_OFFER_FORKS_PER_CASE`) and `priority_probe_due` (armed at every `sample` boundary and discharged on the current or next `Priority` state), preserving `probe_samples` and `FailureReceipt` replay semantics.
- Run `semantic_conformance_tests`, `semantic_conformance fuzz --cases 32 --max-commands 512`, and `semantic_conformance coverage --sets jou` + canary in debug, measuring exact runtime with `/usr/bin/time -p` and verifying zero latent false positives or excessive overhead (adjusting fork bounds only if measurement demands it).

### Pass 2: Focused fixture tests (`#1348` Dragonfly Swarm, SOS `780738` Rubble Rouser, payable & negative controls, replay)
- Add unit tests in `managym/src/conformance/priority_offers.rs` covering:
  - `#1348` Dragonfly Swarm position: unpayable (6 Forests, `mana_floats = Off` and `All`), payable control #1 (7 Forests, `Fire Nation Attacks` offered & stepped into payment), payable control #2 (6 Forests + pre-floated `{G}{G}` from `Raucous Audience`), and forged-offer negative control (injecting the `PlayRoute::SelfCard` flashback `Action::CastSpell` via `action_space_mut()`) reproducing `"empty non-terminal action space: PayOrNot"` with `seed`, `step`, `action`, empty `choice_prefix`, and preserved original `checkpoint(&game)`.
  - SOS `780738` Rubble Rouser position: unpayable sole-graveyard `Tome Blast` (`mana_floats = Off` and `All`), payable control (spare graveyard card: `Tome Blast` steps through `ChooseTarget` immediate choice into `PayOrNot` payment decisions), and forged-offer negative control verifying `choice_prefix` captures `ChooseTarget` before `"empty non-terminal action space: PayOrNot"` while preserving the original game.
  - Illegal `ActivateAbility` (`AgentError`), empty non-terminal `ActionSpace`, deterministic fork-bound enforcement (`offers_seen > max_forks`, `forks == max_forks`), and multi-component cost (`Sacrifice` + `Mana`) coverage.
- Add a `bounded.rs` unit test using `after_step` to forge an unpayable `#1348` flashback offer at a sampled priority boundary, verifying `run_case` fails with the real `PriorityOfferFailure`, persists a `schema_version = 3` `FailureReceipt`, reproduces identically via `replay_failure_with`, and reports `"no longer reproduces"` under clean `replay_failure_receipt` (no test-only probe hooks needed).
- Run full quality gates (`cargo fmt --all -- --check`, `cargo clippy -p managym-engine -p managym --all-targets`, targeted `cargo nextest` on `managym-engine` and `semantic_conformance_tests`, `cargo check -p managym --features python`).
