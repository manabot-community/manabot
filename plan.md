# Plan: Unify damage life loss through `ProposedEvent::LifeChange` for CR 616.1 ordering

## Outcome & demo

Damage dealt to a player routes its resulting life loss (CR 120.3a, 120.4c) through `ProposedEvent::LifeChange` whenever any life-loss replacement (`ReplacementEffect::ModifyLifeLoss`) or damage-life floor (`Modification::DamageLifeFloor`) is present on the battlefield, in the command zone (CR 114.4), or as a continuous effect — deleting `Game::damage_life_loss` and inline `DamageLifeFloor` clamping in `Game::commit_damage`. Affected players now choose CR 616.1 order across non-commutative `ModifyLifeLoss` modifiers and `DamageLifeFloor` (e.g., Angel's Grace + Bloodletter of Aclazotz), identical modifiers fold without spurious prompts (CR 614.5), and boards with neither mechanic stay on the zero-allocation single-event fast path with unchanged `0.4.x` replay digests.

**Precondition (LCI 5 / PR #1355):** `ReplacementEffect::ModifyLifeLoss` and `Game::damage_life_loss` live in Task `46d26e` (PR #1355, currently `OPEN` with auto-merge watching `Rust Tests`). Before Pass 1 edits, check `gh pr view 1355 --json state`: once merged, run `lf sync main` (if still open and stacking is needed, `lf sync 46d26e`; never `git merge` a Task branch). Reproduce the three gaps against the synced base before modifying code.

**Headless acceptance demo:**
```bash
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
  env CARGO_BUILD_JOBS=1 perl -e 'alarm 290; exec @ARGV' -- \
  cargo test --manifest-path managym/Cargo.toml --test rules_tests \
  cr_616_damage_life_loss_ -- --nocapture
```
Demonstrates end-to-end: (1) at 3 life with Angel's Grace and Bloodletter of Aclazotz on the opponent's turn, Lightning Bolt suspends on `Decision::OrderReplacement` for the affected player — choosing Bloodletter first ends at `1` life, choosing Angel's Grace first ends at `-1` life; (2) at 5 life, Angel's Grace is initially inapplicable so Bloodletter auto-applies (`-3 -> -6`) and Angel's Grace then auto-applies (`-6 -> -4`, life `1`) with no prompt (CR 616.1e); (3) non-commutative `ModifyLifeLoss` (`×2` and `+1`) on damage offers both CR 616.1 orders (`7` vs `8`); (4) command-zone emblem and continuous `ModifyLifeLoss` sources apply with zero battlefield replacements (CR 114.4).

## Noun inventory

| Noun | Status | Role / Target |
|---|---|---|
| `Game::damage_life_loss` (`managym/src/flow/damage.rs`) | **deleted** | Split outside `ProposedEvent::LifeChange`; replaced by `damage_consequences` -> `ProposedEvent::LifeChange` |
| Inline `DamageLifeFloor` clamp in `Game::commit_damage` (`managym/src/flow/damage.rs`) | **deleted** | Replaced by `CandidateEffect::DamageLifeFloor` inside `ProposedEvent::LifeChange` replacement resolution |
| `ProposedEvent::LifeChange` (`managym/src/flow/proposed_event.rs`) | **survives** (reshaped) | `lifelink: Option<ObjectId>` becomes `cause: LifeChangeCause` (`Effect`, `Lifelink(ObjectId)`, `Damage`) — one field for why the total changes, so a lifelink-and-damage member cannot be built. The serializer writes `from_damage: true` only for `Damage` (nothing else on the v61 wire moves; `lifelink` was never serialized). `DamageLifeFloor` matches only `cause: Damage` (CR 120.3a) while `ModifyLifeLoss` matches all life loss (`delta < 0`) |
| `LifeChangeCause` (`managym/src/flow/proposed_event.rs`) | **survives** (new, `pub(crate)`) | Replaces the `lifelink` field and the planned `from_damage` flag; `Lifelink` keeps `EventWord::Lifelink` and its focus object, `Damage` maps to the existing `EventWord::Damage` |
| `CandidateEffect::DamageLifeFloor` (`managym/src/flow/proposed_event.rs`) | **survives** (new variant) | Projects active `Modification::DamageLifeFloor` (resolved continuous effect or static `PlayerHas` on battlefield/command zone) into the CR 616.1 `OrderReplacement` pool without changing `tsp.json` or `Modification::DamageLifeFloor` |
| `DuplicateFoldKey::DamageLifeFloor` (`managym/src/flow/proposed_event.rs`) | **survives** (new variant) | Folds multiple active `DamageLifeFloor` effects (e.g. two Angel's Graces) without spurious ordering prompts |
| `ReplacementEffect::ModifyLifeLoss` (`managym/state/src/card.rs`) | **survives** (from `46d26e`) | Shared rules representation of `lost * multiplier + additional` across direct life loss and damage |
| `Modification::DamageLifeFloor` (`managym/state/src/effect.rs`) | **survives** (unchanged) | Preserves `0.4.x` `tsp.angels_grace` definition, `content_digest`, and observation vocabulary |
| `BoardFeatures::LIFE_LOSS_REPLACEMENTS` (`managym/src/flow/statics/board_features.rs`) | **survives** (new cold-board bit) | `1 << (BoardFeature::COUNT + 4)` beside `MOVE_OBSERVER` (with compile-time width assert), set by `ModifyLifeLoss` (incl. `ActiveIf`), `DamageLifeFloor`, `Copy`, and `HasAbilitiesOfSource`, preserved for command-zone and continuous sources; gates `damage_consequences` life-loss emission in O(1) |
| `EventBatch.lifelink_proposed` (`managym/src/flow/proposed_event.rs`) | **collapsed** (reused as-is) | Existing once-per-batch damage-consequences gate; keeping its field/wire name preserves v61 hashes |
| `Game::commit_damage` (`managym/src/flow/damage.rs`) | **survives** (signature unchanged) | The life subtraction becomes a private step that `advance_event_batch` skips for seats whose damage life loss is routed through `ProposedEvent::LifeChange`; the ten direct test callers and the zero-replacement fast path keep plain inline subtraction. **Held split:** this second shape of damage life loss goes away with the gate at `0.5.0` (see `## Deferred findings`) |

*Migration-only pieces:* None. No compatibility shims, schema versions, or catalog rewrites.

## Source of truth & affected surfaces

- **Canonical rules pipeline:** `managym/src/flow/proposed_event.rs` (`advance_event_batch`, `collect_replacements`, `fold_duplicate_candidates`, `apply_replacement`, `commit_proposed_event`) + `managym/src/flow/damage.rs` (`damage_consequences`, `commit_damage`).
  - **Stage 1 (CR 120.4b):** `prepare_event_members` settles all damage replacements/prevention shields on `ProposedEvent::Damage`.
  - **Stage 2 (CR 120.4c):** Once per batch (`!batch.lifelink_proposed`), `damage_consequences` runs:
    - Always collects wither/infect/toxic counters and lifelink gains (existing behavior).
    - When `self.may_have_life_loss_replacements()` is true, accumulates surviving non-suppressed, non-infect player damage per seat in first-seen proposal order (`SmallVec<[(PlayerId, i32); 2]>`). For each seat with `total > 0 && !self.life_total_cant_change(player)`, emits one `ProposedEvent::LifeChange { cause: LifeChangeCause::Damage, player, delta: -total }` **before** lifelink gains (preserving single-hit `DamageDealt` -> loss `LifeChanged` -> lifelink `LifeChanged` event order and matching CR 120.3a/510.2 single-event simultaneous combat life loss for `DamageLifeFloor`).
    - Re-enters `prepare_event_members` so `collect_replacements` gathers:
      1. `ModifyLifeLoss` from battlefield permanents, command-zone emblems/conspiracies (CR 114.4), and continuous `Modification::Replacement` player records (unwrapping `ActiveIf` via `check_source_condition`).
      2. `CandidateEffect::DamageLifeFloor` (only when `cause == Damage && *delta < 0 && !self.life_total_cant_change(*player)` and `life >= 1 && life.saturating_add(*delta) < 1`) from both `LayerBoard.player_modifications[player.0]` (battlefield + command-zone statics) and `self.player_effects(*player)` (continuous effects such as Angel's Grace).
    - `apply_replacement` applies `ModifyLifeLoss` as #1355 wrote it (no `.min(0)` guard: no card has a negative `additional`) and sets `DamageLifeFloor` to `*delta = 1 - life` (so `life == 1` yields `delta == 0`, emitting no `LifeChanged` event and ending further life-loss replacements).
    - `fold_duplicate_candidates` folds identical `ModifyLifeLoss` and `DamageLifeFloor` candidates inside `ProposedEvent::LifeChange`, preserving all distinct CR 616.1 outcomes (e.g., two Bloodletters + Angel's Grace at 3 life yields `{1, -1, -5}`).
  - **Stage 3 (CR 120.4d):** `advance_event_batch` marks `routed_damage_loss: [bool; 2]` from `batch.events` (`LifeChange { cause: Damage, .. }`, including suppressed/zeroed ones) and commits `Damage` without its life step for routed seats, then commits the `LifeChange` consequence(s).
- **Affected consumers:**
  - `managym/src/flow/statics/board_features.rs`: add `BoardFeatures::LIFE_LOSS_REPLACEMENTS`, set in `replacement_features` (`ModifyLifeLoss`, recursing through `ActiveIf`) and `include_modification` (`DamageLifeFloor`), kept across `include_printing(..., on_battlefield: false)` so command-zone emblems are never masked.
  - `managym/src/flow/mana/profile.rs`: include `Modification::DamageLifeFloor` in `PaymentMask::LIFE_REPLACEMENTS` so painland mana-payment shortcuts stay accurate at 1 life under Angel's Grace.
  - `managym/src/policy_input/replacements.rs`: for `ProposedEvent::LifeChange { cause: Damage, .. }`, push existing `EventWord::Damage.word()` into `terms` (zero new `EventWord`s); `CandidateEffect::DamageLifeFloor` projects via `program(other)?` using its serde variant `"ReplacementEffect::DamageLifeFloor"`.
  - `managym/src/agent/record_vocabulary.rs`: register `&CandidateEffect::DamageLifeFloor` alongside `AdventureExile` / `ReboundExile` / `BuybackHand` / `MadnessExile` / `Dredge(3)` so `PolicyInput::admit()` accepts it in both `card_frames=False` and `card_frames=True`.
  - `managym/src/agent/effect_execution.rs`, `managym/src/flow/interchangeable.rs`, `managym/src/flow/resolution.rs`, `managym/src/flow/payment.rs`, `managym/src/conformance/differential/proposals.rs`: update `ProposedEvent::LifeChange` patterns/constructors (the `lifelink: None` sites become `cause: LifeChangeCause::Effect`; use a small `ProposedEvent::life_change(player, delta)` helper where clean).
- **Absent / error states:**
  - `self.life_total_cant_change(player)` or `Keyword::Infect` (CR 119.7, 119.8, 120.3b): no `LifeChange` proposed, no replacements offered, damage still dealt and tracked.
  - `life < 1`: `DamageLifeFloor` does not apply; `ModifyLifeLoss` still applies.
  - Continuous `DamageLifeFloor` / `ModifyLifeLoss` with `source_object: None`: ignored by `record.source_object?` consistently with `add_player_protection` and `replacements_with_players`; all spell/ability resolutions populate `source_object = frame.source_ref()`.
  - `EventBinding::Damage`: already filters `batch.events.iter().zip(results)` by `ProposedEvent::Damage`, so appended `LifeChange` nodes do not alter `excess_damage`, `damaged`, or `damaged_players`.

## Boundaries & security

- **Performance & memory:**
  - Boards without `ModifyLifeLoss` or `DamageLifeFloor` hit a single `u32` bitmask check (`may_have_life_loss_replacements() == false`), keeping single-player-hit damage on the `batch.events.len() == 1` fast path with zero heap allocations and eliminating `46d26e`'s O(hits × printed replacements) scan on boards like 16 Dauntless Dismantlers.
  - Boards with `ModifyLifeLoss` or `DamageLifeFloor` evaluate life-loss replacements once per damaged player per batch (≤ 2 seats) rather than once per attacking creature.
  - No `size_of` growth on `ProposedEvent` (`LifeChangeCause` fits where `Option<ObjectId>` sat; keep the existing `size_of` assertion green), `EventBatch`, or `GameState`.
- **0.4.x compatibility & determinism:**
  - Zero changes to `cards/data/*.json`, `content_digest`, `EventWord::ALL`, or `EventBatch` wire field names.
  - `ProposedEvent::LifeChange` writes `from_damage` in v61 serialization only for `cause: Damage`, preserving byte-identical hashes for all non-damage life changes and all unaffected games.
  - Verify unaffected `bench_steps`, `bench_search`, conformance receipts, and replay digests match identically.
  - **Not unchanged:** games where a shipped `tsp.angels_grace` has resolved. A multi-member damage batch now emits every `DamageDealt` and then one `LifeChanged` per player, where `main` interleaves them, and two simultaneous hits emit one `LifeChanged` instead of two. Pass 3 gates on `uv run --no-sync python -m pytest tests/model/test_pinned_pilot.py -q`; if it fails, stop and report — never run `scripts/pinned_pilot.py record` or `scripts/engine_budget.py record` (a person decides).
- **Security review:** Not needed (`lf security-review` N/A — pure internal deterministic rules engine refactor with no auth, secrets, network, or untrusted external input changes).
- **Host execution discipline (every pass):**
  - Run on `mini-heart` with `sccache` and `uv run` for Python.
  - Prefix every native build, measurement, test, and extension rebuild with the two shared locks in exact order:
    `/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1`
  - Release both locks between commands. Bound native tests with `perl -e 'alarm 290; exec @ARGV' --` immediately after `env CARGO_BUILD_JOBS=1` and before the test binary. Pre-build targeted binaries with `cargo test --no-run` under the same locks when needed. Check free disk/RAM before heavy steps; bounded fixtures only.

## What goes

- **Deleted symbols:**
  - `Game::damage_life_loss` in `managym/src/flow/damage.rs`
  - Inline `Modification::DamageLifeFloor` lookup and `floor` clamping in `Game::commit_damage` (`managym/src/flow/damage.rs`)
- **Exclusions (do not expand scope):**
  - Do not change `tsp.angels_grace` JSON or `Modification::DamageLifeFloor` enum shape.
  - Do not change `Damage` + simultaneous `Lifelink` net-life-delta interaction for Worship/Awe Strike (`cr_examples.jsonl` 120.4d #2 remains `needs` pending Awe Strike / Worship).
  - Do not touch unrelated LCI 5 cards or `bench_states` beyond running bounded verification.

## Passes

### Pass 1: Sync onto LCI 5, unify damage life loss through `ProposedEvent::LifeChange`, and prove CR 616.1 + CR 114.4 end-to-end
- **Sync & repro:** Verify PR #1355 (`46d26e`) status; sync via `lf sync main` (or `lf sync 46d26e` if still open). Confirm `Game::damage_life_loss` is present and fails on (a) Angel's Grace + Bloodletter CR 616.1 order, (b) non-commutative `ModifyLifeLoss` on damage, and (c) command-zone/continuous `ModifyLifeLoss` without battlefield printed replacements.
- **Implement core unification:**
  - `managym/src/flow/statics/board_features.rs`: add `BoardFeatures::LIFE_LOSS_REPLACEMENTS` (`BoardFeature::COUNT + 4` + compile-time assert), wire into `replacement_features` and `include_modification`, add `Game::may_have_life_loss_replacements()`.
  - `managym/src/flow/proposed_event.rs`:
    - Replace `lifelink: Option<ObjectId>` on `ProposedEvent::LifeChange` with `cause: LifeChangeCause`; serialize `from_damage: true` only for `Damage`.
    - Add `CandidateEffect::DamageLifeFloor` (serde `"ReplacementEffect::DamageLifeFloor"`, description `"Reduce life total to 1 instead"`, `apply_replacement` sets `*delta = 1 - life`).
    - Add `DuplicateFoldKey::DamageLifeFloor` and allow `CandidateEffect::DamageLifeFloor` in `fold_duplicate_candidates` for `LifeChange`.
    - Extend `collect_replacements` for `LifeChange` (`delta < 0 && !life_total_cant_change`): collect `ModifyLifeLoss` via `replacements_with_players` (handling battlefield, CR 114.4 command-zone, and continuous `Modification::Replacement` with `ActiveIf` unwrapping) and collect `CandidateEffect::DamageLifeFloor` (when `cause == Damage && life >= 1 && life + delta < 1`) from `LayerBoard.player_modifications` and `player_effects`.
    - Skip `commit_damage`'s private life step from `advance_event_batch` / `commit_proposed_event` based on whether `batch.events` contains a `LifeChange { cause: Damage, player, .. }`.
  - `managym/src/flow/damage.rs`: delete `Game::damage_life_loss` and inline `DamageLifeFloor` clamp in `commit_damage`; emit aggregated per-player damage `LifeChange { cause: Damage, .. }` before lifelink gains in `damage_consequences` when `may_have_life_loss_replacements()` is true.
  - `managym/src/flow/mana/profile.rs`, `managym/src/policy_input/replacements.rs`, `managym/src/agent/record_vocabulary.rs`, and remaining `LifeChange` pattern/constructor sites.
- **Directed unit + rules tests:** Add `cr_616_damage_life_loss_*` tests in `managym/tests/rules/cr_614_replacement.rs` (and `proposed_event.rs` unit tests) covering Angel's Grace + Bloodletter (at 3 life, 5 life, 1 life, -1 life, non-damage `LoseLife`, two Angel's Graces, two Bloodletters + Angel's Grace, two 2/2 simultaneous attackers), non-commutative `ModifyLifeLoss` (`×2` vs `+1`) on damage, CR 114.4 command-zone emblem `ModifyLifeLoss`, battlefield static `PlayerHas(DamageLifeFloor)` (command-zone only if the layer board already collects command-zone `PlayerHas`; add no collection for it), a Bloodletter on its controller's opponent's turn with two simultaneous attackers (bit set, nothing applies: same life total as the fast path and exactly one `LifeChanged`), and continuous `Modification::Replacement(ModifyLifeLoss)` (with and without `ActiveIf`).
- **Locked bounded check:**
  - Pre-build and run `rules_tests` (`cr_614_replacement`), `managym-engine` lib tests (`proposed_event`, `damage`, `board_features`, `record_vocabulary`), and `managym-cards` (`tsp`, `lci`) under `/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 perl -e 'alarm 290; exec @ARGV' -- ...`.

### Pass 2: Cross-card interactions, PolicyInput (`card_frames` both), hidden-info, forks, and replay verification
- **Cross-card tests** (in `managym/cards/tests/cards/lci.rs` and `managym/tests/rules/cr_614_replacement.rs`):
  - `ModifyDamage` (Twinflame Tyrant) + Bloodletter of Aclazotz (+ lifelink): damage doubles first (CR 120.4b), life loss doubles second (CR 120.4c), lifelink sees doubled damage not quadrupled life loss.
  - Paying life on Bloodletter controller's turn (doubled) and painland damage at 1 life under Angel's Grace (stays at 1, `PaymentMask::LIFE_REPLACEMENTS`).
  - Setting opponent's life total lower on Bloodletter controller's turn (CR 119.5, loss doubled).
  - Infect (CR 120.3b) and `LifeTotalCantChange` (CR 119.7/119.8) negative cases: damage dealt, zero life loss, no `OrderReplacement`.
- **PolicyInput, visibility, fork & replay tests** (in `managym/src/policy_input/tests.rs` and `managym/tests/rules/cr_614_replacement.rs`):
  - Suspended `Decision::OrderReplacement` for (a) Bloodletter vs Angel's Grace and (b) non-commutative `ModifyLifeLoss` on damage: assert `admit()` passes for both `card_frames=False` and `card_frames=True`, distinct offer texts and focus nodes, waiting-seat hidden-info equivalence, and exact `state_digest()` across clone/fork and cold replay.
- **Locked bounded check:** Run combined filters across `managym-engine` (`policy_input`), `rules_tests` (`cr_614_replacement`), and `managym-cards` (`lci`, `tsp`, `observability`, `definitions`) in bounded commands under both locks in order.

### Pass 3: Benchmarks, full workspace compile/clippy/fmt, Python extension & bounded QA
- **Performance & digest check** (under both locks in order, bounded):
  - Run `bench_steps`, `bench_search`, and `lci_first` stress boards (specifically verifying the 16 unblocked hits + 16 Dauntless Dismantlers control improves or stays within budget, and unaffected step/search digests match `main`).
- **Workspace quality gates** (under both locks in order):
  - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
  - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets` (required since `ProposedEvent` and `CandidateEffect` changed)
  - `cargo check --manifest-path managym/Cargo.toml -p managym --features python`
  - Run `uv run --no-sync python -m pytest tests/model/test_pinned_pilot.py -q` as the replay gate described under compatibility.
  - Rebuild extension atomically via `uv run python scripts/build_managym_extension.py` and run targeted `uv run python -m pytest` (replay/policy_input/conformance checks) plus bounded seeded QA around Bloodletter + Angel's Grace setups.
- Commit all edits cleanly (no `Co-Authored-By:`) and hand off through the `code` graph.

## Deferred findings

For `ship-review`. None blocks Pass 1.

- **Gate is a held split, not the steady state.** On boards without `LIFE_LOSS_REPLACEMENTS`, damage life loss stays a per-member subtraction inside `commit_damage` and emits one `LifeChanged` per hit; routed boards emit one per player. `TriggerCondition::LosesLife` counts `LifeChanged` events, so an unrelated (even inactive) Bloodletter changes two simultaneous attackers from two triggers to one for the six shipped `LosesLife` cards. The per-player count matches `grievous_wound_triggers_once_for_simultaneous_combat_damage` (`managym/cards/tests/cards/dsk.rs`); no ruling for the life-loss form is cited in the repository yet. Removing the gate (always propose `LifeChange { cause: Damage }`, delete the private life step) is one line plus a declared replay and engine-budget break: hold for `0.5.0`, a person decides. Alternative passed over: also setting the bit when the board has a `LifeChanged` listener — narrower break, but routes every lifegain deck off the fast path.
- **`Modification::DamageLifeFloor` vs `Modification::Replacement(..)`.** The floor is a replacement effect stored outside `ReplacementEffect`; `CandidateEffect::DamageLifeFloor` projects it the way `Dredge(u8)` projects a static. Moving the data is a `tsp.json` migration for `0.5.0`. The policy token `ReplacementEffect::DamageLifeFloor` ships now and is the name that variant would take.
- **`EventBatch.lifelink_proposed` is overloaded.** It already gates wither/infect counters and now life loss. A Rust-side rename (`damage_consequences_proposed`) with `#[serde(rename = "lifelink_proposed")]` costs nothing on the wire.

## Shipping docs updated

- [`docs/engine.md`](docs/engine.md): added `### Life-loss replacements` (`ModifyLifeLoss` + `DamageLifeFloor`, CR 120.3a/120.4b–d/616.1/114.4 examples and rules contract), updated `### Duplicate replacement folding` (`ProposedEvent::LifeChange` row and prose), updated `### Continuous restrictions, replacements, and player statics`, and updated `## Resolution contracts` (proposed-event damage consequences and policy-graph `EventWord::Damage` / `ReplacementEffect::DamageLifeFloor` projection).
