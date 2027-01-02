# Plan: Sampled priority-offer conformance probe (Ring 3 of `0d0113`)

## Outcome & demo

At sampled priority states, the conformance harness forks each offered `CastSpell`, `ActivateAbility`, and `ActivateCardAbility` (within a per-fixture fork bound) using `Game::fork_unobserved`, takes seeded follow-up choices until the fork publishes a `Priority` space again (or `MAX_FOLLOW_UP_CHOICES` runs out) — which carries it through the cast-time `PendingChoice` pipeline, payment entry, and its first payment decisions — and fails immediately on any `AgentError` or empty/missing non-terminal `ActionSpace`. The original `Game` is preserved bit-for-bit, and failures report `seed`, `step`, the offered `action`, and the follow-up `choice_prefix` (encoded with `CardKeys` for replay).

**Headless acceptance check:**
```bash
/usr/bin/lockf -k /tmp/manabot-native-build.lock env RUSTC_WRAPPER=/opt/homebrew/bin/sccache CARGO_BUILD_JOBS=2 \
  cargo test --manifest-path managym/Cargo.toml -p managym-engine -p managym --lib --test semantic_conformance_tests --no-run && \
/usr/bin/lockf -k /tmp/manabot-native-build.lock env RUSTC_WRAPPER=/opt/homebrew/bin/sccache CARGO_BUILD_JOBS=2 \
  perl -e 'alarm 285; exec @ARGV' -- \
  cargo nextest run --manifest-path managym/Cargo.toml -p managym-engine -p managym -j 2 \
    --lib --test semantic_conformance_tests -E 'test(priority_offers) | test(differential_checks_sample_each_fuzz_orientation) | test(priority_offer_probe)'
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
- `#1348` Dragonfly Swarm (`Raucous Audience` + `Fire Nation Attacks`) and SOS `780738` Rubble Rouser (`Tome Blast`) fixtures pass in unpayable, `mana_floats`, and payable-control variants with nonzero `forks` on payable controls and nonzero payment counts when the engine publishes a decision and unchanged pre/post `checkpoint(&game)`.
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
| `bounded::run_case` (`conformance/bounded.rs`) | survives | Shared runner for `fuzz`, `coverage`, and `replay`; tracks the last priority sample so sampled intervals landing off-priority (including `commands == 0` during opening mulligans) probe the next `Priority` state while keeping `probe_samples` and `FailureReceipt` (`schema_version = 3`) unchanged. |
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

- Pass 1 complete in b01e08b8f3. The bounded runner remembers the last priority sample to coalesce deferred and final probes. Replay keeps schema 3.
- Pass 2 complete in b01e08b8f3. The shared boards reproduce both forged PayOrNot failures. Seven Forests force automatic payment, while pre-floating GG exposes manual choices.

## Verification

The debug binary built by cargo test ran the CI arguments with seed 24301. Times exclude compilation and lock waits. The shared host was busy.

| Check | Commands | Elapsed | User + system CPU | Result |
| --- | ---: | ---: | ---: | --- |
| Fuzz, 32 cases, cap 512 | 6845 | 137.98 s | 40.68 s | passed |
| Journey into Nyx, 6 cases | 761 | 2.57 s | 1.75 s | 0 failures |
| Canary, 8 cases | 1462 | 21.55 s | 3.66 s | 0 failures |

The six-orientation integration check passed in the implementation pass.

## Compression and verification (cbdcee4d4f)

- The receipt error string is the replay contract. The probe now keeps the selected Actions until failure and encodes the action and prefix with CardKeys only then. This supersedes the proposed PriorityOfferFailure struct and eager encoding above. The offer cap is MAX_FORKS. PriorityOfferCounts omits offers_seen. None means the sample is still waiting for priority.
- All 12 focused tests passed in 2.771 s, including both corrected controls, the 512-command regression, both forged offers, receipt replay, and stuck cases. Filter used with managym-engine --lib was `test(priority_offer) | test(differential_probe_failures_replay) | test(stuck_game_replays)`. Changed-file rustfmt and git diff --check passed. README now includes bounded replay tests.
- The 16-choice cap applies even if auto-passing reaches resolution. Payment counts can miss a suspended cost and never stop a walk.
- Fuzz and coverage timings above are from the implementation pass. No same-host baseline.
