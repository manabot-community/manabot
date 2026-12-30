# Plan: Gate critical `bench_states` wide-board sentinels in PR CI

## Outcome & demo

Every PR touching the Rust engine, card definitions/data, Cargo manifests, `bench_states`, or `stress_states` runs a fast, parallel **Stress States Sentinel** job (`stress-states`) in `.github/workflows/ci.yml` that builds `bench_states` in release mode and executes the 9 historically brittle wide-board sentinels declared in `managym/perf/stress_states.json` (`sentinels`) via `scripts/stress_states.py --sentinels`, failing PR CI (`Tests Result`) on any work-ceiling breach, timeout, exit error, or missing digest while retaining failure evidence in the job summary and `stress-states-sentinel` artifact. `.github/workflows/stress-states-nightly.yml` keeps its full 350+ state nightly sweep untouched.

**Headless acceptance check (demo):**
1. Local release sentinel execution on synced `main` (already probed at `2ca022637` — 9/9 ok in 7.33 s wall time):
   ```bash
   /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 cargo build --release --locked --features benchmark --manifest-path managym/Cargo.toml --example bench_states
   /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 perl -e 'alarm 290; exec @ARGV' -- uv run --no-project --python 3.13 python scripts/stress_states.py --sentinels
   ```
   Expected: exit 0, `Stress States (9 states across 7 suites, 0 failed)`.
2. Workflow & CI selection verification:
   ```bash
   uv run --python 3.13 --no-default-groups --group play-runtime --extra dev pytest tests/infra/test_ci_selection.py tests/infra/test_stress_states.py tests/infra/test_verify_plan.py -q
   ```
   Expected: all tests pass, including the new PR sentinel workflow test that executes the exact `ci.yml` run and summary steps against a fake `bench_states` binary and verifies failure propagation plus retained `summary.md` / `failures.json` / `$GITHUB_STEP_SUMMARY`.
3. Live PR CI verification before landing: the new `Stress States Sentinel` job runs green on the PR and `Tests Result` passes.

### Baseline probe on `main` (`2ca022637`)

All 9 sentinel states exist in `bench_states --list-json` and pass under default `managym/perf/stress_states.json` ceilings (none require `known_heavy` overrides), finishing in **7.33 s** total wall time locally:

| Suite | State | Wall s | Max ms (cell) | Key work peaks (ceiling) |
| --- | --- | ---: | --- | --- |
| `core` | `pentad-prisms` | 1.692 | 186.02 (`[16]/priority/search`) | `coupled_forks=16872` (30000), `boards=297` (20000) |
| `core` | `attachments` | 0.213 | 15.51 (`[16]/cast-choice/search`) | `trigger_sources=252` (20000), `comparisons=0` (20000) |
| `msh_final` | `ultron-copies` | 0.196 | 5.82 (`[16]/pay-for-last-copy/search`) | `trigger_sources=48`, `boards=42` |
| `eoe_closure` | `eoe-ravine-attack` | 0.132 | 1.83 (`[16]/triggers/search`) | `boards=112`, `trigger_sources=6`, `comparisons=0` |
| `cube_spells` | `nantuko-landfall` | 0.140 | 4.58 (`[16]/payment/search`) | `trigger_sources=144`, `boards=137`, `comparisons=0` |
| `elemental_selection` | `rockets-split` | 0.882 | 141.34 (`[16]/announce/search`) | `coupled_forks=26712` (30000), `trigger_sources=1044` |
| `elemental_selection` | `shared-taps` | 1.447 | 114.53 (`[4]/priority/search`) | `coupled_forks=15278`, `calls=3072`, `trigger_sources=1377` |
| `cube_enlist` | `brewmaster-food` | 2.355 | 705.10 (`[16]/priority/search`) | `boards=6263` (20000), `simulations=1092` |
| `woe_instants` | `stopgap-treasures` | 0.276 | 29.28 (`[16]/bargained/search`) | `calls=16488` (20000), `states=10728` (20000), `plans=2520` (5000) |

## Noun inventory

