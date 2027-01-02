# Plan: Sampled priority-offer conformance probe (Ring 3 of `0d0113`)

## Outcome & demo

At sampled priority states, the conformance harness forks each offered `CastSpell`, `ActivateAbility`, and `ActivateCardAbility` (within a per-fixture fork bound) using `Game::fork_unobserved`, takes seeded follow-up choices until the fork publishes a `Priority` space again (or `MAX_FOLLOW_UP_CHOICES` runs out) — which carries it through the cast-time `PendingChoice` pipeline, payment entry, and its first payment decisions — and fails immediately on any `AgentError` or empty/missing non-terminal `ActionSpace`. The original `Game` is preserved bit-for-bit, and failures report `seed`, `step`, the offered `action`, and the follow-up `choice_prefix` (encoded with `CardKeys` for replay).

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
| `check_priority_offers` (`conformance/priority_offers.rs`) | survives | Core bounded one-step probe over `&Game` at a priority state; takes `(game, seed, step)` directly. |
| `PriorityOfferCounts` (`conformance/priority_offers.rs`) | survives | Nonzero execution counters (`offers_seen`, `forks`, `follow_up_choices`, `payment_entries`, `payment_decisions`) so tests distinguish real exercise from vacuous 0-fork passes. Payment counters read the engine's `Game::paying()` / `Game::pending_receipt()`; they only count and never steer the walk. |
| `PriorityOfferFailure` (`conformance/priority_offers.rs`) | survives | Structured replay diagnostic (`seed`, `step`, `offer_index`, `action`, `choice_prefix`, `error`) with `Display` formatting for `FailureReceipt.error`. |
| `ProbeConfig` / `ProbeRunner` / `ProbeBudget` | collapsed | Replaced by plain arguments (`seed`, `step`) and two module constants (`MAX_PRIORITY_OFFER_FORKS_PER_SAMPLE`, `MAX_FOLLOW_UP_CHOICES`). |
| Conformance-side stage predicates (`is_immediate_choice`, `is_payment_phase` over `RootCompletion` / `Decision` variants) | deleted | A third spelling of "a cost is pending" beside `Game::paying()` and `Game::pending_receipt()`; it already missed `Decision::Behold`, and a miss silently ends the walk. The walk stops on the published `ActionSpaceKind::Priority` instead. |
| `MAX_PRIORITY_OFFER_FORKS_PER_CASE` / `remaining_offer_forks` | deleted | First-come budget spends itself on early turns and leaves late boards (where `#1348` and `780738` live) unprobed. The per-fixture bound is derived: `(max_commands / PROBE_INTERVAL + 2) × MAX_PRIORITY_OFFER_FORKS_PER_SAMPLE`. |
| `MAX_IMMEDIATE_CHOICE_STEPS` / `MAX_PAYMENT_DECISIONS` | collapsed | One `MAX_FOLLOW_UP_CHOICES` per fork; two caps needed the deleted stage predicates to tell which one was ticking. |
| `audience_flashback` / Rubble Rouser board (`flow/mana/tests/manual_payment/coupled_boards.rs`) | survives, shared | The `#1348` and `780738` boards already exist there; the probe tests import them (`pub(crate)` under `#[cfg(test)]`) instead of building a second copy. |
| `Game::fork_unobserved` (`flow/game.rs`) | survives | Existing rules-probe fork primitive; drops coverage/stats/viewer sinks so probing cannot mutate or pollute the original game. |
| `bounded::run_case` (`conformance/bounded.rs`) | survives | Shared runner for `fuzz`, `coverage`, and `replay`; tracks one `priority_probe_due` flag so sampled intervals landing off-priority (including `commands == 0` during opening mulligans) probe the next `Priority` state while keeping `probe_samples` and `FailureReceipt` (`schema_version = 3`) unchanged. |
| `FailureReceipt` (`conformance/bounded.rs`) | survives | Existing `schema_version = 3` replay receipt; carries `PriorityOfferFailure` in `error` and reproduces the exact pre-fork priority state via `action_tape`. |
| `check_sampled_proposals` (`conformance/differential/proposals.rs`) | survives | Existing no-op / replacement differential probe; kept separate from priority-offer probing. |
| Separate CLI subcommand / CI job / receipt schema | deleted | Not created; existing `fuzz`, `coverage`, `replay`, and `semantic-conformance` CI job run the probe with zero schema or workflow churn. |

