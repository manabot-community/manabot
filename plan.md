# Plan: Cryptex & Collect-Evidence Mana-Ability Upfront Support (`f6d22a`)

## Outcome & demo

Admit `mkm.cryptex` (`8186a992-9065-4a7f-bb00-1c20e01e8fb6`, MKM #251) on the `code` graph by adding shared, CR-faithful `CollectEvidence(n)` upfront-cost support for mana abilities across `managym-state`, `managym/src/flow/mana.rs`, the payment solver (`profile.rs`, `problem.rs`, `matcher.rs`, `coupled.rs`, `coupled/memo.rs`), `policy_input`, `decision_context`, `decision_view`, `flow/action.rs`, and `record_vocabulary`.

- **CR citations:** CR 605.1a / 605.3b (activated mana ability resolves immediately off the stack, including its `PutCounters` suffix), CR 601.2g–h / 602.2b (mana abilities precede non-mana cost payments; graveyard exiles commit as one simultaneous batch), CR 701.59a–c (collect evidence `N` exiles cards from your graveyard with total mana value `>= N`, cannot be chosen if total MV `< N`, and emits `GameEvent::CollectedEvidence` when completed), CR 603.3 (triggers from collecting evidence during a mana ability wait for the next priority window), CR 122.1 (`CounterKind::Unlock`).
- **Confirmed on `main` (`c3d23637`):** `mkm.cryptex` is absent from `managym/cards/data/mkm.json`, `CounterKind::Unlock` is absent from `managym/state/src/permanent.rs`, `ActivatedAbilityDefinition::mana_parts()` does not check `CollectEvidence`, and `ManaUpfrontActivation` / `ManaActivation` / `CoupledSearch` / `policy_input` have no `collect_evidence` branch. Host verified: macOS mini-heart, 16 GiB RAM, 217 GiB disk free.
- **Concrete headless acceptance check (end-to-end slice):**
  ```bash
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
    env CARGO_BUILD_JOBS=1 cargo test --manifest-path managym/Cargo.toml -p managym-cards --test m --no-run && \
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
    env CARGO_BUILD_JOBS=1 perl -e 'alarm 290; exec @ARGV' -- \
    cargo test --manifest-path managym/Cargo.toml -p managym-cards --test m cryptex -- --test-threads 2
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
| `ManaUpfrontActivation.collect_evidence` (`flow/decision.rs`) | **survives** | The one new serialized key: immutable printed `min_value: Option<u16>`, `skip_serializing_if = "Option::is_none"`. Chosen cards are **collapsed** into existing `activation.chosen: PaymentReceipt` via `(How::Exiled, Toward::GraveyardExile)`. |
| `ManaUpfrontActivation.evidence_value` | **deleted** (concept review) | It was two things in one `Option`: a running total (derived: sum of `object_mana_value` over `evidence_cards()`, the same read `has_evidence` already does) and a "finished" sentinel (unneeded: finishing consumes the activation in the same call, exactly as `SpendCompletion::Upfront` does at `mana.rs:10340`). A serialized key added on `0.4.x` cannot be removed until `0.5.0`, so it is not added. |
| `ManaActivation::collect_evidence` & `Obligation::CollectEvidence(u16)` (`flow/mana.rs`) | **survives** | Records the mana ability's evidence requirement on scanned sources and pending obligations so `matcher.rs`, `problem.rs`, and `mana.rs` never misclassify it as a free or count-only tap. |
| A second store of in-flight evidence cards (`reserved_graveyard_exiles()` widening, `reserved_model` subtraction) | **deleted** (concept review) | Picks live in exactly one place per world: the top `ManaUpfront`'s receipt (live game or search fork). The evidence phase is always the top decision, offers only `SelectCard`/`PayCost`, and `PayEvidence` really exiles in the fork, so no outer `graveyard_holds`/`reserved_model` read runs between a pick and its commit. See §2/§3. |
| Count exile (`graveyard_exile: u8`, Molt Tender) vs evidence (`collect_evidence`) as two fields and two pick lifecycles | **split held for `0.5.0`** | The domain has one concept, already typed for announced costs as `GraveyardExileNeed::{Count, Evidence}` (`payment.rs:1485`). Closing it here would delete the shipped `graveyard_exile` key and turn Molt Tender's `SelectObjects` picks into `ManaUpfront` picks (replay-shape break on the patch line). Build the evidence phase so Count can move onto it unchanged; see `## Deferred findings`. |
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
  - Add only `collect_evidence: Option<u16>` (`raw.mana_collect_evidence()`, `#[serde(skip_serializing_if = "Option::is_none")]`). No running total and no "finished" flag are stored.
  - `evidence_cards()` = `chosen.contributed(How::Exiled, Toward::GraveyardExile)`. The value collected so far is derived on `Game` (`mana_evidence_value(&activation)`: sum of `object_mana_value` over `evidence_cards()`); threshold met = `value >= min_value`. Below, "needs evidence" means `collect_evidence.is_some()` — true for the activation's whole life.
- **Phase ordering in `Decision::ManaUpfront`**:
  1. `needs_x()` (`Modal`)
  2. `tap_remaining > 0` (`LookAndSelect`)
  3. `departure_remaining > 0` (`LookAndSelect`)
  4. `mana_cost.mana_value > 0` (`PayOrNot` -> `SpendCompletion::Upfront`; on spend completion in `mana.rs` and `coupled.rs`, clear `activation.mana_cost = ManaCost::default()` and if `activation.collect_evidence.is_some()` re-suspend `Decision::ManaUpfront` for phase 5 instead of calling `complete_mana_upfront`. Cryptex prints no fee; this path is reached only through an activation-cost modifier or the synthetic `{1} + CE(3)` fixture)
  5. `mana_cost.mana_value == 0 && collect_evidence.is_some()` (`LookAndSelect`: `SelectCard` for legal unreserved graveyard cards + `PayCost` once the derived value reaches `min_value`). `PayCost` here takes the suspended decision and calls `complete_mana_upfront` directly.
  6. `mana_cost.mana_value == 0 && collect_evidence.is_none()` -> `pay_mana_upfront` -> `complete_mana_upfront` (unchanged path; an evidence activation never completes through it).
- **Execution (`flow/mana.rs`, `flow/decision.rs`)**:
  - `advance_mana_upfront` returns `Ok(())` when `mana_cost.mana_value == 0 && activation.collect_evidence.is_some()` (does not jump straight to `complete_mana_upfront`).
  - `pay_mana_upfront` guards its zero-mana fast-path with `activation.collect_evidence.is_none()`.
  - `mana_evidence_actions(player, selected)` probes `PaymentCandidate::EvidenceCard(card)` (with equivalence-class dedup on `(mv, outer_predicate_match, reads_graveyard)`) and `PaymentCandidate::PayEvidence` (when the derived value reaches `min_value`).
  - `pay_mana_evidence_card(player, object)` validates via `mana_evidence_actions(player, Some(object))`, records `(object, How::Exiled, Toward::GraveyardExile)` in `activation.chosen` (the only write), and leaves `Decision::ManaUpfront` suspended (error leaves state untouched).
  - `finish_mana_evidence(player)` validates the threshold and `PaymentCandidate::PayEvidence`, takes the suspended decision, and calls `complete_mana_upfront(caller)` directly — the same hand-off `SpendCompletion::Upfront` makes (`mana.rs:10340`). No state is written to mark "finished".
  - `complete_mana_upfront`: when `activation.collect_evidence.is_some()`, collects `evidence_cards()` and calls `self.commit_evidence(player, &[evidence])?` (emitting `GameEvent::CollectedEvidence { player }` and exiling all chosen cards simultaneously as one batch via `complete_immediate_batch`) before `emit_ability_activated` and `complete_mana_output` (which runs `suffix = PutCounters(Unlock, 1)` off the stack and suspends `ManaChoice`).
  - **Do not widen `reserved_graveyard_exiles()` (`flow/payment.rs`).** It has two callers (`coupled.rs:630`, `coupled/reservations.rs:85`), both seeding the search's `reserved_graveyard`; `graveyard_shortfall_count`, `graveyard_exile_objects`, and the Delve/exile offers read `reserved_exiles(&payment.receipt)` from `self.paying()` inline and would never see the widening. In-flight evidence cards exist only while the evidence-phase `ManaUpfront` is the top decision (fee already paid, only `SelectCard`/`PayCost` offered), so their only readers are that phase's own offers, which subtract `evidence_cards()` directly. If a directed no-double-spend test (Cryptex + Molt Tender / Delve / outer collect evidence) proves a reader does run between a pick and its commit, route every reader through one "graveyard cards spoken for" helper rather than adding a second store.
  - `reserve_mana_upfront` (`flow/mana.rs`) is **unchanged**: it resolves each chosen object with `self.state.permanent_of(object)`, which is `None` for a graveyard card, so evidence cards already fall out.
  - `automatic_payment_action` (`flow/mana.rs`): include `activation.collect_evidence.is_some()` in `owes_objects` so `ManaPayment::Auto` lets the player choose which graveyard cards to exile while still auto-activating Cryptex, auto-clicking `PayCost` once the threshold is met, and auto-selecting the needed mana color in `ManaChoice`.

### 3. Payment solver (`profile.rs`, `mana.rs`, `problem.rs`, `matcher.rs`, `coupled.rs`, `coupled/memo.rs`)
- **`profile.rs`**: Add `collect_evidence: bool` to `ActivationFacts` (and `union()`); include `facts.collect_evidence` in `activation_mutates`.
- **`mana.rs`**:
  - `ManaActivation::collect_evidence: Option<u16>`, `Obligation::CollectEvidence(u16)`.
  - `payment_sources`: populate `collect_evidence` & `facts.collect_evidence`, clear `reads` when `collect_evidence.is_some()`, do **not** filter out sources whose graveyard currently lacks MV (a sacrificed mana source can feed Cryptex mid-payment).
  - `ManaActivation::is_bare_tap()`: require `self.collect_evidence.is_none()`.
  - `payment_obligations_for`: push `Obligation::CollectEvidence(min_value.saturating_sub(value))` for an activation with `collect_evidence: Some(min_value)`, `value` being the derived total.
  - `capture_priority_mana`: check `ability.collect_evidence.is_none_or(|min| self.has_evidence(self.graveyard_objects(player), min, 0))` (zero cost when `None`).
  - `fixed_mana_x_range`: bail out when `activation.collect_evidence.is_some()`.
  - `search_path`: handle `Obligation::CollectEvidence(_)` safely (returns `None` in pure search since `activation_mutates` routes live games through `CoupledPayment`).
- **`matcher.rs` & `problem.rs`**:
  - `fixed_fee_tap` and `counted_unit_cost` require `ability.collect_evidence.is_none()`; `Demand::new` returns `None` on `Obligation::CollectEvidence(_)`.
  - `PaymentProblem::activation_is_legal` fast-path guards `&& ability.collect_evidence.is_none()`.
- **`coupled.rs` & `coupled/memo.rs`**:
  - `upfront_mutates`: set `collect_evidence: activation.collect_evidence.is_some()`.
  - `choice_funds_payment`: bail out when `activation.collect_evidence.is_some()`.
  - `reserved_model`: `problem.rs:111-116` already zeroes `model.life.graveyard` when the payment owns a graveyard or Delve cost; keep that single rule. Do not subtract in-flight evidence cards here: `PaymentCandidate::EvidenceCard` writes the fork's receipt and `PayEvidence` exiles for real in the fork (as `Chosen` does through `apply_mana_cost_choice`), so the model built after the phase reads the true graveyard. Evidence picks add nothing to `self.reserved_graveyard` (that store stays what it is: outer and Delve reservations that never touch the fork).
  - `expand`: when `Decision::ManaUpfront` has `tap_remaining == 0 && departure_remaining == 0 && mana_cost.mana_value == 0 && activation.collect_evidence.is_some()`:
    - Return `None` if `self.prefix_taps.is_some()`.
    - Candidates are graveyard cards not in `evidence_cards()` and not in `self.reserved_graveyard`. Fast-fail if they fail `has_evidence(..., min_value, value)`.
    - When `remaining == 0`: try `PaymentCandidate::PayEvidence` first; only branch on extra cards if `profile.reads.facts.has(FactMask::GRAVEYARD)`.
    - When `remaining > 0`:
      - If `!reads_identity` (no `FactMask::GRAVEYARD` read and no non-default outer `CardPredicate`): apply dominance pruning — skip MV 0; try ONE card with the **minimum** `mv >= remaining` first (finishes in 1 step while leaving strictly highest MVs), then ONE card per distinct `0 < mv < remaining` (for `CE(3)`, at most 3 branches total regardless of graveyard size).
      - If `reads_identity`: deduplicate by `(mv, outer_predicate_match, card_types)` (including MV 0 only if `FactMask::GRAVEYARD` is read).
  - Guard `ManaProducer` fast-path (`coupled.rs:1577`) with `ability.collect_evidence.is_none()` and `upfront_payable` with `activation.collect_evidence.is_none()`.
  - `coupled/memo.rs`: no correctness change — `Probe::matches` already compares the whole suspended continuation, receipt included. Optionally hash `evidence_cards().count()` for `Decision::ManaUpfront` to spread buckets.

### 4. Observations, policy input, heuristic, and vocabulary
- **`policy_input/choices.rs`**:
  - In `upfront_subject`: emit `PaymentCost::CollectEvidence(min_value)` into announced `costs` and `AnswerLabel::Selected` edges for `activation.evidence_cards()`.
  - In `mana_upfront`: when `tap_remaining == 0 && departure_remaining == 0 && mana_cost.mana_value == 0 && activation.collect_evidence.is_some()`, delegate to `self.component_offers(&CostComponent::CollectEvidence { min_value, value, linked: false }, actions)` (works identically for both `card_frames: false` and `card_frames: true`, waiting seat sees zero offers and `remaining: None`).
- **`decision_context.rs`**: Add `Decision::ManaUpfront` arm for `collect_evidence.is_some()` matching `CostComponent::CollectEvidence` (`"additional_cost"` prompt).
- **`decision_view.rs`**: Keep `source`/`ability`; omit `cost` (or match `CollectEvidence` conventions) when in evidence phase.
- **`flow/action.rs`**: Add `Decision::ManaUpfront` evidence-phase arms in both `SelectCard` (`"Exile {name} to pay"`) and `PayCost` (`"Finish exiling cards"`, checked before `self.pending_choice` so spell-funded and priority activations match `CostComponent::CollectEvidence`).
- **`agent/heuristic/impact.rs`**: Include `|| a.has_collect_evidence_cost()` alongside `has_graveyard_exile_cost()`.
- **`agent/record_vocabulary.rs`**: `CounterKind::Unlock` auto-registers via `CounterKind::ALL`; verify vocabulary tests pass.

### 5. Absent / error states
- Insufficient graveyard MV (`< N`): activation is not offered; forced `activate` / `pay_mana_evidence_card` / `finish_mana_evidence` returns `Err(AgentError)` with zero state mutation.
- Selecting an already-chosen card, non-graveyard card, or a card whose exile breaks an outer bill (e.g., steals the last card for Molt Tender or outer `CollectEvidence`): rejected by `mana_evidence_actions`, returns `Err(AgentError)` with zero state mutation.
- Calling `PayCost` before the derived value reaches `min_value`: returns `Err(AgentError)` with zero state mutation.

## Boundaries & security

- **Latency & scaling:** Dominance pruning caps `CollectEvidence(3)` solver branching to `<= 3` choices per step (`min mv >= 3`, `mv == 2`, `mv == 1`), so a 50-card graveyard stays bounded and fast. Boards without collect-evidence mana abilities do not trigger `CoupledPayment`, do not inspect graveyard MVs, and incur zero allocation/digest change.
- **0.4.x & replay compatibility:** The one new `ManaUpfrontActivation` key (`collect_evidence`) is `skip_serializing_if = "Option::is_none"`; `CounterKind::Unlock` is appended to `CounterKind`; no `PUBLIC_MODULES` or `public_api.json` changes; existing `bench_steps` and `bench_search` digests remain bit-identical.
- **Security review:** Not required — pure local game-rules/solver/catalog change with no auth, secrets, outbound network in runtime, or untrusted external protocol surfaces.

## What goes

- **Deleted files/symbols:** None (no dead code or compatibility shims introduced).
- **Explicit exclusions:**
  - Do **not** rewrite `Molt Tender`'s existing `graveyard_exile` execution path (`Effect::select_cards` in `complete_mana_upfront`) — preserve its existing digests and tests.
  - Do **not** implement `A Killer Among Us` or any other MKM card in this Task.
  - Do **not** alter frozen baselines (`managym/perf/baseline.json`) or weaken any regression/API/census checks.

## Passes

Pass 1 shipped locally in 4317211c3. One state and 20 engine tests passed plus fmt. Use -p managym-engine --lib with separate filters after -- and CARGO_PROFILE_TEST_OPT_LEVEL=0 CARGO_PROFILE_TEST_INCREMENTAL=true. Keep funded outer graveyard costs in PaymentModel when evidence mana is present. No pure Obligation needed. Pass 2 should exercise the real suffix, both activation orders with Molt Tender and trigger timing.

Pass 2 shipped locally in 532301009 after fixing the synced base's missing replacement history in 0bba22cc2. Coupled search had discarded Molt Tender’s SelectObjects when it went first. It now follows the existing ManaOutput cost frame. Seven Cryptex tests, eleven Tender tests, two catalog checks and fmt passed. Pass 1 covers both policy layouts. Use --test m for MKM. The default uv --no-sync environment lacked yaml during repo_index, so check dependencies before the metadata refresh.

Pass 3 shipped locally in 7f42faaa5. Debug extension rebuilt after fixture refresh. coverage.py uses report --set mkm --batch .lf/scratch/cryptex.tsv. Coverage, MKM rulings, Judge Q&A, API, six seeded QA replays across both payment modes and policy layouts (.lf/scratch/qa.py), and five hash/protocol checks passed. Shared ruling hashes require identical summaries. Defer workspace Clippy and release benchmarks to pre-PR/CI. Shared PutCounters label renders “1 unlock counters” in manual mode, leave general label changes for separate review.

## Deferred findings`. |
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
  - Add only `collect_evidence: Option<u16>` (`raw.mana_collect_evidence()`, `#[serde(skip_serializing_if = "Option::is_none")]`). No running total and no "finished" flag are stored.
  - `evidence_cards()` = `chosen.contributed(How::Exiled, Toward::GraveyardExile)`. The value collected so far is derived on `Game` (`mana_evidence_value(&activation)`: sum of `object_mana_value` over `evidence_cards()`); threshold met = `value >= min_value`. Below, "needs evidence" means `collect_evidence.is_some()` — true for the activation's whole life.
- **Phase ordering in `Decision::ManaUpfront`**:
  1. `needs_x()` (`Modal`)
  2. `tap_remaining > 0` (`LookAndSelect`)
  3. `departure_remaining > 0` (`LookAndSelect`)
  4. `mana_cost.mana_value > 0` (`PayOrNot` -> `SpendCompletion::Upfront`; on spend completion in `mana.rs` and `coupled.rs`, clear `activation.mana_cost = ManaCost::default()` and if `activation.collect_evidence.is_some()` re-suspend `Decision::ManaUpfront` for phase 5 instead of calling `complete_mana_upfront`. Cryptex prints no fee; this path is reached only through an activation-cost modifier or the synthetic `{1} + CE(3)` fixture)
  5. `mana_cost.mana_value == 0 && collect_evidence.is_some()` (`LookAndSelect`: `SelectCard` for legal unreserved graveyard cards + `PayCost` once the derived value reaches `min_value`). `PayCost` here takes the suspended decision and calls `complete_mana_upfront` directly.
  6. `mana_cost.mana_value == 0 && collect_evidence.is_none()` -> `pay_mana_upfront` -> `complete_mana_upfront` (unchanged path; an evidence activation never completes through it).
- **Execution (`flow/mana.rs`, `flow/decision.rs`)**:
  - `advance_mana_upfront` returns `Ok(())` when `mana_cost.mana_value == 0 && activation.collect_evidence.is_some()` (does not jump straight to `complete_mana_upfront`).
  - `pay_mana_upfront` guards its zero-mana fast-path with `activation.collect_evidence.is_none()`.
  - `mana_evidence_actions(player, selected)` probes `PaymentCandidate::EvidenceCard(card)` (with equivalence-class dedup on `(mv, outer_predicate_match, reads_graveyard)`) and `PaymentCandidate::PayEvidence` (when the derived value reaches `min_value`).
  - `pay_mana_evidence_card(player, object)` validates via `mana_evidence_actions(player, Some(object))`, records `(object, How::Exiled, Toward::GraveyardExile)` in `activation.chosen` (the only write), and leaves `Decision::ManaUpfront` suspended (error leaves state untouched).
  - `finish_mana_evidence(player)` validates the threshold and `PaymentCandidate::PayEvidence`, takes the suspended decision, and calls `complete_mana_upfront(caller)` directly — the same hand-off `SpendCompletion::Upfront` makes (`mana.rs:10340`). No state is written to mark "finished".
  - `complete_mana_upfront`: when `activation.collect_evidence.is_some()`, collects `evidence_cards()` and calls `self.commit_evidence(player, &[evidence])?` (emitting `GameEvent::CollectedEvidence { player }` and exiling all chosen cards simultaneously as one batch via `complete_immediate_batch`) before `emit_ability_activated` and `complete_mana_output` (which runs `suffix = PutCounters(Unlock, 1)` off the stack and suspends `ManaChoice`).
  - **Do not widen `reserved_graveyard_exiles()` (`flow/payment.rs`).** It has two callers (`coupled.rs:630`, `coupled/reservations.rs:85`), both seeding the search's `reserved_graveyard`; `graveyard_shortfall_count`, `graveyard_exile_objects`, and the Delve/exile offers read `reserved_exiles(&payment.receipt)` from `self.paying()` inline and would never see the widening. In-flight evidence cards exist only while the evidence-phase `ManaUpfront` is the top decision (fee already paid, only `SelectCard`/`PayCost` offered), so their only readers are that phase's own offers, which subtract `evidence_cards()` directly. If a directed no-double-spend test (Cryptex + Molt Tender / Delve / outer collect evidence) proves a reader does run between a pick and its commit, route every reader through one "graveyard cards spoken for" helper rather than adding a second store.
  - `reserve_mana_upfront` (`flow/mana.rs`) is **unchanged**: it resolves each chosen object with `self.state.permanent_of(object)`, which is `None` for a graveyard card, so evidence cards already fall out.
  - `automatic_payment_action` (`flow/mana.rs`): include `activation.collect_evidence.is_some()` in `owes_objects` so `ManaPayment::Auto` lets the player choose which graveyard cards to exile while still auto-activating Cryptex, auto-clicking `PayCost` once the threshold is met, and auto-selecting the needed mana color in `ManaChoice`.

### 3. Payment solver (`profile.rs`, `mana.rs`, `problem.rs`, `matcher.rs`, `coupled.rs`, `coupled/memo.rs`)
- **`profile.rs`**: Add `collect_evidence: bool` to `ActivationFacts` (and `union()`); include `facts.collect_evidence` in `activation_mutates`.
- **`mana.rs`**:
  - `ManaActivation::collect_evidence: Option<u16>`, `Obligation::CollectEvidence(u16)`.
  - `payment_sources`: populate `collect_evidence` & `facts.collect_evidence`, clear `reads` when `collect_evidence.is_some()`, do **not** filter out sources whose graveyard currently lacks MV (a sacrificed mana source can feed Cryptex mid-payment).
  - `ManaActivation::is_bare_tap()`: require `self.collect_evidence.is_none()`.
  - `payment_obligations_for`: push `Obligation::CollectEvidence(min_value.saturating_sub(value))` for an activation with `collect_evidence: Some(min_value)`, `value` being the derived total.
  - `capture_priority_mana`: check `ability.collect_evidence.is_none_or(|min| self.has_evidence(self.graveyard_objects(player), min, 0))` (zero cost when `None`).
  - `fixed_mana_x_range`: bail out when `activation.collect_evidence.is_some()`.
  - `search_path`: handle `Obligation::CollectEvidence(_)` safely (returns `None` in pure search since `activation_mutates` routes live games through `CoupledPayment`).
- **`matcher.rs` & `problem.rs`**:
  - `fixed_fee_tap` and `counted_unit_cost` require `ability.collect_evidence.is_none()`; `Demand::new` returns `None` on `Obligation::CollectEvidence(_)`.
  - `PaymentProblem::activation_is_legal` fast-path guards `&& ability.collect_evidence.is_none()`.
- **`coupled.rs` & `coupled/memo.rs`**:
  - `upfront_mutates`: set `collect_evidence: activation.collect_evidence.is_some()`.
  - `choice_funds_payment`: bail out when `activation.collect_evidence.is_some()`.
  - `reserved_model`: `problem.rs:111-116` already zeroes `model.life.graveyard` when the payment owns a graveyard or Delve cost; keep that single rule. Do not subtract in-flight evidence cards here: `PaymentCandidate::EvidenceCard` writes the fork's receipt and `PayEvidence` exiles for real in the fork (as `Chosen` does through `apply_mana_cost_choice`), so the model built after the phase reads the true graveyard. Evidence picks add nothing to `self.reserved_graveyard` (that store stays what it is: outer and Delve reservations that never touch the fork).
  - `expand`: when `Decision::ManaUpfront` has `tap_remaining == 0 && departure_remaining == 0 && mana_cost.mana_value == 0 && activation.collect_evidence.is_some()`:
    - Return `None` if `self.prefix_taps.is_some()`.
    - Candidates are graveyard cards not in `evidence_cards()` and not in `self.reserved_graveyard`. Fast-fail if they fail `has_evidence(..., min_value, value)`.
    - When `remaining == 0`: try `PaymentCandidate::PayEvidence` first; only branch on extra cards if `profile.reads.facts.has(FactMask::GRAVEYARD)`.
    - When `remaining > 0`:
      - If `!reads_identity` (no `FactMask::GRAVEYARD` read and no non-default outer `CardPredicate`): apply dominance pruning — skip MV 0; try ONE card with the **minimum** `mv >= remaining` first (finishes in 1 step while leaving strictly highest MVs), then ONE card per distinct `0 < mv < remaining` (for `CE(3)`, at most 3 branches total regardless of graveyard size).
      - If `reads_identity`: deduplicate by `(mv, outer_predicate_match, card_types)` (including MV 0 only if `FactMask::GRAVEYARD` is read).
  - Guard `ManaProducer` fast-path (`coupled.rs:1577`) with `ability.collect_evidence.is_none()` and `upfront_payable` with `activation.collect_evidence.is_none()`.
  - `coupled/memo.rs`: no correctness change — `Probe::matches` already compares the whole suspended continuation, receipt included. Optionally hash `evidence_cards().count()` for `Decision::ManaUpfront` to spread buckets.

### 4. Observations, policy input, heuristic, and vocabulary
- **`policy_input/choices.rs`**:
  - In `upfront_subject`: emit `PaymentCost::CollectEvidence(min_value)` into announced `costs` and `AnswerLabel::Selected` edges for `activation.evidence_cards()`.
  - In `mana_upfront`: when `tap_remaining == 0 && departure_remaining == 0 && mana_cost.mana_value == 0 && activation.collect_evidence.is_some()`, delegate to `self.component_offers(&CostComponent::CollectEvidence { min_value, value, linked: false }, actions)` (works identically for both `card_frames: false` and `card_frames: true`, waiting seat sees zero offers and `remaining: None`).
- **`decision_context.rs`**: Add `Decision::ManaUpfront` arm for `collect_evidence.is_some()` matching `CostComponent::CollectEvidence` (`"additional_cost"` prompt).
- **`decision_view.rs`**: Keep `source`/`ability`; omit `cost` (or match `CollectEvidence` conventions) when in evidence phase.
- **`flow/action.rs`**: Add `Decision::ManaUpfront` evidence-phase arms in both `SelectCard` (`"Exile {name} to pay"`) and `PayCost` (`"Finish exiling cards"`, checked before `self.pending_choice` so spell-funded and priority activations match `CostComponent::CollectEvidence`).
- **`agent/heuristic/impact.rs`**: Include `|| a.has_collect_evidence_cost()` alongside `has_graveyard_exile_cost()`.
- **`agent/record_vocabulary.rs`**: `CounterKind::Unlock` auto-registers via `CounterKind::ALL`; verify vocabulary tests pass.

### 5. Absent / error states
- Insufficient graveyard MV (`< N`): activation is not offered; forced `activate` / `pay_mana_evidence_card` / `finish_mana_evidence` returns `Err(AgentError)` with zero state mutation.
- Selecting an already-chosen card, non-graveyard card, or a card whose exile breaks an outer bill (e.g., steals the last card for Molt Tender or outer `CollectEvidence`): rejected by `mana_evidence_actions`, returns `Err(AgentError)` with zero state mutation.
- Calling `PayCost` before the derived value reaches `min_value`: returns `Err(AgentError)` with zero state mutation.

## Boundaries & security

- **Latency & scaling:** Dominance pruning caps `CollectEvidence(3)` solver branching to `<= 3` choices per step (`min mv >= 3`, `mv == 2`, `mv == 1`), so a 50-card graveyard stays bounded and fast. Boards without collect-evidence mana abilities do not trigger `CoupledPayment`, do not inspect graveyard MVs, and incur zero allocation/digest change.
- **0.4.x & replay compatibility:** The one new `ManaUpfrontActivation` key (`collect_evidence`) is `skip_serializing_if = "Option::is_none"`; `CounterKind::Unlock` is appended to `CounterKind`; no `PUBLIC_MODULES` or `public_api.json` changes; existing `bench_steps` and `bench_search` digests remain bit-identical.
- **Security review:** Not required — pure local game-rules/solver/catalog change with no auth, secrets, outbound network in runtime, or untrusted external protocol surfaces.

## What goes

- **Deleted files/symbols:** None (no dead code or compatibility shims introduced).
- **Explicit exclusions:**
  - Do **not** rewrite `Molt Tender`'s existing `graveyard_exile` execution path (`Effect::select_cards` in `complete_mana_upfront`) — preserve its existing digests and tests.
  - Do **not** implement `A Killer Among Us` or any other MKM card in this Task.
  - Do **not** alter frozen baselines (`managym/perf/baseline.json`) or weaken any regression/API/census checks.

## Passes

Pass 1 shipped locally in 4317211c3. One state and 20 engine tests passed plus fmt. Use -p managym-engine --lib with separate filters after -- and CARGO_PROFILE_TEST_OPT_LEVEL=0 CARGO_PROFILE_TEST_INCREMENTAL=true. Keep funded outer graveyard costs in PaymentModel when evidence mana is present. No pure Obligation needed. Pass 2 should exercise the real suffix, both activation orders with Molt Tender and trigger timing.

Pass 2 shipped locally in 532301009 after fixing the synced base's missing replacement history in 0bba22cc2. Coupled search had discarded Molt Tender’s SelectObjects when it went first. It now follows the existing ManaOutput cost frame. Seven Cryptex tests, eleven Tender tests, two catalog checks and fmt passed. Pass 1 covers both policy layouts. Use --test m for MKM. The default uv --no-sync environment lacked yaml during repo_index, so check dependencies before the metadata refresh.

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

## Deferred findings

For `ship-review`. None of these blocks the outcome.

- **One graveyard cost, two lifecycles (hold for `0.5.0`).** After this Task a mana ability's count exile (Molt Tender) is `graveyard_exile: u8`, picked in a `costs` `Frame` (`SelectObjects`) after everything else and modeled in search as an integer, while collect evidence is `collect_evidence: Option<u16>`, picked in the `ManaUpfront` phase and branched in search. The end state is one `Option<GraveyardExileNeed>`-shaped field and one pick phase. Deferred because it deletes the shipped `graveyard_exile` key and changes Molt Tender's decision shape in replays. Cost when taken: move the `select_cards` block (`mana.rs:9162-9173`) onto the phase, replace `Obligation::Exile(u32)` arithmetic in `matcher.rs`/`problem.rs`, re-record Molt Tender replays.
- **"Graveyard cards spoken for" has no single owner (pre-existing).** `graveyard_shortfall_count` and `graveyard_shortfall_excluding` (`payment.rs:3511-3567`) are the same function over two reserved sources; ~10 sites read `reserved_exiles(&payment.receipt)` inline while search carries `reserved_graveyard`. This Task avoids adding a third; unifying them is a separate small outcome (one helper taking the reserved set).
- **`Obligation::CollectEvidence(u16)` may carry no behavior.** As planned its only effect is that pure solvers refuse (`Demand::new` and `search_path` return `None`), which `ActivationFacts::collect_evidence` routing already guarantees. If implement finds no pure path that constructs it, delete the variant and keep the routing fact; if a pure projection does meet it, keep it and say which.
- **Challenge: evidence picked after the fee.** Tap and sacrifice choices in `ManaUpfront` are made before the fee; evidence is made after it (matching Molt Tender and announced payments, and keeping cards that fee-funding abilities put in the graveyard choosable). The price is the re-suspend in `SpendCompletion::Upfront` (two sites) for a fee no printed card has. Picking before the fee would delete that path and lose one narrow legal choice. Kept as planned; recorded in `questions.md`.
- **Note (speculative): `Auto` auto-activating Cryptex.** Exiling graveyard cards and ticking toward the sacrifice ability is a real cost for a payment mode to spend unasked. Follows the Molt Tender precedent; revisit only if play shows it surprising.

## Docs edited (`write-docs`)

- `docs/engine.md` — added `### Collect-evidence mana abilities` (Cryptex JSON authoring example, CR 605.1a/605.3b/701.59a–c/603.3 behavior, `mana_collect_evidence()` boundary, `Decision::ManaUpfront` evidence phase, and `CoupledSearch` disjoint MV packing), cross-linked from `#### Bestow and collect evidence`, and added the `Decision::ManaUpfront` evidence-phase policy-graph projection paragraph under `## Resolution contracts`.
- `managym/README.md` — added coupled-search disjoint MV packing note beside Molt Tender and added the Cryptex `mana_payment="manual"` / `mana_payment="auto"` and multi-bill graveyard-packing example under `### Manual mana sources`.

### Details settled / feedback from writing docs
- **`Action::PayCost` label in `managym/src/flow/action.rs`:** Writing the manual-mode example exposed that `Action::PayCost` currently matches `self.pending_choice` before `self.state.suspended_decision` and has no `Decision::ManaUpfront` arm, which would have shown `"Pay the cost"` instead of `"Finish exiling cards"` during Cryptex's evidence phase. Recorded in §4 above so `PayCost` matches `CostComponent::CollectEvidence`.
- **Priority activation overshoot under `mana_payment="auto"`:** Checking `automatic_payment_action` showed that once the player picks enough graveyard cards to reach `>= N`, `Auto` auto-clicks `PayCost` on both spell-funded and priority activations (while still leaving `ManaChoice` to the player on deliberate priority activations). Documented plainly; follows the existing `questions.md` #4 assumption.