| Noun | Disposition | Rationale |
| --- | --- | --- |
| `managym/perf/stress_states.json` (`timeout_s`, `ceilings`, `known_heavy`, `sentinels`) | **survives** | Single policy owner shared between PR sentinel and nightly sweep. Storing `sentinels` here lets future sentinel edits trigger only `python_unit` + `stress_states` instead of all 10 CI jobs, and eliminates duplicated state lists across `ci.yml`, tests, and docs. |
| `scripts/stress_states.py` (`--sentinels`, `--states`, `--artifact`) | **survives** | Canonical runner, JSONL validator, ceiling enforcer, and Markdown/JSON reporter. Adding `--sentinels` gives CI and local developers one command, fails loudly if `sentinels` is empty/invalid (avoiding `--states=""` silent fallback to all 350+ states), and validates `sentinels` against `bench_states --list-json` on unfiltered nightly runs alongside `known_heavy`. |
| `bench_states` (`--features benchmark`) | **survives** | Canonical Rust benchmark binary and `--list-json` state registry. |
| `stress-states` job in `.github/workflows/ci.yml` (`name: Stress States Sentinel`) | **survives** | Parallel PR CI gate on `ubuntu-24.04`. Using job ID `stress-states`, `CARGO_BUILD_JOBS: '2'`, and `workspaces: managym -> target` shares the `Swatinem/rust-cache@v2` release+benchmark cache key with `.github/workflows/stress-states-nightly.yml` (`stress-states`) without adding 2–4 min to the 30-min `Rust Tests` critical path or coupling into `engine-budget.yml`'s paired timing harness. |
| `stress_states` selector output in `.github/ci/select-tests.sh` | **survives** | Lets `changes` and `result` route engine/card/`bench_states`/`stress_states` diffs to `stress-states` while skipping it on unrelated docs/UI/Python-only diffs. |
| Inline `STRESS_STATES` env var in `.github/workflows/ci.yml` | **deleted** (collapsed) | Collapsed into `managym/perf/stress_states.json["sentinels"]` + `--sentinels` so sentinel edits do not fan out to all 10 CI jobs via `ci.yml -> all` and local runs do not copy-paste 9 state names. |
| New benchmark harness / second cache key | **deleted** (not introduced) | Reuses `scripts/stress_states.py` and the `stress-states` `Swatinem/rust-cache@v2` key. |

No migration-only pieces.

### Alternatives passed over

- **Adding a step inside `rust` in `ci.yml`:** `Rust Tests` is already the 30-minute critical path (`1792 s` in recent PR run `52714403808`) and caches only debug/test artifacts. Adding a release `--features benchmark` build inside `rust` would lengthen every engine PR by 2–4 min and bloat `rust`'s cache with both debug and release targets.
- **Adding a step inside `engine-budget.yml`:** `engine-budget.yml` builds `bench_search` and `bench_steps` *without* `--features benchmark` (so `managym-engine` and `managym` recompile anyway), has a `measure` dispatch mode for historical commits, and is replayed step-by-step by `tests/infra/test_engine_budget.py`. It also takes ~9 min because it builds and pairs two commits; edits to `bench_states.rs` or `stress_states.json` should not trigger a paired `bench_search`/`bench_steps` run.
- **Hardcoding `STRESS_STATES` inline in `.github/workflows/ci.yml`:** Rejected in concept review because `stress_states.json` already owns Stress States policy and has a narrow CI selector (`python_unit` + `stress_states`), whereas `ci.yml` selects `all` 10 CI jobs; inline lists also force local copy-paste and duplicate state names into tests/docs.

## Source of truth & affected surfaces

