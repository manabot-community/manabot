# Plan: Thornvault Forager (inline Forage mana-ability support & 100% BLB)

## Outcome & demo

Add inline `Forage` mana-ability cost and payment-solver support (a `forage` flag on `ManaUpfrontActivation` inside `Decision::ManaUpfront`, progress read from its receipt) and admit `blb.thornvault_forager` (`7b18cfad-a1cf-46c2-bcdd-7762c13d50e5`, Bloomburrow #197, `8c2d6b02-a453-40f9-992a-5c5542987cfb`), taking Bloomburrow to 277/277 (100% playable coverage). `Thornvault Forager`'s `{T}, Forage: Add two mana in any combination of colors` resolves inline off the stack during priority and spell/ability payment (CR 605.1a, 605.3b, 701.61a), supporting both upfront branches (sacrifice a Food OR exile three graveyard cards), emitting `GameEvent::Foraged`, and coordinating cleanly with Delve, Collect Evidence, Food-creature mana/rule sources, self-sacrifice under Ygra, and auto/manual mana payment without regressing 0.4.x compatibility or engine budgets.

**Headless acceptance demo:**
```bash
/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 RUSTC_WRAPPER=sccache \
  cargo test --no-run -p managym-cards --test cards && \
perl -e 'alarm 285; exec @ARGV' -- \
  cargo test -p managym-cards --test cards -- --test-threads 2 thornvault_forager
```
Passes directed end-to-end Rust tests proving:
1. `{T}: Add {G}` pays as an ordinary fixed mana tap without foraging.
2. `{T}, Forage` pays inline during spell casting via Food sacrifice AND via exiling 3 graveyard cards (emitting `GameEvent::Foraged`, never opening opponent priority mid-payment, and offering all 15 two-color combinations).
3. Solver composition: Food vs graveyard branch legality under graveyard competition (Delve / Collect Evidence), Food-as-mana-source ordering, sacrificing a nontoken Food to supply the 3rd graveyard card for a second Forage, and Ygra turning Thornvault Forager into a Food it can tap and sacrifice itself to forage.
4. `{3}{G}, {T}` searches for a Squirrel card, reveals it, puts it into hand, and shuffles (including fail-to-find shuffle).

Followed by full validation: `managym` unit/policy_input/coupled-mana tests, `build_managym_extension.py` `.so` rebuild, `coverage.py --set blb` (277/277), `rulings_census.py --set blb`, `judge_qa_census.py check`, `public_api.py check`, and bounded `bench_states` / `stress_states` checks.

## Noun inventory

| Noun | Disposition | Justification / target |
| --- | --- | --- |
| `ForageUpfront { Pending { exiled } \| Paid }` | **collapsed** | A second spelling of `CostComponent::Forage { exiled }` (`flow/payment.rs`, CR 701.61a), and every value of it is already on the receipt. `ManaUpfrontActivation.forage: bool` (`skip_serializing_if = "std::ops::Not::not"`, like `exert_source`) says the activation forages; `exiled` is `chosen.contributed(How::Exiled, Toward::Forage).count()`, exactly as `collect_evidence` keeps only its threshold and reads progress from `evidence_cards()`. `Paid` is never observable: the Food pick or third card takes the suspended decision and calls `complete_mana_upfront` in the same step. |
| `ManaUpfrontActivation::forage_exiles()` | **survives** | Receipt reader beside `evidence_cards()`; the one owner of forage progress for the decision, the solver memo, views and `policy_input`. |
| `ActivatedAbilityDefinition::has_forage_cost` / `mana_forage` | **survives** | Mirrors `has_collect_evidence_cost` / `mana_collect_evidence` in `managym/state/src/card.rs`. `PaymentCost::Forage` joins the `sole_graveyard_cost()` match (it is not there today), so a single unmixed Forage enters `mana_parts()` while double/mixed graveyard or chosen-departure combinations stay on the stack. |
| `ActivationFacts::forage` | **survives** | One `bool` flag in `managym/src/flow/mana/profile.rs` (mirrors `collect_evidence`, and joins `activation_mutates`): routes Forage boards through `CoupledPayment`, is the only mark a Forage `ManaActivation` carries (no `chosen`, no `graveyard_exile`), retains funded outer graveyard costs in `problem.rs`, and lets sacrificing mana sources supply graveyard cards in `coupled.rs`. Zero cost when `false`. |
| `PaymentCandidate::ForageObject(ObjectId)` | **survives** | Distinct native search transition in `CoupledSearch::after` that applies a Food sacrifice (completing upfront) or graveyard exile step (`exiled` 0 → 1 → 2 → complete). This is where the two branches live: inside the decision, as `EvidenceCard` does for evidence. |
| Two `ManaActivation` entries sharing `ManaActivationKind::Activated(index)` | **collapsed** | The solver names an activation by `(permanent, kind)` (`PaymentCandidate::Produce`, `PaymentStep::Activate`, `kind.step`, and `.position`/`.find` lookups at `mana.rs` 5739 and 10043). Two entries with one kind make the same `Produce` candidate twice, and `facts.forage` already forces coupling, where `activation_is_legal` ignores the entry and asks `step_is_legal(Produce(permanent, kind))`. One entry, like evidence; no dedupe passes to write. |
| Separate `Decision::ForageUpfront` / `DecisionKind::ForageUpfront` | **collapsed** | Collapsed into `Decision::ManaUpfront` via `ManaUpfrontActivation.forage: bool` and `Decision::mana_forage_exiled() -> Option<u8>` (gated like `mana_evidence_threshold`, counting the receipt). Preserves 0.4.x `DecisionKind`, `Observation`, `continuation`, and `PolicyInput` schemas with zero new decision kinds or wire variants. |
| New `Action` or `Obligation` variant for Forage | **collapsed** | Reuses `Action::ActivateAbility`, `Action::SelectCard` (for both Food and graveyard card picks), `PaymentStep::Choose(ObjectId)`, and `CostComponent::Forage { exiled }` in `policy_input` (already in `record_vocabulary`). |
| `blb.thornvault_forager` | **survives** | Card definition in `managym/cards/data/blb.json`, printing in `managym/cards/src/printings/blb.tsv`, Scryfall/Oracle fixtures in `managym/tests/fixtures/{scryfall_cards,oracle_rulings}/blb.jsonl`. |

Migration-only pieces: none (`forage: bool` is omitted when false; no existing snapshot, digest, or public API changes). The serialized shape of this field ships on the 0.4.x line, so a bare `"forage": true` is chosen now rather than an enum to migrate later.

## Source of truth & affected surfaces

- **Canonical card & cost definition**: `PaymentCost::Forage` in `managym/state/src/card.rs` (`sole_graveyard_cost`, `has_forage_cost`, `mana_forage`, `mana_parts`, `mana_cost_has_side_effects`).
  - Absent/error: abilities with multiple `Forage`, mixed graveyard costs (`Forage` + `CollectEvidence`/`ExileFromGraveyard`/`Craft`), or `Forage` + chosen `tap_cost`/`sacrifice`/`mana_exile` return `None` from `mana_parts()` and stay off the inline payment path.
- **In-flight upfront state**: `ManaUpfrontActivation.forage: bool` + `ManaUpfrontActivation.chosen: PaymentReceipt` in `managym/src/flow/decision.rs`. The receipt is the only progress record; nothing else counts exiles.
  - Records sacrificed Food as `(food_obj, How::Sacrificed, Toward::Forage)` and exiled graveyard cards as `(card_obj, How::Exiled, Toward::Forage)`.
  - Ordered after `needs_x`, `tap_remaining`, `departure_remaining`, and `mana_cost.mana_value == 0` (matching `collect_evidence`, so a fee-paying mana ability can tap a Food or populate the graveyard before foraging per CR 601.2g–h).
  - Invalid/illegal `SelectCard` returns `Err(AgentError("invalid mana forage payment"))` leaving state untouched.
- **Payment scan & solver**:
  - `managym/src/flow/mana.rs`:
    - `scan_sources` sets `reads = None` and emits **one** `ManaActivation` for the ability (`chosen = None`, `graveyard_exile = 0`, `facts.forage = true`; `facts.sacrifices` and `facts.rule_source` true when a Food the player could sacrifice exists or supplies payment rules). Its cost is invisible to the flat model, as evidence's is, so every flat screen that already excludes evidence excludes forage too: `is_bare_tap`, the priority shortcut in `problem.rs::activation_is_legal`, `matcher.rs::fixed_fee_tap` / `counted_unit_cost`, and the `source_bounds` closure near `mana.rs` 4500 (zero unless a Food or three unreserved graveyard cards exist).
    - `PurposeProjection::sources_equivalent` compares `facts.forage`; `is_bare_tap` requires `!self.facts.forage`.
    - Candidates come from the predicates stack-paid forage already uses, not new ones: Foods from `forage_food_cost()` through `component_candidates(.., Toward::Forage, ..)` (so "can't be sacrificed" and `can_pay_toward` hold on both paths), cards through `graveyard_choices(.., FORAGE_CARDS - exiled)`. `flow/payment.rs` stays the owner of what a forage may use; `mana.rs` adds only the reservation filters below.
    - `available_forage_foods` excludes permanents held in place by *outer* reservations (allowing self-sacrifice under Ygra while preventing double-sacrifice with an outer spell cost).
    - `available_forage_cards` excludes `activation.forage_exiles()`, `reserved_graveyard_exiles()`, and outer suspended `ManaUpfront` exiles.
    - `mana_forage_actions` / `apply_mana_forage`: offers eligible Foods (only when `exiled == 0`) then eligible graveyard cards (when ≥ `3 - exiled` unreserved cards exist); Food selection or 3rd graveyard card contributes to the receipt and calls `complete_mana_upfront` in the same step.
    - `complete_mana_upfront`: calls `self.emit_foraged(player, &activation.chosen)` (made `pub(super)` in `flow/payment.rs`) and appends `self.graveyard_exile_proposal(card)?` (made `pub(super)` in `flow/payment.rs`) for `activation.forage_exiles()` into `events` so sacrifices and graveyard exiles commit together with full replacement-effect support before `ReturnAction::ManaOutput`.
    - `advance_mana_upfront`, `pay_mana_upfront`, `finish_mana_fee`, `fixed_mana_x_range`, and `automatic_payment_action` recognize `mana_forage_exiled()` (`ManaPayment::Auto` yields `Ok(None)` at `mana_forage_exiled().is_some()` so the player chooses Food vs graveyard cards, matching `collect_evidence`, while `skip_trivial` skips forced singletons).
  - `managym/src/flow/mana/coupled.rs` & `coupled/memo.rs`:
    - `CoupledSearch::after` handles `PaymentCandidate::ForageObject(object)` (checking `upfront_payable` on completing step).
    - `CoupledSearch::expand` handles `mana_forage_exiled()` via `CoupledSearch::forage` and widens `needs_evidence` to `collect_evidence || forage`.
    - `CoupledSearch::forage` deduplicates interchangeable Food permanents via `game.interchangeable_permanents` and deduplicates graveyard cards (single representative when `evidence_by_value && !needs_evidence`, lowest-MV-first per distinct MV when evidence is present, exact per-card when graveyard predicates/reads apply).
    - `upfront_mutates` and `choice_funds_payment` check `activation.forage`.
    - `coupled/memo.rs` hashes `activation.forage` on `Decision::ManaUpfront`; the receipt it already hashes carries the progress.
  - `managym/src/flow/mana/{profile,problem,matcher}.rs`: wire `facts.forage` alongside `facts.collect_evidence`.
- **Views, labels, heuristic, policy input & vocabulary**:
  - `managym/src/flow/action.rs`: `SelectCard` during `mana_forage_exiled().is_some()` labels permanent picks `"Sacrifice <name> (forage)"` and graveyard picks `"Exile <name> (forage)"`.
  - `managym/src/decision_view.rs`: sets `suspended.count = Some(3 - exiled)` when `exiled > 0` (`None` at `exiled == 0`) and omits `suspended.cost` during `mana_forage_exiled()`.
  - `managym/src/decision_context.rs`: adds `"additional_cost"` forage guidance on `Decision::ManaUpfront`.
  - `managym/src/policy_input/choices.rs`: `upfront_subject` includes `PaymentCost::Forage` when `activation.forage` and links `activation.forage_exiles()` with `AnswerLabel::Selected`; `mana_upfront` delegates `mana_forage_exiled()` to `component_offers(&CostComponent::Forage { exiled }, actions)`. Waiting-seat visibility remains zero-leak (no offers, no progress).
  - `managym/src/agent/record_vocabulary.rs`: verify all emitted tokens (`PaymentCost::Forage`, `CostComponent::Forage`, `Toward::Forage`, `GameEvent::Foraged`, `Effect::AddManaCombination`) are admitted; update only if any new token surfaces.
  - `managym/src/agent/heuristic/impact.rs`: include `a.has_forage_cost()` in the resource-cost penalty alongside `has_collect_evidence_cost()`.
- **Card catalog, fixtures & docs**:
  - `managym/cards/data/blb.json`, `managym/cards/src/printings/blb.tsv`, `managym/tests/fixtures/{scryfall_cards,oracle_rulings}/blb.jsonl`, `managym/cards/tests/cards/blb.rs`, `docs/engine.md`, `managym/README.md`.

## Boundaries & security

- **Search & allocation scaling**:
  - Boards without a Forage mana ability keep `facts.forage == false` and take the exact existing uncoupled/fast paths with 0 extra forks, 0 extra memo keys, and unchanged state digests.
  - On Forage boards, `CoupledSearch::forage` collapses interchangeable Food tokens to 1 probe (`interchangeable_permanents`) and collapses interchangeable graveyard cards to 1 probe (or ≤ distinct MV count, lowest MV first, when Collect Evidence is present), preventing combinatorial blowup on large boards/graveyards (N = 4..64).
  - `mana_forage_actions` caches graveyard card legality by MV when `evidence_by_value` holds.
- **0.4.x patch-clean compatibility**: No changes to `PUBLIC_MODULES`, Python signatures, `DecisionKind`, `Action` variants, `Experience` schema, or existing card state digests. `public_api.py check` must pass with zero snapshot diff.
- **Host safety**: Serialize all Cargo/Maturin builds via `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 RUSTC_WRAPPER=sccache`; bound test execution with `perl -e 'alarm 285; exec @ARGV' --` and `--test-threads 2`; bounded fixtures only.
- **Security review**: `lf security-review` is **not** needed (pure local Rust rules engine + card catalog; no auth, secrets, network services, or untrusted external input paths).

## What goes

- Delete the explicit Forage rejection (`|| self.costs.contains(&PaymentCost::Forage)`) in `managym/state/src/card.rs::mana_parts` and update the assertion in `mana_ability_follows_cr_605_1a_not_what_the_payment_engine_runs` that previously asserted `!forage.pays_inline()`.
- **Exclusions**:
  - Do not widen `mana_parts()` for multi-Forage or Forage combined with other graveyard/chosen-departure costs (those stay on the stack; no printed card requires them).
  - Do not touch `CLOSED_LIMITED_SETS` in `scripts/cards/coverage.py` unless `coverage.py --set blb` explicitly confirms all BLB collation/trophy checks pass; if collation/trophy artifacts are separate, leave `CLOSED_LIMITED_SETS` untouched and report the exact `coverage.py --set blb` output.
  - Do not refresh Academy fixtures or conformance receipts (no unrelated card or hash-version changes).

## Passes

### Pass 1: Core engine & solver (inline Forage end-to-end)
Proves the riskiest part first — that a single Forage `ManaActivation`, receipt-derived progress, `CoupledSearch::forage`, `complete_mana_upfront`, and `policy_input` compose cleanly without dead-ends, duplicate actions, or digest/vocabulary regressions.
- Implement `has_forage_cost` / `mana_forage` / `mana_parts` / `mana_cost_has_side_effects` in `managym/state/src/card.rs` (+ unit tests).
- Add `ManaUpfrontActivation.forage: bool`, `forage_exiles()` / `Decision::mana_forage_exiled` / `ActionSpace` / `execute_decision_action` in `managym/src/flow/decision.rs`.
- Wire `scan_sources` single-activation emission and the flat-screen exclusions, `available_forage_foods`/`cards` (over `forage_food_cost()` / `graveyard_choices`), `mana_forage_actions`, `apply_mana_forage`, `complete_mana_upfront` (`emit_foraged` + simultaneous exile batch), and `automatic_payment_action` in `managym/src/flow/mana.rs` (plus `pub(super)` on `emit_foraged` and `graveyard_exile_proposal` in `managym/src/flow/payment.rs`).
- Wire `ActivationFacts::forage`, `CoupledSearch::forage`, `PaymentCandidate::ForageObject`, `coupled/memo.rs`, `profile.rs`, `problem.rs`, and `matcher.rs`.
- Wire `action.rs`, `decision_view.rs`, `decision_context.rs`, `policy_input/choices.rs`, `agent/heuristic/impact.rs`, and verify `record_vocabulary.rs`.
- Add directed Rust unit tests in `managym/src/flow/mana/tests/manual_payment/coupled_boards.rs` (or `manual_payment.rs`) and `managym/src/policy_input/tests.rs` (acting + waiting seat, both `card_frames` layouts, Food + graveyard + Delve + Collect Evidence + Ygra self-sacrifice + fee-funding sacrifice supplying 3rd graveyard card + auto/manual payment).
- Verify: `cargo test` on `managym-state`, `managym` (`flow::mana`, `policy_input`, `record_vocabulary`).

### Pass 2: Admit `blb.thornvault_forager`, fixtures, and directed card tests
- Author `blb.thornvault_forager` in `managym/cards/data/blb.json` (format via `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog`).
- Run `scripts/cards/refresh_printings.py` (with local Scryfall snapshot `/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz`) and `scripts/refresh_card_fixture.py` for `blb`.
- Add Oracle rulings entries for `blb.thornvault_forager` in `managym/tests/fixtures/oracle_rulings/blb.jsonl` (fetching/checking its rulings via Scryfall or `rulings_census.py --set blb`).
- Add directed tests in `managym/cards/tests/cards/blb.rs` covering all three abilities, Food + graveyard Forage mana payment, `GameEvent::Foraged` triggers (e.g. Camellia / Corpseberry Cultivator), Ygra self-sacrifice, opponent-cannot-respond off-the-stack timing, graveyard/Food competition, and Squirrel tutor + fail-to-find shuffle.
- Document Forage mana abilities in `docs/engine.md` (and a brief example in `managym/README.md` matching the Cryptex section).
- Verify: `cargo test -p managym-cards --test catalog --test definitions --test cards -- thornvault_forager`.

### Pass 3: Extension rebuild, censuses, API/budget verification & bounded QA
- Rebuild native extension via `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 RUSTC_WRAPPER=sccache uv run python scripts/build_managym_extension.py`.
- Run `uv run python scripts/cards/coverage.py --set blb` (confirming 277/277 = 100%), `uv run python scripts/rulings_census.py --set blb`, `uv run python scripts/judge_qa_census.py check`, and `uv run python scripts/public_api.py check`.
- Run formatting, clippy, and targeted Rust + Python QA suites (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets`, `cargo test` across affected crates, `uv run python -m pytest` on affected Python tests, and bounded `stress_states.py` / `bench_states.py` check for Forage mana boards).

## Review targets

Plan review, before code. The next `implement` pass is held to these:

- `ManaUpfrontActivation` gains one `forage: bool` and no progress field; a test reads `mana_forage_exiled()` as 0, 1, 2 across three graveyard picks from the receipt alone.
- One `ManaActivation` per Forage ability: a Thornvault Forager board with a Food *and* three graveyard cards offers exactly one `Action::ActivateAbility` for the ability with no dedupe code, and `can_activate_mana_ability` keeps its `.position(...)` lookup.
- Food-only, graveyard-only and neither boards: the ability is offered, offered, and absent. (This is the case a flat screen would get wrong if it read the Forage activation as free.)
- A Food that can't be sacrificed is not offered to forage with on the inline path, matching the stack path.

## Deferred findings

For `ship-review`.

- **Challenged constraint — "scan_sources emitting both activations".** The Task brief lists this as verified design context from an earlier prototype; that prototype's reasoning is not recoverable here (no Work or commit answers to `7124f909`). This plan takes one activation instead, on the evidence in the noun inventory. If a flat-model screen turns out to need a per-branch obligation, say which screen in `.lf/scratch/questions.md` before restoring the second entry.
- **Note — two ways a mana ability picks graveyard cards.** Count-based `graveyard_exile` picks at completion through an `Effect::select_cards` frame; evidence (and now forage) pick upfront into the receipt. Forage follows evidence because the Food/graveyard choice must precede the fee's effects. Unifying the count-based path onto the receipt is a separate outcome (touches `complete_mana_upfront`, `Obligation::Exile`, `PaymentCandidate::ManaExile`; roughly a day plus a replay check), untouched by this Task.
- **Note — `ManaActivation.collect_evidence` and `ActivationFacts::collect_evidence` say the same thing twice.** Forage adds only the fact. Folding the evidence threshold's flat-screen uses onto the fact is a separate small cleanup.

## Docs updated

- `docs/engine.md` — added `### Forage mana abilities` and updated the policy-input payment graph paragraph for `CostComponent::Forage` progress/offers.
- `managym/README.md` — added `Thornvault Forager` (`{T}, Forage`) example for manual/automatic payment and solver composition under `### Manual mana sources`, and linked forage mana abilities beside collect-evidence mana abilities in the exact-search note.