Migration-only pieces: none (internal to `managym-engine`; no public API, snapshot, or wire-format change; patch-clean for `0.4.2`).

## Source of truth & affected surfaces

- **Canonical probe:** `managym/src/conformance/priority_offers.rs` (internal `pub(in crate::conformance)`), using `Game::action_space()`, `Game::fork_unobserved()`, `Game::step()`, `Game::paying()`, `Game::pending_receipt()`, and `CardKeys::new(default_content_pack())` for canonical action encoding.
- **Eligible offers:** `Action::CastSpell { .. } | Action::ActivateAbility { .. } | Action::ActivateCardAbility { .. }` when `space.kind == ActionSpaceKind::Priority`.
- **Walk rule (public facts only):** after `fork.step(offer)`, keep choosing while `!fork.is_game_over()`, `fork.action_space().kind != ActionSpaceKind::Priority`, and fewer than `MAX_FOLLOW_UP_CHOICES` choices were taken. Returning to `Priority` covers a completed cast/activation, a declined or rolled-back one (CR 730.1), a free or auto-paid one, and an instant mana ability. No match on `PendingChoice`, `RootCompletion`, or `Decision` variants lives in `conformance/`.
  - When trivial skipping auto-passes after the cast, the same `step` can resolve the spell and publish a resolution choice. The walk keeps choosing there until `Priority` or the cap; an `AgentError` or empty space there is still a real engine bug and the report (`action` + `choice_prefix`) still replays it.
- **Payment counters (count only):** before each follow-up choice, `paying = fork.paying().is_some() || fork.pending_receipt().is_some()`. `payment_entries` counts forks where `paying` was ever true; `payment_decisions` counts choices taken while it was. These are the engine's existing queries (`flow/payment.rs`); a gap in them undercounts and never cuts the walk short.
- **Deterministic choice walk & `choice_prefix`:**
  - When eligible offers exceed `MAX_PRIORITY_OFFER_FORKS_PER_SAMPLE`, select a deterministic seeded subset of that length via `ChaCha8Rng::seed_from_u64(seed)` (`rand::seq::index::sample` sorted in ascending offer order).
  - Each forked offer seeds `offer_rng = ChaCha8Rng::seed_from_u64(mix_seed(seed, offer_index as u64))`.
  - Before each follow-up `fork.step(choice_idx)`: verify `!fork.is_game_over()`, require `Some(space)` with `!space.actions.is_empty()` (failing immediately on `None` or empty), pick `choice_idx = offer_rng.gen_range(0..space.actions.len())`, encode `space.actions[choice_idx]` with `CardKeys` and push onto `choice_prefix` *before* calling `fork.step(choice_idx)` so any `AgentError` reports the exact choice that triggered it.
- **Consumers:**
  1. `managym/src/conformance/bounded.rs` (`run_case` -> `fuzz`, `coverage`, `replay_failure_receipt`).
  2. Unit tests in `managym/src/conformance/priority_offers.rs` and `managym/src/conformance/bounded.rs`.
  3. Integration tests in `managym/tests/semantic_conformance_tests.rs` (`differential_checks_sample_each_fuzz_orientation`).
  4. CI `semantic-conformance` job (`.github/workflows/ci.yml`) and nightly `ability-coverage-nightly.yml` (automatically via `fuzz` and `coverage`, no YAML edits needed).
