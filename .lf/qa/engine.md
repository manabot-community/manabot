Read when the change touches engine rules, action offers, payments, observations, or replay.

## Debug validation and native builds

- On macOS, serialize builds from the repo root. Use one job on 16 GiB hosts.
  ```sh
  export CARGO_TARGET_DIR="$PWD/.runs/target"
  native_qa() {
    /usr/bin/lockf -k -t 60 /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}" "$@"
  }
  uv sync --locked --extra play --no-install-package managym &&
  native_qa uv run --no-sync python scripts/build_managym_extension.py &&
  uv run --no-sync python -c "import managym; print(managym._managym.__file__)"
  ```
  Rebuild after sync, Rust or card edits. A missing
  `_managym*.so` can look like a circular import. Lock exit 75 means the build
  never started. Check `lsof /tmp/manabot-native-build.lock`.
- For an empty or wrong choice-space bug, play seeded random `managym.Env` games with decks of the affected cards (both `ManaPayment` modes, via `GameSetup`) on the fix and on a base wheel under `.runs/`. A clean sweep counts only if the base one fails.
  When the fix only removes offers, have base decline them without drawing from the
  RNG: its other (count, index) rows must then equal the fix's.
- For an engine-wide change, play the same seeded games on both wheels with
  decks of every changed card and record (rendered text, chosen index, offer
  count) per decision. Equal (index, count) sequences mean only wording moved;
  anything else is a play change to explain, including twins that stop folding.
  `touch` a `git archive` base tree before building it: archive mtimes make Cargo
  reuse newer artifacts, and both wheels run the same engine.
- Reset `managym.Env(seed=…)` with `GameSetup` and two external seats.
  From the opening hand, call `capture_text_decision(env)`, pick from
  `decision.actions` and call `submit_response(env, decision, action.reference)`.
  Log seed, `env.current_agent_index()`, selected description and competing
  offers. Inspect grouped plans with `env.decision()` and `env.preview`.
  Play Tea, Earl Grey, Hot in a Mountain deck. Check for one activation then
  a mode prompt. Preview and submit damage, target the opponent and check life
  and battlefield.
- To resume a live choice, save `env.snapshot().to_replay_json()` under ignored
  `.runs/` and reopen it with `GameSnapshot.from_replay_json(raw).restore()`.
  Capture fresh offers on the restored env and compare the state digests
  before and after submitting the same choice. Keep the original capture to
  verify a second submission to the original env is rejected as stale.
- For a card batch, run small foreground smoke groups of seeded games (a few
  seeds per `ManaPayment` mode, under five minutes per subprocess, ≤60-card
  decks), rendering `manabot.semantic.text_observation.capture_text_decision`
  and submitting via `submit_response` (weighted against passing, ~6 new cards
  per deck). Report terminal games, cap hits, and exceptions separately; treat
  caps and timeouts as incomplete evidence, and test card branches directly.
  For a renderer change, also render each capture with
  `git show <base>:manabot/semantic/text_observation.py` loaded as a module:
  the base must fail where fixed and match byte for byte elsewhere.
- Check bindings with `native_qa cargo check --manifest-path managym/Cargo.toml -p managym --features python`.
- For debug assertions, prebuild with `native_qa cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib --no-run`.
  Run with `native_qa perl -e 'alarm 285; exec @ARGV' -- cargo nextest run --manifest-path managym/Cargo.toml --profile ci --test-threads 2 --ignore-default-filter -p managym-engine --lib -E 'test(manual_payment)'`.

## Conformance, replay, and fixtures

- When `MATCH_STATE_HASH_VERSION`, rules behavior, or a card referenced by the Academy demos or conformance matchups changes (adding unrelated cards leaves these untouched):
  1. Rebuild the native extension.
  2. Run `uv run --extra dev python scripts/refresh_academy_fixtures.py`.
  3. Inspect any drifted case first, then run `./scripts/record-conformance` to re-record the three canonical receipts in place (never add suffixed copies or new `-vN` directories).
     The refresh script skips `trigger-order-w17-token-cards.json`: after a
     hash-version bump, update its `root_digest` and run `test_trigger_order.py`.
  4. Verify with `cargo test --manifest-path managym/Cargo.toml --test conformance_tests --test semantic_conformance_tests`, `uv run --extra dev python scripts/generate_authored_match_receipt.py --check`, and `uv run --extra dev python -m conformance.authored_match_parity verify`.
- Use the [semantic conformance runbook](semantic-conformance.md) for release rules and wire surfaces. Check pending-ability focus, recorded target provenance, and Command replay in directed fixtures before re-recording receipts.
- Always verify recorded `Command` sequences reach the expected decisions before re-recording digests.

## Performance and base-vs-HEAD parity

- Compare uninstrumented release `bench_steps` and `bench_search` (`cargo run --release --locked --manifest-path managym/Cargo.toml --example bench_steps`) against an isolated Loopflow checkout of the base on the same idle host.
- Match Cargo package flags (`-p managym` vs workspace default `fixtures`) so feature unification stays identical across arms, and confirm game digests match byte-for-byte.
- Before trusting local wall time or a local `engine_budget.py compare`, read
  `uptime`: under load, unchanged search code has failed by 50%. Compare
  `/usr/bin/time -l` instructions retired instead.
- To rehearse CI's pairing locally, `git archive <reference>` into
  `.runs/ref`, copy `managym/examples/curated` and both `bench_*.rs` over it,
  build, then `scripts/engine_budget.py sample --candidate … --reference …
  --artifact .runs/budget`.

- For card-data or description changes, seeded games reach few cards. Also
  dump text on both trees: append a temporary `#[test]` to
  `managym/src/agent/ability_description.rs` that writes `effects_description`
  (spells, activations) and `trigger_description` for every
  `default_content_pack().definitions()` row, run it with
  `cargo test -p managym-engine --lib <name>`, diff, and restore the file.

## Card capture

- Run `uv run python -m pytest tests/env/test_card_capture.py` on the rebuilt extension. The fixtures cover tokens that have not yet entered a zone and cards entering from the original sideboard.
- For library shuffles and reordering, add `--lib -E 'test(renewing_a_revealed_library_card)'` to the debug command above. A revealed card that gets a new incarnation must record a Library-to-Library move so `CapturedCards` can validate the history.
- For replay changes, stop a `ScalarCapture` record at an interrupted decision and compare `walk(record, capture_cards=True).cards()` with `captured_cards(env)` at the same decision.

## Viewer event redaction

- Add `--test rules_tests -E 'test(decklist_disclosure)'` to the debug command above. London mulligan redraws and bottoming must retain the move but omit the slot for an opponent who doesn't control that seat.
- For a parity sweep, compare seeded games on branch and base release wheels. Check `state_digest()`, observation JSON with `recent_events` removed, and then the event rows for each seat. The waiting seat's event view is available through `managym._managym._observation_for_player_with_events`.

## Card authoring reference (`docs/engine.md`)

- The snippet test checks JSON shape only. Put changed examples that exist on no
  card into a temporary card at the end of `managym/cards/data/lea.json` and run
  `cargo build -p managym-cards` from `managym/`; the build also validates rows.
  `--test catalog` should then fail only
  `every_admitted_card_is_named_in_its_definition_set_tests`. Restore the file.
- Compare examples that name a card with that card's data: no test does.
