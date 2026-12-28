# MKM 1 — Murders at Karlov Manor enchantments, artifacts, lands and planeswalkers (part 1 of 2, 24 cards)

## Review targets

Updated from `card-review` pass 5 (reviewed HEAD `8bdcf419b`; skipped concept-page rewrite — no new concept since pass 4, all cross-consumer checks pass).
All review targets are **met** — verdict: **`advance`**.

1. **O(1) ability-loss fast-path guard in `turn_up_mana_costs` (`managym/src/flow/action.rs:2159-2177`)** — **Met** (`8bdcf419b`).
   - Guards `self.fork_observed()` behind `self.characteristics(id).abilities_lost || self.layer_board().removes_abilities || self.effects_on(id).any(|effect| matches!(effect.modification, LoseAllAbilities | LoseNonManaAbilities | SetBasicLandType(_) | SetChosenBasicLandType))`, eliminating unconditional `Game` clones on ordinary boards with face-down morph/disguise permanents while remaining exact under every ability-loss interaction.
2. **Rebuild & cross-consumer verification on `8bdcf419b`** — **Met**.
   - Rebuilt `managym/_managym.cpython-313-darwin.so` under dual locks; `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` clean; `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features` exit 0 (0 warnings in `action.rs:21xx`); `cargo test -p managym-cards --test m concealed_weapon` 6/6, `cargo test -p managym-cards --test m mkm` 165/165, `cargo test -p managym-engine --lib face_down` 24/24; `scripts/public_api.py check` ok; `scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv` `Problems: None` (22 ready, 2 blocked: `Cryptex`, `A Killer Among Us`); `scripts/rulings_census.py --set mkm --set soi` 0 missing / 0 stale (183 tested, 0 ignored, 6 needs, 22 out-of-scope); `scripts/judge_qa_census.py check` 0 missing / 0 stale; `pytest tests/model/test_pinned_pilot.py tests/semantic/test_text_observation.py -q` 255 passed. (Prior `a45bed5c1` passes for untouched `catalog` 68/68, `soi` `magnifying_glass` 2/2, and `oracle_rulings` 1/1 also hold.)

## Deferred findings

For `ship-review` (below the `## Review targets` bar for this Task):

- **`PaymentCost::CollectEvidenceLinked(u16)` wire fold (0.5.0):** Fold into `PaymentCost::CollectEvidence { min_value, linked }` on the next minor bump (`0.5.0`) so `0.4.x` serialized tuple JSON (`{"CollectEvidence": N}`) stays patch-clean.
- **Disguise offer wording polish:** `face_down_label` in `managym/src/flow/action.rs:3521` currently renders `"Cast X face down for {3}"` for both Morph and Disguise. Optional follow-up: note `"(disguise, ward {2})"` in human offer text if desired; `PolicyInput` already distinguishes them via `StaticAbility::Disguise` on the card node.
- **Cross-engine blocked cards (2 of 24):** `Cryptex` (`8186a992-9065-4a7f-bb00-1c20e01e8fb6`, `mana-ability-collect-evidence-cost` — requires mana-solver extension across `flow/mana.rs`, `matcher.rs`, `coupled.rs`, `preview.rs`) and `A Killer Among Us` (`79d577a8-53c0-4220-bc0e-70764d72d5fd`, `secret-choice-reveal-payment` — requires `ObjectForm` secret-choice state/hash, viewer-redacted observation schema, `PaymentCost::RevealChosen`, and possible-world resampling). Keep `blocked_on` in `.lf/scratch/batch.tsv` and list both cards and dependencies in the PR body.

## Build, lock, and verification rules (carry across every pass)

- **Host & build cache**: `mini-heart`, `sccache`, one shared native build slot.
- **Shared locks (exact order, release between commands)**:
  `/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 <cmd>`
  Reversing lock order deadlocks concurrent checkouts. Never hold locks across unrelated commands.
- **Bounded native test execution (macOS lacks GNU `timeout`)**:
  Put `perl -e 'alarm 290; exec @ARGV' --` after the two `lockf` commands and `env CARGO_BUILD_JOBS=1`, immediately before the test binary. Pre-build with `cargo test --no-run` under the same locks if compilation needs a separate call. Batch focused filters on the same test binary into one bounded command and record the matched checks.
- **Python & Scryfall snapshot**:
  Use `uv run --no-sync` (after syncing `.venv`) and the rebuilt checkout extension. Use the verified local Scryfall snapshot `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"` (quoted) for `scripts/cards/refresh_printings.py` and `scripts/refresh_card_fixture.py`; fetch newer data only when a printing or ruling is absent.
