## EXPLICIT OPERATOR DECISION (Dec 30 — SPLIT CRYPTEX & A KILLER AMONG US, SHIP MELEK/TOMIK/VOJA NOW)

1. **APPROVED to split `Cryptex` and `A Killer Among Us` out of this batch:** They are now filed as dedicated `code`-graph engine Works:
   - `Cryptex` (collect-evidence upfront cost in mana abilities + solver): `f6d22a7b-c0c6-829e-b06e-08b56c667700`
   - `A Killer Among Us` (secret permanent choice + reveal-chosen cost across hidden info): `34552343-2751-8e1f-867d-55fe6c667700`
   Remove `Cryptex` and `A Killer Among Us` from `.lf/scratch/batch.tsv` (and any partial stubs if present) and reference both Work IDs in the PR/handoff.
2. **Ship Melek, Tomik, and Voja right away:** Close the Slice-1 test gaps (Changeling, ward), rebuild `managym/_managym*.so` under `/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1`, refresh printings, run `coverage.py report --batch .lf/scratch/batch.tsv` (3/3 ready), `rulings_census.py --set mkm`, `judge_qa_census.py check`, `public_api.py check`, `fmt`/`clippy`, and advance cleanly through `card-review` to `land`.

---

# MKM Closure — Remaining 5 Murders at Karlov Manor Cards (`cf0ff1`)

## Scope and baseline

- **Base commit:** `6926af5ce7` (`origin/main`)
- **Assigned cards (5):** All 5 Oracle IDs are absent from `managym/cards/src/printings/*.tsv` and `managym/cards/data/mkm.json` (currently 233 first-printing MKM definitions, 243 printed MKM identities). Sibling Task `c037ddbf` ("MKM 8 — Murders at Karlov Manor creatures part 4 of 4") owns the other 31 missing MKM Standard-legal cards; this Task owns only the 5 cards listed in `.lf/scratch/batch.tsv`.
- **Limited closure status:** `mkm` is not in `.lf/wave/coverage/targets.tsv`, `CLOSED_LIMITED_SETS`, `CLOSED_COLLATIONS`, `oracle_rulings_ledger.rs::CLOSED_SETS`, or `mechanic_rulings_ledger.rs::SETS`. Because 31 other MKM cards live in sibling Task `c037ddbf`, this PR implements only the 5 assigned cards and does not claim MKM Limited closure or pin `mkm` in `CLOSED_SETS` / `CLOSED_LIMITED_SETS`.
- **`review.jsonl`:** None of the 5 Oracle IDs have entries in `.lf/wave/coverage/review.jsonl`. Leave `review.jsonl` untouched per `managym/cards/tests/cards/README.md`.
- **Existing tokens reused:** `A Killer Among Us` reuses existing definitions in `managym/cards/data/tokens.json`:
  - `token.human` (1/1 white Human)
  - `token.merfolk_1_1_u` (1/1 blue Merfolk)
  - `token.goblin_1_1_r` (1/1 red Goblin)
- **Existing subtypes verified** in `managym/state/src/subtype.rs`: `Advisor`, `Detective`, `Elf`, `Goblin`, `Human`, `Merfolk`, `Weird`, `Wolf`.
- **Cross-engine refactors flagged:** None. All 5 cards compose from existing primitives or clean, self-contained local primitives without changing turn scheduling, replay authority, or frozen observation/policy schemas.

## Host, locking, and verification rules (carry across every pass)

