# Plan: Wire hand-exile mana abilities into CoupledPayment payment windows

## Outcome & demo

Hand-exile mana abilities (`"Exile this card from your hand: Add {X}"`, e.g., `plc.simian_spirit_guide` and future `Elvish Spirit Guide`) activate inline inside every CR 601.2g / 605.3b payment window (`PendingChoice::Pay` for spells/activations, `Decision::Payment` for resolution/ward/tax payments, and `Decision::ManaUpfront` for mana-costed mana abilities) in both `ManaPayment::Manual` and `ManaPayment::Auto`, while excluding the spell being cast itself and any hand cards reserved for competing hand costs (`Discard`, `DiscardMatching`, `ExileFromHand`, leaving card-ability source). At priority the exile is a float, offered under `ManaFloats` like any other mana ability. The `definitions.rs:779` carve-out is removed so `is_mana_ability() == pays_inline()` holds unconditionally for every authored card, opponent views preserve hidden-world privacy until exile occurs (CR 406.3), both `card_frames` (`false` / `true`) policy-input layouts project the payment-window offer, `0.4.x` patch compatibility holds, and unaffected `bench_steps`/`bench_search` digests stay identical.

**Headless acceptance check (demo):**
```bash
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog --test n_r --no-run
```
followed by running `every_authored_mana_ability_pays_inline` (in `catalog`) and all `simian_spirit_guide` tests (in `n_r`), proving:
1. Casting `Lightning Bolt` (`{R}`) with 0 lands and `Simian Spirit Guide` in hand succeeds directly through the payment window in both `ManaPayment::Manual` (offers `Action::ActivateCardAbility`) and `ManaPayment::Auto` (witness selects `PaymentStep::ActivateCard`).
2. Casting `Simian Spirit Guide` (`{2}{R}`) with two Forests and only itself in hand is **not** offered (self-exclusion, CR 601.2a), while having a second `Simian Spirit Guide` in hand lets the first cast using the second.
3. Optional resolution payment (e.g., Mana Leak / Ward `{1}` or `{3}`) with `Simian Spirit Guide` in hand activates inline when the payer does not hold priority; CR 117.3c priority retention holds on priority activation; waiting-seat `Observation` and `PolicyInput` (`card_frames = false` and `true`) keep the hand private until exile.
4. `every_authored_mana_ability_pays_inline` passes with no `hand_exile_mana` carve-out.

## Noun inventory