- **Compatibility & hygiene**:
  Preserve `0.4.x` compatibility, both `card_frames` settings of the single graph policy input, exact legal offers, viewer privacy, forks, replay, and unaffected digests/receipts/Academy fixtures. Append new enum variants (`CounterKind`, `LeaveStack`, `TurnCount`, `StaticAbility`, `ValueChoiceKind`, `PaymentCost`) and omit default fields in serde/hash so unrelated cards and worlds stay byte-identical.
  Run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` after the last Rust edit before each push. When adding an enum variant or struct field used outside its crate, compile all targets with the CI clippy command (`cargo clippy --workspace --all-targets --all-features`) under the shared locks before the first push.
  Run `uv run --no-sync python scripts/judge_qa_census.py check` with the rebuilt extension before publishing.
  Keep seeded QA bounded (start with a few seeds per payment mode, timeout after lock acquisition) and use directed scenarios for behaviors random play misses. No additional tasks or workspaces.

## Baseline audit (reconciled on fresh `main` `0c046e794`)

- `mkm` is an authored set (not yet in `.lf/wave/coverage/targets.tsv`): currently 42 admitted / 42 tested (227 Arena paper MKM identities remaining). Limited closure (Step 6) does not apply to this part 1 of 2 batch.
- All 24 assigned Oracle IDs are absent from `managym/cards/data/*.json`, `managym/cards/src/printings/*.tsv`, and `.lf/wave/coverage/review.jsonl`.
- First-printing sets: 23 cards belong in `managym/cards/data/mkm.json` (tested in `managym/cards/tests/cards/mkm.rs`, root `--test m`); **Magnifying Glass** (`f2ce9e55-07c0-4f36-a59e-127693fc0f62`) was first printed in `soi` (`soi.258`, `f7a708d5-f757-4fcf-a167-5b5920c6adeb`) and belongs in `managym/cards/data/soi.json` (tested in `managym/cards/tests/cards/soi.rs`, root `--test s_z`).
- Token audit: `token.human`, `token.merfolk_1_1_u`, `token.goblin_1_1_r`, `token.clue`, `token.thopter_1_1_c_flying`, and `token.dog_1_1_w` already exist in `managym/cards/data/tokens.json`. One new token is required: `token.detective_2_2_wu` (`30a109aa-99d4-4cfe-a9b1-1b40db5b7885`, `tmkm.10`, 2/2 white and blue Detective creature token) for **Chalk Outline**.
- Zero cards require a cross-engine refactor; all 24 are scheduled across 6 slices in `.lf/scratch/batch.tsv` (17 pure compositions first, followed by 5 isolated local primitives unlocking the remaining 7 cards).

---

## Shared mechanisms

### 1. Counters & turn-scoped artifact sacrifice count (`CounterKind::{Bloodstain, Unlock, Impostor}`, `TurnCount::ArtifactsSacrificed`)

- **CR rule & noun**: CR 122.1 (counters with no intrinsic rules meaning, counted by cards); CR 701.21a & 608.2h (sacrificing an artifact permanent, judged by last known information as it leaves the battlefield).
- **External precedent**:
  - **Phase**: counters are generic named counters (`CounterType::Named`); turn-scoped action/sacrifice history records permanent types on departure.
  - **Forge**: `forge-gui/res/cardsfolder/{b/blood_spatter_analysis,c/cryptex,i/illicit_masquerade}.txt` use `BLOODSTAIN`, `UNLOCK`, `IMPOSTOR`; `Detective's Satchel` queries turn-scoped sacrificed artifact history.
  - **XMage**: `CounterType.BLOODSTAIN`, `CounterType.UNLOCK`, `CounterType.IMPOSTOR` (`Cryptex.java` L26, `SourceHasCounterCondition`); `ArtifactsSacrificedThisTurnWatcher` tracks LKI artifact sacrifices per player per turn.
- **Single owner**:
  - `CounterKind` in `managym/state/src/permanent.rs` (append `Bloodstain`, `Unlock`, `Impostor` to preserve all existing ordinals and learning-token indices).
  - `TurnCount::ArtifactsSacrificed` in `managym/state/src/ability.rs`, stored as `artifacts_sacrificed: u16` (omit-zero serde) on `PlayerTurnHistory` in `managym/src/flow/turn.rs`, incremented in `managym/src/flow/proposed_event.rs` right beside `foods_sacrificed` using LKI `types.is_artifact()` (so Artifact Lands like `Scene of the Crime`, Artifact Creatures, Clue tokens, and Food tokens all increment it).
- **Managym choice**: Mirrors `TurnCount::FoodsSacrificed` exactly (1-byte enum variant + `u16` counter on `PlayerTurnHistory` + `PlayerHistoryFact::ArtifactsSacrificed` in `history_reads.rs` and `runtime_facts.rs`), keeping fork/hash cost O(1) and zero-cost when 0 (`skip_serializing_if = "is_zero"`).
- **Consumer projection**:
  - `Observation` (`PermanentData.counters` sparse map; `PlayerTurnHistory.artifacts_sacrificed` omit-zero field, checked in `export_experience_protocol`).
  - `PolicyInput` (`runtime_facts.rs` `count!(ArtifactsSacrificed)`, `record_vocabulary.rs` witnesses for all 3 counters + `TurnCount::ArtifactsSacrificed`).
  - `text_observation` & `ability_description.rs` ("you sacrificed an artifact this turn" / "the number of artifacts sacrificed this turn").
  - `Academy` (renders sparse counters and ability text automatically).
- **Rust test scenarios**:
  - `Blood Spatter Analysis`: 5th bloodstain counter added externally (e.g. proliferate) does NOT immediately sacrifice it; batched multi-creature death adds only 1 counter; sacrificing via its trigger fires reflexive trigger choosing target on stack; sacrificing for another reason does not trigger reflexive return.
  - `Detective's Satchel`: activating fails before sacrificing an artifact, succeeds after sacrificing a Clue token or Artifact Land (`Scene of the Crime`), resets at end of turn, and LKI artifact status (animated artifact / non-artifact turned artifact) governs whether it counts.
  - `Illicit Masquerade`: impostor counter placed by another copy still triggers; `OtherThanTriggering` prevents targeting the dying creature itself; dying creature leaving graveyard before resolution still returns the other target; token with impostor counter dies and still allows returning up to one other target creature card.

### 2. Disguise (`StaticAbility::Disguise`, CR 702.168)

- **CR rule & noun**: CR 702.168 (Disguise — static ability functioning in any zone from which you could cast the card; face-down cast for `{3}` as a 2/2 colorless creature with ward `{2}`, no name, no subtypes, no mana cost; turn face up special action under CR 116.2b / 702.168e).
- **External precedent**:
  - **Phase**: `crates/engine/src/game/casting.rs` L4121–4128, L22243–22293 (`CastingVariant::FaceDown`, `FaceDownCause::Disguise` attaches ward `{2}` vs Morph's plain 2/2, `spell_is_cast_face_down`, works from any castable zone including top of library).
  - **Forge**: `forge-gui/res/cardsfolder/c/concealed_weapon.txt` (`K:Disguise:2 R`, `T:Mode$ TurnFaceUp | ValidCard$ Card.Self`).
  - **XMage**: `Mage/src/main/java/mage/abilities/keyword/DisguiseAbility.java` (CR 702.168a–d) and `Mage.Tests/src/test/java/org/mage/test/cards/abilities/keywords/DisguiseTest.java` (`test_NormalPlay_ClientData_CostRulesVisible`, `testCostReduction` with face-down cost reducers, ward `{2}` trigger while face down, hidden disguise cost from opponent).
- **Single owner**:
  - Append `StaticAbility::Disguise(ManaCost)` in `managym/state/src/card.rs` alongside `StaticAbility::Morph(ManaCost)`.
  - Distinguish face-down cast characteristics via `SpellProfile` / `PrintedCharacteristics::cloaked()` (2/2 colorless creature with ward `{2}` — ALREADY defined in `card.rs:6661` and hashed via `object.is_cloaked()` in `hash.rs:475`!). Specifically, either add `SpellProfile::Disguise` (or let `inset_definition(SpellProfile::FaceDown)` return `Self::cloaked()` for Disguise and `Self::face_down()` for Morph; if a card ever has both Morph and Disguise, a distinct `SpellProfile::Disguise` avoids conflating two distinct CR alternative-cost profiles under one enum variant!). Check `SpellProfile` serialization (`0.4.x` compatibility: appending a variant preserves existing discriminants 0..=5).
  - `turn_up_mana_costs` in `managym/src/flow/action.rs` reads `printing.disguise()` alongside `printing.morph()` and **must verify CR 702.168e / 702.37e ability loss**: if a layer-6 effect removes all abilities from the permanent (e.g., `Dress Down` / `Humility`), its face-up version would have no Morph/Disguise ability, so it cannot be turned face up via Morph or Disguise (still allowing manifested/cloaked creature mana-cost turn-up per CR 701.40b/701.58b).
- **Managym choice**: Reuse `PrintedCharacteristics::cloaked()` for the face-down 2/2 with ward `{2}` (zero new static allocations, `object.is_cloaked()` already drives `hash.rs` and ward `{2}` trigger lowering), append `StaticAbility::Disguise(ManaCost)` and `SpellProfile::Disguise` (or check whether any card needs separate `Morph` + `Disguise` choice — `SpellProfile::Disguise` is cleaner and keeps Morph/Disguise unambiguously distinct in offers, `PolicyInput`, and `DecisionContext`!).
- **Consumer projection**:
  - `Observation`: face-down spell on stack and face-down permanent on battlefield show 2/2 colorless creature with `ward {2}` to opponent (hiding `Concealed Weapon`'s real printing, name, mana cost, and disguise cost); controller sees real printing + `TurnFaceUp` special action.
  - `PolicyInput`: `SpellProfile::Disguise` offer token + face-down ward `{2}` static on battlefield; `record_vocabulary.rs` updated.
  - `text_observation` & `Academy`: spell cast option labeled `"cast face down (disguise)"`, permanent shows `2/2 Creature (Ward {2})` to opponent and real card + turn-up action to controller.
  - `known_decklist` / `selection_sampling`: mirror `bears_morph` in `selection_sampling.rs:280,1375,1612` (`card.morph().is_some() || card.disguise().is_some()`).
- **Rust test scenarios**:
  - Cast `Concealed Weapon` face down for `{3}` -> on stack it is a 2/2 colorless creature spell with MV 0, no name, no mana cost, hidden from opponent; enters battlefield as 2/2 colorless creature with ward `{2}`; opponent targeting it triggers ward `{2}` (XMage `DisguiseTest`).
  - Turn face up for `{2}{R}` as a special action (no stack, cannot be responded to, keeps tap state and attachments, does not trigger ETB); triggers `When this Equipment is turned face up, attach it to target creature you control` (free attachment at instant speed; illegal target leaves it unattached; turning face up with zero creatures controlled is legal).
  - Ability loss (`Dress Down` / `Imprisoned in the Moon`) prevents turning a disguised permanent face up (CR 702.168e, Ruling `5208004a2c18`).
  - Interaction with `Assemble the Players` (Ruling `44f6be6c784a`): a card with Disguise (and printed power > 2 or noncreature like `Concealed Weapon`) on top of library CAN be cast face down for `{3}` as a 2/2 creature via `Assemble the Players`.

### 3. Linked `CollectEvidence` exile cost & `LeaveStack::BottomOfLibraryInsteadOfGraveyard` (CR 607.2a, 614.1a, 701.59a)

- **CR rule & noun**: CR 607.2a (linked abilities where an activated ability's cost exiles cards and a triggered ability refers to "cards exiled with it"); CR 614.1a (replacement effect putting a cast spell on the bottom of its owner's library instead of a graveyard).
- **External precedent**:
  - **Phase**: `crates/engine/src/game/effects/collect_evidence.rs` L268–344 (`move_evidence_costs` tracks source ID for activated ability `Kylox's Voltstrider` and resumes via `finish_activated_ability_at_payment_boundary`).
  - **Forge**: `forge-gui/res/cardsfolder/k/kyloxs_voltstrider.txt` uses `Cost$ CollectEvidence<6>` + `Valid$ Card.ExiledWithSource` + `StaticReplace: Event$ Moved | Origin$ Stack | Destination$ Graveyard | ReplaceWith$ MoveLibrary | LibraryPosition$ -1`.
  - **XMage**: `CollectEvidenceCost.java` L28–39 (`boolean withSource` exiles into `CardUtil.getExileZoneId(game, source)`); `KyloxsVoltstrider.java` L48–158 (`new CollectEvidenceCost(6, true)` + `KyloxsVoltstriderReplacementEffect` moving spell to bottom of owner's library instead of graveyard).
- **Single owner**:
  - `PaymentCost`: add omit-default linked flag or `PaymentCost::CollectEvidenceLinked(u16)` (check serde backwards compatibility: `PaymentCost::CollectEvidence(u16)` is a tuple variant in `0.4.x` JSON! Adding `PaymentCost::CollectEvidenceLinked(u16)` — or custom serde — preserves `{"CollectEvidence": 6}` 100% untouched!). Even cleaner: `CostComponent::CollectEvidence { min_value: u16, value: u16, linked: bool }` (with `#[serde(default, skip_serializing_if = "Not::not")]`) routes exiled cards to `Toward::LinkedExile` when `linked` is true, and committing an activated ability's `PaymentReceipt` pushes `ExileLink`s for each `How::Exiled` + `Toward::LinkedExile` **arrival** `ObjectId` in Exile linked to the activating source permanent!
  - `LeaveStack::BottomOfLibraryInsteadOfGraveyard` appended to `LeaveStack` in `managym/state/src/permission.rs`, handled in `managym/src/flow/proposed_event.rs:5225` right beside `LeaveStack::ExileInsteadOfGraveyard` (moving to `ZoneType::Library` bottom for the card's owner whenever a spell would move from the stack to a graveyard — whether resolving OR countered!).
- **Managym choice**: Single `LeaveStack` enum owns all stack-departure replacements (`Normal`, `Exile`, `ExileInsteadOfGraveyard`, `BottomOfLibraryInsteadOfGraveyard`), and `ExileLink` owns all linked-exile sets (`CastFrom::ExiledWithSource` already reads `state.exile_links`!). Zero new runtime collections; zero impact on unaffected cards.
- **Consumer projection**:
  - `Observation` (`StackSpellData` / `PlayGrant` / `ExileLink` relations already exposed).
  - `PolicyInput` (`policy_input/mod.rs:570`, `choices.rs:602,3011` emit `LeaveStack::BottomOfLibraryInsteadOfGraveyard` token; `record_vocabulary.rs` updated).
  - `text_observation`, `ability_description.rs`, `execution_note.rs`, `Academy` ("put on the bottom of its owner's library instead of a graveyard").
- **Rust test scenarios**:
  - `Kylox's Voltstrider`: activate `Collect evidence 6` to animate -> exiled instant/sorcery cards link to this Voltstrider instance; attack -> attack trigger offers `MayCast` for exiled instant/sorcery (paying its mana cost, ignoring sorcery timing per Ruling `9a19a1ee7081`); cast spell resolves -> goes to bottom of owner's library instead of graveyard; cast spell is countered -> ALSO goes to bottom of owner's library instead of graveyard; cast spell exiled by another replacement (e.g. `No More Lies` / `Rest in Peace`) -> affected player chooses replacement order (CR 616.1); second Voltstrider or flickered Voltstrider has its own empty linked exile set; non-instant/sorcery exiled as evidence is not offered.

### 4. Inline `CollectEvidence` mana ability cost (CR 605.1a, 605.3b, 701.59a)

- **CR rule & noun**: CR 605.1a (activated mana ability: could add mana, doesn't require a target, not a loyalty ability); CR 605.3b (resolves immediately without using the stack, cannot be responded to); CR 701.59a–b (collect evidence N: exile cards from graveyard with total mana value >= N).
- **External precedent**:
  - **Phase**: `crates/engine/src/game/effects/collect_evidence.rs` L107–126, L394–405, L626–713 (`begin_cost_payment_for_mana_ability`, `CollectEvidenceResume::ManaAbility { pending_mana_ability }` — explicitly built for Cryptex!).
  - **Forge**: `forge-gui/res/cardsfolder/c/cryptex.txt` (`A:AB$ Mana | Cost$ T CollectEvidence<3> | Produced$ Any | SubAbility$ DBPutCounter`) + `CostCollectEvidence.java`.
  - **XMage**: `Cryptex.java` L31–35 (`AnyColorManaAbility` + `CollectEvidenceCost(3)` + `AddCountersSourceEffect(UNLOCK)`).
- **Single owner**:
  - `ActivatedAbilityDefinition::mana_collect_evidence(&self) -> Option<u16>` in `managym/state/src/card.rs`; update `mana_parts()` (fix existing bug where `CollectEvidence` was silently ignored by `has_graveyard_exile_cost()`) and `mana_tap_needs_decision_with_suffix()`.
  - `ManaUpfrontActivation.collect_evidence: u16` (omit-zero serde) in `managym/src/flow/decision.rs` and `ManaActivation.collect_evidence: u16` in `managym/src/flow/mana.rs`.
  - Execution in `managym/src/flow/mana.rs` (`commit_mana_upfront`, lines ~9509): runs `PaymentProgress` with `CostComponent::CollectEvidence { min_value, value: 0, linked: false }` off the stack (inside `FrameCompletion::ManaOutput`), then `complete_mana_output` adds the chosen color and runs `mana_suffix` (`PutCounters(This, Unlock, 1)`), never creating a stack object or yielding priority!
  - Solver integration (`mana.rs`, `mana/matcher.rs`, `mana/coupled.rs`): in `matcher.rs`, any ability with `collect_evidence > 0` sets `supply.incomplete = true` so the scalar fast-path never mis-models MV thresholds. When `collect_evidence > 0` is present on board, `can_pay_with_mana_abilities` / `coupled.rs` checks exact available graveyard MV (accounting for `reserved_graveyard` from Delve / Escape / CollectEvidence spells, and exact subset partitioning when multiple `collect_evidence` / `graveyard_exile` sources compete); zero overhead when no `collect_evidence` mana source is on board!
- **Managym choice**: Follows Phase's exact `ManaAbility` resume pattern inside managym's existing `ManaUpfrontActivation` -> `FrameCompletion::ManaOutput` pipeline, keeping `Cryptex` 100% CR 605.3b compliant (no stack, usable inside spell/ability payment windows AND during priority, cannot be Stifled/responded to).
- **Consumer projection**:
  - Uses existing `Decision::Payment` (`CostComponent::CollectEvidence`) and `Decision::ManaUpfront` surfaces across `Observation`, `PolicyInput`, `text_observation`, and `Academy` with no schema changes.
- **Rust test scenarios**:
  - `Cryptex`: activate `{T}, Collect evidence 3` with priority -> chooses graveyard cards totaling MV >= 3 (cannot finish below 3, can overpay e.g. MV 4), resolves immediately without using stack (no opponent priority window / cannot respond), adds chosen color + 1 unlock counter (Ruling `756f4fc00890`).
  - Activate `Cryptex` **inside a spell's mana payment window** (both manual payment and coupled check) to pay for a spell; opponent cannot exile graveyard cards in response (Ruling `51513c97d58d`); cannot activate if graveyard MV < 3 (Ruling `6241b69a09d3`).
  - Coupled edge case: two `Cryptex`es with graveyard `[MV 2, MV 2, MV 2]` (total MV 6, but first takes 2+2=4 leaving 2 < 3 -> only 1 can pay!) vs `[MV 1, MV 2, MV 3]` (both can pay!); `Cryptex` + a `CollectEvidence` or `Delve` spell shares the graveyard pool without double-counting cards.
  - Second ability: blocked at 4 unlock counters, legal at 5+ unlock counters, sacrifices Cryptex to surveil 3 then draw 3.

### 5. Secret choice on a permanent & chooser-only reveal cost (`A Killer Among Us`, CR 608.2d, 701.16a)

- **CR rule & noun**: CR 608.2d (secretly choosing from a stated set of options as an ability resolves); CR 701.16a (revealing the chosen value as an activation cost — only the player who made the secret choice can pay it).
- **External precedent**:
  - **Phase**: no precedent for permanent-level secret creature-type choice (only `ChooseSecretAgendaNames` for Conspiracies in command zone).
  - **Forge**: `forge-gui/res/cardsfolder/a/a_killer_among_us.txt` (`DB$ ChooseType | ValidTypes$ Human,Merfolk,Goblin | Secretly$ True`, `Cost$ Sac<1/CARDNAME> RevealChosen<Type/creature type>`) and `forge-game/src/main/java/forge/game/cost/CostRevealChosen.java` L58–60 (`source.hasChosenType() && chooser.equals(activator)`).
  - **XMage**: `AKillerAmongUs.java` L83–246 (`ChooseHumanMerfolkOrGoblinEffect` stores secret type + `SECRET_OWNER` keyed by `(sourceId, zoneChangeCounter)`) and `AKillerAmongUsTest.java` (`test_TargetChosenCreatureType`, `test_TargetNotChosenCreatureType`, `test_CopyTrigger_TargetLastChosenCreatureType`, `test_CopyTrigger_TargetNotLastChosenCreatureType`).
- **Single owner**:
  - `ValueChoiceKind::CreatureTypes(Vec<String>)` appended in `managym/state/src/card.rs` (generalizes fixed creature-type subsets cleanly without disturbing `LorwynCreatureType`).
  - `Effect::ChooseValue` in `managym/state/src/ability.rs`: omit-default `secret: bool` (so existing `ChooseValue` JSON/tokens stay byte-identical).
  - `ObjectForm` in `managym/state/src/game_object.rs`: optional `secret: Option<SecretChoiceMeta>` (`chooser: PlayerId`, `domain: ValueChoiceKind`, omitted from serde/hash when `None`; since `ObjectForm` is `Option<Box<ObjectForm>>`, ordinary `Object`s pay 0 bytes). `Effect::RememberChoice { on: ObjectSelector::This }` stores both the `ValueChoice` and `secret` metadata when inside a secret `ChooseValue` (and overwrites any prior choice if the ETB trigger is copied, matching XMage `test_CopyTrigger_TargetLastChosenCreatureType`!).
  - `PaymentCost::RevealChosen` appended in `managym/state/src/ability.rs`: legal iff the activating source permanent has a secret choice whose `chooser == activator` (CR 701.16a & Ruling `f3750537d31e`); paying reveals the chosen value publicly (recording a public reveal event and passing `chosen_value` onto the activated stack ability so the resolving `If` reads it after the enchantment is sacrificed!).
- **Managym choice**: Keep the secret choice on `ObjectForm` (same owner as public `ValueChoice`, zero bytes on ordinary objects, zero `MATCH_STATE_HASH_VERSION` churn when absent). Gate all viewer projections on `game.shares_information(viewer, chooser)`.
- **Consumer projection**:
  - `Observation`: `PermanentData.chosen` is `Some(...)` ONLY when `viewer` has permission (`shares_information(viewer, chooser)`), else `None`; omit-default `has_secret_choice: bool` on `PermanentData` (checked in `export_experience_protocol`) lets the opponent see that an unrevealed secret choice exists without revealing its value.
  - `PolicyInput`: emits `perm.chosen` program tokens to chooser and an opaque `SecretChoice` token to opponent; `record_vocabulary.rs` updated.
  - `text_observation`: shows `"chosen Human (secret)"` to chooser and `"secret choice"` to opponent.
  - `Academy` (`academy/ui/src/lib/board/badges.ts` / `Inspect.svelte`): renders `"secret choice"` badge when `has_secret_choice && !chosen`, and normal chosen label for chooser.
  - `DecisionMemory` & `recent_events`: never expose the chosen creature type to the opponent when chosen; publish the revealed type when `PaymentCost::RevealChosen` is paid.
  - `known_decklist` / `possible_worlds` (`selection_sampling.rs`): during opponent-viewer world materialization, resample each unrevealed opponent `ObjectForm.secret` uniformly over its `domain` (`[Human, Merfolk, Goblin]`), ensuring search rollouts from the opponent's perspective cannot peek at the secret choice!
- **Rust test scenarios**:
  - ETB creates 1/1 white Human, 1/1 blue Merfolk, 1/1 red Goblin and secretly chooses one of the three.
  - Viewer privacy: chooser's `Observation`, `PolicyInput`, `text_observation` see the chosen type; opponent's `Observation`, `PolicyInput`, `text_observation`, `recent_events`, and `DecisionMemory` redact it (only showing an unrevealed secret choice).
  - Possible-world sampling from opponent's viewpoint resamples the secret choice across `{Human, Merfolk, Goblin}` without leaking the ground truth.
  - Activated ability targeting an attacking token of the chosen type puts three +1/+1 counters on it and grants deathtouch until EOT (works on ANY attacking creature token of that type, not just the 3 created tokens — Ruling `7ed68e8af502`).
  - Targeting an attacking token of a DIFFERENT type is legal, sacrifices A Killer Among Us, reveals the chosen type, and does nothing (Ruling `7ed68e8af502`, XMage `test_TargetNotChosenCreatureType`).
  - Control change: if opponent gains control of A Killer Among Us, opponent CANNOT activate its last ability (Ruling `f3750537d31e`, Forge `CostRevealChosen`).
  - Multiple copies each track independent secret choices (Ruling `75f0d34d8e2e`).
  - Copied ETB trigger overwrites the secret choice with the last chosen type (XMage `test_CopyTrigger_TargetLastChosenCreatureType`).

---

## Slices

### `slice-1-compositions` (17 cards — pure compositions + `token.detective_2_2_wu`)

- **New token** (`managym/cards/data/tokens.json`):
  - `token.detective_2_2_wu` (`30a109aa-99d4-4cfe-a9b1-1b40db5b7885`, 2/2 white and blue Detective creature token).
- **Cards** (16 in `managym/cards/data/mkm.json`, 1 in `managym/cards/data/soi.json`):
  1. `mkm.assemble_the_players` (`f5bcb21a-8559-4791-8cd0-482e7b8dcfd2`, `mkm.3`) — `LookAtLibraryTop` + `PlayPermission(LibraryTop, OnceEachTurn, Creature + max_power: 2)`.
     - *XMage/Forge scenarios*: normal creature MV/power <= 2 castable once per turn from top; power 3 creature not castable; Morph creature with printed power > 2 castable face down for `{3}` from top (XMage `AssembleThePlayersTest::testNormalAndMorph`, Ruling `44f6be6c784a`); land creature (`Dryad Arbor`) not playable (Ruling `2ed6acdd5534`); flicker / second copy grants fresh once-per-turn permission (Ruling `b09240c3010f`); new top card stays hidden while casting the top card (Ruling `d286db460675`).
  2. `mkm.candlestick` (`5aeae6fb-3834-4891-924e-3d1fb3e19e09`, `mkm.43`) — Clue Equipment `+1/+1`, grants attack trigger `Surveil 2`, `{2}, Sac: Draw`, `Equip {2}`.
  3. `mkm.chalk_outline` (`b3ff56c1-4153-4e15-9ac6-06d93fa2ae50`, `mkm.157`) — `LeavesGraveyard(You, Creature, Batch)` -> create `token.detective_2_2_wu` + `Investigate`.
     - *Scenarios*: multiple creature cards leaving graveyard simultaneously trigger only once (Ruling `6b2295d2dd47`); noncreature card leaving graveyard does not trigger; Clue token sacrifice and Clue artifact (`Wrench`) interactions.
  4. `mkm.connecting_the_dots` (`8e02731a-8698-4b41-99c3-f0a19fc31430`, `mkm.118`) — `Attacks(Creature you control)` -> `Move(LibraryTop(1), Exile, face_down: true, linked: WithSource)` (no look-at); `{1}{R}, DiscardHand, Sac This: Move(ExiledWithSource, Hand)`.
     - *Scenarios*: neither player can look at exiled cards; discarding an empty hand is legal (Ruling `3a941c527ad8`); two copies track separate exiled sets (Ruling `267434ad4d71`); leaving & returning breaks link and cards stay face down forever (Ruling `119f063b54a2`).
  5. `mkm.expedited_inheritance` (`b65209da-cf48-4d37-b045-7d181070fd05`, `mkm.123`) — `IsDealtDamage(Creature)` -> `ForPlayer(TriggeringController, May(Move(LibraryTop(TriggeringAmount), Exile) + GrantPlay(Moved, ThroughYourNextTurn, play_lands: true)))`.
     - *XMage/Forge scenarios*: opponent's creature dealt damage on your turn -> opponent may exile N cards and play them through end of THEIR next turn (XMage `ExpeditedInheritanceTest::test_OpponentsCreature_MayPlayUntilEndOfThatPlayersNextTurn`); exiled land obeys main-phase/empty-stack/land-drop rules (Ruling `67ca8c5fce24`); controller may decline exile.
  6. `mkm.knife` (`b6883788-e1ee-4ddd-add2-24d6bc367717`, `mkm.134`) — Clue Equipment; `Condition::YourTurn` `+1/+0` & `FirstStrike`; `{2}, Sac: Draw`; `Equip {2}`.
  7. `mkm.krovod_haunch` (`f663cd86-39e6-467b-85b7-dd27536251a6`, `mkm.21`) — Food Equipment `+2/+0`; `{2}, {T}, Sac: GainLife 3`; `PutIntoGraveyardFromBattlefield(This)` -> `OptionalPayment({1}{W}, CreateToken(token.dog_1_1_w, 2))`; `Equip {2}`.
     - *Scenarios*: counts as a Food artifact for non-token Food references (Ruling `69ddca486ff1`); dying/sacrificing triggers optional `{1}{W}` for two 1/1 Dogs; declining pays nothing and creates no Dogs.
  8. `mkm.lead_pipe` (`87f69249-c6e4-40c1-9870-b9c45ce24c39`, `mkm.90`) — Clue Equipment `+2/+0`; `Dies(Attached)` -> `LoseLife(EachOpponent, 1)`; `{2}, Sac: Draw`; `Equip {2}`.
  9. `mkm.lost_in_the_maze` (`6308dc62-d945-4761-aa4c-ef8e9271e901`, `mkm.64`) — `{X}{U}{U}`, Flash; ETB `TargetClause(Creature, min: X, max_x: true)` -> `Tap(AllTargets)` + `ForEachTarget(If(ObjectsMatch(Target, controlled_by: Opponent), PutCounters(Target, Stun, 1)))`; static tapped creatures you control have Hexproof.
     - *Scenarios*: tapping both own and opposing creatures puts stun counters ONLY on opponents' creatures; X=0 casts and resolves with 0 targets; tapped own creature gains hexproof and loses it on untap.
  10. `soi.magnifying_glass` (`f7a708d5-f757-4fcf-a167-5b5920c6adeb`, `soi.258`) — `{T}: Add {C}`; `{4}, {T}: Investigate`.
  11. `mkm.makeshift_binding` (`e45d2e0c-d70d-40e5-8c3d-db6803393516`, `mkm.23`) — ETB `TargetClause(Creature opponent controls, 1..=1)` -> `ExileUntilSourceLeaves(Target)` + `GainLife(2)`.
      - *Scenarios*: leaves battlefield before ETB resolves -> creature not exiled, still gain 2 life (Ruling `eb9c06bcdc5c`); target becomes illegal before ETB resolves -> ability fizzles, no life gained (Ruling `62815e4dd59b`); leaving later returns exiled creature.
  12. `mkm.polygraph_orb` (`a6cc4c6f-4a84-4d42-89fa-7405f7ad6ba0`, `mkm.99`) — ETB `SelectCards(LibraryTop(4), 2..=2)` -> `Move(Selected, Hand) + Move(Unselected, Graveyard)` + `LoseLife(2)`; `{2}, {T}, CollectEvidence(3): ForPlayer(EachOpponent, OptionalPayment(AnyOf([Discard, Sacrifice(Creature)]), if_declined: LoseLife(3)))`.
      - *Scenarios*: opponent can choose discard, sacrifice, or lose 3 life even with cards in hand and creatures on board (Ruling `01d41c7a6672`); CollectEvidence(3) cannot activate with graveyard MV < 3.
  13. `mkm.rope` (`6881946c-5036-4d9f-926f-932c9a592aff`, `mkm.173`) — Clue Equipment `+1/+2`, `Reach`, `Restriction::CantBeBlockedByMoreThanOne`; `{2}, Sac: Draw`; `Equip {3}`.
      - *Scenarios*: cannot be double-blocked; combined with Menace, cannot be blocked at all (Ruling `ddd0e0b1b785`).
  14. `mkm.scene_of_the_crime` (`de039992-631b-4feb-a522-acdb0a6d1f26`, `mkm.267`) — Artifact Land — Clue; enters tapped; `{T}: Add {C}`; `{T}, Tap untapped creature you control: ChooseOne(W/U/B/R/G)`; `{2}, Sac: Draw`.
      - *Scenarios*: enters tapped; `{T}` produces `{C}`; tapping an untapped creature produces any color (verified by paying a real colored spell cost); Clue sacrifice draws; counts as Artifact, Land, and Clue.
  15. `mkm.soul_enervation` (`6f22ac67-06ce-47cc-a515-d216d30b9cae`, `mkm.106`) — Flash; ETB target creature gets `-4/-4` until EOT; `LeavesGraveyard(You, Creature, Batch)` -> `LoseLife(EachOpponent, 1) + GainLife(1)`.
      - *Scenarios*: multiple creature cards leaving graveyard at once trigger only once (Ruling `599f7db97db2`).
  16. `mkm.thinking_cap` (`6d2565e1-dd7b-462b-8270-a17913277793`, `mkm.257`) — Equipment `+1/+2`, `equip_matching({1}, Detective)`, `equip({3})`.
      - *Scenarios*: Detective equips for `{1}` (or `{3}`), non-Detective only equips for `{3}`.
  17. `mkm.wrench` (`c36cc39b-8f3b-4297-b118-86fa624308b4`, `mkm.37`) — Clue Equipment `+1/+1`, `Vigilance`, `GrantActivated({3}, {T}: Tap target creature)`; `{2}, Sac: Draw`; `Equip {2}`.
- **Card test roots & focused filters**:
  - `--test m` (`mkm::assemble_the_players`, `mkm::candlestick`, `mkm::chalk_outline`, `mkm::connecting_the_dots`, `mkm::expedited_inheritance`, `mkm::knife`, `mkm::krovod_haunch`, `mkm::lead_pipe`, `mkm::lost_in_the_maze`, `mkm::makeshift_binding`, `mkm::polygraph_orb`, `mkm::rope`, `mkm::scene_of_the_crime`, `mkm::soul_enervation`, `mkm::thinking_cap`, `mkm::wrench`)
  - `--test s_z` (`soi::magnifying_glass`)
  - `--test catalog`
- **Deleted symbols**: none.

### `slice-2-counters-and-turn-count` (3 cards — `CounterKind::{Bloodstain, Unlock, Impostor}` + `TurnCount::ArtifactsSacrificed`)

- **Engine changes**:
  - `managym/state/src/permanent.rs`: append `CounterKind::{Bloodstain, Unlock, Impostor}`.
  - `managym/state/src/ability.rs`: append `TurnCount::ArtifactsSacrificed`.
  - `managym/src/flow/turn.rs`, `proposed_event.rs`, `history_reads.rs`, `policy_input/runtime_facts.rs`, `agent/ability_description.rs`, `agent/record_vocabulary.rs`: wire `artifacts_sacrificed: u16` (omit-zero) and counter witnesses.
- **Cards** (`managym/cards/data/mkm.json`):
  1. `mkm.blood_spatter_analysis` (`2b80feb8-5cc8-4e91-ac22-a733305a67de`, `mkm.189`)
  2. `mkm.detective_s_satchel` (`2c05bf2d-7d4f-4717-b1ea-ec4284854f4f`, `mkm.196`)
  3. `mkm.illicit_masquerade` (`2a7a3ec4-afaa-45e1-8cde-f15bf4bd7379`, `mkm.88`)
- **Card test roots & focused filters**:
  - `--test m` (`mkm::blood_spatter_analysis`, `mkm::detective_s_satchel`, `mkm::illicit_masquerade`)
  - `--test observability` (`observability::every_effect_variant_reaches_the_learning_tokens`), `-p managym-engine --lib` (`record_vocabulary`, `effect_execution`)
  - `--test catalog`
- **Deleted symbols**: none.

### `slice-3-disguise` (1 card — `StaticAbility::Disguise`, CR 702.168)

- **Engine changes**:
  - `managym/state/src/card.rs`: append `StaticAbility::Disguise(ManaCost)` and `SpellProfile::Disguise`; `disguise()` accessor; `cast_profiles` / `may_morph_or_suspend` / `inset_definition` (returning `PrintedCharacteristics::cloaked()` for `SpellProfile::Disguise`).
  - `managym/src/flow/{action.rs, play.rs, zones.rs, layers.rs, functioning_abilities.rs, selection_sampling.rs}`: face-down cast for `{3}` as 2/2 with ward `{2}`, `TurnFaceUp` special action using disguise cost, CR 702.168e/702.37e ability-loss check (`RemoveAllAbilities` prevents turning face up via Morph/Disguise), `known_decklist`/sampler recognition.
  - Consumers: `observation.rs`, `policy_input/`, `ability_description/static_ability.rs`, `decision_context.rs`, `decision_surface.rs`, `effect_execution/execution_note.rs`, `record_vocabulary.rs`.
- **Cards** (`managym/cards/data/mkm.json`):
  1. `mkm.concealed_weapon` (`38e31fa6-a445-47c6-a73f-135087f6d760`, `mkm.117`)
  - Plus Disguise-from-top-of-library witness on `mkm.assemble_the_players` (`44f6be6c784a`).
- **Card test roots & focused filters**:
  - `--test m` (`mkm::concealed_weapon`, `mkm::assemble_the_players`)
  - `--test rules_tests` (disguise / ability-loss / ward / viewer privacy rules tests)
  - `--test observability`, `--test catalog`
- **Deleted symbols**: none.

### `slice-4-linked-evidence-and-bottom-of-library` (1 card — linked `CollectEvidence` + `LeaveStack::BottomOfLibraryInsteadOfGraveyard`)

- **Engine changes**:
  - `managym/state/src/ability.rs`: append `PaymentCost::CollectEvidenceLinked(u16)` (preserving `0.4.x` `CollectEvidence(u16)` wire shape).
  - `managym/state/src/permission.rs`: append `LeaveStack::BottomOfLibraryInsteadOfGraveyard`.
  - `managym/src/flow/{payment.rs, play.rs, proposed_event.rs, action.rs, decision.rs}`: route linked evidence to `Toward::LinkedExile`, record `ExileLink`s on activated-ability cost commit (capturing exile arrival `ObjectId`s), replace stack->graveyard with bottom of owner's library in `proposed_event.rs:5225`.
  - Consumers: `policy_input/{mod.rs, choices.rs}`, `agent/{observation.rs, ability_description.rs, ability_description/static_ability.rs, effect_execution.rs, effect_execution/execution_note.rs, record_vocabulary.rs}`.
- **Cards** (`managym/cards/data/mkm.json`):
  1. `mkm.kylox_s_voltstrider` (`86a8a1af-b1cf-47fc-ab42-7efa07a1c95b`, `mkm.215`)
- **Card test roots & focused filters**:
  - `--test m` (`mkm::kylox_s_voltstrider`)
  - `--test observability`, `-p managym-engine --lib` (`record_vocabulary`, `effect_execution`), `--test catalog`
- **Deleted symbols**: none.

### `slice-5-mana-collect-evidence` (1 card — inline `CollectEvidence` mana ability cost, CR 605.1a / 605.3b)

- **Engine changes**:
  - `managym/state/src/card.rs`: `mana_collect_evidence(&self) -> Option<u16>`, guard `mana_parts()` and `mana_tap_needs_decision_with_suffix()` properly for `CollectEvidence`.
  - `managym/src/flow/{decision.rs, mana.rs, mana/matcher.rs, mana/coupled.rs, mana/preview.rs}`: `collect_evidence: u16` (omit-zero) on `ManaUpfrontActivation` and `ManaActivation`; `supply.incomplete = true` in `matcher.rs`; exact graveyard MV / subset check in `mana.rs` / `coupled.rs` gated on `collect_evidence > 0`; off-the-stack `CostComponent::CollectEvidence` execution in `commit_mana_upfront` before `FrameCompletion::ManaOutput` + `mana_suffix`.
- **Cards** (`managym/cards/data/mkm.json`):
  1. `mkm.cryptex` (`f92a2563-6cfb-4d12-9513-b44d1a7a20ab`, `mkm.251`)
- **Card test roots & focused filters**:
  - `--test m` (`mkm::cryptex`)
  - `-p managym-engine --lib flow::mana` (new manual-payment & coupled-board tests for Cryptex)
  - `--test catalog`
- **Deleted symbols**: none.

### `slice-6-secret-choice` (1 card — secret permanent choice + `PaymentCost::RevealChosen` + final handoff checks)

- **Engine changes**:
  - `managym/state/src/card.rs`: append `ValueChoiceKind::CreatureTypes(Vec<String>)`.
  - `managym/state/src/ability.rs`: omit-default `secret: bool` on `Effect::ChooseValue`; append `PaymentCost::RevealChosen`.
  - `managym/state/src/game_object.rs` & `managym/src/state/hash.rs`: optional `SecretChoiceMeta { chooser, domain }` on `ObjectForm` (omitted when `None` -> zero size/digest impact on ordinary objects).
  - `managym/src/flow/{decision.rs, resolution.rs, payment.rs, play.rs, action.rs, selection_sampling.rs}`: private choice recording, `RevealChosen` legality (`chooser == activator`) and public reveal onto stack ability, possible-world resampling of opponent's unrevealed secret choice.
  - Consumers: `managym/src/agent/{observation.rs, decision_memory.rs, ability_description.rs, effect_execution.rs, record_vocabulary.rs}`, `managym/src/policy_input/{mod.rs, choices.rs, coverage.rs}`, `managym/managym/text_observation.py`, `academy/ui/src/lib/board/badges.ts`.
- **Cards** (`managym/cards/data/mkm.json`):
  1. `mkm.a_killer_among_us` (`2c1392c5-91a5-4e6e-803d-ed032e4d594b`, `mkm.167`)
- **Card test roots & focused filters**:
  - `--test m` (`mkm::a_killer_among_us`)
  - `--test observability`, `--test catalog`
- **Deleted symbols**: none.
- **Final slice handoff checks** (run under the shared locks for all native commands):
  1. Format & compile all targets:
     - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
     - `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog` (from `managym/`)
     - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`
  2. Rebuild extension & refresh printings / Scryfall snapshot:
     - `uv run --no-sync python scripts/build_managym_extension.py`
     - `uv run --no-sync python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
     - `uv run --no-sync python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  3. Rust handoff suite (from `managym/`, bounded with `perl -e 'alarm 290; exec @ARGV' --`):
     - `cargo test -p managym-cards --test m mkm::` and `--test s_z soi::magnifying_glass`
     - `cargo test -p managym --test conformance_tests`
     - `cargo test -p managym-cards --lib printings::`
     - `cargo test -p managym-cards --test catalog`
     - `cargo test -p managym-cards --test observability`
     - `cargo test -p managym --test rules_tests oracle_rulings`
     - `cargo test -p managym --test rules_tests mechanic_rulings -- --nocapture`
     - `cargo test -p managym --test rules_tests cr_citations`
     - `cargo test -p managym-engine --lib state_edit`
  4. Python handoff & census checks (from repo root):
     - `uv run --no-sync --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
     - `uv run --no-sync python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
     - `uv run --no-sync --no-project python scripts/rulings_census.py --set mkm --set soi`
     - `uv run --no-sync python scripts/judge_qa_census.py check`
     - `uv run --no-sync --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
     - `uv run --no-sync --extra dev pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`

---

## Oracle rulings plan (all 24 cards: 17 with 51 distinct rulings, 7 zero-ruling cards)

**Zero-ruling cards** (append to `managym/tests/fixtures/oracle_rulings/mkm.none.txt`):
`mkm.candlestick`, `mkm.knife`, `mkm.lead_pipe`, `mkm.lost_in_the_maze`, `mkm.scene_of_the_crime`, `mkm.thinking_cap`, `mkm.wrench`.

**Cards with WotC rulings** (write to `mkm.jsonl` and `soi.jsonl` after `refresh_printings.py` + `rulings_census.py --set mkm --set soi --dump-missing`; preserve existing shared summaries verbatim):

- **A Killer Among Us** (`mkm.a_killer_among_us`, 4 rulings):
  - `75f0d34d8e2e`: `tested` — `cards::mkm::a_killer_among_us_multiple_copies_track_independent_secret_choices`
  - `7ed68e8af502`: `tested` — `cards::mkm::a_killer_among_us_targets_any_attacking_token_and_boosts_only_chosen_type`
  - `eb9c8f1b9ccf`: `out-of-scope` (`reason`: `table procedure`)
  - `f3750537d31e`: `tested` — `cards::mkm::a_killer_among_us_control_change_blocks_reveal_activation`
- **Assemble the Players** (`mkm.assemble_the_players`, 6 rulings):
  - `10f8cd40b367`: `tested` — `cards::mkm::assemble_the_players_obeys_costs_and_timing`
  - `2ed6acdd5534`: `tested` — `cards::mkm::assemble_the_players_cannot_play_land_creature` (uses `Dryad Arbor` in catalog!)
  - `44f6be6c784a`: `tested` — `cards::mkm::assemble_the_players_casts_face_down_disguise_and_morph_from_top`
  - `9662d62eaa0e`: `tested` — `cards::mkm::assemble_the_players_peeks_top_privately_without_priority`
  - `b09240c3010f`: `tested` — `cards::mkm::assemble_the_players_flicker_and_multiple_copies_grant_separate_uses`
  - `d286db460675`: `tested` — `cards::mkm::assemble_the_players_hides_new_top_while_casting`
- **Blood Spatter Analysis** (`mkm.blood_spatter_analysis`, 3 rulings):
  - `41350cdb9450`: `tested` — `cards::mkm::blood_spatter_analysis_reflexive_trigger_targets_on_stack_after_sacrifice`
  - `418e87304f46`: `tested` — `cards::mkm::blood_spatter_analysis_external_sacrifice_does_not_fire_reflexive`
  - `f207509f19ae`: `tested` — `cards::mkm::blood_spatter_analysis_fifth_counter_outside_trigger_does_not_sacrifice`
- **Chalk Outline** (`mkm.chalk_outline`, 6 rulings):
  - `6b2295d2dd47`: `tested` — `cards::mkm::chalk_outline_batches_multiple_creatures_leaving_graveyard`
  - `03c9201f72cc`, `60d5e73d29dc`, `70fb33cf79bb`, `868eb2660720`, `ee1d6b1f1dea`: `tested` — reuse verified catalog Clue/Investigate witnesses (`cards::soi::tireless_tracker_counts_both_clues_and_their_sacrifice_only_once_each`, `cards::soi::panther_pounce_does_not_investigate_if_all_its_targets_are_illegal`) and add direct Chalk Outline / Wrench Clue interaction witness.
- **Concealed Weapon** (`mkm.concealed_weapon`, 15 rulings):
  - `20be7ee68165`, `a5fb607b8bad`, `e943b2c04ee0`: `tested` — `cards::mkm::concealed_weapon_disguise_casts_as_nameless_mv0_ward2_creature`
  - `270315166e4f`: `tested` — `cards::mkm::concealed_weapon_turn_face_up_is_special_action_on_battlefield_only`
  - `2dc1a92bb733`, `9f77343a15bf`, `ff639fefba1b`: `tested` — `cards::mkm::concealed_weapon_turning_face_up_preserves_tap_state_and_attachments_without_etb`
  - `5208004a2c18`: `tested` — `cards::mkm::concealed_weapon_losing_abilities_blocks_disguise_turn_face_up` (resolves existing `needs` for this ruling on Concealed Weapon!)
  - `7db57e19b0a1`: `tested` — `cards::mkm::concealed_weapon_face_down_visible_only_to_controller`
  - `b403bc840b37`: `tested` — `cards::dsk::nameless_manifests_do_not_share_a_name` (or dedicated disguised pair witness)
  - `d5d545cb95b8`: `tested` — `cards::mkm::concealed_weapon_turns_face_up_with_no_creatures`
  - `f765b419f3e4`: `tested` — `cards::mkm::concealed_weapon_turn_up_attach_is_free_and_instant_speed`
  - `fa50267d1a60`: `tested` — `cards::mkm::concealed_weapon_illegal_attach_target_leaves_it_unattached`
  - `9e3aeebf729b`: `out-of-scope` (`reason`: `table procedure`, matches existing ledger)
  - `c37674aeb5f4`: `needs` (`["face-down-reveals", "face-down-spells"]`, matches existing 15+ DSK/MKM rows for game-end/departure face-down reveal)
- **Connecting the Dots** (`mkm.connecting_the_dots`, 3 rulings):
  - `119f063b54a2`: `tested` — `cards::mkm::connecting_the_dots_leaving_battlefield_severs_face_down_link`
  - `267434ad4d71`: `tested` — `cards::mkm::connecting_the_dots_multiple_copies_keep_separate_exile_piles`
  - `3a941c527ad8`: `tested` — `cards::mkm::connecting_the_dots_discards_empty_hand_to_return_exiled_cards`
- **Cryptex** (`mkm.cryptex`, 3 rulings):
  - `756f4fc00890`: `tested` — `cards::mkm::cryptex_first_ability_is_mana_ability_off_the_stack`
  - `51513c97d58d`, `6241b69a09d3`: `tested` — `cards::mkm::cryptex_collect_evidence_requires_mv3_and_blocks_response`
- **Detective's Satchel** (`mkm.detective_s_satchel`, 5 rulings):
  - `03c9201f72cc`, `60d5e73d29dc`, `70fb33cf79bb`, `868eb2660720`, `ee1d6b1f1dea`: `tested` — reuse verified Clue/Investigate witnesses alongside `cards::mkm::detective_s_satchel_investigates_twice_and_requires_artifact_sacrifice`.
- **Expedited Inheritance** (`mkm.expedited_inheritance`, 1 ruling):
  - `67ca8c5fce24`: `tested` — `cards::mkm::expedited_inheritance_exiled_cards_follow_timing_and_expire_after_their_next_turn`
- **Illicit Masquerade** (`mkm.illicit_masquerade`, 1 ruling):
  - `3fb6bf1849e7`: `tested` — `cards::mkm::illicit_masquerade_triggers_for_any_impostor_counter_and_excludes_dying_card`
- **Krovod Haunch** (`mkm.krovod_haunch`, 1 ruling):
  - `69ddca486ff1`: `tested` — `cards::mkm::krovod_haunch_counts_as_food_and_creates_dogs_on_optional_payment`
- **Kylox's Voltstrider** (`mkm.kylox_s_voltstrider`, 3 rulings):
  - `9a19a1ee7081`: `tested` — `cards::mkm::kylox_s_voltstrider_casts_exiled_spell_during_trigger_and_bottoms_it`
  - `51513c97d58d`, `6241b69a09d3`: `tested` — `cards::mkm::kylox_s_voltstrider_collect_evidence_6_requires_mv6` (plus `cards::mh3::detectives_phoenix_evidence_payment`)
- **Magnifying Glass** (`soi.magnifying_glass`, 3 rulings):
  - `03c9201f72cc`, `60d5e73d29dc`, `868eb2660720`: `tested` — reuse verified SOI Clue witnesses alongside `cards::soi::magnifying_glass_adds_colorless_and_investigates`.
- **Makeshift Binding** (`mkm.makeshift_binding`, 2 rulings):
  - `62815e4dd59b`: `tested` — `cards::mkm::makeshift_binding_illegal_target_fizzles_without_life_gain`
  - `eb9c06bcdc5c`: `tested` — `cards::mkm::makeshift_binding_leaving_before_resolution_still_gains_life`
- **Polygraph Orb** (`mkm.polygraph_orb`, 5 rulings):
  - `01d41c7a6672`: `tested` — `cards::mkm::polygraph_orb_opponent_chooses_discard_sacrifice_or_life_loss`
  - `51513c97d58d`, `6241b69a09d3`: `tested` — `cards::mkm::polygraph_orb_collect_evidence_requires_mv3` (plus `cards::mh3::detectives_phoenix_evidence_payment`)
  - `e352dfc53850`: `out-of-scope` (`reason`: `Two-Headed Giant`)
  - `f151d2cf7710`: `out-of-scope` (`reason`: `multiplayer`, matches existing ledger)
- **Rope** (`mkm.rope`, 1 ruling):
  - `ddd0e0b1b785`: `tested` — `cards::mkm::rope_with_menace_makes_equipped_creature_unblockable`
- **Soul Enervation** (`mkm.soul_enervation`, 1 ruling):
  - `599f7db97db2`: `tested` — `cards::mkm::soul_enervation_batches_multiple_creatures_leaving_graveyard`

---

## Stress shapes (for `card-perf`)

1. **Cryptex + large graveyard + multi-source payment (`Cryptex`, `Scene of the Crime`, `Polygraph Orb`)**:
   - **Step**: mana payment / `can_pay_with_mana_abilities` and `ManaUpfront` `CollectEvidence(3)` selection.
   - **Growth axis**: graveyard size (20–40 cards with mixed MV 0–5), 2–4 `Cryptex` copies + `Scene of the Crime` + a `CollectEvidence` / `Delve` spell. Verify `matcher.rs` / `coupled.rs` stays bounded and zero cost when no `collect_evidence` mana source is on board.
2. **Expedited Inheritance + wide combat / sweepers (`Expedited Inheritance`, `Chalk Outline`, `Soul Enervation`)**:
   - **Step**: combat damage / damage sweeper (`Blasphemous Act` / multi-blocker combat) + exile `PlayGrant` accumulation across turns.
   - **Growth axis**: N damaged creatures (10–20) triggering N separate `May` exile-and-grant frames, accumulating 20+ `ThroughYourNextTurn` `PlayGrant`s in exile and firing `PlayPermission` scans on every priority pass.
3. **Kylox's Voltstrider + accumulated linked exile (`Kylox's Voltstrider`, `Connecting the Dots`)**:
   - **Step**: attack trigger (`CastFrom::ExiledWithSource` / `ExileLink` scan) and `Move(ExiledWithSource, Hand)`.
   - **Growth axis**: repeated `CollectEvidence(6)` activations or repeated creature attacks growing `state.exile_links` to 20–40 linked exiled cards (including multiple copies of `Connecting the Dots` / `Kylox's Voltstrider`).
4. **Lost in the Maze + wide battlefield (`Lost in the Maze`, `Illicit Masquerade`)**:
   - **Step**: ETB `TargetClause` with large `X` (e.g. X = 6..10 on 15 creatures) and layer-6 hexproof evaluation across tapped creatures; `Illicit Masquerade` board wipe triggering N simultaneous death triggers with N graveyard targets (`OtherThanTriggering`).
   - **Growth axis**: combinatorial target selection prefix length and simultaneous trigger placement / observation encoding.
5. **A Killer Among Us + multiple copies + attacking tokens (`A Killer Among Us`)**:
   - **Step**: `Observation` / `PolicyInput` viewer-relative projection + opponent-viewer `possible_worlds` sampling.
   - **Growth axis**: 3–4 copies of `A Killer Among Us` with independent secret choices alongside 9–12 attacking creature tokens (verifying no leak and bounded resampling cost).
6. **Assemble the Players + multiple copies + Disguise (`Assemble the Players`, `Concealed Weapon`)**:
   - **Step**: priority legal-action enumeration (`play.rs` `LibraryTop` routes + `SpellProfile::Disguise` face-down profile evaluation + `TurnFaceUp` special actions).
   - **Growth axis**: 3–4 copies of `Assemble the Players` + 4–6 face-down disguised permanents on board (verifying `cast_profiles` and `turn_up_mana_costs` stay fast and `may_morph` / `may_disguise` flag skips scanning on boards without morph/disguise).

## Pass log
- Pass 1 (slice-1 part A): authored 12 cards (Candlestick, Knife, Lead Pipe, Rope, Wrench, Thinking Cap, Krovod Haunch, Chalk Outline, Soul Enervation, Makeshift Binding, Scene of the Crime, soi Magnifying Glass) + `token.detective_2_2_wu`; tests in `mkm.rs::part_1_compositions` and `soi.rs`. Catalog + `--test m part_1_compositions` pass.
- Finding: bare `move_card` does not fire graveyard-leave batch triggers; use a real spell (Regrowth) in tests.
- Remaining slice-1: Assemble the Players, Connecting the Dots, Expedited Inheritance, Lost in the Maze, Polygraph Orb (CollectEvidence). Remaining-ruling witnesses (batch of two cards leaving, Krovod decline, Wrench/Candlestick grants, Binding fizzle) deferred to a later pass. Author script kept at /tmp/mkm1/author1.py (not in repo).

- Pass 2 (slice-1 finish): authored Assemble the Players, Connecting the Dots, Expedited Inheritance, Lost in the Maze, Polygraph Orb (pure compositions; no engine change). `--test m part_1_compositions` 15/15 and `--test catalog` 67/67 pass. Author script /tmp/mkm1/author2.py. Traps: `choose_mode(s, X)` announces X at cast; `bolt()` pulls Bolt from library (don't count library); Connecting the Dots needs `set_player_mana_pool(0,"1R")` after combat. Still deferred: ruling witnesses (two creatures leaving gy, Krovod decline, Wrench/Candlestick grants, Binding fizzle, Scene colored pay, Dots face-down hidden/link-break, Lost in the Maze hexproof, Assemble Morph/Dryad Arbor), `--test s_z`, clippy, printings refresh, rulings census. Slices 2–6 not started.

- Pass 3: added witnesses (Krovod accept/decline, Lost in the Maze hexproof while tapped, Wrench granted tap ability) — `--test m part_1_compositions` 18/18. Still deferred for slice 1: two-creature batch leave (need a multi-card graveyard-return spell), Binding fizzle/early-leave, Scene colored pay, Dots face-down hidden/link break, Assemble Morph/Dryad Arbor, `--test s_z`, clippy, printings refresh, coverage report, rulings census + mkm.none.txt. Slices 2–6 not started.

- Pass 4 (no code): `coverage.py report --batch` shows all 24 ids as `batch_unknown_id` (printings/fixture not refreshed, so ids unrecognized) — run `scripts/cards/refresh_printings.py` + `scripts/refresh_card_fixture.py` with the local Scryfall snapshot first. Next: refresh printings, then remaining slice-1 witnesses (two-creature batch leave, Binding fizzle, Scene colored pay, Dots hidden/link-break, Assemble Morph), `--test s_z`, clippy, rulings census; then slice 2.
- Pass 5: rebuilt extension, refreshed printings+fixture (committed); coverage report now only flags slices 2–6 (unauthored, batch_unknown_id expected). Slice-1 witnesses (batch leave, Binding fizzle, Scene colored pay, Dots hidden/link break, Assemble Morph), s_z, clippy, rulings census still pending; then slice 2.
- Pass 6: tried Scene colored-pay witness; `five_color_setup` lands pay Bolt first so Scene's tap-creature ability is never used — needs an isolated board (no basic lands, e.g. clear lands) to be a real witness. No code committed. Remaining slice-1 witnesses, `--test s_z`, clippy, rulings census, then slice 2 unchanged.
- Pass 7: slice-1 witnesses committed (Scene isolated colored pay, batch leave via Murderous Cut delve, Binding fizzle/early leave, Assemble morph/Dryad Arbor, Dots unlink); `--test m part_1_compositions` 23/23, `--test s_z magnifying` ok. Slice 1 still owes clippy + rulings census (do at final handoff). Next: slice 2 (counters + TurnCount::ArtifactsSacrificed), then 3–6; rebuild managym/_managym*.so under dual locks at the end.

### Pass 8 findings (slice 2 prep, no code)
- `CounterKind::Unlock` is not used by any of the three slice-2 cards; append only `Bloodstain` and `Impostor` (drop Unlock unless a later card needs it).
- Oracle (snapshot read with `gzip -dc`; macOS `zcat` fails on `.gz`): Blood Spatter = ETB 3 dmg to opp creature; "whenever one or more creatures die: mill 1, bloodstain counter, then sac if >=5, when you do return target creature card gy->hand" (use `WhenYouDo`, see big.json/clb.json). Satchel = ETB investigate twice; `{T}`: Thopter token, activate only if you've sacrificed an artifact this turn (`TurnCount::ArtifactsSacrificed`, mirror `permanents_sacrificed` in turn.rs:205, proposed_event.rs:3397, history_reads.rs:29/104, runtime_facts.rs:362, record_vocabulary.rs:287/590, ability_description.rs:1510/3694/3728, differential.rs:392/596). Masquerade = Flash; ETB impostor counter on each creature you control; creature-with-impostor-counter dies: exile it, return up to one other creature card gy->bf.
- Cards are not yet in `managym/cards/data/mkm.json` (58 entries now); batch.tsv oracle IDs: aa929252…, e4ecfccd…, fa2a275a….

### Pass 9 (slice 2 code)
- Built + committed 3e4f7cd58: `TurnCount::ArtifactsSacrificed` (+ history fact, projections), `CounterKind::Bloodstain/Impostor` (appended).
- **blocked_on `targets-exclude-triggering`: Illicit Masquerade (oracle fa2a275a…).** "Return up to one OTHER target creature card" from a Dies trigger needs the dying creature excluded from targets chosen at trigger time; `TargetRequirement.another` only excludes the source and `TargetSpec` has no `except` (only `EachSelector`/`Chosen` do, `Except::Triggering`). Needs a targeting-path change (`resolution.rs:~9496` candidate filter, `targeting.rs:542` simple-target fast path). Card JSON drafted (ETB PutCounters on Each creature you control `impostor`; Dies subject Matching with_counter impostor; Move Triggering to Exile; TargetClause min 0 max 1) but removed from mkm.json until then.
- Blood Spatter + Satchel authored in mkm.json; witnesses next.

## Pass 7 result
- slice-3-disguise built: commit (see git log "Add Disguise"). `StaticAbility::Disguise` appended; `.morph()` renamed `face_down_cost()`; `face_down_face()` picks cloaked (ward {2}) for disguise. Witness `mkm::concealed_weapon_disguise_casts_as_nameless_ward_two_creature` passes (m, observability 122, catalog 68).
- Not yet: ability-loss turn-up ruling `5208004a2c18`, Assemble-the-Players top-of-library disguise witness, other rulings listed in the Concealed Weapon ledger block; PolicyInput/record_vocabulary unchanged (no new SpellProfile). Next: slices 4–6.

## Pass 9 findings (slice-4 recon, no code written)
- `CostComponent::CollectEvidence { min_value, value }` (managym/src/flow/payment.rs:321) is a struct variant; add `linked: bool` there (not only `PaymentCost::CollectEvidenceLinked`) — ~25 match sites: payment.rs 357,385,450,617,1979,2188,2286,2482,2584,2644,2696,3084,3223,3238,3359,4510; play.rs 1581,2756; action.rs 778,828,838,934,998,2958; decision.rs 4180,4202,5392,5613.
- Evidence cards are only reserved as `Toward::GraveyardExile` and exiled in the final batch (payment.rs ~1372, reserved_graveyard_exiles ~5721). Linking: contribute `Toward::LinkedExile` when `linked`, add it to `reserved_graveyard_exiles`.
- Only existing consumer of `Toward::LinkedExile` is spell cast at zones.rs:~2176 (Behold). Activated abilities have no path that pushes `ExileLink`s (state.exile_links, trigger.rs:252); add one at activation cost commit (source = permanent, ability_set latched).
- Next pass: implement the above, then LeaveStack::BottomOfLibraryInsteadOfGraveyard (proposed_event.rs:~5225), author Kylox's Voltstrider, run `--test m mkm::kylox_s_voltstrider` + catalog + observability.

## Pass 10 (slice 4 built)
- Done, committed: `CostComponent::CollectEvidence.linked`, `PaymentCost::CollectEvidenceLinked`, `Toward::LinkedGraveyardExile` (new Toward instead of overloading LinkedExile, which is already-exiled; reserved list needs graveyard-only), activation-commit `ExileLink` in decision.rs `FrameCompletion::Activated`, `LeaveStack::BottomOfLibraryInsteadOfGraveyard` (reuses `GraveyardInstead{OwnerLibrary Bottom}` candidate), policy_input/description/vocabulary consumers, `mkm.kylox_s_voltstrider` + witness `mkm::kylox_s_voltstrider_casts_exiled_spell_during_trigger_and_bottoms_it`.
- Passed: `--test m mkm::kylox_s_voltstrider`, `--test catalog`, `--test observability`, engine lib `execution_field`/`record_vocabulary`/`collect_evidence`.
- Not yet: countered-spell bottoming witness, Rest in Peace ordering witness, ruling `51513c97d58d`/`6241b69a09d3` MV6 witness named in plan ledger, Python `text_observation` tests. Final handoff checks (clippy, .so, printings/fixtures, judge_qa_census, coverage report, rulings census) still deferred.

## Pass 11
- Added `mkm::kylox_s_voltstrider_collect_evidence_6_requires_mv6` (rulings 51513c97d58d/6241b69a09d3); `--test m kylox` 2/2. Trap: Hill Giant is MV4, use Gray Ogre (3).
- Still open: countered-spell bottom + Rest in Peace witnesses (low priority), slice 5 Cryptex (inline CollectEvidence mana cost), slice 6 A Killer Among Us, Illicit Masquerade (blocked_on targets-exclude-triggering), final handoff checks.

## Pass 12 — routing (no code changed)

- Slice 5 (Cryptex) and slice 6 (A Killer Among Us) both need cross-engine changes (mana solver: `flow/mana.rs` 10k lines + `matcher/coupled/preview`, `ManaActivation` shape; secret choice: `ObjectForm` hash, `PaymentCost::RevealChosen`, possible-world resampling). Marked `blocked_on` in batch.tsv: `mana-ability-collect-evidence-cost`, `secret-choice-reveal-payment`. Plan sections above hold the design; no edits were started.
- Illicit Masquerade stays blocked_on `targets-exclude-triggering`.
- Still open (non-blocked, low priority): slice-4 witnesses (countered-spell-bottoms, Rest in Peace ordering).
- Final handoff checks still deferred (clippy, .so rebuild, printings/fixture refresh, judge_qa_census, coverage report, rulings census, Python text_observation tests). Pass 11's post-`cargo fmt` rewrap of mkm.rs/payment.rs was not re-verified.

## Pass log (review-fix)
- Review fix pass A: targets 3 and 5 done (Blood Spatter If(Moved) guard, alloc-free sacrifice facts, Voltstrider printing id, LinkedGraveyardExile in without_mana + test, artifacts_sacrificed in pyi/ts/test, debug eprintln removed). `--test m mkm` 134 pass. Remaining: 1 (Disguise/Morph split), 2 (ability-loss turn-up), 4 (Illicit Masquerade), 6 (witnesses), 7 (rebuild/fixtures/rulings/handoff). Witness for Blood Spatter external-sacrifice still to add (target 6).
- Review fix pass B: targets 1, 2, 4 built. (1) `PrintedCharacteristics::morph()/disguise()`; `EntryFace::played_as` maps a face-down disguise spell to `Cloaked`, manifests/morph stay plain `FaceDown`; `HiddenSlots.disguises` split (draw/apply/allocation/deal slots). (2) `turn_up_mana_costs` drops morph/disguise cost when `abilities_lost` (manifest mana-cost path kept). (4) `mkm.illicit_masquerade` authored (scryfall 2a7a3ec4…), unblocked in batch.tsv, 2 witnesses pass. Not yet: sampling unit test for morph/disguise both directions, manifested Concealed Weapon no-ward witness, ability-loss turn-up witness (Humility-style on Cryptic Coat disguise; update mkm.jsonl `5208004a2c18`/`68f0e811c54a`), Illicit Masquerade ruling witnesses (token with impostor, leaving graveyard, copy-placed counter). Remaining: 6, 7. Checked: `cargo test -p managym-cards --test m mkm` (136 pass), `managym-engine --lib face_down` (23 pass), fmt clean. Not run: clippy, Python tests, full engine lib.
- Pass C: manifested Concealed Weapon no-ward witness committed. Still open: sampling morph/disguise unit test, ability-loss disguise turn-up witness + mkm.jsonl rulings, Illicit Masquerade ruling witnesses, targets 6 (rest), 7.
- Pass D: sampling morph/disguise test committed (`face_down_spells_are_dealt_only_cards_with_their_own_face_down_keyword`, engine lib, passes). Open: ability-loss disguise turn-up witness + mkm.jsonl rulings 5208004a2c18/68f0e811c54a, Illicit Masquerade x3, target 6 rest, target 7.
- Pass E: ability-loss/cloaked turn-up witness + rulings committed. Open: Illicit Masquerade x3, target 6 rest, target 7.
- Pass F: Illicit Masquerade witnesses (external counter, no-counter creature) committed, fmt clean. Token/leaves-graveyard witnesses skipped (no token helper; leaving-graveyard covered by no-target test). Open: target 6 rest (Blood Spatter external sacrifice), target 7.
- Pass G: Blood Spatter external-removal witness committed (target 6 done). Open: target 7 (rebuild, printings/fixture/census, rulings mkm+soi, fmt/clippy/coverage).
- Pass H: rebuilt extension; refreshed printings/fixture; judge_qa_census check clean; fmt clean; coverage report ran. Ledgered mkm (40 rows, 7 zero-ruling cards) and soi (3 rows) -> commit 0ad98a854. 13 mkm rulings still lack witnesses (assemble b09240, blood_spatter f207, chalk_outline 6b22, concealed_weapon 270315/7db57e/d5d545/f765b4/fa50267, connecting_the_dots 267434, expedited 67ca8c, krovod 69ddca, rope ddd0e0, soul_enervation 599f7d, polygraph none). Not run: clippy, rules_tests oracle_rulings guard (rules_tests needs a feature to build), Python tests.

## Compress 61108ec15

Shared hidden slot draws, name allocations and eligibility for foretell, morph and disguise. Retained draw order and the face-up ability loss fast path. Removed a temporary linked evidence vector and repeated payment dispatch. No catalog, schema, Python or fixture changes.

Under both shared locks in the specified order (one Cargo job, sccache, prebuild then 285s alarm, two test threads), 240 Rust tests passed. Engine lib filters face_down, foretold, manifest and state_edit passed 86 combined. Card target m filters concealed_weapon, dress_down and voltstrider passed 16 combined, printings:: 4 and observability 122. For -p managym use --features managym-test-support/fixtures (plain --features fixtures failed to expose Scenario::snapshot and restore in cr_510_combat_damage.rs). conformance_tests passed 6, rules_tests cr_citations and oracle_rulings 4 combined, mechanic_rulings --nocapture 2.
uv run --no-sync python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py tests/model/test_input_readings.py -q passed 93. Retained the existing catalog, extension, fixture, coverage, census and text evidence recorded above. The Rust tests cover this private flow refactor. The Python checks used the existing catalog build. Batch still lists 22 ready and 2 blocked (Cryptex and A Killer Among Us).

## card-perf — 61108ec15 against fc923a8e8

Local arm64 mini-heart, serialized release builds with CARGO_BUILD_JOBS=2, identical package selection and no benchmark feature for the curated pair. Base from git archive of the merge base. Raw /usr/bin/time -l results in base.log and head.log in scratch. Linux paired timing remains with CI Engine Budget.

| workload | base seconds | head seconds | base instructions | head instructions | change |
|---|---:|---:|---:|---:|---:|
| bench_steps | 2.897654 | 2.872819 | 26,237,600,487 | 26,310,545,983 | +0.278% |
| bench_search | 37.089 | 36.886 | 286,755,219,068 | 287,031,952,882 | +0.097% |

Matched all 119,452 steps over 512 games with no caps, digest 143573614047661880. Matched all three search action-count arrays, simulation counts (6400/6912/6464), cap hits, score digests including full BLAKE3 and integer digests 315857608085864485 / 4742163620004439216 / 17561986124750677614. Wall time and instruction deltas go in opposite directions. The face-down profile scan remains gated by may_morph and turn-up forks require a face-down cost and possible ability loss. Evidence linking uses existing payment receipts. Sacrifice handling now checks artifact type as well as Food via the recorded appearance on each sacrifice, preserving separate history facts.

### Engine measurement at 2710ee16f — one optimization slice

Reused the card-perf pair above. Only bench_states sources changed since 61108ec15. Rebuilt and ran both release examples without benchmark instrumentation on mini-heart under the same package selection. Builds took the cube-native lock then native-build lock, CARGO_BUILD_JOBS=2. Separate sample runs (3 s, 1 ms interval, bench_{steps,search}.sample and corresponding .profile.jsonl) matched base digests, BLAKE3 scores, action counts, caps, steps and simulation counts. Use the unprofiled time -l numbers above for comparisons.

**engine-performance triage.** The largest engine leaf in steps was Observation::permanent_data (140 samples). Search showed priority_actions (63) and evaluate_board (41). These short windows include startup. Neither profile isolated a new cost on ordinary boards or a specific redundant operation worth a global change. No global slice.

**Slice 1 complete cfdd1ac70.** Under Dress Down at 4/8/16, actions fell from 28.13/60.75/157.33 to 4.58/5.13/6.29 µs (control 4.42/5.04/6.25), 9/13/21 actions, zero preview builds, 13/17/26 allocations and 1632/1920/3776 bytes matching control. All 11 dress_down/ concealed_weapon debug tests passed with the full-preview assertion, including funded morph and Witness Protection. Full digest below and all non-timing fields matched. Uninstrumented steps 3.039874 s / 26,402,060,839 instructions (+0.35% vs head), search 36.996 s / 287,269,212,888 (+0.08%). No global win claimed. See measure.jsonl, opt.jsonl, opt-alloc.jsonl, opt-pair.log. No more optimization slices.

Pre-optimization baseline follows.

CARGO_BUILD_JOBS=2 under the native build lock, repeat with --allocations for traffic. Raw final.jsonl digest d46efaaa881da6820f9ed7563fd430a1b3d25c58b6a3b2e58d13638486fa05fc.

    cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- --sizes 4,8,16 --layers actions,step,observe,characteristics,hypothesize mkm-delve mkm-inheritance mkm-dots mkm-voltstrider mkm-maze mkm-masquerade mkm-tokens mkm-disguise mkm-dress-down

Median µs of three samples

| shape and operation | 4 | 8 | 16 |
|---|---:|---:|---:|
| Scene + Orb, 3N graveyard, Treasure Cruise payment choice |24.58|26.79|30.96|
| Inheritance Pyroclasm resolution |31.92|40.25|62.29|
| Inheritance priority, 2N Bolt grants + pass |5.29|9.75|21.50|
| Connecting the Dots return N |16.33|19.21|25.04|
| Voltstrider attack trigger with N linked Bolts |23.50|26.71|37.38|
| Maze first target, X=N/2 |8.92|9.42|12.25|
| Maze tapped cold characteristics |1.17|1.71|2.54|
| Masquerade wipe |27.17|36.29|50.83|
| Masquerade graveyard target choice |15.17|17.25|23.71|
| Attacking tokens observe |5.33|6.46|9.54|
| Attacking tokens hypothesize both seats |456.04|700.67|1240.38|
| Assemble + disguise actions |4.46|5.08|6.38|
| Assemble + disguise hypothesize both seats |826.62|1082.58|1647.92|
| Same with Dress Down actions |27.29|58.12|151.25|
| Same with Dress Down observe |29.96|61.58|157.29|

Cryptex and A Killer Among Us remain absent from the catalog. The first and token rows are controls only. No evidence for evidence-as-mana, secret-choice privacy or policy-viewers (Python feature). An exploratory Inheritance extension to 24 and 32 missed the resolution checkpoint, so only the requested sizes are used. At 4/8/16 verified 9/17/33 granted priority actions. No engine edits.

### Engine performance review — Pass 1 (`cfdd1ac70`, decision: `iterate`)

**What held:**
- **Behavior-identical:** all curated digests match base (`fc923a8e8`) verbatim (`bench_steps`: 119,452 steps, 512 games, 0 capped, digest `143573614047661880`; `bench_search`: action counts, simulations 6400/6912/6464, cap hits 0, digests `315857608085864485` / `4742163620004439216` / `17561986124750677614`, BLAKE3 score digests). `bench_states` digest (`d46efaaa881da6820f9ed7563fd430a1b3d25c58b6a3b2e58d13638486fa05fc`) and all non-timing output/witness fields match pre-opt `measure.jsonl`.
- **Target speedup:** `mkm-dress-down` (16 Concealed Weapons under Dress Down) dropped from 157.33 → 6.29 µs (`actions`, 25×), 165.2 → 12.37 µs (`observe`), 345.6 → 37.54 µs (`step:cast`), 0 preview board rebuilds, allocations 13/17/26 (1632/1920/3776 B) matching the `mkm-disguise` control.
- **Semantic soundness:** `only_creature_ability_loss` preconditions (`removes_abilities && !has_effects && !has_attachments && all nodes unconditional creature-only LoseAllAbilities`, `masked_copy().is_none()`, and `face_under_mask` static allowlist) hold and are cross-checked by `debug_assert!(!self.face_up_loses_abilities(id, object))`.
- **Scaling check across all MKM shapes:** `mkm-inheritance granted actions` (4.79/9.17/20.29 µs at N=4/8/16, 16/8=2.21) was checked against `grants1.jsonl` N=20 (40 exiled Bolts: 23.92 µs, 0.60–0.70 µs/Bolt; 4/5/7 allocs as `ExilePlays.objects: SmallVec<[ObjectId; 16]>` spills above 16) — linear O(N), not quadratic. All other touched MKM shapes scale linearly or sublinearly in time and allocations.

**What did NOT hold (requires `iterate`):**
1. **Unprofiled global regression introduced by `cfdd1ac70` (cross-crate de-inlining of `Object::is_face_down`):**
   - `cfdd1ac70` refactored `Object::is_face_down` (`managym/state/src/game_object.rs:1210`) to call `self.face_under_mask().is_some()` without `#[inline]` on either method. Without LTO in release builds, `Object::is_face_down` stopped cross-crate inlining into `managym-engine`: `nm` confirms `__ZN13managym_state11game_object6Object12is_face_down` is newly emitted out-of-line in HEAD (absent in base), and `otool -tV` on `bench_steps` shows `is_face_down` call sites jumped from 17 (all `is_face_down_in_exile`) in base to **85** (+68 cross-crate `bl` calls across `Observation`, `sba`, `action`, `proposed_event`).
   - Same-machine paired uninstrumented release `bench_steps` (`/usr/bin/time -l`, mini-heart): base `26,237,600,487` (re-run #2: `26,240,181,607`) → pre-opt `61108ec15` `26,310,545,983` (+0.28%) → `cfdd1ac70` `26,402,060,839` (re-run #2: `26,409,257,703`; **+91.5M / +0.35% from `cfdd1ac70` alone**, **+0.64% vs base**). `bench_search`: base `286,755,219,068` → `61108ec15` `287,031,952,882` (+0.10%) → `cfdd1ac70` `287,269,212,888` (**+237.3M / +0.08% from `cfdd1ac70` alone**, **+0.18% vs base**).
   - **Fix:** mark `Object::is_face_down` and `Object::face_under_mask` `#[inline]` in `managym/state/src/game_object.rs`, and hoist the `only_creature_ability_loss` node scan in `managym/src/flow/layers.rs` behind a `#[cold]`/`#[inline(never)]` helper gated on `removes_abilities && !has_effects && !has_attachments` so `evaluate_board` stays compact on ordinary boards.
2. **Remaining easy headroom on the touched paths:**
   - `loses_turn_up_ability` (`managym/src/flow/action.rs:2188`) only short-circuits `!face.types.is_creature()`; face-down creatures (e.g. `Grim Haruspex`) under `Dress Down` still pay the `O(N^2)` `fork_observed()` + `evaluate_board` per offer even though `only_creature_ability_loss` already proved every phased-in creature unconditionally loses abilities. Return `face.types.is_creature()` when `only_creature_ability_loss && !self.is_phased_out(id)` (cross-checked by `debug_assert_eq!`).
   - `proposed_event.rs:3644` calls `recorded_object_matches_predicate` twice on every sacrifice (`Food` subtype + `Artifact` type). Combining the LKI/live lookup into one read removes the redundant per-sacrifice lookup contributing to the `base → 61108ec15` +0.28% `bench_steps` delta.

**Pre-existing global hotspots (out of scope for `card-perf`; no additional Work filed per task directive):**
- `bench_steps.sample`: `Observation::permanent_data` (140 samples), `_platform_memmove` (87), `evaluate_board` (26).
- `bench_search.sample`: `priority_actions` (63), `evaluate_board` (41), `advance_event_batch` (30).
- Re-verify uninstrumented same-machine `bench_steps` + `bench_search` retired instructions (expect `bench_steps` to recover the ~91.5M regression back toward base) and `bench_states` digest after applying the fixes.

- Engine performance pass 2, c59fd5fdc — advance. Inlined mask reads (16 matching calls, no separate Object::is_face_down symbol), isolated the cold scan, extended Dress Down to phased-in creature faces with a debug preview check, and combined sacrifice reads. Focused rustfmt and 16 debug tests passed. mini-heart /usr/bin/time -l uninstrumented release fc923a8e8 → c59fd5fdc steps 26,249,469,059 → 26,295,237,771 (+0.174%, 2.98 → 3.29 s wall, 2.94 → 2.95 s user), search 286,693,546,065 → 286,709,790,146 (+0.006%, 36.73 → 36.84 s wall), all non-time fields match cfdd1ac70 and base. All 175 bench_states records match opt.jsonl excluding ms, Dress Down actions 4/8/16 at 4.54/5.04/6.33 µs, zero preview boards. Raw recovery-{base,head}.log and recovery.jsonl. Linux paired timing remains with CI Engine Budget.

### Engine performance review — Pass 2 (`c59fd5fdc`, decision: `advance`)

**What held:**
- **Global regression recovered and verified on same-machine uninstrumented release binaries (`fc923a8e8` vs `c59fd5fdc`, mini-heart arm64):**
  - `nm` confirms no out-of-line `Object::is_face_down` or `Object::face_under_mask` symbol in `bench_steps`, `only_creature_ability_loss` is isolated out-of-line (`#[cold] #[inline(never)]`), and `otool -tV` confirms `is_face_down` call sites returned to **17** (matching base **17**, down from **85** in `cfdd1ac70`).
  - `bench_steps` retired instructions: Pass 2 paired log `26,249,469,059 → 26,295,237,771` (`+45.8M` / `+0.174%`, elapsed `2.899 → 2.892 s`); independent paired re-run `26,253,969,777 → 26,299,890,038` (`+45.9M` / `+0.175%`, elapsed `3.101 → 2.973 s`, cycles `9.39B → 9.18B`, peak memory `36.13 → 36.18 MB`). This recovers ~110M retired instructions from `cfdd1ac70` (`26.40–26.41B`) and beats pre-opt `61108ec15` (`26,310,545,983`, `+0.278%`) by ~15M instructions.
  - `bench_search` retired instructions: `286,693,546,065 → 286,709,790,146` (`+16.2M` / `+0.006%`, total `36.589 → 36.474 s`, worst `0.888 → 0.879 s`, cycles `112.11B → 111.32B`) — recovers ~559M instructions from `cfdd1ac70` (`287.27B`) and ~322M from `61108ec15` (`287.03B`), flat against base.
  - All curated digests match verbatim: `bench_steps` (`games: 512`, `capped: 0`, `steps: 119452`, `digest: 143573614047661880`) and `bench_search` (all 3 seeds: `action_counts`, `cap_hits: 0`, `simulations: 6400/6912/6464`, digests `315857608085864485` / `4742163620004439216` / `17561986124750677614`, and BLAKE3 score digests).
- **Target speedup and scaling hold across all 175 `bench_states` records:**
  - `recovery.jsonl` digest (`d46efaaa881da6820f9ed7563fd430a1b3d25c58b6a3b2e58d13638486fa05fc`) and all 175 non-timing records match `opt.jsonl` verbatim (`0` diffs). Compared to pre-opt `measure.jsonl`, only the 12 `mkm-dress-down` records change, strictly in work counters (`boards` `4/8/16 → 0` for `actions`/`observe`, `9/17/33 → 1` for `step:cast`, `2/2/2 → 1` for `step:choice`), with identical `output` and `witness_digest`.
  - `mkm-dress-down` at N=4/8/16: `actions` `4.54 / 5.04 / 6.33 µs` (25× vs pre-opt `157.33 µs`, matching `mkm-disguise` `4.54 / 5.08 / 6.42 µs`), `observe` `8.29 / 9.04 / 12.29 µs` (12.8× vs `157.29 µs`).
  - No superlinear growth across any of the 53 `(state, checkpoint, layer)` series (`16/8` ≤ `2.17`; `mkm-inheritance/granted/actions` already confirmed linear O(N) at N=20).
- **Semantic soundness & verification:**
  - `loses_turn_up_ability` (`managym/src/flow/action.rs:2188`) requires `only_creature_ability_loss && masked_copy().is_none() && !is_phased_out(id)` and a `face_under_mask` whose statics are exclusively `Morph`, `Disguise`, or `StaticScope::Attached` (inert when `!has_attachments`); `only_creature_ability_loss` (`managym/src/flow/layers.rs:2033`) requires `removes_abilities && !has_effects && !has_attachments` with every node unconditional `Layer::Ability LoseAllAbilities` over `StaticScope::Matching { whose: ANY, predicate: creature(), another: false }`. Cross-checked via `debug_assert_eq!(loses, self.face_up_loses_abilities(id, object))`.
  - `proposed_event.rs:3643` combines the duplicate sacrifice `Food`/`Artifact` checks into one live (`board.view(id)`) / LKI (`lki.battlefield`) / `source_base` inspection, semantically equivalent to `recorded_object_matches_predicate` (`Food` is not a creature type).
  - Verified `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` clean and 16 focused debug tests (`dress_down`, `concealed_weapon`, `krovod`, `detectives_satchel`) passing in 0.10 s with debug preview assertions active.

**Ruled out / deferred:**
- Remaining `+0.174%` (`+45.8M` instructions) in `bench_steps` vs `+0.006%` (`+16.2M`) in 10×-larger `bench_search` reflects catalog/startup growth from the 22 new MKM cards and `PlayerTurnHistory.artifacts_sacrificed`, not a per-step hot-loop regression; no worthwhile headroom remains on touched MKM paths.
- Pre-existing global hotspots (`Observation::permanent_data`, `_platform_memmove`, `priority_actions`, `evaluate_board`, `advance_event_batch`) remain out of scope for `card-perf` (no additional Work filed per task directive).
- Linux paired timing remains deferred to CI `Engine Budget`.