- **Canonical sentinel list, ceilings & timeouts:** `managym/perf/stress_states.json` (`sentinels` array: `["attachments", "pentad-prisms", "nantuko-landfall", "rockets-split", "shared-taps", "stopgap-treasures", "brewmaster-food", "eoe-ravine-attack", "ultron-copies"]`).
- **Canonical runner:** `scripts/stress_states.py` (`--sentinels` reads and validates `config["sentinels"]`; existing `--states`/`--suites`/`--sizes`/`--layers` unchanged).
- **Canonical job selection:** `.github/ci/select-tests.sh` (`jobs=(... stress_states)` appended at the end):
  - Engine/card/Cargo/CI-core paths select `all` (includes `stress_states`).
  - `managym/examples/bench_states.rs|managym/examples/bench_states/*` selects `rust stress_states` (leaving `managym/examples/bench_footprint.rs` at `rust`).
  - `managym/perf/stress_states.json|scripts/stress_states.py` selects `python_unit stress_states` (leaving `scripts/nightly_report.py|scripts/select_changed_cards.py` at `python_unit`).
  - `--only engine_budget` (`measure` dispatch) still selects only `engine_budget`.
- **Consumers updated in the same change:**
  - `managym/perf/stress_states.json` (`sentinels` array)
  - `scripts/stress_states.py` (`--sentinels` CLI flag + config/catalog validation)
  - `.github/workflows/ci.yml` (`changes.outputs.stress_states`, `stress-states` job, `result.needs`, `result.steps[0].env.RESULTS`)
  - `.github/ci/select-tests.sh`
  - `tests/infra/test_ci_selection.py` (`JOBS` set, path selection table, and full `ci.yml` aggregate wiring invariant)
  - `tests/infra/test_stress_states.py` (`--sentinels` validation tests + PR sentinel workflow contract and fake-binary execution test covering both run and summary steps)
  - `tests/infra/test_verify_plan.py` (`ALL_GATE_JOBS` tuple, matching `select-tests.sh` order)
  - `docs/development.md` (edited in `write-docs`: CI jobs/selection tables and `Stress states` section)
- **Absent / error states:**
  - Empty, non-list, duplicate, or unknown entries in `sentinels`, or combining `--sentinels` with `--states`/`--suites`, fail loudly via `scripts/stress_states.py` (exit 1) and never silently fall back to running all 350+ states.
  - Unfiltered nightly runs also validate `sentinels` against `bench_states --list-json` alongside `known_heavy`.
  - Any ceiling breach, 30 s per-state timeout, non-zero exit, malformed JSONL row, or missing digest exits 1, appends `summary.md` to `$GITHUB_STEP_SUMMARY` (`if: always()`), uploads the `stress-states-sentinel` artifact (`if: always()`), and fails `Tests Result` (required by the `main` branch ruleset).
  - If `Build bench_states` fails, `Publish stress states sentinel summary` (`if: always()`) sees no `$STRESS_ARTIFACT/summary.md` and exits 0 without masking the build failure.
  - If `stress_states` is not selected by `changes`, `stress-states` is skipped and `result` accepts `skipped` when `selected=false` (and rejects unexpected skips when `selected=true`).

## Boundaries & security

- **Latency & CI budget:**
  - Sentinel execution: **7.3 s** locally on mini-heart (~15–30 s on GitHub-hosted `ubuntu-24.04`). Step timeout `timeout-minutes: 8` so even a worst-case shared regression where all 9 sentinels hit the 30 s per-state timeout (`9 × 30 s = 270 s` + `--list-json` + `uv run` startup) finishes cleanly and writes `summary.md` + `failures.json` before step cancellation.
  - Release build (`--features benchmark --example bench_states`): ~1–4 min depending on `Swatinem/rust-cache@v2` warmth (`CARGO_BUILD_JOBS: '2'`); step timeout `timeout-minutes: 15`, job timeout `timeout-minutes: 25` (`15 + 8 + 2` buffer for checkout/cache/upload).
  - Runs in parallel with `Rust Tests` (~30 min) and `Engine Budget` (~9–15 min): **0 s** added to PR CI critical path.
- **Security:** No new secrets, tokens, permissions, outbound network calls, or untrusted inputs. No `${{ }}` expression interpolation in shell `run:` blocks. No `lf security-review` needed.

## What goes

- **Deleted:** nothing deleted (purely additive CI gate, sentinel config key, flag, and tests).
- **Exclusions:**
  - Do **not** modify `.github/workflows/stress-states-nightly.yml`.
  - Do **not** modify `scripts/verify_plan.py` or any Rust engine/benchmark source code.
  - Do **not** weaken any existing ceiling in `managym/perf/stress_states.json`.
  - Do **not** create extra tasks or workspaces.