- **Absent / error states:**
  - Non-priority `ActionSpace` or `GameOver`: returns `Ok(PriorityOfferCounts::default())` (no-op).
  - `fork.step(...) -> Err(AgentError)`: fails immediately with `PriorityOfferFailure` (includes `AgentError("empty non-terminal action space: ...")` raised by `Game::tick()`).
  - Non-terminal `fork.action_space()` is `None` or `actions.is_empty()`: fails immediately with `PriorityOfferFailure`.
  - `bounded::run_case`: failure writes `FailureReceipt` to `failure_directory` and reproduces identically under `semantic_conformance replay <receipt.json>`.
- **Unaffected surfaces:** `conformance/semantic-kernel-w17-v6/evidence.json` (`check_root` uses `generate_case`, not `run_case`), Python `PUBLIC_MODULES`, snapshot/replay digests, `card_frames`, and release `Engine Budget` / `Stress States` benchmarks.

## Boundaries & security

- **Fork & step bounds (initial defaults, verified against debug timing in Pass 1):**
  - `MAX_PRIORITY_OFFER_FORKS_PER_SAMPLE = 4` (deterministic seeded subset when a priority state has more eligible offers). Every sample gets the same allowance, so turn-12 boards are probed as often as turn-2 boards.
  - Per-fixture bound, derived, not stored: `(max_commands / PROBE_INTERVAL + 2) × 4` — 136 forks for a 512-command fuzz case. No per-case counter in `run_case`.
  - `MAX_FOLLOW_UP_CHOICES = 16` per fork (enough for targets plus a sacrifice + manual mana payment; a wide land board is cut off mid-payment, which is the intended "first payment decisions").
  - If Pass 1 timing is too slow, lower `MAX_PRIORITY_OFFER_FORKS_PER_SAMPLE` first; do not reintroduce a first-come case budget.
- **Runtime target:** `semantic_conformance_tests` stays well under 5 minutes local, and `semantic_conformance fuzz --cases 32 --max-commands 512` plus `coverage --sets jou` add minimal debug overhead suitable for the existing `semantic-conformance` CI job (measured with `/usr/bin/time -p` in Pass 1; tune the per-sample fork cap if overhead is material).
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
- Wire `check_priority_offers` into `managym/src/conformance/bounded.rs` (`run_case`) with `priority_probe_due` (armed at every `sample` boundary and discharged on the current or next `Priority` state, seeded from the `commands` count at discharge so replay lands on the same probe), preserving `probe_samples` and `FailureReceipt` replay semantics.
- Run `semantic_conformance_tests`, `semantic_conformance fuzz --cases 32 --max-commands 512`, and `semantic_conformance coverage --sets jou` + canary in debug, measuring exact runtime with `/usr/bin/time -p` and verifying zero latent false positives or excessive overhead (adjusting fork bounds only if measurement demands it).

### Pass 2: Focused fixture tests (`#1348` Dragonfly Swarm, SOS `780738` Rubble Rouser, payable & negative controls, replay)
- Make `audience_flashback` `pub(crate)` and extract the inline Tome Blast board from `cast_move_cannot_fund_rubble_rouser_with_the_flashback_spell` into a `pub(crate)` helper taking the spare-graveyard-card switch (both in `flow/mana/tests/manual_payment/coupled_boards.rs`, with `pub(crate) mod` on the `tests` / `manual_payment` / `coupled_boards` chain, all `#[cfg(test)]`). The existing tests keep using them.
- Add unit tests in `managym/src/conformance/priority_offers.rs` that import those boards and cover:
  - `#1348` Dragonfly Swarm position: unpayable (6 Forests, `mana_floats = Off` and `All`), payable control #1 (7 Forests, `Fire Nation Attacks` offered & stepped into payment), payable control #2 (6 Forests + pre-floated `{G}{G}` from `Raucous Audience`), and forged-offer negative control (injecting the `PlayRoute::SelfCard` flashback `Action::CastSpell` via `action_space_mut()`) reproducing `"empty non-terminal action space: PayOrNot"` with `seed`, `step`, `action`, empty `choice_prefix`, and preserved original `checkpoint(&game)`.
  - SOS `780738` Rubble Rouser position: unpayable sole-graveyard `Tome Blast` (`mana_floats = Off` and `All`), payable control (spare graveyard card: `Tome Blast` steps through `ChooseTarget` immediate choice into `PayOrNot` payment decisions), and forged-offer negative control verifying `choice_prefix` captures `ChooseTarget` before `"empty non-terminal action space: PayOrNot"` while preserving the original game.
  - Illegal `ActivateAbility` (`AgentError`), empty non-terminal `ActionSpace`, deterministic fork-bound enforcement (`offers_seen > MAX_PRIORITY_OFFER_FORKS_PER_SAMPLE`, `forks == MAX_PRIORITY_OFFER_FORKS_PER_SAMPLE`), a late-sample check that a 512-command case still forks at its last priority sample, and multi-component cost (`Sacrifice` + `Mana`) coverage.
