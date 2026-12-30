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
| `ManaActivation::collect_evidence` (`flow/mana.rs`) | **survives** | Records the mana ability's evidence requirement on scanned sources so `matcher.rs`, `problem.rs`, and `mana.rs` never treat it as a free or count-only tap. |
| `Obligation::CollectEvidence(u16)` | **deleted** (never built) | `ActivationFacts::collect_evidence` routes these boards to `CoupledPayment` and the matcher guards reject the ability, so no pure consumer prices evidence (`questions.md` #7). |
| A second store of in-flight evidence cards (`reserved_graveyard_exiles()` widening, `reserved_model` subtraction) | **deleted** (concept review) | Picks live in exactly one place per world: the top `ManaUpfront`'s receipt (live game or search fork). The evidence phase is always the top decision, offers only `SelectCard`/`PayCost`, and `PayEvidence` really exiles in the fork, so no outer `graveyard_holds`/`reserved_model` read runs between a pick and its commit. See §2/§3. |
| Count exile (`graveyard_exile: u8`, Molt Tender) vs evidence (`collect_evidence`) as two fields and two pick lifecycles | **split held for `0.5.0`** | The domain has one concept, already typed for announced costs as `GraveyardExileNeed::{Count, Evidence}` (`payment.rs:1485`). As built the split is two fields, two search candidates (`ManaExile`, `EvidenceCard`), and two live filters. Closing it deletes the shipped `graveyard_exile` key and turns Molt Tender's `SelectObjects` picks into `ManaUpfront` picks (replay-shape break on the patch line). See `## Review targets

None open. Built concept review (after pass 3) found the outcome holds: the seven `mkm::cryptex` tests pass at `7f42faaa5`, and every direction from the plan review is met in code (no stored total or finished flag, no second store of in-flight cards, `Obligation::CollectEvidence` never built).

## Deferred findings

For `ship-review`. None of these blocks the outcome.

- **One graveyard pick, two lifecycles (hold for `0.5.0`).** Count exile (Molt Tender) is `graveyard_exile: u8`, picked in a trailing `SelectObjects` frame recognized by `selecting_mana_exile` (a `ReturnAction::ManaOutput` continuation); evidence is `collect_evidence: Option<u16>`, picked in the `ManaUpfront` phase. Each has its own candidate (`ManaExile` / `EvidenceCard`), live filter (`mana_exile_payable` / `mana_evidence_actions`), and by-value classing. End state: one `Option<GraveyardExileNeed>`-shaped field, one pick phase, one candidate. Deferred because it deletes the shipped `graveyard_exile` key and changes Molt Tender's decision shape in replays. Cost when taken: move the `select_cards` block in `complete_mana_upfront` onto the phase, replace `Obligation::Exile(u32)` arithmetic in `matcher.rs`/`problem.rs`, delete the three pass-2 nouns above, re-record Molt Tender replays.
- **Optional here (~30 lines): share the probe-per-mana-value helper.** `mana_exile_payable` and `mana_evidence_actions` (`flow/mana.rs`) each build model, pool, obligations, and reserved set, then memoize a `step_is_legal` probe by mana value. One helper taking the candidate constructor serves both. No shape change.
- **Nit: evidence-phase predicate spelled three times.** `Decision::choosing_mana_evidence()` owns it; `policy_input/choices.rs` (`mana_upfront`) and `coupled.rs` (`expand`) repeat `collect_evidence.filter(|_| mana_cost.mana_value == 0)` inline.
- **Nit: stale comment in `PaymentModel::for_cost` (`problem.rs`).** It says the coupled search "does not simulate that exile"; since pass 2 it does through `ManaExile`. The `model.life.graveyard = 0` rule is still right.
- **Nit: unformatted long lines** in `flow/action.rs` (two evidence-phase arms) and `Decision::choosing_mana_evidence` that `rustfmt` does not reflow.
- **"Graveyard cards spoken for" has no single owner (pre-existing).** `graveyard_shortfall_count` and `graveyard_shortfall_excluding` are the same function over two reserved sources; many sites read `reserved_exiles(&payment.receipt)` inline while search carries `reserved_graveyard`. This Task added readers but no third store; unifying is a separate small outcome.
- **Challenge kept: evidence picked after the fee.** Built as `finish_mana_fee`, which zeroes `mana_cost` and re-suspends; covered by `collect_evidence_mana_fee_can_sacrifice_its_evidence`. A seat no longer sees the fee once paid. No printed card has such a fee (`questions.md` #5).
- **Note (speculative): `Auto` activates Cryptex unasked,** then stops for the player to pick cards. Follows the Molt Tender precedent.
- **Note: shared `PutCounters` label reads "1 unlock counters"** in manual mode; a general label fix is separate.
- **Not run locally:** workspace `clippy` and release benchmarks, left to pre-PR/CI.

## Docs edited (`write-docs`)

- `docs/engine.md` — added `### Collect-evidence mana abilities` (Cryptex JSON authoring example, CR 605.1a/605.3b/701.59a–c/603.3 behavior, `mana_collect_evidence()` boundary, `Decision::ManaUpfront` evidence phase, and `CoupledSearch` disjoint MV packing), cross-linked from `#### Bestow and collect evidence`, and added the `Decision::ManaUpfront` evidence-phase policy-graph projection paragraph under `## Resolution contracts`.
- `managym/README.md` — added coupled-search disjoint MV packing note beside Molt Tender and added the Cryptex `mana_payment="manual"` / `mana_payment="auto"` and multi-bill graveyard-packing example under `### Manual mana sources`.

### Details settled / feedback from writing docs
- **`Action::PayCost` label in `managym/src/flow/action.rs`:** Writing the manual-mode example exposed that `Action::PayCost` currently matches `self.pending_choice` before `self.state.suspended_decision` and has no `Decision::ManaUpfront` arm, which would have shown `"Pay the cost"` instead of `"Finish exiling cards"` during Cryptex's evidence phase. Recorded in §4 above so `PayCost` matches `CostComponent::CollectEvidence`.
- **Priority activation overshoot under `mana_payment="auto"`:** Checking `automatic_payment_action` showed that once the player picks enough graveyard cards to reach `>= N`, `Auto` auto-clicks `PayCost` on both spell-funded and priority activations (while still leaving `ManaChoice` to the player on deliberate priority activations). Documented plainly; follows the existing `questions.md` #4 assumption.

## Compress checks

Passed managym-engine --lib collect_evidence_mana (5) and managym-cards --test m cryptex (7), two threads. Shared live exile probes and evidence threshold, preserved separate replay paths.