## Passes

### Pass 1 (single cohesive pass): Wire `stress-states` sentinel job into PR CI, policy config, runner, selector, tests, and docs

**Host & command discipline (mini-heart):**
- For any native builds, measurements, tests, or extension rebuilds, prefix the foreground command with `/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1` (exact lock order; release both locks between commands).
- Bound native executions under 5 min after lock acquisition with `perl -e 'alarm 290; exec @ARGV' --` immediately before the command.
- Use `uv run` for all Python invocations. Bounded fixtures only; no artificial load.

**Changes:**
1. `managym/perf/stress_states.json`:
   - Add `"sentinels": ["attachments", "pentad-prisms", "nantuko-landfall", "rockets-split", "shared-taps", "stopgap-treasures", "brewmaster-food", "eoe-ravine-attack", "ultron-copies"]` while leaving `timeout_s`, `ceilings`, and `known_heavy` untouched.
2. `scripts/stress_states.py`:
   - Add `--sentinels` (`action="store_true"`, help="run the sentinel states listed in stress_states.json").
   - When `--sentinels` is set:
     - Reject `--states` or `--suites` (`--sentinels cannot be combined with --states or --suites`).
     - Validate `config["sentinels"]` is a non-empty list of non-empty unique strings, and select them via `select_states(catalog, ",".join(sentinels), "")` (failing loudly on any unknown state).
   - On unfiltered runs (`not any((args.states, args.suites, args.sizes, args.layers, args.sentinels))`), validate `config.get("sentinels", ())` entries against `catalog.keys()` alongside `known_heavy` (failing on unknown sentinel states).
3. `.github/ci/select-tests.sh`:
   - Append `stress_states` to `jobs=(...)`.
   - Split `managym/examples/bench_states.rs|managym/examples/bench_states/*` to `select_jobs rust stress_states ;;` (keep `managym/examples/bench_footprint.rs` as `select_jobs rust ;;`).
   - Split `managym/perf/stress_states.json|scripts/stress_states.py` to `select_jobs python_unit stress_states ;;` (keep `scripts/nightly_report.py|scripts/select_changed_cards.py` as `select_jobs python_unit ;;`).
4. `.github/workflows/ci.yml`:
   - Export `stress_states: ${{ steps.classify.outputs.stress_states }}` from `changes`.
   - Add job `stress-states` (`name: Stress States Sentinel`, `needs: [changes]`, `if: needs.changes.outputs.stress_states == 'true'`, `runs-on: ubuntu-24.04`, `timeout-minutes: 25`, `defaults.run.shell: bash`):
     - `env`: `CARGO_BUILD_JOBS: '2'`, `STRESS_ARTIFACT: target/stress-states`.
     - Steps: `actions/checkout@v4`, `dtolnay/rust-toolchain@stable`, `Swatinem/rust-cache@v2` (`workspaces: managym -> target`, with a short comment noting job ID `stress-states` shares the release+benchmark cache with `stress-states-nightly.yml`), `astral-sh/setup-uv@v6` (`python-version: '3.13'`, `enable-cache: false`), `Build bench_states` (`timeout-minutes: 15`, `cargo build --release --locked --features benchmark --manifest-path managym/Cargo.toml --example bench_states`), `Run stress states sentinel` (`timeout-minutes: 8`, `uv run --no-project --python 3.13 python scripts/stress_states.py --artifact "$STRESS_ARTIFACT" --sentinels`), `Publish stress states sentinel summary` (`if: always()`, appends `$STRESS_ARTIFACT/summary.md` to `$GITHUB_STEP_SUMMARY` if present), `Upload stress states sentinel report` (`if: always()`, `actions/upload-artifact@v4`, `name: stress-states-sentinel`, `path: ${{ env.STRESS_ARTIFACT }}`, `if-no-files-found: ignore`).
   - Add `stress-states` to `result.needs` and `stress-states=${{ needs.stress-states.result }}` to `result.steps[0].env.RESULTS`.