- **Host:** `mini-heart` (macOS, lacks GNU `timeout`), `sccache`, `uv run` for Python.
- **Native build/test lock ordering:** Wrap every Cargo build, measurement, test binary, and Maturin extension rebuild with:
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 ...
  ```
  Acquire only those two lock paths in that exact order (reversing deadlocks concurrent checkouts) and release both locks between commands.
- **Bounded execution (<5 min):** Place `perl -e 'alarm 290; exec @ARGV' --` *after* the two `lockf` commands and `env CARGO_BUILD_JOBS=1`, immediately before the test binary or QA command. If compilation needs its own step, run `cargo test --no-run` under the same locks first. Group focused filters targeting the same test binary into one bounded command and record matched checks.
- **Local Scryfall snapshot:** `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"` (quote the path when passing to `scripts/cards/refresh_printings.py` and `scripts/refresh_card_fixture.py`). Rebuild `managym/_managym*.so` before refreshing printings or running `coverage.py` / `judge_qa_census.py`.
- **Pre-push gates:**
  - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` after the last Rust edit before each push.
  - Because slices 2 and 3 add enum variants/fields in `managym-state` used outside the crate, run CI's `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features` under the shared locks before the first push.
  - Preserve `0.4.x` compatibility, both `card_frames` settings of the single graph policy input, exact legal offers, viewer privacy, replay, and unaffected state digests (`MATCH_STATE_HASH_VERSION = 61`, omit-default serialization on new optional fields).
  - Before any `lf sync --continue`, inspect every conflict path for residual conflict markers and re-verify resolved tests.

---

## Shared mechanisms

### 1. Inline mana ability with `Collect evidence N` cost and self-counter suffix (`Cryptex`)

- **CR rule and noun:** CR 605.1a / 605.3b (activated mana ability resolves immediately without using the stack, including non-targeted trailing instructions), CR 701.59a–b (collect evidence N — exile any number of cards from your graveyard with total mana value N or greater), CR 122.1 (counters — `unlock` counter).
- **External engine precedents:**
  - **XMage** (`2fa03deedc`): `Mage.Sets/src/mage/cards/c/Cryptex.java` builds `AnyColorManaAbility` + `CollectEvidenceCost(3)` (`Mage/src/main/java/mage/abilities/costs/common/CollectEvidenceCost.java`) + `AddCountersSourceEffect(CounterType.UNLOCK)`. `canPay` checks `getAvailableEvidence(controllerId, game) >= amount`. No dedicated `CryptexTest.java` in `single/mkm/`.
  - **Forge** (`068513f95d`): `forge-gui/res/cardsfolder/c/cryptex.txt` uses `A:AB$ Mana | Cost$ T CollectEvidence<3> | Produced$ Any | SubAbility$ DBPutCounter` with `CostCollectEvidence.java` (`canPay` checks `CardLists.getTotalCMC(...) >= amount`). No dedicated Forge test file.
  - **Phase** (`9afbeabdbb`): `crates/engine/src/game/casting.rs` (`find_collect_evidence_activation_cost`, lines 30292 and 35353) detours non-mana activated abilities with `AbilityCost::CollectEvidence` to `WaitingFor::CollectEvidenceChoice`; no precedent for `CollectEvidence` inside `mana_payment.rs` inline mana abilities.
- **Single owner and design in managym:**
  - `CounterKind::Unlock` appended to `managym/state/src/permanent.rs` (`CounterKind`, `name()`, `ALL`) and registered in `managym/src/agent/record_vocabulary.rs`. Appending preserves existing enum ordinals and learning-token identity.
  - `ActivatedAbilityDefinition` (`managym/state/src/card.rs`):
    - Add `mana_collect_evidence(&self) -> Option<u16>` alongside `mana_graveyard_exile(&self) -> Option<u8>` (matches sole `PaymentCost::CollectEvidence(min)` with `min > 0`, mutually exclusive with other graveyard costs).
    - Harden `has_graveyard_exile_cost(&self)` so all graveyard-exile `PaymentCost` variants (`ExileFromGraveyard*`, `Craft`, `CollectEvidence*`) are detected — preventing `mana_parts()` from ever silently dropping an unsupported graveyard cost.
    - Admit `mana_collect_evidence().is_some()` in `mana_parts()` (and `finite` check). `is_mana_suffix_effect` (`card.rs:2340`) already admits `Effect::PutCounters { on: ObjectSelector::This, .. }`.
  - `ManaUpfrontActivation` (`managym/src/flow/decision.rs`) + `Decision::ManaUpfront` (single owner for upfront mana-ability costs, zero new `Decision` variants):
    - Add `#[serde(default, skip_serializing_if = "crate::state::is_zero")] pub(crate) collect_evidence: u16` (omit-zero preserves `MATCH_STATE_HASH_VERSION = 61` for all existing games/fixtures).
    - While `activation.collect_evidence > 0` and evidence selection is not finished, `Decision::ManaUpfront` lets the controller pick graveyard cards (`Action::SelectCard`) into `activation.chosen` (as `How::Exiled`, `Toward::Printed`) and finish (`Action::PayCost`) once the chosen cards' total MV >= `collect_evidence` (auto-finishing when threshold is met and no more unchosen graveyard cards exist, or when all graveyard cards are required). Any card selection respects outer payment graveyard reservations (e.g., casting a Delve/Escape/CollectEvidence spell).
    - When `pay_mana_upfront` commits, it taps the source, exiles the reserved graveyard cards in one batch (`EventCause::Cost`), emits `GameEvent::ActionPerformed { player, action: KeywordAction::CollectEvidence }` (so "Whenever you collect evidence" triggers fire at the next priority check per CR 605.3b / 603.3a), then completes `ManaOutput`: adds one mana of the chosen color (`ManaChoice`) and runs the suffix (`PutCounters(This, Unlock, 1)`), resuming the caller inline with no stack object created.
  - **Solver & compact encoding (`managym/src/flow/mana.rs`, `mana/problem.rs`, `mana/coupled.rs`, `mana/matcher.rs`, `mana/profile.rs`):**
    - Hot path: `LifeBudget` gains a compact `Copy` `EvidenceBudget` (`mv1: u8`, `mv2: u8`, `mv3plus: u8`, `total_mv: u16`; 5 bytes, zero heap allocation). For threshold 3 (`Cryptex`), exact max disjoint activations is O(1) (`mv3plus + min(mv1, mv2) + (mv2 - pair)/2 + (mv1 - pair)/3`, provably optimal since replacing `(2,2)+(1,1,1)` with two `(2,1)`s strictly dominates); for general `N`, checks `total_mv >= N`.
    - `ManaActivation` gains `collect_evidence: u16` and `Obligation::CollectEvidence(u16)` (parallel to `Obligation::Exile(u32)`).
    - `mana_suffix_life_delta` recognizes `Effect::PutCounters { on: ObjectSelector::This, amount: EffectValue::Fixed(_), .. }` as `Some(0)` (and `ActivationFacts` uses `counter_tap`-style coupling: coupled only when `reads.facts.has(FactMask::COUNTERS) || flags.has(PaymentMask::COUNTER_OR_ZONE_REPLACEMENTS)`), keeping ordinary Cryptex boards on the fast uncoupled solver path!
    - In `CoupledSearch` (`coupled.rs`), when a board *is* coupled (e.g., Cryptex + Vorinclex/Doubling Season, Cryptex + Delve/CollectEvidence spell, Cryptex + Ashnod's Altar sacrificing a creature to feed the graveyard), `Decision::ManaUpfront` handles `collect_evidence` in the same `expand` arm as `tap_remaining`/`departure_remaining`: checks unreserved graveyard MV >= `min_value` and simulates exiling minimal-MV / MV-class representatives so shared graveyard cards are never double-counted.
- **Consumer projection:** `Decision::ManaUpfront` already projects `activation.chosen` through `Observation`, `PolicyInput` (`policy_input/choices.rs:1079`, both `card_frames` layouts), `effect_execution.rs:3385`, `text_observation.py`, and `Academy`. `CounterKind::Unlock` flows through existing sparse counter facts and labels.
- **Rust test scenarios:**
  1. Priority activation: `{T}, Collect evidence 3` adds chosen color mana and puts 1 unlock counter immediately without using the stack (opponent gets no response window; Ruling `756f4fc00890`).
  2. Insufficient graveyard MV (e.g., total MV 2): Cryptex mana ability is not offered / cannot activate (Ruling `6241b69a09d3`).
  3. During spell casting: activating Cryptex to help pay for a spell completes inline before the opponent can exile cards from the graveyard (Ruling `51513c97d58d`), and cannot use the spell being cast itself.
  4. Multiple Cryptexes with `[2, 2, 2]` in graveyard (total MV 6): exact solver proves only 1 activation is payable, not 2; with `[2, 1, 2, 1]` both are payable.
  5. Coupled graveyard: Cryptex + spell with `Collect evidence 6` (`Deadly Cover-Up` / `Evidence Examiner`) does not double-count exiled graveyard cards; collecting evidence via Cryptex fires `"Whenever you collect evidence"` triggers (`Evidence Examiner`).
  6. Over-exiling choice: with `[2, 2, 2]` in graveyard, player may stop after exiling 2 cards (MV 4) or exile the 3rd card too (CR 701.59a "total mana value 3 or greater").
  7. Second ability: gated on `>= 5` unlock counters (not offered at 4, offered at 5), sacrifices Cryptex, surveils 3, then draws 3.

### 2. Secret permanent choice and reveal-chosen activation cost (`A Killer Among Us`)

- **CR rule and noun:** CR 607.2d (linked abilities where one instructs a player to choose a value and another refers to the chosen value), CR 701.16a (reveal), CR 205.3m (creature types), CR 400.7 (new object on zone change clears prior choice).
- **External engine precedents:**
  - **XMage** (`2fa03deedc`): `Mage.Sets/src/mage/cards/a/AKillerAmongUs.java` stores two string-keyed entries (`_susCreatureType`, `_secOwn`) on `game.getState()` keyed by `sourceId + "_" + zoneChangeCounter`. `AKillerAmongUsCost.canPay` verifies `controllerId.equals(secretOwner) && secretType != null`. `AKillerAmongUsTest.java` tests 4 scenarios: matching target, non-matching target, copied ETB trigger (last choice wins — matching), and copied ETB trigger (last choice wins — non-matching).
  - **Forge** (`068513f95d`): `forge-gui/res/cardsfolder/a/a_killer_among_us.txt` + `ChooseTypeEffect.java` (`Secretly$ True`, `ValidTypes$ Human,Merfolk,Goblin`, calls `card.setSecretChosenType`) + `CostRevealChosen.java` (`RevealChosen<Type/creature type>`). Note Forge bug to avoid: `CostRevealChosen.canPay` checks `source.getTurnInController().equals(activator)` instead of the player who actually made the secret choice.
  - **Phase** (`9afbeabdbb`): No precedent for secret permanent creature-type choices or reveal-chosen costs (only secret voting).
- **Single owner and design in managym:**
  - **Bounded creature-type choice:** Add `ValueChoiceKind::CreatureTypes(Vec<String>)` to `managym/state/src/card.rs` (same pattern as `AnchorWord(Vec<String>)`; produces `ValueChoice::CreatureType(String)`). Validates in `managym/cards/build.rs` / catalog tests that every listed string is a valid CR 205.3m creature type. Avoids adding a card-specific `KillerCreatureType` variant.
  - **Secret choice storage (0 bytes added to `Permanent`, keeping `size_of::<Permanent>() <= 176` at `flow/game.rs:3186`):**
    - Add `#[serde(skip_deserializing)] ValueChoice::Secret { chooser: PlayerId, kind: crate::card::ValueChoiceKind, value: Box<ValueChoice> }` to `ValueChoice` in `managym/state/src/permanent.rs`, stored in existing `Permanent.chosen: Option<Arc<ValueChoice>>` (same internal pattern as `ValueChoice::Objects` right above it).
    - Zero inline size increase on `Permanent`; zero serialization/hash change for non-secret choices (`MATCH_STATE_HASH_VERSION = 61` untouched for unrelated cards); compiler exhaustiveness forces every `ValueChoice` consumer to handle privacy explicitly.
  - **Choosing & remembering secretly:**
    - Add `#[author(default)] #[serde(skip_serializing_if = "std::ops::Not::not")] pub secret: bool` to `Effect::ChooseValue`, `Effect::RememberChoice`, and `Decision::ChooseEntryValue` (omit-false preserves `0.4.x` JSON/tokens/digests).
    - When `Decision::ChooseEntryValue { secret: true, .. }` resolves:
      - Acting seat (`frame.actor`) sees the choice; waiting seat never sees the suspended decision.
      - `decision_memory.rs` redacts `choice.mode` for viewers who do not share `player` (same privacy gate as hidden-zone `SelectCard`).
      - `public_facts.rs` / `presentation.rs` / `recent_events` never leak the chosen creature type to non-sharing viewers.
      - `Effect::RememberChoice { on: This, secret: true }` writes `ValueChoice::Secret { chooser: frame.actor, kind, value }` into `permanent.chosen` (overwriting any prior secret choice so a copied ETB trigger keeps the last choice).
  - **Revealing as an activation cost (`PaymentCost::RevealChosen` / `CostComponent::RevealChosen`):**
    - `can_pay` / `nonmana_parts_payable`: true iff the source permanent's `chosen` is `Some(ValueChoice::Secret { chooser, .. })` with `*chooser == player` (false if ETB was countered/stifled, copied without ETB, or another player gained control — exact match for Ruling `f3750537d31e`).
    - On payment (CR 602.2b / 601.2h, before the ability enters the stack and before `Sacrifice(This)` departs the permanent): unwraps `ValueChoice::Secret { value, .. }` into public `permanent.chosen = Some(Arc::new(*value))` and records the revealed value on the activation's `PaymentReceipt` / `StackAbility` + emits a public reveal event!
    - Because `permanent.chosen` becomes public *before* sacrifice LKI is captured, `SourceRelation::ChosenSubtype` works automatically on resolution (even after `A Killer Among Us` is in the graveyard), and both viewers immediately see the revealed creature type on the stack before priority passes!
  - **Consumer projection & sampling:**
    - `Observation` (`PermanentData` & `WirePermanentData`):
      - `chosen`: for `ValueChoice::Secret { chooser, value, .. }`, returns `Some((**value).clone())` iff `viewer.is_none_or(|v| v.shares(*chooser))`, else `None`.
      - Add `#[serde(default, skip_serializing_if = "Option::is_none")] pub secret_choice_by: Option<i32>` on `PermanentData` (omitted when `None` → zero fixture drift): `Some(chooser.0 as i32)` while unrevealed, `None` once revealed or absent.
      - `StackObjectData.chosen_creature_type` (`observation.rs:3192`): also reads revealed `CreatureType` on `StackObject::Ability`, so both viewers see the revealed creature type on the stack.
    - `Experience` protocol (`managym/src/experience.rs` & `protocol/experience-v1.schema.json`): add optional `secret_choice_by` to permanent payload if permanent data is exported there; check `test_academy_drift_gates.py`.
    - `PolicyInput` (`managym/src/policy_input/mod.rs`, both `card_frames` layouts):
      - Chooser (or turn-controller sharing `chooser`): emits `entry_answer(node, value)` + public secret-choice-by runtime fact.
      - Opponent (`!view.shares(chooser)`): never emits `value`; emits only the public runtime fact that an unrevealed secret choice by `chooser` exists.
      - Stack ability node: projects revealed `chosen_creature_type` to both viewers.
    - `text_observation.py`: renders `secret_choice_by` (`; secretly chosen creature type Merfolk` for chooser; `; secret choice by P0` for opponent).
    - `Academy` (`academy/ui/src/lib/types.ts`, `badges.ts`): optional `secret_choice_by?: number | null`, badge shows `secretly chosen Merfolk` for chooser and `secret choice` for opponent.
    - `determinize` & `possible_worlds.rs`:
      - `Game::determinize` (`flow/search.rs`): when `!view.shares(chooser)`, uniformly resamples `value` from `kind` using `rng`; when `view.shares(chooser)`, preserves `value`.
      - `PossibleWorldSpace::new` (`possible_worlds.rs`): rejects when an opponent has an unrevealed `ValueChoice::Secret` (same honesty contract as hidden command-zone cards at `search.rs:537`, since `PossibleWorldSpace` weights only count deck/hand/exile deals).
- **Rust test scenarios:**
  1. ETB creates 1/1 white Human, 1/1 blue Merfolk, 1/1 red Goblin tokens and prompts chooser for Human/Merfolk/Goblin; targeting attacking matching token puts 3 +1/+1 counters and grants deathtouch until end of turn (XMage `test_TargetChosenCreatureType`).
  2. Targeting attacking non-matching creature token (or another token not created by A Killer Among Us, or an opponent's attacking creature token) is legal, reveals the chosen type on the stack, and does not buff non-matching types (Ruling `7ed68e8af502`, XMage `test_TargetNotChosenCreatureType`).
  3. Copied ETB trigger: second choice overwrites first; last chosen creature type governs the activated ability (XMage `test_CopyTrigger_TargetLastChosenCreatureType`, `test_CopyTrigger_TargetNotLastChosenCreatureType`).
  4. Multiple copies of A Killer Among Us track independent secret choices; activating one reveals only its own choice (Ruling `75f0d34d8e2e`).
  5. Control change & no-choice guard: gaining control of opponent's A Killer Among Us prevents activating its reveal ability; Stifling ETB prevents activating; regaining control of the same incarnation allows the original chooser to activate; flickering clears the secret choice (Ruling `f3750537d31e`, CR 400.7).
  6. Strict viewer privacy across all consumers: before activation, opponent's `Observation`, `PolicyInput` (both `card_frames` settings), `text_observation`, `decision_memory`, and `recent_events` never leak the chosen type while chooser sees it; `determinize` from opponent perspective resamples the secret choice across seeds while chooser perspective preserves it; once activated, both viewers see the revealed creature type on the stack before resolution (Ruling `eb9c8f1b9ccf`).

### 3. Planeswalker defender check in `AtLeastAtPlayerAndPlaneswalkers` / `RememberedAttackersAtYou` (`Tomik, Wielder of Law`)

- **CR rule and noun:** CR 508.1b (attacking player chooses which defending player, planeswalker, or battle each creature attacks), CR 310.8 (battle protector/controller), CR 603.4 (intervening-if rechecked on resolution).
- **Precedent:** `m21.mangara_the_diplomat` already uses `AttackSize::AtLeastAtPlayerAndPlaneswalkers(2)` and `Condition::RememberedAttackersAtYou(2)`. However, `triggers.rs:2648` and `statics.rs:3895` currently check only `self.source_controller(object) == Some(controller)` without verifying `is_planeswalker()` (unlike `AttackedKind::PlayerOrPlaneswalker` at `triggers.rs:2512`).
- **Fix:** Check `is_planeswalker()` on `AttackTarget::Permanent(object)` in both `triggers.rs:2648` and `statics.rs:3895` so a Battle controlled by the defending player cannot falsely count as a planeswalker. Preserve the existing Mangara ruling (`None => true` for departed attackers vs removed-from-combat attackers).

---

## Slices

### Slice 1 — `mkm-compositions` (3 cards: Melek, Tomik, Voja) — **DONE (pass 1; Voja/Melek/Tomik defs, planeswalker guard, tests in mkm.rs, mkm.none.txt). Deferred to final slice: refresh_printings / refresh_card_fixture / judge_qa_census (lib test `printings_records_cover_the_catalog` fails until then); Changeling and ward witnesses skipped.**
- **Cards:**
  - `mkm.melek_reforged_researcher` (`23140c6f-c674-4d13-9b78-bce0ffcb981f`): `*/*` CDA (`SetBasePt` = `Arithmetic(Mul, Objects(Each { zones: [Graveyard], whose: { owned_by: You }, card_types_any: [Instant, Sorcery] }), 2)`), `CostModification` reducing first instant/sorcery spell cast each turn by `{3}` (`Not(CastThisTurn { card_types_any: [Instant, Sorcery] })`).
  - `mkm.tomik_wielder_of_law` (`2ef0961a-0543-4371-8c2a-333881b735e5`): `Affinity` for planeswalkers (`CostModification` reducing `{1}` per planeswalker you control), `flying`, `vigilance`, `Attacks` batch trigger with `AtLeastAtPlayerAndPlaneswalkers(2)` + `intervening_if: RememberedAttackersAtYou(2)` -> opponent loses 3 life and you draw a card. Plus `is_planeswalker()` defender guard in `managym/src/flow/triggers.rs` and `managym/src/flow/statics.rs`.
  - `mkm.voja_jaws_of_the_conclave` (`d94ff0b8-5499-4eeb-80f0-20c7fbf07499`): `vigilance`, `trample`, `ward: {3}`, `Attacks(This)` trigger -> `PutCounters` (`+1/+1`, count = Elves you control) on each creature you control, `DrawCards` (count = Wolves you control).
- **Non-trivial upstream/rules test scenarios to reproduce:**
  - **Melek:** CDA applies in all zones (hand, library, graveyard, exile, stack, battlefield — CR 604.3) and is 0/0 under ability loss; cost reduction applies to first instant/sorcery even after casting a creature first, does *not* apply if an instant/sorcery was already cast earlier this turn (even before Melek entered or if countered), works on opponent's turn, does not reduce colored pips, and casting the spell does not boost Melek's P/T until it hits the graveyard.
  - **Tomik:** Affinity reduces `{1}{W}{B}` to `{W}{B}` with 1+ planeswalkers (never reduces colored pips); triggers once for 2+ attackers split across you and/or your planeswalkers; does not trigger for 1 attacker or when a 2nd attacker attacks a Battle; intervening-if fails if an attacker is removed from combat (still on battlefield) before resolution, and still resolves if an attacker dies/leaves the battlefield while on stack (CR 603.4 / 608.2h).
  - **Voja:** XMage `VojaJawsOfTheConclaveTest.java` (`test_NoElves`: 0 Elves -> 0 counters, still draws 1 for Voja; `test_2_Elves`: +2/+2 counters on Voja and both Elves, draws 1); Changeling counts as both Elf and Wolf; Elf/Wolf count evaluated at resolution (removing Voja or an Elf in response changes the resolution count); Ward `{3}` counters opponent's targeting spell unless `{3}` paid.
- **Test roots & focused commands (under shared locks + `alarm 290`):**
  - `managym/cards/tests/m.rs` (`--test m` filters `mkm::melek_`, `mkm::tomik_`, `mkm::voja_`, `m21::mangara_`)
  - `managym/cards/tests/catalog.rs` (`--test catalog`)
- **Deleted symbols:** None.

### Slice 2 — `mkm-cryptex` (local primitive + 1 card: Cryptex)
- **Engine + state changes:**
  - `managym/state/src/permanent.rs`: append `CounterKind::Unlock`.
  - `managym/state/src/card.rs`: `mana_collect_evidence`, fix `has_graveyard_exile_cost`, admit in `mana_parts`.
  - `managym/src/flow/decision.rs`: omit-zero `collect_evidence: u16` on `ManaUpfrontActivation`.
  - `managym/src/flow/mana.rs`, `mana/problem.rs`, `mana/coupled.rs`, `mana/matcher.rs`, `mana/profile.rs`: `EvidenceBudget`, `Obligation::CollectEvidence`, `ManaUpfront` interactive collect-evidence selection/exile/`Performs(CollectEvidence)` event, `PutCounters(This)` `mana_suffix_life_delta` + counter-aware coupling.
  - `managym/src/agent/record_vocabulary.rs`, `managym/src/agent/effect_execution.rs`, `managym/src/policy_input/` (verify `Unlock` and `ManaUpfront` collect-evidence projection).
- **Card:** `mkm.cryptex` (`8186a992-9065-4a7f-bb00-1c20e01e8fb6`).
- **Test roots & focused commands (under shared locks + `alarm 290`):**
  - `managym/cards/tests/m.rs` (`--test m` filter `mkm::cryptex_`)
  - `managym-engine --lib` (`flow::mana::`)
  - `managym/cards/tests/catalog.rs` + `observability.rs` (`--test catalog --test observability`)
- **Deleted symbols:** None.

### Slice 3 — `mkm-killer-among-us` (local primitive + 1 card: A Killer Among Us + final handoff checks)
- **Engine + state + consumer changes:**
  - `managym/state/src/card.rs`: `ValueChoiceKind::CreatureTypes(Vec<String>)` + catalog validation.
  - `managym/state/src/permanent.rs`: `ValueChoice::Secret { chooser, kind, value }` (zero size growth on `Permanent`).
  - `managym/state/src/ability.rs`: omit-false `secret: bool` on `Effect::ChooseValue` & `Effect::RememberChoice`; `PaymentCost::RevealChosen`.
  - `managym/src/flow/{decision,action,payment,play,resolution,proposed_event,presentation,search}.rs`: secret choice execution, `CostComponent::RevealChosen` (can_pay + reveal-before-sacrifice), stack revealed type, `determinize` resampling for non-sharing viewers.
  - `managym/src/possible_worlds.rs`: refuse unrevealed opponent `ValueChoice::Secret`.
  - `managym/src/agent/{ability_description,decision_memory,effect_execution,observation,observation_json,public_facts,record_vocabulary}.rs` + `managym/src/policy_input/`: strict privacy projection (`PermanentData.secret_choice_by`, chooser-only `chosen`, stack `chosen_creature_type`, redacted opponent `decision_memory`), both `card_frames` layouts.
  - `managym/src/experience.rs`, `protocol/experience-v1.schema.json`, `manabot/semantic/text_observation.py`, `academy/ui/src/lib/{types.ts,board/badges.ts}`.
- **Card:** `mkm.a_killer_among_us` (`79d577a8-53c0-4220-bc0e-70764d72d5fd`).
- **Test roots & focused commands (under shared locks + `alarm 290`):**
  - `managym/cards/tests/m.rs` (`--test m` filter `mkm::a_killer_among_us_`)
  - `managym-engine --lib` (`flow::`, `agent::observation`, `agent::decision_memory`, `policy_input::`, `possible_worlds::`, `record_vocabulary`, `effect_execution`, `state_edit`)
  - `managym/cards/tests/catalog.rs` + `observability.rs`
- **Deleted symbols:** None.
- **Final card-batch handoff checks (run after Slice 3 on final commit):**
  1. `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog` (from `managym/`, under locks).
  2. `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`.
  3. `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features` (under locks).
  4. Rebuild extension atomically under locks:
     `uv run --no-sync python scripts/build_managym_extension.py`
  5. Refresh printings and Scryfall card snapshot using local bulk file:
     ```sh
     uv run --no-sync python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
     uv run --no-sync python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
     ```
  6. Rust handoff checks (under locks + `alarm 290`):
     - `cargo test -p managym --test conformance_tests`
     - `cargo test -p managym-cards --lib printings::`
     - `cargo test -p managym-cards --test catalog`
     - `cargo test -p managym-cards --test observability`
     - `cargo test -p managym --test rules_tests oracle_rulings`
     - `cargo test -p managym --test rules_tests mechanic_rulings -- --nocapture`
     - `cargo test -p managym --test rules_tests cr_citations`
     - `cargo test -p managym-engine --lib state_edit`
     - `cargo test -p managym-cards --test m mkm::` (focused filters for all 5 new cards)
  7. Python handoff checks:
     - `uv run --no-sync python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
     - `uv run --no-project python scripts/rulings_census.py --set mkm`
     - `uv run --no-sync python scripts/judge_qa_census.py check`
     - `uv run --no-sync python scripts/public_api.py check`
     - `uv run --no-sync python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py tests/semantic/test_text_observation.py -k "label or every_observed_field or test_check_scryfall or test_card_coverage_audit" -q`
     - `uv run --no-sync python -m pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`
     - If `protocol/` or `academy/` changed: `uv run --no-sync python -m pytest tests/academy/test_academy_drift_gates.py -q` and `npm --prefix academy/ui run check && npm --prefix academy/ui run test`.
  8. Bounded seeded QA + changed-card ability coverage (`semantic_conformance coverage --cards ...`) under locks + `alarm 290`.

---

## Authoritative rulings plan

Live Scryfall rulings fetched for all 5 cards (2026-12-30). Note: hashes `6241b69a09d3` and `51513c97d58d` already exist in `managym/tests/fixtures/oracle_rulings/mkm.jsonl` and must reuse their exact existing `summary` strings to satisfy `oracle_rulings_ledger_is_valid`.

### `managym/tests/fixtures/oracle_rulings/mkm.jsonl` (7 rows to add)

| Card | Published | Hash | Status | Planned Rust Witness (`cards::mkm::*`) | Summary / Behavior |
|---|---|---|---|---|---|
| `mkm.a_killer_among_us` | `2024-02-02` | `eb9c8f1b9ccf` | `tested` | `cards::mkm::a_killer_among_us_secret_choice_is_private_until_revealed` | Each A Killer Among Us records a private creature-type choice hidden from opponents until revealed. |
| `mkm.a_killer_among_us` | `2024-02-02` | `75f0d34d8e2e` | `tested` | `cards::mkm::a_killer_among_us_multiple_copies_track_independent_secret_choices` | Multiple copies of A Killer Among Us each track their own independent secret creature-type choice. |
| `mkm.a_killer_among_us` | `2024-02-02` | `7ed68e8af502` | `tested` | `cards::mkm::a_killer_among_us_can_target_any_attacking_token_and_only_buffs_matching_type` | A Killer Among Us's activated ability can target any attacking creature token, but only buffs a token of the chosen type. |
| `mkm.a_killer_among_us` | `2024-02-02` | `f3750537d31e` | `tested` | `cards::mkm::a_killer_among_us_only_chooser_can_reveal_and_activate` | Only the player who secretly chose the creature type can pay the reveal cost; another controller cannot activate it. |
| `mkm.cryptex` | `2024-02-02` | `756f4fc00890` | `tested` | `cards::mkm::cryptex_mana_ability_does_not_use_the_stack` | Cryptex's first ability is a mana ability that resolves inline without using the stack. |
| `mkm.cryptex` | `2024-02-02` | `6241b69a09d3` | `tested` | `cards::mkm::cryptex_cannot_activate_without_enough_graveyard_mana_value` | `Collecting evidence requires enough cards to reach the required mana value without the casting spell.` *(exact existing summary)* |
| `mkm.cryptex` | `2024-02-02` | `51513c97d58d` | `tested` | `cards::mkm::cryptex_mana_ability_during_casting_cannot_be_interrupted` | `Opponents cannot remove graveyard cards during casting to prevent collection of evidence.` *(exact existing summary)* |

### `managym/tests/fixtures/oracle_rulings/mkm.none.txt` (3 cards to add)
- `mkm.melek_reforged_researcher` (0 rulings)
- `mkm.tomik_wielder_of_law` (0 rulings)
- `mkm.voja_jaws_of_the_conclave` (0 rulings)

### External scenario ledger (`managym/tests/fixtures/external_scenarios.jsonl`)
- Check whether `AKillerAmongUsTest.java` (4 tests) and `VojaJawsOfTheConclaveTest.java` (2 tests) should be linked once admitted, and verify `judge_qa_census.py check` for any newly in-scope Cranial Insertion Q&As.

---

## Stress shapes

Boards that can grow copies, choices, or solver work (for `card-perf`):

1. **Cryptex + large graveyard + multiple mana sources (mana solver & upfront selection):**
   - **Cards:** 2–4× `Cryptex` + 10–20 cards of varied mana values (`0, 1, 2, 3+`) in graveyard + a spell with `Collect evidence 6` (`Deadly Cover-Up`) or `Delve` (`Treasure Cruise`) + 6 lands.
   - **Step:** Priority / spell-casting mana payment (`PaymentModel::current`, `CoupledSearch::expand`, `mana_ability_actions_with`).
   - **Growth axis:** Graveyard size `G` × number of `Cryptex` copies `K` (coupled graveyard subset/MV-class branching and legal-action enumeration during `Decision::ManaUpfront` card selection).
2. **Multiple copies of `A Killer Among Us` + many attacking tokens (observation / policy input / determinization):**
   - **Cards:** 4× `A Killer Among Us` (each with independent `ValueChoice::Secret`) + 12+ attacking creature tokens (Human/Merfolk/Goblin + other tokens).
   - **Step:** Declare-blockers priority & `Game::determinize` / `PolicyInput` encoding from opponent viewer.
   - **Growth axis:** Number of unrevealed `A Killer Among Us` permanents `K` × attacking tokens `T` (target offer enumeration, viewer-relative privacy projection, and secret-choice resampling in `determinize`).
3. **Voja + wide Elf/Wolf board (batch counter placement & triggers):**
   - **Cards:** `Voja, Jaws of the Conclave` + 15× Elves + 5× Wolves + counter-watching triggers/replacements (`Doubling Season`).
   - **Step:** Declare attackers trigger resolution (`PutCounters` batch over `Each` creature you control).
   - **Growth axis:** Creature count `N` (simultaneous counter-placement batch size and layer-7c P/T recomputation).
4. **Melek + deep graveyard & storm turn (CDA & cast-history queries):**
   - **Cards:** `Melek, Reforged Researcher` + 25 instant/sorcery cards in graveyard + multiple instant/sorcery spells in hand.
   - **Step:** Priority spell-cost pricing and continuous layer evaluation across zone changes.
   - **Growth axis:** Graveyard size `G` (CDA `SetBasePt` evaluation on graveyard mutations) × instants/sorceries in hand (first-spell-of-turn cost modification checks).

## Pass 2 findings (Slice 2 Cryptex — recon only, no code committed)
- Slice 1 committed as 68f3b74db. Slice 2 not started in code; map below is for the next fresh window.
- Existing count-based analogue to copy: `ManaUpfrontActivation.graveyard_exile: u8` (`flow/decision.rs:91,119`), `ManaActivation.graveyard_exile` (`flow/mana.rs:1101,1140,5132,5544`), `LifeBudget.graveyard`/`exile()` (`mana.rs:739,3219-3229,3428,3562`), `problem.rs:393`, `matcher.rs:193,275,753`, `Obligation::Exile`, and execution in `mana.rs:8989` (a `select_cards` + exile effect pushed on the cost frame). Evidence needs the MV-aware variant of each.
- `state/src/card.rs:3079,3117,3125`: `has_graveyard_exile_cost` only matches `ExileFromGraveyard`; `mana_graveyard_exile` already excludes `PaymentCost::CollectEvidence(_)`. Cryptex currently falls to the stack, so add `mana_collect_evidence` and widen `has_graveyard_exile_cost` as planned.
- Simplest reversible first cut: execute the cost with a `select_cards` frame at `mana.rs:8989` (min total MV, any number) and give the solver a conservative-but-exact `EvidenceBudget` only for the uncoupled path; mark coupled boards (graveyard reservations) via `coupled.rs:619` reps.
- Next: implement per Slice 2 list, then `--test m mkm::cryptex_`, `flow::mana::` lib tests.

## Pass 3 routing (cross-engine blockers) — REJECTED in `card-review` pass 1
- Pass 3 marked `Cryptex` (`8186a992-...`) and `A Killer Among Us` (`79d577a8-...`) `blocked_on` in `.lf/scratch/batch.tsv` without an open Task and skipped Slice 1 handoff artifacts. Neither card requires a cross-engine refactor; both belong in this Task.

---

## Review targets (card-review pass 3 on `d457dadf4` — ALL MET; `advance`)

No new concepts added since pass 2 (`d457dadf4` fixed the two pass 2 targets after merging `36c428939`), so the concept review page was skipped per skill rule and all cross-consumer handoff gates were re-verified cleanly:

- **MET (pass 1 -> pass 2 -> pass 3):** 7 accidental collateral mana-pool edits in unrelated `mkm.rs` tests cleanly reverted (`10c5293ca`); `remove_from_combat` recheck failure added to `tomik_rechecks_attackers_when_the_trigger_resolves`.
- **MET (pass 2 -> pass 3, `d457dadf4`):** `tomik_ignores_attackers_at_a_battle_you_protect` (`managym/cards/tests/cards/mkm.rs:14608–14651`) now calls `set_counters(&mut s, siege, CounterKind::Defense, 3)` and asserts `combat.defender(ogres[0]) == Some(AttackTarget::Player(PlayerId(0)))` and `combat.defender(ogres[1]) == Some(AttackTarget::Permanent(siege_object))` before `settle(&mut s)`; passes non-vacuously.
- **MET (pass 2 -> pass 3, `d457dadf4`):** `Game::attack_target_is_player_or_planeswalker` (`managym/src/flow/combat_actions.rs:1246`) now cites `(CR 506.2)`; `cr_citations_are_valid` passes.
- **MET (pass 2 -> pass 3, `e765f2582` + `d457dadf4`):** Synced cleanly with `origin/main` (`36c428939`, incl. `6015fac80` Cryptex) and verified all local gates:
  - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`: pass
  - `cargo test -p managym-cards --test m -- mkm::melek_ mkm::tomik_ mkm::voja_ m21::mangara_ --test-threads 2`: 15/15 pass
  - `cargo test -p managym-cards --test catalog`: 68/68 pass
  - `cargo test -p managym-cards --lib printings::`: 4/4 pass
  - `cargo test -p managym --test rules_tests oracle_rulings`: 1/1 pass
  - `cargo test -p managym --test rules_tests mechanic_rulings -- --nocapture`: 2/2 pass
  - `cargo test -p managym --test rules_tests cr_citations`: 3/3 pass
  - `cargo test -p managym --test conformance_tests`: 6/6 pass
  - `cargo test -p managym-cards --test observability`: 123/123 pass
  - `cargo test -p managym-engine --lib state_edit`: 29/29 pass
  - `scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`: 3/3 Ready (Problems: None)
  - `scripts/rulings_census.py --set mkm`: 0 missing rulings, 0 missing zero-ruling cards, 0 stale rows
  - `scripts/judge_qa_census.py check`: 0 missing, 0 stale
  - `scripts/public_api.py check`: matches `tests/public_api.json`
  - Offline Scryfall snapshot check (`managym/cards/tests/cards/check_scryfall.py` against `managym/tests/fixtures/scryfall_cards/`): 7488/0 problems
  - Note for next step (`card-qa` / `land`): `managym/_managym.cpython-313-darwin.so` was built before the `36c428939` merge (it already includes Melek/Tomik/Voja, which did not change, but omits merged `main` cards like `mkm.cryptex` and the 34 LCI cards); rebuild via `scripts/build_managym_extension.py` under the shared locks if `card-qa` exercises Python bindings against post-merge `main`.

## Deferred findings (for `ship-review`)

- **Split cards tracked in dedicated `code`-graph Works:**
  - `Cryptex` (`8186a992-9065-4a7f-bb00-1c20e01e8fb6`): `f6d22a7b-c0c6-829e-b06e-08b56c667700`
  - `A Killer Among Us` (`79d577a8-53c0-4220-bc0e-70764d72d5fd`): `34552343-2751-8e1f-867d-55fe6c667700`
  Reference both Work IDs in the PR body.
- **Additional nice-to-have edge tests for Melek / Voja (non-blocking):** Voja resolution-time Elf/Wolf recount, Melek opponent-turn discount / ability-loss 0/0 CDA. Existing shared primitives (`Objects(Each)` resolution evaluation, `CastThisTurn`, layer-6 CDA loss) already have engine/catalog coverage.
- **Battle-attacker remembered in `Per::Batch` + `AtLeastAtPlayerAndPlaneswalkers` (separate outcome, small, pre-existing):** When 2+ creatures attack you/your planeswalkers and a 3rd attacks a Battle simultaneously (`triggers.rs:2631-2678`), `remembered` includes the Battle-attacker; if it dies while a player-attacker is removed from combat before resolution, `None => true` in `RememberedAttackersAtYou` (`statics.rs:3893`) could over-count it.
- **Worktree environment notes (deferred to CI):** `cargo-nextest` and `pytest` (`--extra dev`) are not installed in this checkout's `.venv`, so Python pytest handoff suites (`test_check_scryfall.py`, `test_card_coverage_audit.py`, `test_text_observation.py`, `test_input_readings.py`) and full workspace `cargo clippy --workspace --all-targets --all-features` are deferred to CI (`check_scryfall.py`, `coverage.py`, `rulings_census.py`, `judge_qa_census.py`, `public_api.py`, and all Rust handoff test binaries passed locally).

## Pass 4 (card-implement) status
- Done: planeswalker-defender helper unified (`Game::attack_target_is_player_or_planeswalker`, combat_actions.rs) — commit "Share one planeswalker-defender helper…"; Melek creature-first/earlier-instant + Voja Changeling tests (mkm.rs) — commit "Test Melek's discount…". `blocked_on` cleared in batch.tsv.
- Still open: Tomik remove_from_combat + Battle-defender tests; Voja resolution recount + Ward {3}; Melek opponent-turn + ability-loss; Slice 2 Cryptex (Decision::ManaUpfront, EvidenceBudget, Obligation::CollectEvidence, CounterKind::Unlock); Slice 3 A Killer Among Us; handoff checks (printings, census, .so rebuild, coverage report).
- Next pass: start Cryptex per Pass 2 recon map (mana.rs / problem.rs / matcher.rs / decision.rs analogues of graveyard_exile).

## Pass 5 (card-implement) status
- Done: `CounterKind::Unlock` appended (permanent.rs; ALL len 90); `cargo check -p managym-engine` clean. Commit "Add the unlock counter kind for Cryptex".
- Next: Cryptex engine work per Pass 2 recon map (state/card.rs mana_collect_evidence + has_graveyard_exile_cost widening; decision.rs ManaUpfrontActivation.collect_evidence omit-zero; mana.rs ManaActivation/Obligation/EvidenceBudget/pay_mana_upfront ~9148-9163; problem.rs:393; matcher.rs:193,275,753; coupled.rs:630). Do it in one fresh window, then `--test m mkm::cryptex_` and `flow::mana::`.

## Pass 6 (card-implement) status
- Committed: card.rs `mana_collect_evidence` + widened `has_graveyard_exile_cost` + mana_parts admits it (engine check clean; no card uses it yet, so solver/payment not yet wired).
- Next: decision.rs `collect_evidence` field (ManaUpfrontActivation::new), then mana.rs EvidenceBudget/Obligation/pay_mana_upfront, problem.rs/matcher.rs/coupled.rs, Cryptex def + tests.

## Pass 7 (card-implement) status
- Committed 78f747f28: `ManaUpfrontActivation.collect_evidence` (omit-zero, set from `mana_collect_evidence()`); the mana.rs shortcut (~8662) and `pay_mana_upfront` fast path (~9148) refuse it.
- Findings: (a) no select-until-total-MV effect exists for graveyard cards (`ExileStop::TotalManaValue` is library-only), so the interactive choice must reuse the spell machinery (`PaymentProgress` + `CostComponent::CollectEvidence`, payment.rs ~2431, `has_evidence`) resumed via a new `ReturnAction`, or add an Effect. (b) The solver models the graveyard as a count (`CostBudget.graveyard`, `Obligation::Exile(u32)`, `ManaActivation.graveyard_exile`; mana.rs 2870/3288/3497/3631/4482, problem.rs:393). Simplest sound shape: when building `ManaActivation` (~5200) compute k = fewest graveyard cards (highest MV first) reaching N, reuse the count path, and mark infeasible if the graveyard total MV < N.
- Remaining: payment path in `pay_mana_upfront`, k-card solver model, Cryptex def, 7 tests, 3 ruling rows, A Killer Among Us, handoff checks.

## Pass 9 (card-implement) status
- No code change (worktree clean at 78f747f28). Re-checked `pay_mana_upfront` (mana.rs ~9148-9200): the costs frame only pushes a count-based `select_cards` for `graveyard_exile`; `collect_evidence != 0` currently has no payment branch. `CostComponent::CollectEvidence` accumulates MV per exiled card (payment.rs ~2431) but is only driven by spell `PaymentProgress`.
- Pass 10 order: (1) Cryptex payment via new graveyard total-MV select effect or `ReturnAction` resume; (2) k-card solver count at `ManaActivation` build (~5200) + problem/matcher/coupled; (3) def + 7 tests + 3 ruling rows.
- Fallback: if Pass 10 lands no commit, set `blocked_on` for Cryptex in `.lf/scratch/batch.tsv` (solver/payment refactor, route to `code`) and build A Killer Among Us (independent) instead.

## Pass 10 (card-implement) — replan
- Plan assumption "no cross-engine refactors" broke. Both remaining cards need them: Cryptex (collect-evidence payment inside mana-ability upfront payment + k-card count in solver problem.rs/matcher.rs/coupled.rs; started edits: none, 78f747f28 only carries the cost) and A Killer Among Us (secret `ValueChoice::Secret`, `RevealChosen` cost, Observation/PolicyInput/text_observation/Academy/determinize/possible_worlds privacy). Marked `blocked_on` in batch.tsv for routing to `code`.
- Done: Melek, Tomik, Voja (Slice 1). Deferred handoff for them: Slice 1 test gaps (Changeling, ward), refresh_printings/refresh_card_fixture, rulings census, `.so` rebuild, `coverage.py report --batch`.

## Pass 11 (card-implement) — final
- Reverted Cryptex scaffolding (Unlock counter, collect_evidence); Cryptex f6d22a7b and A Killer Among Us 34552343 are dedicated code Works. batch.tsv = Melek/Tomik/Voja. Added Voja ward test; refreshed mkm printings (cn2/eoe snapshot drift discarded). Passed: mkm voja/melek/tomik, printings, rules_tests rulings/cr_citations, coverage report 3/3, rulings_census mkm, judge_qa_census, public_api, fmt. Deferred to CI: clippy workspace, pytest handoff suites.

## Compress handoff on 165e806cb

Test-only cut. Shared declare_ogres asserts each player, Ajani or Siege target before resolution for Mangara and Tomik. Voja's changeling case and Tomik's Siege case are now table rows. Melek survives the first Divination and is verified at 4/4. No production code changes. The prior mixed departed battle-attacker finding remains separate.

Checks on this tree (both native locks in order, sccache, one build job, bounded tests with two threads):
- Focused m target mkm::melek_, mkm::tomik_, mkm::voja_, m21::mangara_ passed 13/13. Four pre-existing unused imports outside the diff.
- Conformance 6, printings 4, catalog 68, observability 123, Oracle ledger 1, mechanic rulings 2, CR citations 3, state_edit 29 all passed.
- Rebuilt the post-sync CPython 3.13 extension atomically. Temporary uv --with dependencies supplied pytest and FastAPI. Scryfall and audit 88, text labels and observed fields 20, input readings 5 all passed.
- coverage.py report --batch .lf/scratch/batch.tsv 3/3 ready, no problems. MKM census 2026-12-30T22:00:32.781+00:00 covers 278 cards, 1071 tested / 0 ignored / 50 needs / 116 out of scope. No missing or stale rows in either census. Public API matches.
- rustfmt on edited files and git diff --check passed. Workspace linters left to CI. Separate Works remain Cryptex f6d22a7b-c0c6-829e-b06e-08b56c667700 and A Killer Among Us 34552343-2751-8e1f-867d-55fe6c667700.

## Card-perf — 165e806cb against Workspace base 36c428939

Scope follows batch.tsv. Stress shapes 1 and 2 require definitions absent here. Carry Cryptex into f6d22a7b-c0c6-829e-b06e-08b56c667700 and A Killer Among Us into 34552343-2751-8e1f-867d-55fe6c667700. Shapes 3 and 4 plus the changed planeswalker guard now have recipes in managym/examples/bench_states/mkm.rs. Only benchmark code changed during this step.

On mini-heart, built each revision with sccache and both native locks in order, CARGO_BUILD_JOBS=2 per card-perf, one command at a time. Base was git archive of managym and content. Used cargo build --release --manifest-path managym/Cargo.toml --example bench_steps --example bench_search (workspace default features, no benchmark instrumentation), then /usr/bin/time -l on each release example with the same 285 s alarm wrapper. One pair, base → branch. Timing is descriptive, paired Linux timing belongs to CI Engine Budget.

| default workload | retired instructions | local elapsed in benchmark | behavior |
| --- | --- | --- | --- |
| bench_steps | 26,363,150,461 → 26,361,123,072 (−0.008%) | 2.952251 → 2.917078 s | 512 games, 119452 steps, no caps, digest 143573614047661880 |
| bench_search | 286,567,720,569 → 286,425,399,642 (−0.050%) | total 37.705 → 36.657 s, worst 0.868 → 0.873 s | seeds 1–3 digests 315857608085864485, 4742163620004439216, 17561986124750677614 |

Compared all per-seed action counts and full BLAKE3 score digests as well. All matched. No evidence of an unrelated workload regression. Both new call sites are confined to the specific attack condition variants. The player path is still equality, and only a permanent defender can reach characteristics.

```sh
cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- mkm-voja mkm-melek mkm-tomik --sizes 4,8,16,20,32,64 --layers actions,step:attack,step:cast,step:resolve,characteristics
```

Median µs per operation from states-final.jsonl, digest 0b73cacba2fe3ed2230c21eb2291f4f03c6d70517acd36fff21fbc7284ea36ff.

| checkpoint | 4 | 8 | 16 | 20 | 32 | 64 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Voja attack | 17.58 | 15.62 | 16.62 | 18.12 | 19.29 | 26.29 |
| Voja resolution | 26.25 | 30.25 | 43.00 | 50.04 | 67.92 | 124.04 |
| Melek actions | 14.04 | 26.54 | 55.71 | 80.21 | 135.92 | 410.00 |
| Melek resolution | 31.21 | 47.75 | 81.79 | 98.04 | 163.88 | 396.46 |
| Melek actions after | 11.04 | 24.79 | 57.79 | 74.12 | 133.04 | 352.62 |
| Melek characteristics | 1.04 | 1.17 | 1.46 | 1.54 | 1.96 | 2.96 |
| Tomik last attack at Ajani | 19.08 | 20.42 | 28.75 | 34.25 | 53.08 | 173.54 |
| Tomik resolution | 15.50 | 17.25 | 18.88 | 19.96 | 23.25 | 34.50 |

Voja scales roughly linearly with N other creatures. N=20 has 15 Druids and 5 Ambush Wolves. The recipe checks all N+1 creatures have twice the Elf count in counters. The initial token setup also doubled the tokens, so use nontoken creatures. Melek grows N Divinations alongside 2N graveyard Opts, with 2UU for the discounted spell and another at full price. An extended run exposed trivial skipping past a landless opening turn at N=20. The recipes now reach the active main phase before adding mana. The table excludes those failed fixture attempts.

### Route optimize — scope for engine-measure

Recipes committed in 2e24d1b55. cargo fmt --all -- --check and git diff --check passed. A second sweep after restoring the recipe controls reproduced the digest, with 32 → 64 last-attack 52.25 → 167.83 µs and Melek priority 141.12 → 404.04 µs. No engine edits.

- Tomik. Substituting Mangara, the Diplomat on both revisions gives the same batch condition. At N=16/32/64 the last attack on Ajani cost 27.42/46.62/140.33 µs on base and 28.12/52.42/169.04 µs on head. Focus on the added planeswalker classification in combat_actions.rs and its repetition in triggers.rs. The batch threshold is invariant across candidates. Compute it once per relevant trigger, short-circuit at the threshold and retain every matching attacker in the batch. source_controller already looks up the current permanent before the helper looks it up again. Measure a single lookup checking controller and current planeswalker type. Preserve Battles, player attacks, changes of control and the separate intervening-if recheck. No CR type compression proposed.
- Pre-existing searches through permanent_defenders and remembered attack_targets are filed separately as Engine-performance Work 07711f4b-6eda-8a5a-9d98-09066c667700 (unstarted, saved locally). Linear sync retry blocked by the MTG team claim for loopflowstudio/manabot instead of manabot-community/manabot.
- Melek. On head with graveyard fixed at eight Opts, N=16/32/64 priority took 50.62/106.75/253.42 µs versus 55.71/135.92/410.00 with 2N Opts. After the first cast those series were 49.96/107.38/245.37 versus 57.79/133.04/352.62. Base control with Gray Ogre, 2N Opts and 4UU to retain two full-price casts took 4.46/10.62/26.08 µs before the cast. Isolate how often pricing each offered spell re-evaluates Melek's graveyard-dependent characteristics, including after the discount is spent. Check for repeated layer reads or rebuilds before changing code. Keep first-spell eligibility, CDA updates on zone changes and every legal cast. General priority enumeration already has Work 716851.

## Engine-measure — two slices for 2e24d1b55

Use these slices in place of the hypotheses above. Reused the card-perf pair and both large-board sweeps above. Only bench_states sources changed since 165e806cb. Rechecked the saved action counts, score hashes and digests against a fresh workspace-default release run at HEAD on mini-heart (both locks, sccache, CARGO_BUILD_JOBS=2). All match. Use the original unsampled instruction counts for comparison. The new runs used sample PID 4 1, so their elapsed times are excluded. Search sampling covers the opening seconds only.

In .lf/scratch/steps.sample, permanent_data accounts for 198 leaf samples and priority_actions 53. In search.sample, priority_actions has 72 and evaluate_board 54. Existing engine-performance Works acb5d1, 716851 and da4582 cover these paths. No global changes here. Voja resolution grew 1.83× for 2× the creatures at 32 → 64. No slice.

For attribution, .lf/scratch/probe.sh temporarily compiled the same recipes into a release example without the benchmark feature. Each trial forks the N=64 checkpoint and takes one ordinary Env::step with observations and trivial skipping enabled. The counts below are inclusive within the step, excluding fixture setup and the outer fork. The temporary example source was removed. Use bench_states for timings and digest comparisons.

### Engine-implement — advance

- d53253fe7 Melek skips speculative announcements for type-only CastThisTurn. No payable_announced_cost in the new 6,000-trial sample (301 Env::step samples), with the same step digest.
- c9a028d03 Tomik checks the threshold once and retains the ordered batch. Both large for_each_attack_match stacks combined now have 74 samples in the 12,000-trial sample, down from over 1,196, with the same step digest. General indexing stays in 07711f.

Debug reads_cast_move 3/3, mkm::melek_, mkm::tomik_, m21::mangara_ 12/12 and tdm::harmonize_reads_power_after_the_spell_leaves_the_graveyard 1/1 passed. cargo fmt --all -- --check and git diff --check passed. A first controller test directly changed Ajani and broke the controlled_sources debug assertion. The committed fixture uses apply_continuous and verifies the new controller before resolution. Existing mixed departed-attacker issue is still separate.

Same mini-heart and lock order, sccache, one debug job and two for release. opt-states.jsonl matches states-final.jsonl in every field except ms across all six sizes, including the digest and 66/67 actions. Median µs at 16/32/64:

| Checkpoint | Before | After |
| --- | --- | --- |
| Melek priority | 55.71/135.92/410.00 | 7.42/15.92/37.00 |
| Melek resolution | 81.79/163.88/396.46 | 29.12/43.12/74.17 |
| Melek after | 57.79/133.04/352.62 | 6.58/15.00/35.04 |
| Tomik last attack | 28.75/53.08/173.54 | 24.08/33.25/53.08 |
| Tomik resolution | 18.88/23.25/34.50 | 18.00/22.42/32.00 |
| Mangara last attack | 28.12/52.42/169.04 | 25.08/34.21/55.08 |

The first Mangara-only comparison mistakenly selected states-tomik.jsonl (Tomik), so the digest differed. Reproduced the actual states-control.jsonl pair with fixed eight Opts and Mangara in opt-pair.jsonl. All non-timing fields and digest match. Mangara resolution 18.46/22.63/32.58 µs. Temporary sources restored.

Uninstrumented release bench_steps 26,369,955,899 instructions, 3.085 s, bench_search 286,762,304,367 instructions, 36.553 s total and 0.873 s worst. Counts within 0.2% of both prior runs. Compared parsed JSON against base and head excluding timing fields (initial diff included total_overall_s). All action counts, score hashes, digests, steps and caps identical. No general speedup claimed. CI owns paired Linux timing.

### Engine-performance-review pass 1 — `iterate`

**What held (verified directly against logs, diffs, and semantics on `c9a028d03`):**
- **Honest default workloads:** Uninstrumented release `bench_steps` (`26,369,955,899` retired instructions vs base `26,363,150,461`, `+0.026%`, digest `143573614047661880`) and `bench_search` (`286,762,304,367` vs base `286,567,720,569`, `+0.068%`, all 3 seeds' action counts, digests, and BLAKE3 score digests identical) match base and pre-opt exactly across every non-timing field.
- **Behavior-identical `d53253fe7` (`cost_modification.rs`):** `Condition::CastThisTurn { spell, .. } => !spell.only_card_types()` is sound because `record_cast` runs only after payment (`CR 601.2i`), every recorded `cast.object` is a stack `ObjectId` (never a battlefield permanent), `only_card_types()` (`PredicateDomain::only(TYPES)`) excludes all `SourceRelation`s/colors/subtypes/PT, and `reads_cast_move` still checks `self.amount()` separately. Confirmed by `probe_spell_cost` debug assert and exact `bench_states` digest/action match.
  - `mkm-melek` N=64: `priority/actions` `410.00 -> 37.00 µs` (`11.08×`), `after/actions` `352.62 -> 35.04 µs` (`10.06×`), `resolution/step:resolve` `396.46 -> 74.17 µs` (`5.35×`), graveyard-size scaling gone (`37.00 µs` with 128 Opts vs `37.50 µs` with 8 Opts), `payable_announced_cost` 0 samples in `opt-mkm-melek.sample`.
- **Behavior-identical `c9a028d03` (`triggers.rs`, `combat_actions.rs`):** Moving `AttackSize::AtLeastAtPlayerAndPlaneswalkers(n)` out of the per-candidate filter with `.take(usize::from(n))` and fusing `lookup_current_permanent` + `live_permanent(id).controller == controller` + `characteristics(id).types.is_planeswalker()` is exact (`lookup_current_permanent` already guarantees live permanent and matches `source_controller` on live permanents).
  - `mkm-tomik` N=64: `last-attacker/step:attack` `173.54 -> 53.08 µs` (`3.27×`, `64/32` ratio `3.27× -> 1.60×`; Mangara control `169.04 -> 55.08 µs`, `2.55×` faster than base `140.33 µs`).

**Remaining easy, profile-proven headroom on touched `mkm-tomik` paths (slice for pass 2 `engine-implement`):**
In `opt-mkm-tomik.sample` (479 `Env::step` samples: 260 `Observation::try_new`, 217 `Game::step`), 32 of 217 `Game::step` samples (~15%, and 32 of 74 `for_each_attack_match` samples = 43%) are two unneeded O(N²) loops in files this branch already edits:
1. **`managym/src/flow/statics.rs:3885-3902` (`Condition::RememberedAttackersAtYou(at_least)`):** Directly edited by `cf0ff1` to call `attack_target_is_player_or_planeswalker`, but still runs `.filter(...).count(); count >= usize::from(*at_least)` across all `N` remembered attackers instead of short-circuiting with `.take(usize::from(*at_least))` (mirroring `triggers.rs:2636`). Accounts for **20 / 217 `Game::step` samples (~9.2%)** during `check_intervening_if` on `last-attacker/step:attack` AND runs a second time during `mkm-tomik/resolution/step:resolve` (driving `15.29 -> 32.00 µs` from N=4 to N=64).
2. **`managym/src/flow/triggers.rs:2639-2678` (`destination(id)` inside `matching`):** Calls `destination(id)` (O(N) scan of `permanent_defenders`) for every candidate `id` in `candidates` (O(N²)) even when `*attacked_kind == AttackedKind::Any` and `size` is neither `AloneAtDefender` nor `AtLeastAtDefender(_)`, so `target` is never read. Accounts for **12 / 217 `Game::step` samples (~5.5%)** in `for_each_attack_match` (`FnMut::call_mut` before `subject_matches_permanent`). Gate `destination(id)` lazily on needing `target` (and skip candidate iteration altogether when a candidate-independent `size` threshold such as `AtLeastAtPlayerAndPlaneswalkers` fails).

**Ruled out / left to existing global Works (do not chase in pass 2):**
- `mkm-voja`: linear (`64/32` = `1.33×` attack, `1.74×` resolve); no worthwhile headroom.
- `mkm-melek`: remaining `priority_actions` cost (`37.00 µs` vs Gray Ogre `26.08 µs` at N=64 = `+170 ns`/spell in hand) is general priority enumeration/pricing (`716851`).
- `Observation::try_new` / `permanent_data` (260 samples in `opt-mkm-tomik.sample`, 80 in `opt-mkm-melek.sample`) and `evaluate_board`: pre-existing global Works `acb5d1`, `716851`, `da4582`.
- General indexing of `permanent_defenders` / `attack_targets` for cases that genuinely must inspect all `N` targets (`AttackedKind::PlayerOrPlaneswalker`, `AloneAtDefender`, `AtLeastAtDefender`, or non-firing `RememberedAttackersAtYou`): remains in filed Work `07711f4b`.

**Verification for pass 2:** After applying both local fixes, re-run debug tests (`mkm::tomik_`, `m21::mangara_`, `mkm::voja_`, `mkm::melek_`, `reads_cast_move`, plus verify `RememberedAttackersAtYou` with 0, 1, and 2+ qualifying attackers including departed/removed/Battle/control-change), same-machine `bench_states` (`mkm-voja`, `mkm-melek`, `mkm-tomik` + Mangara control, checking both `last-attacker/step:attack` and `resolution/step:resolve` with exact digest match), `mkm-tomik` CPU sample, and uninstrumented release `bench_steps`/`bench_search` with retired instructions + exact digest match.

### Engine-implement pass 2 — advance
a287c2d52 bounds threshold checks and avoids unused targets while preserving all bindings. 26 focused debug tests, fmt and git diff --check passed. See pass2-results.md for mixed timing and paired 7.0% instruction win. General indexing and mixed departed-attacker semantics remain separate.

### Engine-performance-review pass 2 — `advance`

**What held (verified directly against `a287c2d52` diff, benchmark logs, JSONLs, and CPU profiles):**
- **Exact semantics and digests:** Line-by-line review of `managym/src/flow/statics.rs:3885-3904` (`.take(usize::from(*at_least))`) and `managym/src/flow/triggers.rs:2495-2705` (early `batch_matches || !attacked.includes(...)` return, lazy `destination(id)` gated on `!attacked_kind.is_any()` or per-defender `AttackSize`, `.take(usize::from(n))` on `MatchingAtLeast`/`AtLeastAtDefender`, `matches_kind` refactor in `AttacksUnblocked`) confirms behavior-identical execution. All non-timing fields match base/pre-opt/pass 1 across:
  - Uninstrumented release `bench_steps`: `26,329,442,626` retired instructions (`−0.13%` vs base `26,363,150,461`, `−0.15%` vs pass 1 `26,369,955,899`), `2.948 s` (base `2.952 s`), exact digest `143573614047661880` (`512` games, `119,452` steps, `0` capped).
  - Uninstrumented release `bench_search`: `286,673,657,299` retired instructions (`+0.037%` vs base `286,567,720,569`, `−0.031%` vs pass 1 `286,762,304,367`), `36.711 s` total / `0.871 s` worst (base `37.705 s` / `0.868 s`), all 3 seeds' action counts, digests, and BLAKE3 score digests identical.
  - `bench_states`: `pass2-states.jsonl` (133 rows, digest `0b73cacb…`), `pass2-pair.jsonl` (97 rows, digest `a0d2b884…`), and `pass2-isolated.jsonl` (31 rows, digest `109c70a4…`) match pre-opt and pass 1 exactly on every non-timing field.
  - Debug suite (`check2.sh`, `more2.sh`): 14 MKM/M21 tests (including new leading-Battle and both-attackers-removed cases), 3 `reads_cast_move`, 9 target/subject trigger tests (`Coveted Jewel`, `Trouble in Pairs`, `Yuriko`, `Spinneret`), `cargo fmt --all -- --check`, and `git diff --check`.
- **Both pass 1 targets eliminated in CPU profile and paired instruction count:**
  - Paired same-machine `/usr/bin/time -l` on 12,000 N=64 Tomik fork + `Env::step` trials (`pass2-cpu.log`, exact digest `d880b928…`): retired instructions `8,880,327,970 -> 8,257,841,078` (**−7.01%**), user CPU `0.71 s -> 0.65 s` (`−8.5%`).
  - `pass2-mkm-tomik.sample` vs `opt-mkm-tomik.sample`: `collect_occurrences` dropped from `74/217` (`34.1%`) to `61/297` (`20.5%`) of `Game::step`; `condition_holds_announced` (`RememberedAttackersAtYou`) dropped from `20/217` (`9.2%`) to `2/297` (`0.7%`) (`check_intervening_if` `24/217 -> 9/297`); `FnMut::call_mut` self-time (`destination(id)`) dropped from `12/217` (`5.5%`) to `3/297` (`1.0%`); `AtLeastAtPlayerAndPlaneswalkers` threshold check is `1/297` (`0.3%`).
- **Linear scaling across all touched large boards (combined branch total vs pre-opt):**
  - `mkm-melek` N=64: `priority/actions` `410.00 -> 37.00–38.17 µs` (`~11×`, graveyard scaling gone), `after/actions` `352.62 -> 35.04–36.46 µs` (`~10×`), `resolution/step:resolve` `396.46 -> 74.17–77.67 µs` (`~5.2×`).
  - `mkm-tomik` N=64: `last-attacker/step:attack` `173.54 -> 52.29 µs` isolated (`3.32×`, `64/32 = 1.55×`), `resolution/step:resolve` `34.50 -> 30.62 µs` isolated (`64/32 = 1.37×`). Mangara control N=64: `54.79 / 30.75 µs` (`2.56×` faster than base `140.33 µs`).
  - `mkm-voja` N=64: linear (`64/32` = `1.32×` attack, `1.72×` resolve).

**What didn't hold cleanly / caveats:**
- Combined `pass2-states.jsonl` wall-clock medians shifted +4–13% slower across *all* recipes including untouched Melek (`37.00 -> 38.17 µs`) and Voja (`16.50..26.08 -> 18.67..27.67 µs`; Tomik `53.08/32.00 -> 57.75/35.46 µs`), consistent with host contention on `mini-heart`. Isolated Tomik (`52.29/30.62 µs`), Mangara pair (`54.79/30.75 µs`), paired retired instructions (`−7.01%`), and CPU samples establish the real work reduction; no general throughput gain is claimed on default workloads, and paired Linux `Engine Budget` timing remains deferred to CI.

**Ruled out / no worthwhile local headroom left:**
- Remaining `pass2-mkm-tomik.sample` costs are either necessary O(N) trigger work (`subject_matches_permanent` 22/297) or pre-existing global engine paths outside this branch's scope: `Observation::try_new` / `permanent_data` (264/566 `Env::step`, Work `acb5d1`), `priority_actions` (29/297 `Game::step`, Work `716851`), `evaluate_board` (Work `da4582`), general `permanent_defenders`/`attack_targets` indexing (Work `07711f4b`), plus pre-existing N=64 declare-attackers overhead (`perform_turn_based_actions` 78/297, `remember_decklist` 47/297, `member_remembered` 22/297, `check_state_based_actions` 26/297, none of which are top hotspots in `steps.sample`/`search.sample`).
- Pre-existing mixed departed Battle-attacker edge case remains a separate deferred finding.
