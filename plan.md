# Plan: Cryptex & Collect-Evidence Mana-Ability Upfront Support (`f6d22a`)

## Outcome & demo

Admit `mkm.cryptex` (`8186a992-9065-4a7f-bb00-1c20e01e8fb6`, MKM #251) on the `code` graph by adding shared, CR-faithful `CollectEvidence(n)` upfront-cost support for mana abilities across `managym-state`, `managym/src/flow/mana.rs`, the payment solver (`profile.rs`, `problem.rs`, `matcher.rs`, `coupled.rs`, `coupled/memo.rs`), `policy_input`, `decision_context`, `decision_view`, `flow/action.rs`, and `record_vocabulary`.

- **CR citations:** CR 605.1a / 605.3b (activated mana ability resolves immediately off the stack, including its `PutCounters` suffix), CR 601.2g–h / 602.2b (mana abilities precede non-mana cost payments; graveyard exiles commit as one simultaneous batch), CR 701.59a–c (collect evidence `N` exiles cards from your graveyard with total mana value `>= N`, cannot be chosen if total MV `< N`, and emits `GameEvent::CollectedEvidence` when completed), CR 603.3 (triggers from collecting evidence during a mana ability wait for the next priority window), CR 122.1 (`CounterKind::Unlock`).
- **Confirmed on `main` (`c3d23637`):** `mkm.cryptex` is absent from `managym/cards/data/mkm.json`, `CounterKind::Unlock` is absent from `managym/state/src/permanent.rs`, `ActivatedAbilityDefinition::mana_parts()` does not check `CollectEvidence`, and `ManaUpfrontActivation` / `ManaActivation` / `CoupledSearch` / `policy_input` have no `collect_evidence` branch. Host verified: macOS mini-heart, 16 GiB RAM, 217 GiB disk free.
- **Concrete headless acceptance check (end-to-end slice):**
  ```bash
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
    env CARGO_BUILD_JOBS=1 cargo test --manifest-path managym/Cargo.toml -p managym-cards --test mkm --no-run && \
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
    env CARGO_BUILD_JOBS=1 perl -e 'alarm 290; exec @ARGV' -- \
    cargo test --manifest-path managym/Cargo.toml -p managym-cards --test mkm cryptex -- --test-threads 2
  ```
  Proves: Cryptex's mana ability is blocked below MV 3, activates off the stack at MV >= 3, exiles chosen graveyard cards simultaneously, fires `CollectedEvidence` triggers at next priority, puts an unlock counter on Cryptex, funds spells in both `Manual` and `Auto` modes without double-spending graveyard cards across multiple Cryptexes / Molt Tender / Delve / outer collect-evidence costs, and activates its 5-unlock-counter sacrifice ability to surveil 3 and draw 3.

### Shared Mini-Heart Execution Discipline (applies to every pass)

- Serialize **all** native builds, measurements, tests, and extension rebuilds with:
  `/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1`
  in that exact order (reversing deadlocks concurrent checkouts), releasing both locks between commands.
- Pre-build test binaries with `cargo test --no-run` under those locks before timed runs; place `perl -e 'alarm 290; exec @ARGV' --` immediately before the test/QA binary after lock acquisition.
- Run related filters for the same test binary together in one bounded command (< 5 min) and record matched checks.
- Use `uv run` for Python, sccache for Rust, and the local Scryfall snapshot `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"` (quoted).
- Run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` after the last Rust edit and `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets` before push (since this adds enum/struct fields used across crates).

## Noun inventory

| Noun | Disposition | Reason / distinct behavior |
| --- | --- | --- |
| `CounterKind::Unlock` (`state/src/permanent.rs`) | **survives** | New named counter variant appended to `CounterKind` & `CounterKind::ALL` (CR 122.1); sparse storage preserves unaffected digests and auto-registers in `record_vocabulary.rs`. |
| `ActivatedAbilityDefinition::mana_collect_evidence` / `has_collect_evidence_cost` (`state/src/card.rs`) | **survives** | Mirrors `mana_graveyard_exile` / `has_graveyard_exile_cost`; extracts sole `PaymentCost::CollectEvidence(min_value)` while rejecting unsupported forms (`Linked`/`Value`/`X`/mixed graveyard costs) in `mana_parts()`. |
| `ManaUpfrontActivation.{collect_evidence, evidence_value}` (`flow/decision.rs`) | **survives** | Stores immutable printed `min_value: Option<u16>` and active running `evidence_value: Option<u16>` (`Some(v)` while choosing cards, `None` once finished/absent); both `skip_serializing_if = "Option::is_none"`. Chosen cards are **collapsed** into existing `activation.chosen: PaymentReceipt` via `(How::Exiled, Toward::GraveyardExile)`. |
| `ManaActivation::collect_evidence` & `Obligation::CollectEvidence(u16)` (`flow/mana.rs`) | **survives** | Records the mana ability's evidence requirement on scanned sources and pending obligations so `matcher.rs`, `problem.rs`, and `mana.rs` never misclassify it as a free or count-only tap. |
| `ActivationFacts::collect_evidence` (`flow/mana/profile.rs`) | **survives** | Routes any board containing a collect-evidence mana ability through `CoupledPayment` (`activation_mutates = true`), keeping unaffected boards at zero overhead. |
| `PaymentCandidate::{EvidenceCard(ObjectId), PayEvidence}` (`flow/mana/coupled.rs`) | **survives** | Probes individual graveyard card picks and threshold completion inside `CoupledSearch` for exact live action filtering and witness construction. |
| Separate `Decision::ManaEvidence` variant | **deleted** (passed over) | Collapsed into `Decision::ManaUpfront` phase (after `mana_cost == 0`), reusing existing `ManaUpfront` continuation, focus, reservations, and `component_offers(&CostComponent::CollectEvidence)` in `policy_input`. |
| Running collect evidence via `costs` `Frame` (`Decision::Payment` / `SelectObjects`) in `complete_mana_upfront` | **deleted** (passed over) | Rejected by probe: `CoupledSearch::visit_board` clears `Decision::Payment` and `expand` returns `None` on `SelectObjects`, which would break every `Cryptex` coupled search and blind card offers to outer bills. |
| Subset-sum flow node in `matcher.rs` | **deleted** (passed over) | Rejected by probe: bipartite max-flow cannot encode NP-hard disjoint MV subset packing (e.g., `[2, 2, 2]` fails two `CE(3)` costs despite total MV 6 and 3 cards); `CoupledSearch` with dominance pruning is exact and fast. |

## Source of truth & affected surfaces

### 1. Card AST & catalog (`managym/state/src/`, `managym/cards/`)
- **`managym/state/src/permanent.rs`**: Append `CounterKind::Unlock` (`"unlock"`), extend `CounterKind::ALL` from 89 to 90.
- **`managym/state/src/card.rs`**:
  - Add `has_collect_evidence_cost(&self) -> bool` and `mana_collect_evidence(&self) -> Option<u16>`.
  - Update `mana_parts()` to reject `self.has_collect_evidence_cost() && self.mana_collect_evidence().is_none()` (and ensure `mana_graveyard_exile` and `mana_collect_evidence` remain mutually exclusive).
  - Include `self.has_collect_evidence_cost()` in `mana_cost_has_side_effects()` (automatically covering `mana_tap_needs_decision_with_suffix` and `mana_activation_has_side_effects`).
- **`managym/cards/data/mkm.json`**: Author `mkm.cryptex` (sorted between `mkm.crowd_control_warden` and `mkm.cryptic_coat`, `scryfall_id: "f92a2563-6cfb-4d12-9513-b44d1a7a20ab"`, no `keywords` array since `collect_evidence`/`surveil` are keyword actions):
  1. `{T}, Collect evidence 3`: `ChooseOne` of `{W}/{U}/{B}/{R}/{G}`, followed by `PutCounters { on: This, kind: "unlock", amount: 1 }` (`mana_suffix`, already supported by `is_mana_suffix_effect`).
  2. `Sacrifice this` (`restrictions.condition`: `Counters(Unlock) >= 5`): `Surveil 3`, `DrawCards 3`.

### 2. Upfront activation lifecycle (`managym/src/flow/decision.rs`, `mana.rs`, `payment.rs`)
- **`ManaUpfrontActivation` (`flow/decision.rs`)**:
  - Add `collect_evidence: Option<u16>` and `evidence_value: Option<u16>` (initialized to `raw.mana_collect_evidence()` and `collect_evidence.map(|_| 0)`), both `#[serde(skip_serializing_if = "Option::is_none")]`.
  - Helpers: `needs_evidence()`, `evidence_remaining() -> Option<u16>`, `evidence_threshold_met()`, `evidence_cards()` (`chosen.contributed(How::Exiled, Toward::GraveyardExile)`).
- **Phase ordering in `Decision::ManaUpfront`**:
  1. `needs_x()` (`Modal`)
  2. `tap_remaining > 0` (`LookAndSelect`)
  3. `departure_remaining > 0` (`LookAndSelect`)
  4. `mana_cost.mana_value > 0` (`PayOrNot` -> `SpendCompletion::Upfront`; on spend completion in `mana.rs` and `coupled.rs`, clear `activation.mana_cost = ManaCost::default()` and if `activation.needs_evidence()` re-suspend `Decision::ManaUpfront` for phase 5 instead of calling `complete_mana_upfront`)
  5. `mana_cost.mana_value == 0 && needs_evidence()` (`LookAndSelect`: `SelectCard` for legal unreserved graveyard cards + `PayCost` once `evidence_threshold_met()`)
  6. `mana_cost.mana_value == 0 && !needs_evidence()` -> `pay_mana_upfront` -> `complete_mana_upfront`.
- **Execution (`flow/mana.rs`, `flow/decision.rs`)**:
  - `advance_mana_upfront` returns `Ok(())` when `activation.needs_evidence()` (does not jump straight to `complete_mana_upfront`).
  - `pay_mana_upfront` guards its zero-mana fast-path with `!activation.needs_evidence()`.
  - `mana_evidence_actions(player, selected)` probes `PaymentCandidate::EvidenceCard(card)` (with equivalence-class dedup on `(mv, outer_predicate_match, reads_graveyard)`) and `PaymentCandidate::PayEvidence` (when `evidence_threshold_met()`).
  - `pay_mana_evidence_card(player, object)` validates via `mana_evidence_actions(player, Some(object))`, records `(object, How::Exiled, Toward::GraveyardExile)` in `activation.chosen`, increments `evidence_value` by `object_mana_value(object)`, and leaves `Decision::ManaUpfront` suspended (error leaves state untouched).
  - `finish_mana_evidence(player)` validates `evidence_threshold_met()` and `PaymentCandidate::PayEvidence`, sets `evidence_value = None`, and calls `advance_mana_upfront()` (which enters `complete_mana_upfront`).
  - `complete_mana_upfront`: when `activation.collect_evidence.is_some()`, collects `evidence_cards()` and calls `self.commit_evidence(player, &[evidence])?` (emitting `GameEvent::CollectedEvidence { player }` and exiling all chosen cards simultaneously as one batch via `complete_immediate_batch`) before `emit_ability_activated` and `complete_mana_output` (which runs `suffix = PutCounters(Unlock, 1)` off the stack and suspends `ManaChoice`).
  - `reserved_graveyard_exiles()` (`flow/payment.rs`): include `evidence_cards()` from every suspended `Decision::ManaUpfront` in `self.state.suspended_decision` so outer `graveyard_holds`, `Delve`, nested `ManaUpfront`, and `reserved_model` never double-count in-flight evidence cards.
  - `reserve_mana_upfront` (`flow/mana.rs`): read battlefield departures via `contributed(activation.departure_how(), Toward::Printed)` so `Toward::GraveyardExile` never collides with `How::Exiled`.
  - `automatic_payment_action` (`flow/mana.rs`): include `activation.needs_evidence()` in `owes_objects` so `ManaPayment::Auto` lets the player choose which graveyard cards to exile while still auto-activating Cryptex, auto-clicking `PayCost` once the threshold is met, and auto-selecting the needed mana color in `ManaChoice`.

### 3. Payment solver (`profile.rs`, `mana.rs`, `problem.rs`, `matcher.rs`, `coupled.rs`, `coupled/memo.rs`)
- **`profile.rs`**: Add `collect_evidence: bool` to `ActivationFacts` (and `union()`); include `facts.collect_evidence` in `activation_mutates`.
- **`mana.rs`**:
  - `ManaActivation::collect_evidence: Option<u16>`, `Obligation::CollectEvidence(u16)`.
  - `payment_sources`: populate `collect_evidence` & `facts.collect_evidence`, clear `reads` when `collect_evidence.is_some()`, do **not** filter out sources whose graveyard currently lacks MV (a sacrificed mana source can feed Cryptex mid-payment).
  - `ManaActivation::is_bare_tap()`: require `self.collect_evidence.is_none()`.
  - `payment_obligations_for`: push `Obligation::CollectEvidence(remaining)` when `activation.evidence_remaining()` is `Some(remaining)`.
  - `capture_priority_mana`: check `ability.collect_evidence.is_none_or(|min| self.has_evidence(self.graveyard_objects(player), min, 0))` (zero cost when `None`).
  - `fixed_mana_x_range`: bail out when `activation.collect_evidence.is_some()`.
  - `search_path`: handle `Obligation::CollectEvidence(_)` safely (returns `None` in pure search since `activation_mutates` routes live games through `CoupledPayment`).
- **`matcher.rs` & `problem.rs`**:
  - `fixed_fee_tap` and `counted_unit_cost` require `ability.collect_evidence.is_none()`; `Demand::new` returns `None` on `Obligation::CollectEvidence(_)`.
  - `PaymentProblem::activation_is_legal` fast-path guards `&& ability.collect_evidence.is_none()`.
- **`coupled.rs` & `coupled/memo.rs`**:
  - `upfront_mutates`: set `collect_evidence: activation.collect_evidence.is_some()`.
  - `choice_funds_payment`: bail out when `activation.collect_evidence.is_some()`.
  - `reserved_model`: if `self.payment.graveyard.is_some() || help.delve.is_some()`, set `model.life.graveyard = 0`; otherwise subtract live graveyard cards in `self.reserved_graveyard` and suspended `ManaUpfront::evidence_cards()` from `model.life.graveyard` so `pure_finish` (`Molt Tender`) never double-spends reserved cards.
  - `expand`: when `Decision::ManaUpfront` has `tap_remaining == 0 && departure_remaining == 0 && mana_cost.mana_value == 0 && activation.needs_evidence()`:
    - Return `None` if `self.prefix_taps.is_some()`.
    - Fast-fail if remaining unreserved graveyard cards fail `has_evidence(..., min_value, value)`.
    - When `remaining == 0`: try `PaymentCandidate::PayEvidence` first; only branch on extra cards if `profile.reads.facts.has(FactMask::GRAVEYARD)`.
    - When `remaining > 0`:
      - If `!reads_identity` (no `FactMask::GRAVEYARD` read and no non-default outer `CardPredicate`): apply dominance pruning — skip MV 0; try ONE card with the **minimum** `mv >= remaining` first (finishes in 1 step while leaving strictly highest MVs), then ONE card per distinct `0 < mv < remaining` (for `CE(3)`, at most 3 branches total regardless of graveyard size).
      - If `reads_identity`: deduplicate by `(mv, outer_predicate_match, card_types)` (including MV 0 only if `FactMask::GRAVEYARD` is read).
  - Guard `ManaProducer` fast-path (`coupled.rs:1577`) with `ability.collect_evidence.is_none()` and `upfront_payable` with `!activation.needs_evidence()`.
  - `coupled/memo.rs`: include `activation.evidence_value` in `Probe::hash` for `Decision::ManaUpfront`.

### 4. Observations, policy input, heuristic, and vocabulary
- **`policy_input/choices.rs`**:
  - In `upfront_subject`: emit `PaymentCost::CollectEvidence(min_value)` into announced `costs` and `AnswerLabel::Selected` edges for `activation.evidence_cards()`.
  - In `mana_upfront`: when `tap_remaining == 0 && departure_remaining == 0 && mana_cost.mana_value == 0 && activation.needs_evidence()`, delegate to `self.component_offers(&CostComponent::CollectEvidence { min_value, value, linked: false }, actions)` (works identically for both `card_frames: false` and `card_frames: true`, waiting seat sees zero offers and `remaining: None`).
- **`decision_context.rs`**: Add `Decision::ManaUpfront` arm for `needs_evidence()` matching `CostComponent::CollectEvidence` (`"additional_cost"` prompt).
- **`decision_view.rs`**: Keep `source`/`ability`; omit `cost` (or match `CollectEvidence` conventions) when in evidence phase.
- **`flow/action.rs`**: Add `Decision::ManaUpfront` arm in `SelectCard` description (`"Exile {name} to pay"`).
- **`agent/heuristic/impact.rs`**: Include `|| a.has_collect_evidence_cost()` alongside `has_graveyard_exile_cost()`.
- **`agent/record_vocabulary.rs`**: `CounterKind::Unlock` auto-registers via `CounterKind::ALL`; verify vocabulary tests pass.

### 5. Absent / error states
- Insufficient graveyard MV (`< N`): activation is not offered; forced `activate` / `pay_mana_evidence_card` / `finish_mana_evidence` returns `Err(AgentError)` with zero state mutation.
- Selecting an already-chosen card, non-graveyard card, or a card whose exile breaks an outer bill (e.g., steals the last card for Molt Tender or outer `CollectEvidence`): rejected by `mana_evidence_actions`, returns `Err(AgentError)` with zero state mutation.
- Calling `PayCost` before `evidence_value >= min_value`: returns `Err(AgentError)` with zero state mutation.

## Boundaries & security

- **Latency & scaling:** Dominance pruning caps `CollectEvidence(3)` solver branching to `<= 3` choices per step (`min mv >= 3`, `mv == 2`, `mv == 1`), so a 50-card graveyard stays bounded and fast. Boards without collect-evidence mana abilities do not trigger `CoupledPayment`, do not inspect graveyard MVs, and incur zero allocation/digest change.
- **0.4.x & replay compatibility:** New `ManaUpfrontActivation` fields are `skip_serializing_if = "Option::is_none"`; `CounterKind::Unlock` is appended to `CounterKind`; no `PUBLIC_MODULES` or `public_api.json` changes; existing `bench_steps` and `bench_search` digests remain bit-identical.
- **Security review:** Not required — pure local game-rules/solver/catalog change with no auth, secrets, outbound network in runtime, or untrusted external protocol surfaces.

## What goes

- **Deleted files/symbols:** None (no dead code or compatibility shims introduced).
- **Explicit exclusions:**
  - Do **not** rewrite `Molt Tender`'s existing `graveyard_exile` execution path (`Effect::select_cards` in `complete_mana_upfront`) — preserve its existing digests and tests.
  - Do **not** implement `A Killer Among Us` or any other MKM card in this Task.
  - Do **not** alter frozen baselines (`managym/perf/baseline.json`) or weaken any regression/API/census checks.

## Passes

### Pass 1: Shared collect-evidence mana-ability engine, solver, and policy input
**Goal:** Prove the core mechanism (the riskiest slice: upfront execution + coupled solver dominance/packing + `policy_input` projection + zero regression on existing mana/payment tests).
1. Add `CounterKind::Unlock` (`managym/state/src/permanent.rs`) and `has_collect_evidence_cost` / `mana_collect_evidence` / `mana_parts` / `mana_cost_has_side_effects` (`managym/state/src/card.rs`).
2. Implement `ManaUpfrontActivation` evidence fields & helpers (`managym/src/flow/decision.rs`), `ManaUpfront` evidence phase + `complete_mana_upfront` `commit_evidence` + `SpendCompletion::Upfront` + `automatic_payment_action` + `ManaActivation`/`Obligation` updates (`managym/src/flow/mana.rs`), and `reserved_graveyard_exiles` (`managym/src/flow/payment.rs`).
3. Implement solver support across `profile.rs`, `problem.rs`, `matcher.rs`, `coupled.rs`, and `coupled/memo.rs`.
4. Wire `policy_input/choices.rs`, `decision_context.rs`, `decision_view.rs`, `flow/action.rs`, and `agent/heuristic/impact.rs`.
5. Add focused unit tests in `managym/src/flow/mana/tests/manual_payment/coupled_boards.rs` (including `[2, 2, 2]` vs two `CE(3)`, `[6]` vs two `CE(3)`, `[4, 2, 1]` for `CE(3) + CE(4)`, `CE(3) + Molt Tender`, `CE(3) + Delve`, sacrificing MV-3 mana source to feed `CE(3)`, `{1} + CE(3)` mana ability, and `Manual` vs `Auto` parity) and `managym/src/policy_input/tests.rs` (both `card_frames: false/true` + waiting seat privacy + state-unchanged illegal picks).
6. **Verify (locked, pre-built, timed):**
   ```bash
   /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
     env CARGO_BUILD_JOBS=1 cargo test --manifest-path managym/Cargo.toml -p managym-state --lib --no-run && \
   /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
     env CARGO_BUILD_JOBS=1 perl -e 'alarm 290; exec @ARGV' -- \
     cargo test --manifest-path managym/Cargo.toml -p managym-state --lib -- --test-threads 2
   ```
   ```bash
   /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
     env CARGO_BUILD_JOBS=1 cargo test --manifest-path managym/Cargo.toml -p managym --lib --no-run && \
   /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
     env CARGO_BUILD_JOBS=1 perl -e 'alarm 290; exec @ARGV' -- \
     cargo test --manifest-path managym/Cargo.toml -p managym --lib \
       "collect_evidence|mana_upfront|molt_tender|graveyard_shortfall|record_vocabulary" -- --test-threads 2
   ```

### Pass 2: Admit `mkm.cryptex`, directed card tests, and Oracle rulings
**Goal:** Author `mkm.cryptex`, format catalog data, verify all 3 Scryfall Oracle rulings and edge interactions with directed tests.
1. Add `mkm.cryptex` to `managym/cards/data/mkm.json` and format via `MANAGYM_CARDS_FORMAT=write cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog`.
2. Add comprehensive directed tests in `managym/cards/tests/cards/mkm.rs` (`mod cryptex`):
   - Mana ability does not use the stack, cannot be responded to (including opponent holding instant graveyard hate while casting a spell funded by Cryptex), adds 1 mana of chosen color, puts 1 unlock counter on Cryptex (Oracle rulings 1 & 3).
   - Cannot activate when graveyard total MV < 3 (empty, MV 0 lands only, MV 2 total); legal at exact MV 3, multi-card MV >= 3, and optional overshoot (Oracle ruling 2).
   - Fires "Whenever you collect evidence" (`Surveillance Monitor`) and "leaves your graveyard" (`Chalk Outline` / `Insidious Roots`) triggers, queued for next priority when casting a spell (CR 603.3, 701.59c).
   - Two Cryptexes vs `[2, 2, 2]` / `[6]` (negative) and `[3, 2, 1]` (positive); Cryptex + Molt Tender / Delve / outer `CollectEvidence` (no double-spending); `Manual` and `Auto` payment modes.
   - Second ability gated strictly at `< 5` vs `>= 5` unlock counters: sacrifices Cryptex, surveils 3 (verifying kept-card ordering & graveyard batch), then draws 3 cards.
   - `policy_input` projection for Cryptex's upfront evidence selection in both `card_frames` settings (`false` and `true`) plus waiting-seat privacy.
3. Add the 3 Cryptex Oracle ruling entries to `managym/tests/fixtures/oracle_rulings/mkm.jsonl` linked to the new `cards::mkm::cryptex::*` tests.
4. **Verify (locked, pre-built, timed):**
   ```bash
   /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
     env CARGO_BUILD_JOBS=1 cargo test --manifest-path managym/Cargo.toml -p managym-cards --test mkm --test catalog --test observability --no-run && \
   /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
     env CARGO_BUILD_JOBS=1 perl -e 'alarm 290; exec @ARGV' -- \
     cargo test --manifest-path managym/Cargo.toml -p managym-cards --test mkm cryptex -- --test-threads 2 && \
   /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
     env CARGO_BUILD_JOBS=1 perl -e 'alarm 290; exec @ARGV' -- \
     cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog --test observability -- --test-threads 2
   ```

### Pass 3: Extension rebuild, printings/fixtures, censuses, bounded QA, fmt & clippy
**Goal:** Refresh generated catalog metadata, rebuild the native Python extension, pass every repository quality gate, and verify bounded seeded QA + engine digests.
1. Rebuild `managym/_managym*.so` atomically under locks:
   ```bash
   /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
     env CARGO_BUILD_JOBS=1 uv run python scripts/build_managym_extension.py
   ```
2. Refresh printings and card fixtures from the local Scryfall snapshot (quoted path):
   ```bash
   uv run --no-sync python scripts/cards/refresh_printings.py \
     "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz" && \
   uv run --no-sync python scripts/refresh_card_fixture.py \
     --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
   ```
3. Run all Python census / coverage / API gates with the rebuilt extension:
   ```bash
   uv run --no-sync python scripts/cards/coverage.py check && \
   uv run --no-sync python scripts/rulings_census.py --set mkm && \
   uv run --no-sync python scripts/judge_qa_census.py check && \
   uv run --no-sync python scripts/public_api.py check
   ```
   (If `judge_qa_census.py check` flags any newly in-scope Q&A involving Cryptex, add a directed test and link it in the Judge Q&A ledger.)
4. Run bounded seeded QA in the foreground (few seeds per payment mode — `Manual` and `Auto` — with a Cryptex + graveyard/evidence deck using `managym.Env` via `uv run --no-sync python`, bounded by `perl -e 'alarm 290; exec @ARGV' --`, verifying zero errors, replay `state_digest` parity, and valid `policy_input` across both `card_frames` settings).
5. Run final Rust formatting, cross-crate compilation (`clippy`), and unaffected-digest check (`bench_steps` / `match_state_hash_tests` / `experience_protocol_tests`) under locks:
   ```bash
   cargo fmt --manifest-path managym/Cargo.toml --all -- --check && \
   /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
     env CARGO_BUILD_JOBS=1 cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets
   ```
   ```bash
   /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
     env CARGO_BUILD_JOBS=1 cargo test --manifest-path managym/Cargo.toml -p managym \
       --test match_state_hash_tests --test experience_protocol_tests --no-run && \
   /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
     env CARGO_BUILD_JOBS=1 perl -e 'alarm 290; exec @ARGV' -- \
     cargo test --manifest-path managym/Cargo.toml -p managym \
       --test match_state_hash_tests --test experience_protocol_tests -- --test-threads 2
   ```