| Noun | Disposition | Role / reason |
|---|---|---|
| `ActivatedAbilityDefinition::hand_exile_mana` (`managym/state/src/card.rs`) | **survives** | Canonical CR 605.1a/605.3b recognizer for hand-exile fixed-mana abilities (`ActivationZone::Hand`, zero mana cost, sole cost `Object { This, Exiled }`, unrestricted fixed mana). |
| `ActivatedAbilityDefinition::pays_inline` (`managym/state/src/card.rs`) | **survives** (reshaped) | Returns `self.mana_parts().is_some() || self.hand_exile_mana().is_some()`. Aligns `pays_inline()` with `is_mana_ability()` across all authored cards. Battlefield-only checks (`mana.rs:5631`, `coupled.rs:464`) read `mana_parts().is_none()` directly so a Spirit Guide on the battlefield does not trip permanent-only predicates. |
| `definitions.rs:779` hand-exile carve-out | **deleted** | `every_authored_mana_ability_pays_inline` checks `ability.pays_inline()` directly with no exception. |
| `PaymentStep::ActivateCard(ObjectId, usize)` (`managym/src/flow/mana.rs`) | **survives** (new private variant) | Card-based hand-mana witness step in `flow::mana`; `PaymentStep::action(player)` maps it to existing `Action::ActivateCardAbility { player, object, ability_index }`. |
| `PaymentCandidate::ActivateCard(ObjectId, usize)` (`managym/src/flow/mana/coupled.rs`) | **survives** (new private variant) | Coupled-search transition that executes `exile_card_for_hand_mana` on a payment fork for exact feasibility and witness search. |
| `HandMana { sources, slots }` as `CoupledPayment.hand: Option<HandMana>` (`payment.rs` / `coupled.rs`) | **survives** (new, one field) | Hand twin of `graveyard: Option<GraveyardExile>`. `sources` are the `(ObjectId, ability_index)` hand cards that may be exiled for mana in this payment, already filtered; `slots` are the candidate lists of competing hand costs (`Discard`, `DiscardMatching`, `ExileFromHand`) still unchosen. Built only by `Game::hand_mana(player, committed, slots) -> Option<HandMana>`; `None` is the ordinary game. Checked by `CoupledSearch::hand_holds` (via `every_slot_fills`) beside `graveyard_holds`. |
| `CoupledPayment.excluded_hand` | **collapsed** into `Game::hand_mana`'s required `committed` argument | The spell being cast, a leaving hand-ability source, and receipt-reserved cards (`How::Discarded`, `reserved_hand_exiles`) are filtered out of `HandMana.sources` at construction, never stored. `committed` has no default, so a probe cannot forget self-exclusion. |
| `CoupledPayment.hand_costs` | **collapsed** into `HandMana.slots` | Empty inside a live window: hand costs are chosen before the mana step (`chosen_after_mana` is false for them) and sit on the receipt. Carries weight only in pre-choice probes. |
| `Game::has_hand_exile_mana` / `has_hand_exile_mana_excluding` | **collapsed** into `hand_mana(..).is_some()` | One enumerator feeds the menu, the witness search, the validator, and the fast-path guard. |
| `Action::ActivateCardAbility` (`managym/src/agent/action.rs`) | **collapsed** (reused) | No new `Action`, `ActionType`, `DecisionVerb`, or `TextTerm` variant; keeps `0.4.x` wire, replay, observation, experience, and policy-input contract untouched. |
| `Game::activate_card_mana_ability` / `can_activate_card_mana_ability` (`mana.rs` / `play.rs`) | **survives** | Payment-window validator and executor for `Action::ActivateCardAbility` (parallel to `activate_mana_ability` for `Action::ActivateAbility`); validates active mana window and open mana-ability stage without requiring `priority.holder == player`. |
| `Game::explicit_optional_mana(player, cost)` (name at the implementer's choice; `decision.rs` or `mana.rs`) | **survives** (new, replaces two copies) | The one answer to "must an optional mana payment stay a `PayCost`/`Decline` choice under `Auto`": `offers_life_for_mana`, `life_to_mana_permission`, or `hand_mana(..).is_some()`. Called by both guards in `decision.rs` (`~4281`, `~5683`). |
| Priority offer of hand-exile mana outside `ManaFloats` | **deleted** | A mana ability at priority is a float. `action.rs` offers `Action::ActivateCardAbility` for a `hand_exile_mana` ability only when `!mode.is_off()`, like `Action::ActivateAbility` at `action.rs:2312`. |
| `Game::exile_for_hand_mana` (`managym/src/flow/play.rs`) | **survives** | Single rules-execution path shared by priority activation, payment-window activation, and `CoupledSearch::after`. |
| `CoupledMemoKey` hand tracking (`coupled/memo.rs`) | **collapsed** into `CoupledMemoKey.zones` | Includes payer's `Hand` (or `[Graveyard, Exile, Hand]`) so memoized failures stay sound even if a replacement effect redirects the hand exile away from Exile/Graveyard. |
| `Game.pool_has_hand_mana` flag | **collapsed** (not added) | Direct scan of `zone_cards(ZoneType::Hand, player)` (0–7 cards, skipping empty `activated_abilities` with no continuous card abilities) avoids a new `Game` field and closed-decklist gating; only reconsider if release benchmarks regress. |

Migration-only pieces: none. No compatibility shims or format migrations are needed.

## Source of truth & affected surfaces

- **Canonical rule predicate:** `ActivatedAbilityDefinition::hand_exile_mana()` in `managym/state/src/card.rs`; `Game::hand_mana(player, committed, slots) -> Option<HandMana>` is the only enumerator of legal hand sources in `ZoneType::Hand` of `player` (respecting `!requires_priority()`, `!activation_locked`, `check_activation_terms`, and not in `committed`). The menu, `CoupledSearch`, `can_activate_card_mana_ability`, the `fixed_mana_payable` fast-path guard, and the optional-payment guard all read it. `CoupledSearch` intersects `sources` with the fork's live hand, since an inline "discard your hand" mana ability can remove a source mid-search.
- **Affected consumers:**
  1. `managym/state/src/card.rs` — `pays_inline()` includes `hand_exile_mana().is_some()`.
  2. `managym/src/flow/mana.rs` — `PaymentStep::ActivateCard(ObjectId, usize)` (`.action()`, `find_owed` match, `automatic_payment_action` waterbend ordering), `append_hand_exile_mana_payments` called from `compute_announced_mana_actions`, `resolution_mana_actions`, and `mana_upfront_actions`, `can_activate_card_mana_ability` / `activate_card_mana_ability`, `mana_x_range`, `fixed_mana_x_range`, `advance_mana_upfront`, `payment_model_with_help` + `reserve_announced_payment` + `announced_model` building `hand: Option<HandMana>`, and `mana.rs:5631` using `a.mana_parts().is_none()`.
  3. `managym/src/flow/mana/coupled.rs` & `coupled/memo.rs` — `PaymentCandidate::ActivateCard(ObjectId, usize)`, `CoupledPayment.hand: Option<HandMana>`, `activations_coupled`, `needs_coupled_mana`, `payment_shortfall`, `waterbend_shortfall` (`ability.mana_parts().is_none()`), `split_payable`, `CoupledSearch::after`, `CoupledSearch::expand` (empty-pool funding guard + deduplicated hand-mana branching + `hand_holds` check at completion and in `pure_finish`), `CoupledMemoKey` tracking hand changes.
  4. `managym/src/flow/mana/help.rs` & `managym/src/flow/play.rs` & `managym/src/flow/payment.rs` — `can_pay_priced_spell` builds `hand_mana(player, [object], slots)` (self-exclusion, CR 601.2a; competing `Discard`/`DiscardMatching`/`ExileFromHand` slots) and passes the one `Option<HandMana>` into `payable_with_help_and_life` / `payment_model_with_help`, whose `fixed_mana_payable` fast path adds `hand.is_none()` beside `graveyard.is_none()`; `announced_discard_candidates` and `exile_payment_objects` filter out a hand-exile mana card if reserving it leaves the remaining payment unpayable; `exile_for_hand_mana` made `pub(super)` for `mana`/`coupled`.
  5. `managym/src/flow/decision.rs` — both optional resolution payment auto-collapse guards (`~4281`, `~5683`) call one predicate (`explicit_optional_mana`) that owns `offers_life_for_mana`, `life_to_mana_permission`, and `hand_mana(..).is_some()`, so `Auto` does not silently exile a hand card for an optional tax. With a hand source the window opens and offers `Action::ActivateCardAbility` beside `PayCost`/`Decline`.
  6. `managym/src/flow/action.rs` — `Action::ActivateCardAbility` routes to `activate_card_mana_ability` when `self.state.suspended_decision.is_some() || matches!(self.paying(), Some((_, _, CostComponent::Mana { .. })))`, otherwise `activate_card_ability_action` (priority). Priority enumeration offers a `hand_exile_mana` ability only when `!mode.is_off()` (`ManaFloats`), the same gate as `Action::ActivateAbility` at `action.rs:2312`; `activate_card_ability_action` rejects it otherwise.
  7. `managym/src/policy_input/choices.rs` — `permanent_ability_offer` (rename to match once it projects a card ability, e.g. `mana_ability_offer`; called by `announced_mana`, `resolution_payment`, `mana_upfront`, and priority fallback) handles `Action::ActivateCardAbility` using the existing card-ability projection (`view.activation_program(ActivationSource::Card(card), &ability, Some(cost))` + `Some(view.card(*object)?)`), working for both `card_frames = false` and `card_frames = true`.
  8. `managym/cards/tests/cards/definitions.rs` & `plc.rs` — remove carve-out; add directed tests.
- **Absent / error states:**
  - Invoking `Action::ActivateCardAbility` during a payment window when `player` is not the active payment player, when mana abilities are closed (`!stage.mana_abilities_open()`), when the card is excluded/reserved, locked (`CantCastOrActivate`), not in hand, or lacks `hand_exile_mana()` returns `Err(AgentError(...))` (never panics).
  - Non-hand-mana `ActivateCardAbility` during a payment window is rejected with `Err(AgentError(...))`.
  - When `player` has no hand-exile mana cards in hand (or all are excluded), `CoupledPayment` is not forced, keeping `fixed_mana_payable` and pure `PaymentModel` on their existing fast path.

## Boundaries & security

- **Latency / scaling:**
  - **Ordinary games (no hand-exile mana in hand):** `hand_mana` inspects 0–7 hand cards and returns `None`, checking `activated_abilities.is_empty()` and `effects.card_abilities_on(object)` — zero heap allocations, no `CoupledPayment` activation, exact same `bench_steps`/`bench_search` digests.
  - **Multiple Spirit Guides in hand (up to 4+):** `CoupledSearch::expand` deduplicates identical hand-mana cards (same `definition_id` + `ability_index` + no per-object continuous effects) at each depth so 4 copies branch linearly (`O(k)`), not factorially (`k!`). Menu probing in `append_hand_exile_mana_payments` caches `payable_after` across identical hand cards while preserving every individual card's `Action::ActivateCardAbility` offer.
  - **Inert-board pruning:** in `CoupledSearch::expand`, skip hand-exile mana cards whose fixed output has `usable_total(cost) == 0` for all owed obligations and source fees when `inert_board` holds.
- **Hidden-world privacy:** opponent `Observation` and `PolicyInput` (`card_frames = false` and `true`) never expose a hand-exile mana card before exile; after exile, CR 406.3 public zone visibility exposes it in Exile.
- **Compatibility:** no changes to `Action`, `ActionType`, `Observation`, `Experience`, `PolicyInput` column schemas, serialized snapshots, or `tests/public_api.json` (`0.4.x` patch-clean).
- **Security review:** `lf security-review` is **not** needed (pure local rules/payment engine change; no auth, secrets, outbound data, or untrusted network input).

## What goes

- Delete the `|| ability.hand_exile_mana().is_some()` carve-out and its comment at `managym/cards/tests/cards/definitions.rs:778-779`.
- Delete the ungated priority offer of hand-exile mana in `action.rs` (now under `ManaFloats`); the existing `plc.rs` tests that activate at priority set `ManaFloats` on.
- Delete the second copy of the optional-payment `Auto` guard in `decision.rs` in favour of the shared predicate.
- Delete duplicated `Action::ActivateCardAbility` projection arm in `managym/src/policy_input/choices.rs:2910-2925` once handled in `permanent_ability_offer` (fallback at line 3024).
- **Exclusions (out of scope):** do not add `Elvish Spirit Guide` to the card catalog; do not touch unrelated decks, fixtures, or conformance replays.

## Native build & test execution rules (carry across all passes)

- Always run native builds, tests, clippy, and release benchmarks in the foreground under both locks in this exact order:
  `/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 ...`
- Release both locks between commands; never reverse lock order.
- Pre-build test binaries with `cargo test --no-run` under the locks, then run tests bounded via `perl -e 'alarm 290; exec @ARGV' --` immediately before the test binary (after `env CARGO_BUILD_JOBS=1`). Combine focused filters for the same test binary into one command and record matched checks.
- Run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` after the last Rust edit before each push.
- Run `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets` before the first push.

## Passes

### Pass 1: Core hand-exile mana wiring in `state`, `mana`, `coupled`, `decision`, `action`, and `policy_input`
*Proves the architecture end-to-end (and would expose any flaw in self-exclusion, competing hand costs, Auto mode, or policy-input projection immediately).*
1. `managym/state/src/card.rs`: update `pays_inline()` to `self.mana_parts().is_some() || self.hand_exile_mana().is_some()`; add unit test for `hand_exile_mana` + `pays_inline`.
2. `managym/src/flow/mana.rs`, `mana/coupled.rs`, `mana/coupled/memo.rs`, `mana/help.rs`, `play.rs`, `payment.rs`:
   - Add `PaymentStep::ActivateCard(ObjectId, usize)` and `PaymentCandidate::ActivateCard(ObjectId, usize)`.
   - Add `HandMana` and `CoupledPayment.hand: Option<HandMana>`; wire `Game::hand_mana(player, committed, slots)` as the only enumerator, `CoupledSearch::hand_holds`, `append_hand_exile_mana_payments`, `can_activate_card_mana_ability`, `activate_card_mana_ability`.
   - Wire all `CoupledPayment` / `CoupledSearch` / `memo` / `mana_x_range` / `fixed_mana_x_range` / `advance_mana_upfront` / `automatic_payment_action` sites; fix battlefield `mana_parts().is_none()` guards at `mana.rs:5631` and `coupled.rs:464`.
   - Wire self-exclusion (`[object]`) and competing hand-cost slots in `can_pay_priced_spell`, `announced_model`, `reserve_announced_payment`, `announced_discard_candidates`, and `exile_payment_objects`.
3. `managym/src/flow/decision.rs`, `managym/src/flow/action.rs`, `managym/src/policy_input/choices.rs`:
   - Replace both optional resolution payment auto-collapse guards with the shared predicate, including `hand_mana(..).is_some()`.
   - Gate the priority offer of hand-exile mana on `ManaFloats`.
   - Rank hand sources last in the `Auto` witness (after every permanent source), and say so in the `automatic_payment_action` doc comment.
   - Route `Action::ActivateCardAbility` to `activate_card_mana_ability` inside payment windows.
   - Move `Action::ActivateCardAbility` projection into `permanent_ability_offer` so every payment window projects cleanly under both `card_frames` layouts.
4. Verification (locked, pre-built with `--no-run`, bounded with `perl` alarm):
   - Unit tests in `managym-state` (`pays_inline`) and `managym-engine` (`coupled`, `manual_payment`, `policy_input`).

### Pass 2: Remove `definitions.rs` carve-out & add directed tests in `plc.rs`
1. Remove the carve-out at `managym/cards/tests/cards/definitions.rs:778-779`.
2. Add directed tests in `managym/cards/tests/cards/plc.rs` covering:
   - Inline spell payment-window activation (0 lands + Lightning Bolt + Simian Spirit Guide) in **both** `ManaPayment::Manual` and `ManaPayment::Auto`, plus `Auto` preferring an untapped Mountain over exiling Simian Spirit Guide.
   - Inline resolution payment window (e.g., Mana Leak / Ward when payer does not hold priority) and nested mana-ability fee window (`Decision::ManaUpfront`, e.g. Signet `{1}, {T}: Add ...`).
   - Self-exclusion: Simian Spirit Guide (`{2}{R}`) with two Forests and only itself in hand is uncastable (CR 601.2a), while a second Simian Spirit Guide in hand lets the first cast; competing Discard / ExileFromHand cost cannot reuse one Spirit Guide for both mana and discard; Ninjutsu oracle ruling test continues to pass.
   - Priority: with `ManaFloats::Off` the exile is not offered at priority and the Bolt cast still is; with floats on it is offered. CR 117.3c priority retention (existing test, floats on) and activation locks (`CantCastOrActivateNonmana` allows, `CantCastOrActivate` blocks in payment windows too).
   - Hidden-world privacy during an open payment window (waiting seat sees neither the hand card nor any leak in `Observation` or `PolicyInput` before exile, and sees it in Exile after exile) across **both** `card_frames = false` and `card_frames = true`, plus acting-seat `PolicyInput` projection in both `card_frames` layouts. After the payer **declines** an optional tax with a Spirit Guide in hand, the waiting seat's `Observation` and `PolicyInput` equal those of the same game with no Spirit Guide.
3. Verification (locked, pre-built, bounded): run `catalog` (`every_authored_mana_ability_pays_inline`) and `n_r` (`simian_spirit_guide`), plus `managym-engine` payment/policy-input tests.

### Pass 3: Benchmarks, patch compatibility, clippy, fmt, and full regression checks
1. Run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`.
2. Run `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets` under locks.
3. Run release `bench_steps` and `bench_search` under locks (with `/usr/bin/time -l` for retired instructions) and compare digests and instructions against `main` (`33eef899be44`) to confirm unaffected digests and negligible ordinary-board cost.
4. Rebuild the Python extension (`uv run python scripts/build_managym_extension.py` under locks) if needed for `public_api` check, and run `uv run python scripts/public_api.py check` + `uv run --no-sync python -m pytest tests/test_public_api_contract.py -q` to verify `0.4.x` patch compatibility.
5. Run bounded seeded QA across both payment modes (`Manual` and `Auto`) if applicable, confirm clean `git status` and zero leftover artifacts.

## Deferred findings

- **What `Auto` may spend without asking (open tension, reversible).** The `automatic_payment_action` doc says the automatic payer "never picks an object … cards are not" interchangeable, which argues a hand exile is the player's pick like a delve exile. This plan follows the nearer precedent, `PayLifeToAddMana` and sacrifice sources: on a mandatory cost `Auto` follows the witness (hand sources last); on an optional cost the choice stays explicit. Alternative: treat a hand source as `helped` so `Auto` stops and offers it whenever mana from permanents cannot pay. Flipping later changes only games where a seat holds a Spirit Guide.
- **Prompt timing (note).** A tapped-out payer is asked about an optional tax only when holding a hand source; a person watching Academy can see the pause. The decline test covers what the waiting seat's observations contain; hiding the pause would mean prompting every tapped-out payer.
- **`permanent_ability_offer` name** once it projects a card ability (private; rename in passing).
- **`statics.rs:2143` `matching_priced_details`** returns `None` for a battlefield Spirit Guide once `pays_inline()` is true for its hand ability: a lost price-sharing shortcut, no behaviour change.

## Docs updated (pre-implementation)

- `docs/engine.md` — added `### Hand-exile mana abilities` covering inline payment-window behavior, CR 601.2a self-exclusion, competing hand costs, `pays_inline()` alignment, `mana_floats` priority gating, and CR 406.3 hidden-world privacy.
- `managym/README.md` — updated `### Manual mana sources` and `### Mana taps at priority and during payment` with hand-exile mana behavior, realistic Lightning Bolt + Mountain / Simian Spirit Guide example, `mana_payment="auto"` permanent-first / explicit-optional rules, and `mana_floats` priority gating.
- `docs/academy.md` — updated manual/automatic payment guidance to cover hand-exile mana sources (`Activate <Name>`, permanent-first on mandatory costs, explicit on optional taxes).