5. `tests/infra/test_ci_selection.py`:
   - Add `"stress_states"` to `JOBS`.
   - Update expected sets for `managym/examples/bench_states.rs`, `managym/examples/bench_states/msh_history.rs`, `managym/perf/stress_states.json`, and `scripts/stress_states.py`.
   - Add an invariant test verifying every job in `JOBS` is wired into `changes.outputs`, `result.needs`, and `result.steps[0].env.RESULTS`.
6. `tests/infra/test_verify_plan.py`:
   - Append `"stress_states"` to `ALL_GATE_JOBS` (matching `select-tests.sh` order).
7. `tests/infra/test_stress_states.py`:
   - Update `config` fixture to clear `config["sentinels"] = []` alongside `config["known_heavy"] = {}` so existing synthetic-state tests remain isolated.
   - Add unit tests for `--sentinels`: real `managym/perf/stress_states.json["sentinels"]` contains the 9 critical wide-board sentinels with no duplicates; `--sentinels` runs only configured sentinels; empty/duplicate/unknown `sentinels` and combining `--sentinels` with `--states`/`--suites` fail with exit 1 and artifact evidence; unfiltered runs reject unknown `sentinels`.
   - Add `test_pr_sentinel_workflow_gates_critical_states_and_keeps_reports_on_failure` verifying:
     - `ci.yml` `stress-states` job build command (`--release`, `--locked`, `--features benchmark`, `--example bench_states`), `--sentinels` invocation, `timeout-minutes` (`>= 8` on run step, `>= 25` on job), no `${{` in the run script, no `continue-on-error`, and `if: always()` on summary + artifact upload.
     - Running the actual `Run stress states sentinel` and `Publish stress states sentinel summary` shell steps against a fake `bench_states` binary fails with exit code 1 on a ceiling breach, retains `summary.md` and `failures.json` under `STRESS_ARTIFACT`, appends `summary.md` to `$GITHUB_STEP_SUMMARY`, and exits 0 cleanly in the summary step when `summary.md` is absent.
8. `docs/development.md`:
   - Update the CI jobs table, CI selection table, and the `Stress states` section to document the PR CI `Stress States Sentinel` gate, `sentinels` in `managym/perf/stress_states.json`, and `scripts/stress_states.py --sentinels`.

**Verification:**
- `uv run --python 3.13 --no-default-groups --group play-runtime --extra dev ruff check manabot/ tests/ scripts/`
- `uv run --python 3.13 --no-default-groups --group play-runtime --extra dev pytest tests/infra/test_ci_selection.py tests/infra/test_stress_states.py tests/infra/test_verify_plan.py tests/infra/test_context_docs.py -q`
- Re-verify sentinel slice on release `bench_states` via `scripts/stress_states.py --sentinels` under the two `lockf` locks + `CARGO_BUILD_JOBS=1` + `perl -e 'alarm 290; exec @ARGV' --`.
- Confirm `git diff .github/workflows/stress-states-nightly.yml` is empty.
- Push PR and confirm `Stress States Sentinel` and `Tests Result` run green in GitHub Actions before landing.

## Deferred findings

- **Focused `scripts/verify_plan.py` routes for `stress_states.py` and `stress_states.json` (separate outcome, low cost):** Editing `scripts/stress_states.py` or `managym/perf/stress_states.json` currently falls through to `BROAD_PYTHON` in `scripts/verify_plan.py` (building the dev Rust extension and skipping `tests/infra/test_stress_states.py`). Adding explicit `PYTHON_CHECKS` / `PYTHON_WITHOUT_EXTENSION` entries (matching `select-tests.sh` and `select_changed_cards.py`) is pre-existing cleanup outside this CI-gating task.
- **Ceiling proximity note (observation, no change here):** On `2ca022637`, `rockets-split` (`coupled_forks=26712 / 30000`, 89%) and `stopgap-treasures` (`calls=16488 / 20000`, 82%) sit above the 50% `known_heavy` rule of thumb in `docs/development.md`. Keep existing ceilings strict here (never weaken regression gates); verify exact deterministic work counts on GitHub-hosted `ubuntu-24.04` PR CI before landing.