- Add a `bounded.rs` unit test using `after_step` to forge an unpayable `#1348` flashback offer at a sampled priority boundary, verifying `run_case` fails with the real `PriorityOfferFailure`, persists a `schema_version = 3` `FailureReceipt`, reproduces identically via `replay_failure_with`, and reports `"no longer reproduces"` under clean `replay_failure_receipt` (no test-only probe hooks needed).
- Run full quality gates (`cargo fmt --all -- --check`, `cargo clippy -p managym-engine -p managym --all-targets`, targeted `cargo nextest` on `managym-engine` and `semantic_conformance_tests`, `cargo check -p managym --features python`).

## Deferred findings

For `ship-review`; none blocks the build.

- **Forged-offer error string is unverified.** The acceptance text expects `"empty non-terminal action space: PayOrNot"` from a forged flashback `CastSpell`. Since `14820c1455` the cast path announces on a fork first and may reject the forged action with a different `AgentError`. Assert whatever the engine returns through `PriorityOfferFailure`; never loosen the engine to bring the old crash back. Prior art for forging: `managym/tests/interchangeable.rs:1951`.
- **Walk can enter resolution.** Stopping at `Priority` means an auto-passed cast is followed into its resolution choices, up to `MAX_FOLLOW_UP_CHOICES`. Kept as extra coverage. Alternative if failures there prove noisy: an engine-owned `Game` query for "cast or activation still in progress" in `flow/payment.rs`, never a variant list in `conformance/`.
- **`pending_receipt()` has gaps** (a `RootCompletion::CostStep` suspension carries its `Payment` in the root, not a `Decision`), so `payment_decisions` can undercount on sacrifice-with-replacement costs. Counting only; separate outcome if the number ever gates anything.
- **Deferral flag.** `priority_probe_due` exists because a sample boundary can land off-priority. If Pass 1 shows most boundaries are already `Priority`, the flag can go and off-priority samples simply skip.
- **Fuzz runs with `mana_floats` off**, so `ActivateAbility` offers for mana abilities are rare there; the floated `#1348` variant is covered by the fixture tests only.

## Docs

Edited user-facing docs:
- `managym/README.md` (`### Differential conformance checks`): documented the **Priority offers** check alongside History, No-op writes, and Replacements, updated the `nextest` filter to include `test(priority_offers)`, and added a realistic `semantic_conformance replay` failure output example.

Open question surfaced while writing docs:
- **`PriorityOfferFailure` Display wording (`failing_step` vs `commands`):** `bounded::run_case` records 0-based `FailureReceipt.failing_step` (`15` after 16 commands) and `FailureReceipt::compare` prints `reproduced failure at step 15: <error>`, whereas `sample` passes the 1-based `commands` count (`16`) and `differential/proposals.rs` formats it as `after {commands} commands`. Should `PriorityOfferFailure`'s `Display` format its `step` field as `priority offer after {step} commands (...)` (matching `differential/proposals.rs` and the example in `managym/README.md`) rather than `step={step}` so replay output does not print conflicting numbers (`step 15` vs `step=16`)? (Default assumption if unasked: use `priority offer after {step} commands (...)` and keep the `step: usize` field on `PriorityOfferFailure`.)
