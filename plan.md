# MTG-765: Bound debug step time on Krenko's large Goblin boards

## Disposition: Already resolved on `main` (`b094b5ad5`) — no code changes planned

Reproducing on freshly synced `main` (`b094b5ad5`) confirms the queued issue no longer reproduces. Commit `fe7c4155ab0341c81ca6936b0b395cc0f129040e` (**MTG-770**, merged 2026-12-05, 5 hours after MTG-765 was edited) explicitly resolved `MTG-765` alongside the full-catalog ability sweep, landed fixes for both reported hotspots, added a dedicated wide-board debug regression test, and wired `m13.krenko_mob_boss` into the CI PR canary.

Per the task direction ("Confirm this queued issue is still present against main. Avoid speculative fixes or expanding scope. For a performance task measure only the bounded fixture, do not induce pressure, preserve semantics and do not force an optimization if profiling does not support it"), **no engine edits or speculative optimizations are planned**. Close/complete `MTG-765` against `fe7c4155a` rather than publishing a synthetic diff.

## Outcome & demo

**Outcome:** `m13.krenko_mob_boss` stays well within the 30,000 ms debug process-CPU step budget across both large Goblin token batches and interchangeable attacker declines, while preserving native action order, trivial-decision skipping, and frozen replay digests.

**Headless acceptance check (already verified on `main` at `b094b5ad5`):**

```sh
/usr/bin/lockf -k /tmp/manabot-cube-native.lock \
  /usr/bin/lockf -k /tmp/manabot-native-build.lock \
  env CARGO_BUILD_JOBS=1 \
  cargo run --locked --manifest-path managym/Cargo.toml --bin semantic_conformance -- \
    coverage --cards m13.krenko_mob_boss --seed 24301 --max-commands 128 \
    --case-timeout-ms 30000 --report target/krenko/coverage.json \
    --failure-dir target/krenko/failures

/usr/bin/lockf -k /tmp/manabot-cube-native.lock \
  /usr/bin/lockf -k /tmp/manabot-native-build.lock \
  env CARGO_BUILD_JOBS=1 \
  cargo test --locked --manifest-path managym/Cargo.toml --test m krenko -- --nocapture
```

## Probe results on `main` (`b094b5ad5`, `mini-heart`, `sccache`, debug assertions enabled)

1. **Brief repro command (`--seed 24301 --max-commands 128 --case-timeout-ms 30000`)**:
   - Exited `0`, `0 failures`, `128 commands`, `elapsed_ms: 314` (~95× below the 30,000 ms per-step CPU budget), `1/1` rated ability resolved (`stacked: 2, resolved: 2`), no failure receipt written (`target/krenko/coverage.json`).
2. **Extended command cap (`--seed 24301 --max-commands 256 --case-timeout-ms 30000`)**:
   - Exited `0`, `0 failures`, reached a terminal state at `226 commands`, `elapsed_ms: 434`, `stacked: 5, resolved: 5` (`target/krenko/coverage-256.json`).
3. **Wide-board debug regression test (`m13::krenko_doubles_a_wide_goblin_board_within_the_case_budget`)**:
   - Doubles 500 Goblins to 999 Goblin tokens (500 tokens entering simultaneously) and declines 1 of 499 ready Goblin attackers so the 498 interchangeable twins auto-skip.
   - All 3 Krenko tests in `--test m` passed in **0.42 s total** (both the 500-token batch and the 499-Goblin attacker-decline together are <1.4% of the 30 s budget).

## Source of truth & affected surfaces (already fixed in `fe7c4155a`)

- **Per-write debug cache validation (token batch / `check_triggers_for_event`)**:
  - `managym/src/flow/game.rs` (`TrackedState::writes` under `#[cfg(debug_assertions)]`, `note_debug_write`) and `managym/src/flow/statics.rs` (`validate_derived`): revalidates `LayerBoard` and `TriggerIndex` once per counted write instead of on every scan/trigger read.
- **Attacker-decline path**:
  - `managym/src/flow/game.rs` (`next_declarer`, `decline_declarer`): combat declaration queues and declined lists do not increment `TrackedState::writes` or bump cache revisions, so auto-skipping interchangeable attackers keeps derived caches warm without debug revalidation.
  - `managym/src/flow/interchangeable.rs` (`ReferenceCensus::by_object` sorted lookup + `watched_slots` bitmask; `anchor_views` cache in `interchangeable_with_any_permanent`).
- **Regression coverage & CI gates**:
  - `managym/cards/tests/cards/m13.rs::krenko_doubles_a_wide_goblin_board_within_the_case_budget` (500→999 tokens + 499-attacker decline under 30 s in debug).
  - `.github/workflows/ci.yml` (`Run ability coverage regression canary`, `--cards m13.krenko_mob_boss,...` at seed 24301, 128 commands) and `.github/workflows/ability-coverage-nightly.yml` (`--sets all`).

## Boundaries & security

- Host constraints on `mini-heart` (16 GiB RAM, 311 GiB free disk at check time, `/opt/homebrew/bin/sccache` active in `~/.cargo/config.toml`):
  - Every native build, measurement, test, or extension rebuild must run in the foreground wrapped with `/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1`, releasing both locks between commands.
  - Bounded fixtures only; no artificial load or full training.
- No auth, secrets, outbound data, or untrusted-input changes; `lf security-review` is not needed.
- No compatibility shims, public API changes, or digest changes; `0.4.x` compatibility, both `card_frames` settings, exact legal offers, hidden information, and replay digests remain untouched.

## What goes

- Nothing deleted or added; working tree stays clean against `main` (`b094b5ad5`).
- Exclusions: do not touch `interchangeable.rs` or `triggers.rs` speculatively (the 500→999 Goblin board + 499-attacker decline already completes in 0.42 s in debug). If a future card combination (e.g., an ETB trigger listener paired with Krenko's large token batch, where `next_trigger_id()` / `pending_triggers_mut()` bumps `TrackedState::writes` per fired trigger) ever trips the nightly debug step watchdog, file a focused follow-up with that concrete reproducer.

## Passes

- **Pass 0 (No-op verification — complete in kickoff):** Confirmed on `b094b5ad5` using the shared lock command (`/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1`) that both the brief's `semantic_conformance` command (314 ms at 128 commands; 434 ms terminal at 226/256 commands) and `m13::krenko_doubles_a_wide_goblin_board_within_the_case_budget` (0.42 s total) pass in debug well inside the 30,000 ms budget.
- **No implementation passes remain.** Downstream steps should not introduce speculative edits; verify the disposition and complete/close `MTG-765` as already delivered by `fe7c4155a`.
