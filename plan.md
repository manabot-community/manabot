# Announce variable hand-exile costs for the two designated March spells (`0ae3cc`)

## Outcome & demo

Model the Marches' two printed sentences as two composed concepts — an optional additional cost paid any number of times (CR 118.8, 601.2b, 601.2h) and the spell's own cost reduction that counts those payments (CR 601.2f) — and ship both designated Paper NEO March spells with exact printings, directed rules tests, dual-layout `PolicyInput` / `Observation` / privacy checks, and Oracle rulings entries:

- **March of Otherworldly Light** (`neo.march_of_otherworldly_light`, Oracle ID `ed06e421-480c-40c8-8c3e-1e466e5327b2`, first printing `neo#28`, Scryfall `553fb946-2706-475b-89f9-e4355ec9ea2b`) — moved from Staples 13 (`a26fa5`).
- **March of Wretched Sorrow** (`neo.march_of_wretched_sorrow`, Oracle ID `6e638332-fba1-4e91-9237-fdff23826640`, first printing `neo#111`, Scryfall `050a604e-6146-4e2e-88a5-863ecb3dfa1f`) — moved from Staples 38 (`129e90`).

**Reconciliation on fresh `main` (`ef746e0c5`):** Neither Oracle ID is defined in `managym/cards/data/neo.json`; both appear in `.lf/wave/coverage/targets/cube-staples.tsv` (lines 832–833) and have been removed from `a26fa5` and `129e90` manifests. On fresh `main`, `AdditionalCost` has no variable hand-exile discount variant (`PaymentCost::ExileFromHand` pays 1 card; `AdditionalCost::Replicate` is mana-only and aliases `AnnounceX`), `castable_mana_value`/`legal_x_values` do not probe X > 0 when a spell's `TargetClause` uses `max_mana_value: "X"`, and `CostComponent::ExileFromHand` moves one card eagerly via `move_appearance` instead of reserving `remaining` distinct cards for simultaneous commit through `announced_cost_batch`.

**Headless acceptance demo (Pass 1 end-to-end slice):**
```sh
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 \
  cargo test --manifest-path managym/Cargo.toml -p managym-cards --test n_r --no-run
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 \
  perl -e 'alarm 290; exec @ARGV' -- \
  cargo test --manifest-path managym/Cargo.toml -p managym-cards --test n_r -- neo::march_of_
```
Proves both March spells cast cleanly from hand through `AnnounceX` -> independent `AnnounceAdditionalCount` -> `ChooseTargets` -> multi-card `ExileFromHand` + mana payment (in both automatic and manual payment modes), honoring over-exile, the `{W}`/`{B}` colored floor, Thalia tax + cost-floor ordering, stack mana value `X + 1`, exact reachable `X`/targets, target appearance/fizzle, Wretched Sorrow damage prevention + life gain, privacy, and atomic rejection.

---

## Host, lock, and verification rules (carry in every pass)

- Run on `mini-heart` with `sccache` and one shared native build slot.
- Wrap every foreground native build, measurement, test, and extension rebuild with:
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 <cmd>
  ```
  Release both locks between commands.
- Keep each test execution under 5 minutes. `mini-heart` runs macOS without GNU `timeout`; pre-build with `cargo test --no-run` under both locks if compilation needs a separate call, then wrap the test command with `perl -e 'alarm 290; exec @ARGV' --` immediately after the two `lockf` wrappers and `env CARGO_BUILD_JOBS=1`.
- Combine focused filters targeting the same test binary into one bounded command and record matched checks.
- Use `uv run` (or `uv run --no-sync` once the checkout extension is rebuilt) for Python.
- For Scryfall printings/fixture refreshes, rebuild this checkout's extension first (`uv run python scripts/build_managym_extension.py` under both locks) and pass the quoted local Default Cards snapshot:
  `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`.
- Run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` from repo root after the last Rust edit before each push.
- Because this change adds enum variants/fields in `managym-state` and `managym`, run CI's full-target clippy (`cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`) under both locks before the first push.
- Run `uv run --no-sync python scripts/judge_qa_census.py check` with the rebuilt checkout extension before publishing (verified: `The Reality Chip` is not in catalog, so `judge_qa` #3810 q4 remains out-of-catalog; verify census exits clean).
- Preserve 0.4.x compatibility, both `card_frames` settings (`false` and `true`) of `PolicyInput`, exact legal offers, hidden information, deterministic replay, and unaffected digests. Bounded fixtures only; no extra Tasks or workspaces.

---

## Source of truth & affected surfaces

### 1. Canonical rules types (`managym/state/src/`)
- **`managym/state/src/card.rs`**:
  - Append `AdditionalCost::AnyNumber(PaymentCost)` at the end of `enum AdditionalCost` ("you may [cost] any number of times"; preserves all existing enum discriminants and learning-token ordinals). The Marches author it as `AnyNumber(PaymentCost::ExileFromHand(predicate))`. It carries **no** reduction: the discount is the card's own static (below).
  - `payment()` -> `Some(cost)` so `AnnouncedCosts::printed_payments` (which already repeats a payment `count` times) is the one source of what the announced count owes; `tail_choice_rank()` -> `None` (a count, not a yes/no); `may_spend_mana()` -> `cost.may_spend_mana()`; `marks_kicked()` -> `false`; `kicked_words()` -> `None`.
  - Add `PrintedCharacteristics::any_number_cost(&self) -> Option<(usize, &PaymentCost)>`.
- **`managym/state/src/ability.rs`**:
  - Append `EffectValue::TimesAdditionalCostPaid` (the announced count of the spell's `AnyNumber` cost: "for each card exiled this way"), with the same `ContextRead::SourceCastPayment` classification as `TimesKicked`. At pricing it reads the cast's `AnnouncedCosts` (add an `announced_costs` field to `GameValueEnv`, set by `spell_cost_value`); at resolution it reads `frame.announced_costs` like `TimesKicked`.
- **`managym/state/src/stack_object.rs`**:
  - Append `AnnouncedPrintedCost::AnyNumber` at the end of `enum AnnouncedPrintedCost`.
  - `AnnouncedCosts::record_additional` maps `AdditionalCost::AnyNumber(_) => Kind::AnyNumber` (count `0` stays omitted -> zero allocation and `kicked: false` canonical serialization on ordinary casts and 0-exile casts).
  - Add `AnnouncedCosts::any_number_count(&self) -> u8`.
- **`managym/state/src/payment.rs`**:
  - Add `PaymentReceipt::rebind_exiled(&mut self, mut map: impl FnMut(ObjectId) -> Option<ObjectId>)` so `commit_spell_payment` (and `FrameCompletion::Activated`) rebinds reserved hand-exile receipt entries to their post-batch arrival `ObjectId`s (preserving existing `spell.spent.contributed(How::Exiled, Toward::Alternative)` expectations such as `policy_input/tests.rs:1311`).

### 2. Casting announcement, affordability, pricing & payment (`managym/src/flow/`)
- **`managym/src/flow/game.rs`**:
  - Add `pub count_announced: bool` on `CastChoices` (omitted when `false` in the manual `Serialize` impl -> zero serialized diff for all casts without an `AnyNumber` cost). It exists only because an unannounced count must price optimistically while an announced `0` must price exactly, and `AnnouncedCosts::record` drops zero counts; name it for the count, not for exile.
  - Add `PendingChoice::AnnounceAdditionalCount { player: PlayerId, #[serde(rename = "card")] object: ObjectId, #[serde(flatten)] cast: CastChoices, slot: usize }` (CR 601.2b count choice, independent of `cast.x` and `AnnounceX`).
- **`managym/src/flow/cost_modification.rs`**:
  - **No March-specific pricing.** The discount is each March's own `StaticAbility::CostModification` (`subject: This`, `Reduce { Generic(Arithmetic Mul 2 × TimesAdditionalCostPaid) }`, the Scion of Draco shape at `managym/cards/data/mh2.json:1072`). `own_spell_modifiers` is then non-empty, so `price_spell_cost` skips its early exit and applies the reduction in the existing `for modifier in untargeted()` reduction loop (`cost_modification.rs:511`): after every increase (Thalia), generic-only, clamped by `reduce_spell_cost`, colored pips and stack mana value (`X + 1`) untouched.
  - The only change here is passing `&cast.announced_costs` through `spell_cost_value` so `TimesAdditionalCostPaid` evaluates during pricing.
  - Ordering against a battlefield floored reduction follows the engine's existing rule for every self-reducing spell (own reductions first, each floor limiting only its own reduction). Write the floor test's expected totals from that rule; do not add a March-specific stage.
- **`managym/src/flow/play.rs` & `managym/src/flow/action.rs`**:
  - **`spell_cost_branches`**: no bespoke push. The announced `AnyNumber` payments arrive through the existing `printed_payments` chain (`play.rs:1421`), `count` copies of `PaymentCost::ExileFromHand`; coalesce adjacent equal hand-exile components into one `CostComponent::ExileFromHand { predicate, remaining: count, toward: Toward::Printed }` where `PaymentCost` becomes components (`payment.rs:559`).
  - **Affordability before count is chosen (`payable_spell_cost`)**: when `!cast.count_announced` and `spell.any_number_cost()` is `Some((slot, PaymentCost::ExileFromHand(predicate)))`, compute `max_exiles = self.hand_exile_objects(player, Some(object), predicate).len().min(u8::MAX as usize) as u8`. Probe by recording the count on a scratch `CastChoices` (the static then prices it). Fast-path `count = max_exiles` when no other hand-consuming nonmana cost exists (since generic reduction is monotone and consumes no battlefield mana sources); fall back downward `(0..=max_exiles).rev()` only when another hand-consuming cost (`Discard*`/`ExileFromHand`/`Behold`/`Reveal`) could compete for the same hand cards.
  - **Exact reachable X & targets (`castable_mana_value`, `free_cast_branch_cost`, `legal_x_values`)**:
    - Add `spell_targets_depend_on_x(object, cast)` checking whether any spell `TargetRequirement` has `max_mana_value` or `exact_mana_value` reading `ContextRead::X`.
    - In `castable_mana_value` (`action.rs`) and `free_cast_branch_cost` (`play.rs`), probe `nonzero_x_cost` when `restricted_spend_mana_value(player) > 0 || self.spell_targets_depend_on_x(object, cast)` so March of Otherworldly Light is castable when only a MV >= 1 target exists.
    - In `legal_x_values`, keep `take_while` gated only on payability (monotone once `x >= reach`), and filter by `spell_targets_available(player, object, &announced, &clauses)` when `spell.spell_modes().is_none() && spell_targets_depend_on_x(object, cast)` so un-targetable low values of X (e.g. X=0..3 when the only permanent has MV 4) are never offered while legal high values (X=4..6) are all offered.
  - **Count announcement (`begin_mode_selection`, `additional_count_options`, `announce_additional_count_action`)**:
    - Immediately after `offer_splice` (at entry to `begin_mode_selection`, after `AnnounceX` / `CastCostChoice` / `Splice` and before `EmergeSacrifice` / `HarmonizeTap` / `AdditionalCost` / `AnnounceHybrid` / `SpellMode` / `ChooseTargets` / `Pay`), settle the `AnyNumber` count:
      - Compute legal counts in `0..=max_exiles` via `additional_count_options`: binary-search `k_min` in $O(\log W)$ when no competing hand-consuming cost exists (returning `(k_min..=max_exiles).collect()`, with a `debug_assert!` verifying equality against naive linear scan), or linear check otherwise. Preserves every legal over-exile count up to `max_exiles`.
      - `[]` -> `Err("no payable exile count")`; `&[only]` -> auto-settle without a trivial prompt (e.g. 0 eligible cards in hand or forced max exile); `len >= 2` -> `PendingChoice::AnnounceAdditionalCount`.
    - Wire `PendingChoice::AnnounceAdditionalCount` into `pending_spell_cast`, `write_announced_choices`, `fixed_cast_price`, `action.rs` (`pending_choice_action_space` via `x_action_space`, `mode_description`, `Action::ChooseMode` dispatch), `interchangeable.rs`, `mana/preview.rs`.
    - Keep `Game::announces_x()` `false` for `AnnounceAdditionalCount` (it is a count, not X; native heuristic falls through to `Prompt::Mode`, picking the minimum legal exile count instead of blindly over-exiling).
- **`managym/src/flow/payment.rs`**:
  - Upgrade `CostComponent::ExileFromHand` to struct variant `ExileFromHand { predicate: Box<CardPredicate>, remaining: u8, toward: Toward }` (preserves variant name `"CostComponent::ExileFromHand"` in `policy_input/words.rs`).
  - **`nonmana_parts_payable`**: compute `hand_exile_objects` once per `ExileFromHand` component, check `candidates.len() >= usize::from(remaining)`, and check distinctness via `every_slot_fills` whenever multiple hand-exile or hand-discard components coexist.
  - **`exile_payment_objects`**: filter out objects already reserved in `payment.receipt.paid_as(How::Exiled)` or `How::Discarded`, ensuring exact distinct eligible choices on multi-exile.
  - **`pay_with_object`**: instead of moving eagerly via `move_appearance`, **reserve** `object` on `payment.receipt` with `(How::Exiled, toward)` and decrement `remaining` (removing the component at `remaining == 1`). Cards remain in hand through multi-pick selection and CR 601.2g manual mana abilities (preserving privacy and atomic cancellation).
  - **`chosen_card_events` & `complete_announced_payment`**: validate every reserved non-battlefield `How::Exiled` (`Toward::Alternative | Toward::Printed`) is still latest in `ZoneType::Hand` (failing closed with `AgentError` otherwise) and emit `zone_move_proposal(object, ZoneType::Exile, Default::default())` into `announced_cost_batch` (CR 601.2h simultaneous exile through replacement effects).
  - **`commit_spell_payment` (and `FrameCompletion::Activated`)**: rebind `How::Exiled` receipt entries to `self.state.zones.successor(object)` so post-commit `spell.spent` holds the arrival `ObjectId`s in Exile.

### 3. Consumer projections, vocabulary & catalog (`managym/src/`, `managym/cards/`)
- **`managym/src/policy_input/`**:
  - `choices.rs`: project `PendingChoice::AnnounceAdditionalCount` with `AskTerm::AdditionalCosts`, `ask_text = program(&[cost])`, and per-offer tokens `[count, post_discount_mana_pips]`. For `CostComponent::ExileFromHand { remaining, .. }`, set `self.ask_term = Some(AskTerm::ExileFromHand)` and `self.remaining = (*remaining > 1).then_some(i32::from(*remaining))` (unchanged for single-card Force/Evoke).
  - `mod.rs`: add `PendingChoice::AnnounceAdditionalCount { player, .. }` to `payer`; verify `cost_objects` never leaks opponent's reserved hand cards (already viewer-filtered via `self.cards`).
- **`managym/src/decision_context.rs`, `decision_view.rs`, `agent/observation.rs`, `agent/ability_description.rs`, `agent/effect_execution.rs`, `agent/effect_execution/execution_note.rs`, `agent/record_vocabulary.rs`**:
  - Project `PendingChoice::AnnounceAdditionalCount` (prompt kind `"additional_cost"`, clear instruction naming the exiled card predicate and generic reduction, action labels `"Exile 0 white cards"`, `"Exile 1 white card"`, etc.).
  - Preserve existing `Toward::Alternative` wording for `CostComponent::ExileFromHand`; add clear additional-cost wording (with remaining count when > 1) for `Toward::Printed`.
  - Register `AdditionalCost::AnyNumber`, `AnnouncedPrintedCost::AnyNumber`, `EffectValue::TimesAdditionalCostPaid`, `CastChoices { count_announced: true, .. }`, and `CostComponent::ExileFromHand` in `record_vocabulary.rs` and `managym/cards/tests/cards/observability.rs`.
- **Card definitions & fixtures**:
  - `managym/cards/data/neo.json`: add `neo.march_of_otherworldly_light` (`{X}{W}`, additional cost `AnyNumber(ExileFromHand { colors_any: [White] })`, static `CostModification(This, Reduce Generic 2 × TimesAdditionalCostPaid)`, `TargetClause(Artifact|Creature|Enchantment, max_mana_value: X)` -> `Move(Target, Exile)`) and `neo.march_of_wretched_sorrow` (`{X}{B}`, additional cost `AnyNumber(ExileFromHand { colors_any: [Black] })`, the same static, `DealDamage(X, Target(Creature|Planeswalker))` + `GainLife(X)`).
  - `managym/cards/tests/cards/neo.rs`: comprehensive directed rules tests + dual-layout `PolicyInput` / `Observation` / privacy / replay tests.
  - `managym/tests/fixtures/oracle_rulings/neo.jsonl`: all 5 WotC rulings (3 for March of Otherworldly Light: `9ad7a58251f5`, `6ff71cd6417c`, `3fed971be1a4`; 2 for March of Wretched Sorrow: `26edaad9c82e`, `c355ac724be0`).
  - Refresh printings (`scripts/cards/refresh_printings.py`) and Scryfall card fixture (`scripts/refresh_card_fixture.py`) using the local snapshot.

---

## Boundaries & security

- **Complexity / performance limits:**
  - Ordinary spells (no `AnyNumber` cost, no X-dependent targets) hit existing fast paths (`count_announced == false` omitted from serde; `price_spell_cost` early-exit preserved; `legal_x_values` unchanged).
  - White/black-rich hands ($W \le 25$ eligible cards, $M \le 12$ mana): zero $\binom{W}{k}$ subset enumeration; `payable_spell_cost` is $O(H)$ (1 probe at `k = max_exiles`), `additional_count_options` is $O(\log W)$ binary search on `k_min`, `legal_x_values` is $O(M + 2W)$.
  - All native builds/tests stay single-job under both locks and < 290 s execution alarm.
- **Privacy & atomicity boundary:**
  - Reserved hand-exile picks remain in `ZoneType::Hand` until `complete_announced_payment` commits `announced_cost_batch`; opponent `Observation`, `DecisionContext`, `PolicyInput` (both `card_frames` layouts), and `recent_events` must expose zero hand-card identities before commit.
  - Illegal counts, duplicate/non-matching hand picks, or rejected `AtomicCommand`s return `Err(AgentError)` atomically with unchanged `state_digest`.
- **Security review:** Not needed (pure local rules engine / card catalog; no auth, secrets, network endpoints, or untrusted external inputs).

---

## What goes

- **Deleted / replaced behavior:** Remove the eager `self.move_appearance(appearance, ZoneType::Exile)` inside `pay_with_object` for `CostComponent::ExileFromHand` (`managym/src/flow/payment.rs:3945-3967`), replacing it with reservation on `payment.receipt` + simultaneous `ProposedEvent::ZoneMove` execution in `chosen_card_events` / `announced_cost_batch`.
- **Exclusions (out of scope):**
  - Do not author the other 3 NEO Marches (`March of Swirling Mist`, `March of Reckless Joy`, `March of Burgeoning Life`) — only the two designated Oracle IDs belong to `0ae3cc`.
  - Do not invent a Trinisphere global cost-floor static; test cost-floor interaction using the existing `CostModification::reduce_with_floor` + `CostChange::Increase` (Thalia) + colored mana floor.
  - Do not bump `MATCH_STATE_HASH_VERSION` or re-record unrelated conformance / Academy / pilot fixtures.

---

## Passes

Pass 1a complete in 6a489e0ca — counted hand-exile reservation, batching, arrival receipts, policy remaining count and single-card wire preservation passed six focused engine checks. Printed reservations use Toward::HandExile until commit to preserve battlefield exile LKI.

Pass 1b complete in 3f5a17baa — X-dependent target probing, menu and acceptance passed 3 focused engine tests. TargetClauseRef::mana_value_depends_on_x uses ContextRead::AnnouncedX, including nested values.

### Pass 1c — Core shared mechanism + both NEO March definitions & directed rules suite (riskiest slice first)
1. Add `AdditionalCost::AnyNumber`, `AnnouncedPrintedCost::AnyNumber`, `EffectValue::TimesAdditionalCostPaid`, `PrintedCharacteristics::any_number_cost`, in `managym-state`.
2. Add `CastChoices.count_announced`, `PendingChoice::AnnounceAdditionalCount`, `announced_costs` on the pricing value environment (no new pricing stage), and  $O(\log W)$ `additional_count_options` in `play.rs` and `action.rs`.
3. Wire every consumer surface: `decision_context.rs`, `decision_view.rs`, `observation.rs`, `ability_description.rs`, `effect_execution.rs`, `execution_note.rs`, `interchangeable.rs`, `mana/preview.rs`, `policy_input/{choices,mod}.rs`, `record_vocabulary.rs`, `observability.rs`.
4. Author `neo.march_of_otherworldly_light` and `neo.march_of_wretched_sorrow` in `managym/cards/data/neo.json` and canonicalize JSON (`MANAGYM_CARDS_FORMAT=write`).
5. Add directed Rust tests in `managym/cards/tests/cards/neo.rs` (plus unit tests in `play.rs` / `policy_input/tests.rs`) covering:
   - Both Marches: zero exiles, 1 exile, multi-exile (2+ distinct eligible cards, non-matching colors rejected, March cannot exile itself, already-picked card cannot be re-picked), legitimate over-exile, `{W}`/`{B}` colored mana floor, stack mana value `X + 1` (e.g., Disdainful Stroke / Spell Snare check).
   - Post-addition cost + Thalia tax (`+{1}` reduced by exiling) + free cast with Thalia tax + `CostModification::reduce_with_floor` cost floor interaction.
   - Replacement effect on hand->exile move during CR 601.2h cost payment (proving `announced_cost_batch` runs replacements!).
   - Exact reachable X and targets for March of Otherworldly Light (MV 0 token, MV 4 permanent uncastable at X<4 and castable at X=4 via 2 white cards + 1 Plains, X > target MV allowed, rejects land/planeswalker/MV>X, target appearance flicker/loss fizzles).
   - March of Wretched Sorrow: targets creature or planeswalker (rejects player/noncreature artifact), damage prevention still grants full X life, illegal/flickered target stops BOTH damage and life gain.
   - Both payment modes (automatic and manual), atomic cancellation/rejection (illegal count, illegal exile card, atomic command rejection leaves state digest unchanged), privacy (opponent sees no hand card / reserved pick across `Observation`, `DecisionContext`, `PolicyInput` before commit), deterministic replay, and both `card_frames=false` and `card_frames=true` `PolicyInput` projections.
   - Stress check on white-rich hand ($W = 20$ white cards + mana) confirming fast, bounded X/count calculation without subset blowup.
6. **Pass 1 verification (under both locks + `CARGO_BUILD_JOBS=1` + `perl -e 'alarm 290; ...'`):**
   - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`
   - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test n_r -- neo::march_of_`
   - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test a_c --test m --test s_z -- force_of_ pyrokinesis solitude` (verify existing `ExileFromHand` cards unaffected!)
   - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib -- record_vocabulary policy_input::tests::input_projects_force`

### Pass 2 — Catalog printings, Scryfall fixture, Oracle rulings, Judge Q&A & full verification gates
1. Rebuild checkout extension under both locks: `uv run python scripts/build_managym_extension.py`.
2. Refresh printings and Scryfall card fixture from the local snapshot:
   - `uv run --no-sync python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
   - `uv run --no-sync python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
3. Author all 5 Oracle rulings in `managym/tests/fixtures/oracle_rulings/neo.jsonl` linked to the Pass 1 directed tests; verify `uv run --no-project python scripts/rulings_census.py` (0 missing, 0 stale) and `uv run --no-sync python scripts/judge_qa_census.py check`.
4. Run bounded verification gates (under both locks + `CARGO_BUILD_JOBS=1` + `alarm 290`):
   - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
   - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`
   - `(cd managym && cargo test --test conformance_tests)` (verify pre-existing digests untouched)
   - `(cd managym && cargo test -p managym-cards --lib printings::)`
   - `(cd managym && cargo test -p managym-cards --test catalog)`
   - `(cd managym && cargo test -p managym-cards --test observability -- every_effect_variant_reaches_the_learning_tokens)`
   - `(cd managym && cargo test --test rules_tests -- oracle_rulings mechanic_rulings cr_citations)`
   - `uv run --no-sync python -m pytest tests/infra/test_check_scryfall.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`
   - Bounded seeded QA check (a few seeds per payment mode — automatic and manual — exercising both March spells in real games under both locks with `alarm 290`).

---

## Review targets

Set by the concept review of this plan (no code yet). Each is checkable in the diff.

1. `managym/cards/data/neo.json` authors each March as two parts: an `AnyNumber` additional cost holding the existing `PaymentCost::ExileFromHand`, and a `CostModification` static with `subject: This`. No type in `managym/state/src` names both hand exile and a discount.
2. `managym/src/flow/cost_modification.rs` gains no stage or branch that names the March cost; the reduction is applied by the existing own-modifier loop.
3. `PendingChoice::AnnounceAdditionalCount` and `CastChoices.count_announced` carry nothing exile-specific (slot-addressed, so Replicate could use them).
4. Hand cards chosen for the cost stay in hand until `complete_announced_payment` and leave together through `announced_cost_batch`, the way reserved discards already do (`payment.rs:4412`).

## Deferred findings

- **Replicate still announces its count through `PendingChoice::AnnounceX`** (`Game::announced`, `play.rs:2635`), so "how many times to pay a printed additional cost" has two announcement choices once `AnnounceAdditionalCount` lands. Moving Replicate changes the serialized pending choice and prompt for six shipped cards (`gpt`, `mh2`, `mh3`), a 0.4.x wire change: hold for `0.5.0` or a person's call. Cost: small once the slot-addressed choice exists.
- **Note:** `PaymentReceipt::rebind_exiled` exists to keep `spent` holding arrival `ObjectId`s. Before adding it, check what reads `spent.contributed(How::Exiled, ..)` after the cast; reserved discards do not rebind.

## Docs edited

- `docs/engine.md` (`### Spell costs`, `### Cost modifications`, policy-graph `AskTerm::AdditionalCosts` / `AskTerm::ExileFromHand`, and `#delve-exile-batching`)
- `managym/README.md` (payment batching, `AdditionalCost::AnyNumber`, `PendingChoice::AnnounceAdditionalCount`, `CastChoices.count_announced`, `AnnouncedPrintedCost::AnyNumber`, X-dependent target probing, and `CostComponent::ExileFromHand`)

## Open questions from docs

- **Catalog validation of unsupported `AdditionalCost::AnyNumber` shapes:** `AdditionalCost::AnyNumber(PaymentCost)` accepts any `PaymentCost` in the state type, while this Task supports at most one `AnyNumber` entry per face and only `PaymentCost::ExileFromHand` payloads. Should `managym/cards/tests/cards/definitions.rs` reject multiple `AnyNumber` entries on one face and non-`ExileFromHand` payloads in `--test catalog` so card authors fail fast instead of hitting a silent no-op or runtime error?
- **Catalog vocabulary naming (carrying over from `questions.md` #4):** Documenting `EffectValue::TimesAdditionalCostPaid` beside `EffectValue::TimesKicked` highlighted that `TimesAdditionalCostPaid` counts only the spell's `AnyNumber` additional cost (not Kicker, Entwine, Optional, Bargain, Gift, or Replicate). Confirm `AnyNumber` and `TimesAdditionalCostPaid` before merge, since card JSON tokens are append-only on `0.4.x`.
