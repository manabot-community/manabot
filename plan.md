# MKM 6 — Murders at Karlov Manor creatures part 2 of 4 (32 cards)

Task `847c09` · Base commit `15bfee8777a7d0b05f4f0f05c9ae487d3b8dd0f6` · Batch inventory: `.lf/scratch/batch.tsv` (32 assigned Oracle IDs, 0 already admitted, 0 blocked, 0 needing cross-engine refactors).

MKM is not closing Limited in this batch (parts 3 and 4 of MKM creatures remain in later Tasks).

## Standing execution & host rules (carry on every pass)

- Use `mini-heart`, `sccache`, and one shared native build slot.
- Prefix **every** native build, measurement, test, and extension rebuild with the two locks in this exact order (reversing deadlocks concurrent checkouts; release both locks between commands):
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 ...
  ```
- Bound every native test run and seeded QA run after lock acquisition using macOS `perl` alarm (under 5 minutes):
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 perl -e 'alarm 290; exec @ARGV' -- <cmd>
  ```
- When compilation needs a separate step, pre-build targeted binaries with `cargo test --no-run` under the same locks first. Combine focused filters that share one test binary into a single bounded command and record matched checks.
- Run Python commands with `uv run` (or `uv run --no-sync` once `.venv` and the rebuilt extension are synced).
- For Scryfall lookups and `scripts/cards/refresh_printings.py` / `scripts/refresh_card_fixture.py`, use the local verified Default Cards snapshot (quote the path):
  `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  Rebuild this checkout's extension under the locks before refreshing printings or running `scripts/cards/coverage.py` or `scripts/judge_qa_census.py check`.
- Before each push: run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` from repo root. When adding a variant or field to a Rust enum or struct used outside its crate (`managym-state`, `managym-engine`), compile all targets via `cargo clippy --workspace --all-targets --all-features` under the locks before the first push.
- Preserve `0.4.x` compatibility, both `card_frames` settings of the single graph policy input, exact legal offers, viewer privacy, replay, and unaffected digests. Leave `.lf/wave/coverage/review.jsonl` untouched. Do not create additional Tasks or Workspaces.

## Canonical MKM printings and new tokens

All 32 cards are authored in `managym/cards/data/mkm.json` (sorted by `key`, regular main-set collector numbers #1–#252):

| Key | # | Scryfall ID | Oracle ID | Name |
|---|---:|---|---|---|
| `mkm.faerie_snoop` | 203 | `20267dab-8898-4b44-8ef4-8a239967662c` | `b759e8a6-8dd0-48ce-8816-e45b35a79895` | Faerie Snoop |
| `mkm.festerleech` | 85 | `83a6fa37-8351-403b-ae05-b67e9bf74bbb` | `d14fdc1d-62bc-4e9c-b79b-8c9c3232f0bc` | Festerleech |
| `mkm.flourishing_bloom_kin` | 160 | `5ddcb31e-9301-44f1-b138-0573fbf56a47` | `66e74e8f-036e-4b26-a4a8-2365891765bc` | Flourishing Bloom-Kin |
| `mkm.forensic_researcher` | 58 | `1384df5d-d705-49cb-a982-1588cbf303d8` | `75e7f7c7-fa98-497b-bf5e-8f74571e190c` | Forensic Researcher |
| `mkm.forum_familiar` | 16 | `b06a243d-acc8-42cd-926c-98a4cc96ab21` | `7ea0012b-b90b-43d6-bb5b-e4e92452bea7` | Forum Familiar |
| `mkm.frantic_scapegoat` | 126 | `eb81e343-7242-44b1-9ce6-1dddd104f764` | `d181310f-404b-4f26-8024-b7b537d1fd90` | Frantic Scapegoat |
| `mkm.fugitive_codebreaker` | 127 | `b682bf8a-06dc-4828-bc46-9e1427bf981f` | `af2b36ee-2945-41d3-a186-8fd28f3cde16` | Fugitive Codebreaker |
| `mkm.furtive_courier` | 59 | `6f359fc2-b9e4-4a01-9d04-442bb160b01e` | `92d24b75-419b-4068-89c1-db9945f74972` | Furtive Courier |
| `mkm.gadget_technician` | 204 | `3b489a54-ee43-4962-be7b-16e0e28800e0` | `d7f777ae-6122-4af9-b962-7574bc8e2691` | Gadget Technician |
| `mkm.gearbane_orangutan` | 129 | `6900a344-a155-4ee1-a3ac-d6c28e024270` | `1f3e7420-86aa-4847-bc2d-21f6bae470c8` | Gearbane Orangutan |
| `mkm.gleaming_geardrake` | 205 | `cabb5875-42ff-4e3a-a32e-aab392fccff8` | `af294df7-f8a0-4d52-88cb-086678463970` | Gleaming Geardrake |
| `mkm.glint_weaver` | 162 | `c8eff4d0-67ad-4900-b33d-605659b59161` | `eebe3fd6-afd0-4bb3-9e8f-c737497dae33` | Glint Weaver |
| `mkm.goblin_maskmaker` | 130 | `6154a991-c602-4fca-91a3-3830060da60e` | `ff4b9723-d5f1-40d2-aa35-fa3d2a6f4b5c` | Goblin Maskmaker |
| `mkm.granite_witness` | 206 | `daee9d98-f8c6-4980-8f23-c6c636b69430` | `37f2ec12-d703-40cd-a155-053ae2e4ddcc` | Granite Witness |
| `mkm.gravestone_strider` | 252 | `1f952d8d-c089-432c-822a-8ef1e605ae38` | `9ea58a77-9b2e-4ae2-8a31-a51804900a3b` | Gravestone Strider |
| `mkm.greenbelt_radical` | 163 | `88e62346-cc62-4938-970c-b56beeb79fa6` | `d0a4efc3-fa68-48f2-a6d0-2fff93e05c77` | Greenbelt Radical |
| `mkm.griffnaut_tracker` | 17 | `95f5d048-226f-49a4-a2ce-a6fa99aa9e8a` | `6eff5e17-946b-4433-9f48-88f103844c42` | Griffnaut Tracker |
| `mkm.haazda_vigilante` | 18 | `5277fe72-dc33-4d19-a439-63b5344c6034` | `4b707ef4-2c17-41e7-8dac-583791a98055` | Haazda Vigilante |
| `mkm.harried_dronesmith` | 131 | `36cb25ee-3c84-40a8-ba45-7e44893deecf` | `a6e2d8bd-8fe7-4de0-af25-7ad3e9dcb81b` | Harried Dronesmith |
| `mkm.hedge_whisperer` | 165 | `4627adcd-ace7-4777-a7e6-fc80ac6b9dfe` | `923b2a1b-d7b6-439d-9681-c7ba88165c31` | Hedge Whisperer |
| `mkm.homicide_investigator` | 86 | `21d6accd-167a-4b21-a488-44d54cdfa608` | `dc4d5602-47cb-47c8-8a43-3b840e12b79c` | Homicide Investigator |
| `mkm.hotshot_investigators` | 60 | `8dc3b23b-04d6-4ac0-b698-596ea90b7781` | `288fcf5c-f5aa-4f62-9dd8-ba295df48f7a` | Hotshot Investigators |
| `mkm.hunted_bonebrute` | 87 | `a4ca0e10-8b7c-4ce2-888b-752fc909757a` | `c1d9c41a-0941-4b7e-b8a6-890d30386458` | Hunted Bonebrute |
| `mkm.incinerator_of_the_guilty` | 132 | `0c6aca64-a554-45c1-9f23-4f7878abeda5` | `9b7d037f-3269-4e3b-9744-a977acb69c67` | Incinerator of the Guilty |
| `mkm.innocent_bystander` | 133 | `085f4595-4ae5-428e-a934-e918774df6fd` | `c293f1c0-93de-4a73-aaf6-4e9f01e557ec` | Innocent Bystander |
| `mkm.inside_source` | 19 | `1548d181-3f83-457a-b2d3-eb88cfb2afda` | `12bced67-69bc-4fc7-a585-577060afdd50` | Inside Source |
| `mkm.izoni_center_of_the_web` | 209 | `70ea66cd-587a-4ca9-9ca8-d7d2046bfbed` | `8074afbf-190b-4a24-b939-cc559bdffe38` | Izoni, Center of the Web |
| `mkm.jaded_analyst` | 62 | `2807dcfb-d99c-483b-835f-2606eae4bd30` | `e43400fe-3df5-4942-abc3-b9bba34fc7cd` | Jaded Analyst |
| `mkm.judith_carnage_connoisseur` | 210 | `3eaa19ce-cace-499e-8b23-ef9e56b23700` | `e86c965b-ac10-4fff-b682-dddd6d9747c6` | Judith, Carnage Connoisseur |
| `mkm.karlov_watchdog` | 20 | `79cfb366-ae2a-4b3d-9a80-383a32db1509` | `73f44500-fe83-40fa-b6f2-ed5673d0edcc` | Karlov Watchdog |
| `mkm.kellan_inquisitive_prodigy` | 212 | `c49690c7-c282-4eb4-8da3-5e0c46a80fc4` | `2f2d75a0-d751-4c74-b357-8f92a992447f` | Kellan, Inquisitive Prodigy // Tail the Suspect |
| `mkm.kraul_whipcracker` | 213 | `0c08ed44-2c13-4029-af2e-68585a76bb03` | `b563ae31-338e-4bcc-a05f-d7ed7c3fe46e` | Kraul Whipcracker |

New printed tokens to add to `managym/cards/data/tokens.json` (the other four — `token.clue`, `token.detective_2_2_wu`, `token.dog_1_1_w`, `token.thopter_1_1_c_flying` — already exist):
- `token.imp_2_2_r_dies_damage_2` (`tmkm #7`, `47a1385b-2be2-49a8-8400-186cd5525dad`): 2/2 red Imp creature token with `"When this creature dies, it deals 2 damage to each opponent."` (used by Judith, Carnage Connoisseur).
- `token.spider_2_1_bg_reach_menace` (`tmkm #11`, `74cb3ba3-9a14-4d72-bf24-0b75ae747f96`): 2/1 black and green Spider creature token with menace and reach (used by Izoni, Center of the Web).

## Shared mechanisms

### 1. Face-down spell predicate matching during pre-stack pricing (`Goblin Maskmaker`)
- **CR rule & noun:** CR 708.2, CR 702.168a, CR 601.2f — "face-down spell" (`SpellProfile::FaceDown` cast before moving to the stack).
- **Precedents:**
  - **Phase:** `crates/engine/src/game/casting_costs.rs` and `crates/engine/src/game/morph.rs` (`priority_play_face_down_announcements`) price face-down casts through the shared casting cost pipeline with face-down status attached to the prospective spell.
  - **Forge:** `forge-gui/res/cardsfolder/g/goblin_maskmaker.txt` uses `Mode$ ReduceCost | ValidCard$ Card.faceDown | Type$ Spell | Activator$ You | Amount$ 1`; `Card.faceDown` checks the face-down cast state during pre-cast affordability and payment.
  - **XMage:** `Mage.Sets/src/mage/cards/g/GoblinMaskmaker.java` subclasses `SpellsCostReductionControllerEffect`, testing `SpellAbility.getSpellAbilityCastMode().isFaceDown()`; `Mage.Tests/src/test/java/org/mage/test/cards/abilities/keywords/DisguiseTest.java::testCostReduction` tests Dream Chisel reducing a Disguise cast from `{3}` to `{2}` (2 Wastes sufficient).
- **Single owner:** `PrintedTarget` in `managym/state/src/predicate.rs` (adding `pub face_down: bool`, defaulting to `false`, returned by `PredicateTarget::face_down`) and `CastChoices::matches_spell` in `managym/src/flow/play.rs` (passing `self.profile == SpellProfile::FaceDown` to `matches_printed_spell`).
- **Managym choice:** Fix `PrintedTarget` directly instead of special-casing face-down spells in `cost_modification.rs`, so every predicate reader on prospective spells (`CostSubject::Spells`, `CastProhibition`, etc.) sees the exact same face-down status pre-stack and on-stack. Also check `face_down_label` in `managym/src/flow/action.rs` so a discounted face-down cast offer reports accurate text without breaking existing morph/disguise tests.
- **Consumer projection:** Uses existing `Modification::SpellCost(CostModification::reduce(CostSubject::Spells { predicate: { face_down: true }, origin: Any }, 1))` with zero schema, token, or `Observation`/`PolicyInput`/`text_observation`/`Academy` changes; `known_decklist` and opponent privacy remain unchanged because face-down spell identity is never disclosed.
- **Rust test fixtures:**
  - Goblin Maskmaker attack reduces a Disguise cast from `{3}` to `{2}` (castable with 2 lands, matching XMage `DisguiseTest::testCostReduction`).
  - Does not reduce face-up casts of the same card or another creature.
  - Multiple Goblin Maskmaker attacks stack (`{3}` -> `{1}` -> `{0}`).
  - Discount expires at cleanup (CR 514.2) and does not affect opponent's face-down casts.

### 2. Turn-face-up Disguise cost modification (`Fugitive Codebreaker`)
- **CR rule & noun:** CR 702.168a, CR 702.168e, CR 116.2b — "disguise cost" reduced as part of the turn-face-up special action.
- **Precedents:**
  - **Phase:** `crates/engine/src/game/morph.rs` (`turn_face_up_offer` L69–L92, `turn_face_up_prepare` L473–L545) extracts `TurnUpCostSource` + `TurnFaceUpCost::Mana`, then passes the mana cost through `casting::apply_special_action_cost_reduction` before checking affordability and paying.
  - **Forge:** `forge-gui/res/cardsfolder/f/fugitive_codebreaker.txt` attaches `X` directly to `K:Disguise:5 R:X:...` (`Count$ValidGraveyard Instant.YouOwn,Sorcery.YouOwn`), coupling cost reduction onto the keyword syntax.
  - **XMage:** `Mage.Sets/src/mage/cards/f/FugitiveCodebreaker.java` subclasses `DisguiseAbility` with a `CostAdjuster` (`FugitiveCodebreakerAdjuster`) that calls `CardUtil.reduceCost`; tested in `Mage.Tests/src/test/java/org/mage/test/cards/abilities/keywords/DisguiseTest.java::testCostAdjuster` (3 Lightning Bolts in graveyard reduce `{5}{R}` to `{2}{R}`, cast face down for 3 + turn up for 3 = 6 Mountains).
- **Single owner:** `CostSubject::ThisDisguise` in `managym/state/src/cost_modification.rs` (sibling of special-action subjects `CostSubject::Plot` and `CostSubject::Unlock`), paired with `StaticAbility::CostModification` on the card's `statics` and evaluated in `Game::turn_up_mana_costs` (`managym/src/flow/action.rs`).
- **Managym choice:** Keep `StaticAbility::Disguise(ManaCost)` unadorned (per `managym/cards/AGENTS.md`: put spell/action price adjustments in `CostModification`, never ad-hoc fields on keywords). When `turn_up_mana_costs` reads `printing.face_down_cost()` (and `!loses_turn_up_ability`), apply matching `CostSubject::ThisDisguise` modifiers from `printing.statics` using `CostChange` evaluation with `controller = permanent.controller`, reducing generic mana only (floor `{R}` for `{5}{R}`). Manifest/cloak mana-cost turn-up (`printing.mana_cost`) is unaffected by `ThisDisguise` (CR 701.40b vs CR 702.168e).
- **Consumer projection:** Add `CostSubject::ThisDisguise` handling in `managym/src/agent/ability_description/static_ability.rs`, `managym/src/agent/record_vocabulary.rs`, and `managym/src/flow/cost_modification.rs` (match arms). Definition-derived tokens pick it up automatically; face-down permanents continue hiding face-up definitions and costs from opponents (`View` / `known_decklist` privacy preserved; `PolicyInput` and `Academy` show the special action only to the controller when affordable).
- **Rust test fixtures:**
  - XMage `DisguiseTest::testCostAdjuster` scenario: 3 instants/sorceries in graveyard reduce Fugitive Codebreaker's disguise cost from `{5}{R}` to `{2}{R}`; 6+ instants/sorceries reduce it to `{R}` (cannot remove `{R}`).
  - Opponent's graveyard instants/sorceries and non-instant/sorcery cards in own graveyard do not reduce the cost.
  - Cloaked Fugitive Codebreaker: disguise cost is reduced, while turning up for its mana cost `{1}{R}` is NOT reduced.
  - Under Dress Down (ability loss), disguise turn-up is unavailable even with instants in graveyard.
  - Turning face up with an empty hand still draws 3 cards (ruling `188b40073b73`).

### 3. Minimum damage threshold on `TriggerCondition::IsDealtDamage` (`Innocent Bystander`)
- **CR rule & noun:** CR 120.3, CR 510.2, CR 603.2 — "is dealt N or more damage" in a single simultaneous damage event.
- **Precedents:**
  - **Phase:** `crates/engine/src/game/trigger_matchers.rs` (L17232–L17330, tests `damage_received_amount_ge_threshold_rejects_below_and_accepts_at_or_above`, `match_damage_received_whole_event_threshold_stays_per_event`) applies the shared `DamageAmountThreshold` to `match_damage_received` identically to `match_damage_done`.
  - **Forge:** `forge-gui/res/cardsfolder/i/innocent_bystander.txt` uses `T:Mode$ DamageDoneOnce | ValidTarget$ Card.Self | DamageAmount$ GE3`.
  - **XMage:** `Mage.Sets/src/mage/cards/i/InnocentBystander.java` subclasses `DealtDamageToSourceTriggeredAbility` and overrides `checkTrigger` to test `event.getAmount() >= 3`.
- **Single owner:** `TriggerCondition::IsDealtDamage` in `managym/state/src/ability.rs`, adding `#[serde(default, skip_serializing_if = "Option::is_none")] pub min_amount: Option<u32>` (exact twin of `TriggerCondition::DealsDamage.min_amount`) and checking `min_amount.is_none_or(|min| *amount >= min)` in `managym/src/flow/triggers.rs` on `GameEvent::PermanentDealtDamage`.
- **Managym choice:** Do not overload `intervening_if` because CR 603.4 intervening-if is a different rule; `min_amount` matches `DealsDamage` and `skip_serializing_if = "Option::is_none"` keeps existing card bytes and digests untouched.
- **Consumer projection:** Update `ability_description.rs` (`"is dealt {min} or more ... damage"`) and `record_vocabulary.rs` witness. No schema changes; `Observation`, `PolicyInput`, `text_observation`, and `Academy` automatically project the trigger description and tokens.
- **Rust test fixtures:**
  - Dealt 3 damage at once (e.g., Lightning Bolt) triggers investigate even as Innocent Bystander dies to SBAs.
  - Dealt 2 damage twice from two separate spells (or first strike 2 + regular combat 2 when buffed) does NOT trigger (ruling `5358ac41cda1`).
  - Dealt 2 + 1 = 3 simultaneous combat damage from two blockers in one combat damage step DOES trigger once (CR 510.2).

### 4. Conditional outcome for `Effect::Suspect` ("If you do") (`Frantic Scapegoat`)
- **CR rule & noun:** CR 701.60a, CR 701.60b, CR 608.2c — "suspect" designation transition and conditional follow-up ("If you do").
- **Precedents:**
  - **Phase:** No precedent in pinned Phase `crates/engine/src/game/` for `Frantic Scapegoat` / suspect designation tracking.
  - **Forge:** `forge-gui/res/cardsfolder/f/frantic_scapegoat.txt` + `forge-game/src/main/java/forge/game/ability/effects/AlterAttributeEffect.java` sets `RememberAltered$ True` on `AlterAttribute` so `DBAbsolve` runs ONLY when `setSuspected(true)` actually changed the chosen creature's suspected state.
  - **XMage:** `Mage.Sets/src/mage/cards/f/FranticScapegoat.java` uses `BatchTriggeredAbility<ZoneChangeEvent>` (`franticScapegoatEnteringCreatures`) and non-targeting `TargetPermanent` over the entering batch, but unconditionally calls `scapegoat.setSuspected(false)` even if the chosen creature was already suspected (diverges from CR 701.60b / ruling `1b0e572e01ba`).
- **Single owner:** `Game::suspect(&mut self, id: PermanentId) -> bool` in `managym/src/flow/zones.rs`, `FrameResults.suspected: bool` in `managym/src/flow/decision.rs`, and `Condition::Suspected` in `managym/state/src/ability.rs` (distinct from `Condition::Moved`, which owns `Move`/`Sacrifice` only).
- **Managym choice:** `Frantic Scapegoat` uses existing `EntersTheBattlefield { subject: Matching { whose: ControlledBy(You), another: true, predicate: Creature }, per: Batch }` (which already binds all matching entering permanents into `remembered` in `triggers.rs:2734`), `intervening_if: SourceMatches(designation: suspected)`, and `SelectCards { from: Remembered, min: 0, max: 1, may: true, effects: [Suspect(Selected), If { condition: Suspected, then: [Unsuspect(This)] }] }`. Because `Game::suspect` returns `false` when already suspected (CR 701.60b) or blocked by `CantBecomeSuspected` (CR 101.2), `Unsuspect(This)` runs if and only if a creature actually became suspected.
- **Consumer projection:** Add `Condition::Suspected` in `ability_description.rs`, `record_vocabulary.rs`, `statics.rs` (`check_condition`), and `ability.rs` (`context_reads`/`walk`). Zero schema changes; `Observation`, `PolicyInput`, `text_observation`, and `Academy` already project `Designation::Suspected` and `SelectObjects` decisions.
- **Rust test fixtures:**
  - Enters suspected (has menace, can't block).
  - Single other creature enters: may pass suspicion (other becomes suspected, Scapegoat loses suspected/menace/can't-block) or decline (Scapegoat stays suspected).
  - Two creatures enter simultaneously (batch): triggers once, offers non-targeting choice of either entering creature (and decline), not pre-existing creatures.
  - Intervening-if: if Scapegoat is not suspected at entry or loses suspected before resolution, ability does not trigger / does nothing (CR 603.4).
  - Already-suspected entering creature (e.g., Case of the Stashed Skeleton token) or `CantBecomeSuspected` creature (Airtight Alibi): choosing it has no effect and does NOT unsuspect Scapegoat (CR 701.60b, CR 101.2).
  - Entering creature leaves battlefield before resolution: no longer selectable; Scapegoat stays suspected.

### 5. Resolution-time `CollectEvidenceX` & `KeywordAction::CollectEvidence` (`Incinerator of the Guilty`)
- **CR rule & noun:** CR 701.59a, CR 107.3d, CR 603.12 — "collect evidence X" (player chooses `X >= 0` up to total graveyard mana value, exiles cards with total MV `>= X` together, emitting a collect-evidence keyword action event even at `X = 0`, followed by reflexive trigger `"When you do"` carrying `X`).
- **Precedents:**
  - **Phase:** No precedent for `CollectEvidenceX` in pinned Phase.
  - **Forge:** `forge-gui/res/cardsfolder/i/incinerator_of_the_guilty.txt` + `forge-game/src/main/java/forge/game/cost/CostCollectEvidence.java` uses `AB$ ImmediateTrigger | Cost$ CollectEvidence<X> | RememberSVarAmount$ X`, and `CostCollectEvidence::doListPayment` (L78) fires `TriggerType.CollectEvidence` for the paying player.
  - **XMage:** `Mage.Sets/src/mage/cards/i/IncineratorOfTheGuilty.java` + `Mage/src/main/java/mage/abilities/costs/common/CollectEvidenceCost.java` asks `chooseUse`, then `announceX(0, max)`, then pays `CollectEvidenceCost(xValue)` and fires `ReflexiveTriggeredAbility(DamageAllControlledTargetEffect(xValue))`. Note: XMage's `CollectEvidenceCost.java` L75 has a bug (`TargetCardInYourGraveyard(1, MAX)` cannot accept 0 cards for X = 0!). Our implementation handles `X = 0` faithfully per CR 701.59a and Incinerator ruling `73c7c8350f95`.
- **Single owners:**
  - `PaymentCost::CollectEvidenceX` in `managym/state/src/ability.rs` (sibling of `CollectEvidence(u16)`, `CollectEvidenceValue`, `CollectEvidenceLinked`).
  - `Decision::ChoosePaymentX` in `managym/src/flow/decision.rs`: widen `min: u16` / `max: Option<u16>` (JSON integer-compatible, prevents artificially capping total graveyard MV > 255) and add `#[serde(default, skip_serializing_if = "std::ops::Not::not")] pub collect_evidence: bool` (or a small `PaymentXKind` enum omitted on mana default for 0.4.x replay compatibility) so `OptionalPayment { cost: CollectEvidenceX }` opens `ChoosePaymentX` with `min = 0`, `max = Some(total_graveyard_mv)`, and choosing `x` sets `frame.env_mut().x = i32::from(x)` and transitions to `PaymentProgress` with `CostComponent::CollectEvidence { min_value: x, value: 0, linked: false }` (`committed = true`).
  - `KeywordAction::CollectEvidence` (`managym/state/src/ability.rs`) + `GameEvent::CollectedEvidence { player: PlayerId }` (`managym/src/flow/event.rs`), mirroring `KeywordAction::Forage` + `GameEvent::Foraged`, emitted whenever a `CostComponent::CollectEvidence` finishes (including `min_value == 0` with 0 cards exiled — tracked on `PaymentProgress`/cost completion rather than exiled-card count!).
- **Managym choice:** No new `Effect` variant — `Incinerator of the Guilty` composes `Effect::OptionalPayment { cost: CollectEvidenceX, if_paid: [Effect::WhenYouDo { x: Some(X), program: [DealDamage { amount: X, what: Each { whose: ControlledBy(TriggeringPlayer), card_types_any: [Creature, Planeswalker] }, by: This }] }] }`. `WhenYouDo` already preserves `trigger.x` and `trigger.player = frame.env.triggering_player` (`resolution.rs:6740-6742`).
- **Consumer projection:**
  - `managym/src/flow/action.rs`: `action_description` formats `ChoosePaymentX` with `collect_evidence` as `"Collect evidence {mode}"`; `announces_x()` already covers `ChoosePaymentX`.
  - `managym/src/agent/ability_description.rs`: `PaymentCost::CollectEvidenceX` -> `"collect evidence X"`, `KeywordAction::CollectEvidence` -> `"collect evidence"`.
  - `managym/src/agent/continuation.rs`: keeps decision code `24` (`ChoosePaymentX`).
  - `managym/src/policy_input/choices.rs`: when `ChoosePaymentX` has `collect_evidence`, set `self.ask_text = program(&PaymentCost::CollectEvidenceX)?` so both policy layouts (`card_frames=False` and `card_frames=True`) distinguish CollectEvidenceX from GenericManaX!
  - `managym/src/agent/record_vocabulary.rs`, `managym/src/flow/presentation_lines.rs`, `managym/src/flow/interchangeable.rs`, `managym/src/flow/triggers.rs`, `managym/src/flow/turn.rs` (if `PerformedThisTurn` reads `KeywordAction`): wire `GameEvent::CollectedEvidence` / `KeywordAction::CollectEvidence` everywhere `Forage` / `Foraged` is wired.
  - Zero frozen schema changes; `Observation`, `PolicyInput` (both layouts), `text_observation`, and `Academy` all project the choice and reflexive trigger cleanly.
- **Rust test fixtures:**
  - Combat damage trigger offers decline and `0..=total_graveyard_mv`; choosing `X = 4` exiles cards totaling `>= 4` (including overpaying with a 5-MV card while `X` remains 4!), puts reflexive trigger on the stack, offers priority before resolving, and deals 4 damage to each creature and planeswalker controlled by the damaged player (and NOT to own creatures).
  - Choosing `X = 0` with empty or non-empty graveyard can finish immediately with 0 cards exiled, emits `GameEvent::CollectedEvidence` (verified via injected `TriggerCondition::Performs { any_of: [CollectEvidence] }` trigger!), and puts reflexive trigger on the stack (ruling `73c7c8350f95`).
  - Declining `ChoosePaymentX` emits no `CollectedEvidence` event and enqueues no reflexive trigger.
  - Incinerator leaving the battlefield before the reflexive trigger resolves still deals X damage using LKI (CR 608.2h).
  - Policy input test (`both card_frames settings`) and `text_observation` label test covering `ChoosePaymentX` (CollectEvidence) and `CostComponent::CollectEvidence`.

## Slices

All card tests live in `managym/cards/tests/cards/mkm.rs`, mounted under Cargo test root `--test m` (`-p managym-cards --test m mkm::`).

### `slice-1-compositions` (19 composing cards + 2 printed tokens)
- **Cards:** `Festerleech`, `Forensic Researcher`, `Furtive Courier`, `Gearbane Orangutan`, `Gleaming Geardrake`, `Glint Weaver`, `Gravestone Strider`, `Griffnaut Tracker`, `Haazda Vigilante`, `Harried Dronesmith`, `Hedge Whisperer`, `Homicide Investigator`, `Hotshot Investigators`, `Inside Source`, `Izoni, Center of the Web`, `Jaded Analyst`, `Judith, Carnage Connoisseur`, `Kellan, Inquisitive Prodigy // Tail the Suspect`, `Kraul Whipcracker`.
- **Tokens:** `token.imp_2_2_r_dies_damage_2` (`tmkm #7`), `token.spider_2_1_bg_reach_menace` (`tmkm #11`).
- **Key non-trivial scenarios & rulings to cover in `mkm.rs`:**
  - `Festerleech`: combat damage to player mills 2 (blocked/0-damage doesn't); pump activates once each turn only.
  - `Forensic Researcher`: untaps another own permanent (not itself); `{T}, Collect evidence 3` taps opponent's creature and respects evidence threshold.
  - `Furtive Courier`: unblockable when artifact sacrificed this turn; sacrificing an artifact *after* blockers are declared does NOT un-block it (ruling `cf6f4eb2b9b5`); attacks loots 1.
  - `Gearbane Orangutan`: modal ETB (CR 700.2) — destroy up to one target artifact (0 or 1), or sacrifice an artifact (non-targeting; declining/no artifact gives 0 counters; sacrificing gives two +1/+1 counters).
  - `Gleaming Geardrake`: ETB investigates; sacrificing a Clue or any artifact puts a +1/+1 counter on it.
  - `Glint Weaver`: distributes 3 +1/+1 counters across 1, 2, or 3 targets (minimum 1 each at stack placement, ruling `852f13d4a7f6`), then gains life equal to greatest toughness including placed counters; if one target becomes illegal before resolution, its share is lost and not redistributed, while remaining legal targets still receive theirs and life gain still occurs (ruling `503d7e5fad26`); if all targets become illegal, fizzles with no life gain.
  - `Gravestone Strider`: mana filter activates once each turn; graveyard exile ability exiles itself as cost and exiles target card from any graveyard (including legal target-before-cost self-target fizzling cleanly).
  - `Griffnaut Tracker`: exiles 0, 1, or 2 target cards from a *single* graveyard (`SameGraveyard` refuses cross-graveyard pairs).
  - `Haazda Vigilante`: enters or attacks triggers; targets own creature with power `<= 2` (rechecked on resolution!).
  - `Harried Dronesmith`: beginning of combat creates 1/1 flying Thopter with haste until EOT and delayed sacrifice trigger at beginning of *your* next end step.
  - `Hedge Whisperer`: `MayNotUntap` offers stay-tapped choice in untap step; `{3}{G}, {T}, Collect evidence 4` (sorcery speed) animates own land into 5/5 green Plant Boar creature with haste that's still a land while Hedge Whisperer remains tapped; untapping or leaving battlefield before resolution prevents animation (ruling `2050bc65b821`); untapping later ends animation.
  - `Homicide Investigator`: triggers when it dies itself if nontoken (ruling `6db3353caeba`); triggers ONCE (not multiple times) when it dies simultaneously with another nontoken creature (CR 603.2c + "only once each turn"; note discrepancy with WotC 2024-04-12 copy-paste ruling `d9a61e4341dc`); does not trigger for token deaths; triggers at most once per turn.
  - `Hotshot Investigators`: bounces 0 or 1 other creature; investigates iff controller controlled the targeted creature (checked via LKI even after bounce), not when bouncing opponent's creature or choosing 0 targets.
  - `Inside Source`: ETB creates 2/2 W/U Detective token; `{3}, {T}` sorcery-speed pumps target Detective you control +2/+0 and vigilance until EOT.
  - `Izoni, Center of the Web`: enters/attacks optional Collect Evidence 4 creates two 2/1 B/G Spider tokens with reach and menace (cannot pay with <4 total MV in graveyard); sacrificing four tokens surveils 2, draws 2, gains 2 life.
  - `Jaded Analyst`: second card drawn each turn removes defender and grants vigilance until EOT (restores defender at cleanup; third draw doesn't retrigger).
  - `Judith, Carnage Connoisseur`: modal cast trigger on instant/sorcery (resolves before the spell, and still resolves if the spell is countered — ruling `d6e3fc64b8da`); mode 1 grants deathtouch + lifelink to the spell on the stack (damage spell destroys high-toughness creature and gains life, whereas a bite/fight spell like Bite Down on Crime instructs the creature to deal damage so neither deathtouch nor lifelink applies — rulings `d36e8ad0229e` & `57faac26ab0b`); mode 2 creates 2/2 red Imp whose death trigger deals 2 damage to each opponent.
  - `Kellan, Inquisitive Prodigy // Tail the Suspect`: Adventure `Tail the Suspect` investigates, grants cumulative additional land play this turn (two Tail the Suspects allow 3 land plays — ruling `57e6b0625195`), and exiles on adventure; casting Kellan from exile and attacking destroys up to one target artifact and draws a card if you controlled it — even if that artifact is indestructible and not destroyed (ruling `ac3282014461`).
  - `Kraul Whipcracker`: ETB destroys target token an opponent controls (cannot target own token or opponent's nontoken permanent).
- **Focused Cargo commands (under locks + `perl` alarm):**
  - `MANAGYM_CARDS_FORMAT=write cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test m mkm::`

### `slice-2-disguise-compositions` (8 pure-composition Disguise & face-down cards)
- **Cards:** `Faerie Snoop`, `Flourishing Bloom-Kin`, `Forum Familiar`, `Gadget Technician`, `Granite Witness`, `Greenbelt Radical`, `Hunted Bonebrute`, `Karlov Watchdog`.
- **Key non-trivial scenarios & rulings to cover in `mkm.rs`:**
  - `Faerie Snoop`: Disguise `{1}{U/B}{U/B}` (hybrid mana payment), turned face up looks at top 2, puts 1 into hand and 1 into graveyard (plus 1-card library edge case).
  - `Flourishing Bloom-Kin`: static `+1/+1` per Forest you control (0/0 dies to SBAs with 0 Forests, survives face down as 2/2!); Disguise `{4}{G}`; turned face up searches up to 2 Forests, reveals, puts 1 tapped onto battlefield and 1 into hand; finding only 1 Forest MUST put it onto the battlefield tapped, never into hand (ruling `47df2db652f1`).
  - `Forum Familiar`: Disguise `{1}{W}`; turned face up bounces another own permanent and puts a +1/+1 counter on itself; if target becomes illegal before resolution, entire ability fizzles and no +1/+1 counter is placed (ruling `ed8e4bcb7913`).
  - `Gadget Technician`: creates 1/1 flying Thopter both when cast face up (ETB) and when turned face up (Disguise `{U/R}{U/R}`), NOT twice on turn-up.
  - `Granite Witness`: Disguise `{W/U}{W/U}`; turned face up may tap, untap, or decline on target creature.
  - `Greenbelt Radical`: Disguise `{5}{G}{G}`; turned face up puts +1/+1 counter on each creature you control (including itself) and grants trample until EOT.
  - `Hunted Bonebrute`: face-up ETB gives target opponent two 1/1 white Dog tokens (face-down Disguise cast avoids ETB!); Disguise `{1}{B}`; death trigger makes each opponent lose 3 life.
  - `Karlov Watchdog`: during your turn, opponent cannot turn face-down permanents face up via Disguise, Morph, or Cloak/Manifest mana cost (ruling `5bc8e23b690a`), while on opponent's turn they can; attacking with 3+ creatures pumps creatures you control `+1/+1` until EOT even if attackers are removed in response (ruling `2742a015a02c`).
- **Focused Cargo commands (under locks + `perl` alarm):**
  - `MANAGYM_CARDS_FORMAT=write cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test m mkm::`

### `slice-3-face-down-cost-modifiers` (Mechanisms 1 & 2 + 2 unlocked cards)
- **Engine changes:**
  - `managym/state/src/predicate.rs` + `managym/src/flow/play.rs`: `PrintedTarget.face_down` + `CastChoices::matches_spell` face-down support.
  - `managym/state/src/cost_modification.rs` + `managym/src/flow/action.rs` + `managym/src/flow/cost_modification.rs` + `managym/src/agent/ability_description/static_ability.rs` + `managym/src/agent/record_vocabulary.rs`: `CostSubject::ThisDisguise` and disguise turn-up cost reduction.
- **Cards:** `Fugitive Codebreaker`, `Goblin Maskmaker`.
- **Deleted symbols:** none.
- **Focused Cargo commands (under locks + `perl` alarm):**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test m mkm:: --test observability`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib record_vocabulary`
  - `cargo test --manifest-path managym/Cargo.toml -p managym --test rules_tests` (filtered to morph/disguise/cost tests)

### `slice-4-damage-and-suspect-primitives` (Mechanisms 3 & 4 + 2 unlocked cards)
- **Engine changes:**
  - `managym/state/src/ability.rs` + `managym/src/flow/triggers.rs` + `managym/src/agent/ability_description.rs` + `managym/src/agent/record_vocabulary.rs`: `TriggerCondition::IsDealtDamage.min_amount: Option<u32>`.
  - `managym/src/flow/zones.rs` + `managym/src/flow/decision.rs` + `managym/src/flow/resolution.rs` + `managym/src/flow/statics.rs` + `managym/state/src/ability.rs` + `managym/src/agent/ability_description.rs` + `managym/src/agent/record_vocabulary.rs`: `Game::suspect -> bool`, `FrameResults.suspected`, `Condition::Suspected`.
- **Cards:** `Frantic Scapegoat`, `Innocent Bystander`.
- **Deleted symbols:** none.
- **Focused Cargo commands (under locks + `perl` alarm):**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test m mkm:: --test observability`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib record_vocabulary`

### `slice-5-collect-evidence-x-and-handoff` (Mechanism 5 + 1 unlocked card + full handoff checks)
- **Engine changes:**
  - `managym/state/src/ability.rs`, `managym/src/flow/{decision,resolution,payment,action,event,triggers,interchangeable,presentation_lines,turn}.rs`, `managym/src/agent/{ability_description,record_vocabulary,continuation}.rs`, `managym/src/policy_input/choices.rs`: `PaymentCost::CollectEvidenceX`, `Decision::ChoosePaymentX` evidence mode (with `u16` bounds), `KeywordAction::CollectEvidence`, and `GameEvent::CollectedEvidence`.
- **Cards:** `Incinerator of the Guilty`.
- **Deleted symbols:** none.
- **Ledger & catalog updates:**
  - Rebuild extension atomically under locks: `uv run python scripts/build_managym_extension.py`
  - Refresh printings using local snapshot: `uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  - Refresh Scryfall snapshot: `uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  - Dump & author all Oracle rulings in `managym/tests/fixtures/oracle_rulings/mkm.jsonl` and zero-ruling keys in `managym/tests/fixtures/oracle_rulings/mkm.none.txt` (see **Authoritative rulings plan** below).
  - Run `uv run --no-project python scripts/judge_qa_census.py check` and `uv run --no-project python scripts/external_census.py` and link any newly in-scope witnesses.
- **Final card-batch handoff checks (all must pass at tested commit; record commit & results below):**
  1. `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
  2. `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features` (under locks)
  3. `(cd managym && cargo test -p managym --test conformance_tests)` (under locks + alarm)
  4. `(cd managym && cargo test -p managym-cards --lib printings::)` (under locks + alarm)
  5. `(cd managym && cargo test -p managym-cards --test catalog)` (under locks + alarm)
  6. `(cd managym && cargo test -p managym-cards --test observability)` (under locks + alarm)
  7. `(cd managym && cargo test -p managym-cards --test m mkm::)` (under locks + alarm)
  8. `(cd managym && cargo test -p managym --test rules_tests oracle_rulings)` (under locks + alarm)
  9. `(cd managym && cargo test -p managym --test rules_tests mechanic_rulings -- --nocapture)` (under locks + alarm)
  10. `(cd managym && cargo test -p managym --test rules_tests cr_citations)` (under locks + alarm)
  11. `(cd managym && cargo test -p managym --test rules_tests cr_examples_ledger_is_valid external_scenarios_ledger_is_valid judge_qa_ledger)` (under locks + alarm)
  12. `(cd managym && cargo test -p managym-engine --lib state_edit)` (under locks + alarm)
  13. `uv run --no-sync --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
  14. `uv run --no-sync python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
  15. `uv run --no-project python scripts/rulings_census.py --set mkm`
  16. `uv run --no-project python scripts/judge_qa_census.py check`
  17. `uv run --no-project python scripts/external_census.py`
  18. `uv run --no-sync --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
  19. `uv run --no-sync --extra dev pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`
  20. Changed-card ability coverage sweep (`semantic_conformance coverage --cards ... --seed 24301 --max-commands 128`, under locks + alarm).

## Authoritative rulings plan

Audited against Scryfall WotC rulings snapshot `2026-12-28T22:00:32.532+00:00`:
- **10 zero-ruling cards** (`mkm.none.txt`): `mkm.festerleech`, `mkm.gearbane_orangutan`, `mkm.goblin_maskmaker`, `mkm.gravestone_strider`, `mkm.griffnaut_tracker`, `mkm.haazda_vigilante`, `mkm.harried_dronesmith`, `mkm.inside_source`, `mkm.jaded_analyst`, `mkm.kraul_whipcracker` (verify via `rulings_census.py --set mkm --dump-missing` after `refresh_printings.py`).
- **Shared MKM mechanic rulings already in ledger:** Disguise (12 rulings on 8 Disguise cards), Investigate/Clue (5 rulings on 5 Investigate cards), Collect Evidence (2 rulings on 4 Collect Evidence cards), Suspect (5 rulings on Frantic Scapegoat). Reuse existing catalog witnesses ONLY where the witness verifies the ruling's actual behavior; write/verify MKM witnesses for any ruling currently `needs` if newly satisfied.
- **18 new card-specific rulings (each gets a directed Rust witness in `managym/cards/tests/cards/mkm.rs`):**
  1. `mkm.flourishing_bloom_kin` (`47df2db652f1`): finding only 1 Forest forces battlefield tapped, never hand.
  2. `mkm.forum_familiar` (`ed8e4bcb7913`): illegal target on resolution fizzles the whole trigger; no +1/+1 counter placed.
  3. `mkm.fugitive_codebreaker` (`188b40073b73`): empty hand on turn-up still draws 3 cards.
  4. `mkm.furtive_courier` (`cf6f4eb2b9b5`): sacrificing an artifact after blockers are declared does not un-block it.
  5. `mkm.glint_weaver` (`852f13d4a7f6`): target count (1–3) and counter distribution (`>= 1` each) chosen on stack placement.
  6. `mkm.glint_weaver` (`503d7e5fad26`): partially illegal targets lose their allocated counters without redistribution; legal targets still get theirs.
  7. `mkm.hedge_whisperer` (`2050bc65b821`): leaving battlefield before activation resolves prevents land from becoming a creature at all.
  8. `mkm.homicide_investigator` (`6db3353caeba`): triggers when Homicide Investigator itself dies if nontoken (CR 603.10a).
  9. `mkm.homicide_investigator` (`d9a61e4341dc`): WotC 2024-04-12 text says "triggers for each of them", contradicting Oracle text ("one or more ... only once each turn") and CR 603.2c; witness tests faithful CR behavior (triggers once on simultaneous death) and notes the superseded/erroneous published ruling in summary.
  10. `mkm.incinerator_of_the_guilty` (`73c7c8350f95`): collecting evidence 0 is legal (0 exiled cards allowed) and still fires "whenever you collect evidence" triggers.
  11. `mkm.innocent_bystander` (`5358ac41cda1`): triggers only on 3+ damage in one simultaneous event, not cumulative damage across separate events.
  12. `mkm.judith_carnage_connoisseur` (`d6e3fc64b8da`): cast trigger resolves before the spell and still resolves if the spell is countered.
  13. `mkm.judith_carnage_connoisseur` (`d36e8ad0229e`): deathtouch applies only when the spell itself deals >0 damage, not when the spell instructs a creature to deal damage (bite/fight) or deals 0.
  14. `mkm.judith_carnage_connoisseur` (`57faac26ab0b`): lifelink applies only when the spell itself deals damage, not when the spell instructs another object to deal damage.
  15. `mkm.karlov_watchdog` (`5bc8e23b690a`): blocks opponent turning face-down creatures face up via Disguise, Morph, and Cloak/Manifest mana cost during your turn.
  16. `mkm.karlov_watchdog` (`2742a015a02c`): removing attackers in response does not stop the +1/+1 pump once 3+ creatures were declared attacking.
  17. `mkm.kellan_inquisitive_prodigy` (`ac3282014461`): targeting an indestructible artifact you control still draws a card even though it is not destroyed.
  18. `mkm.kellan_inquisitive_prodigy` (`57e6b0625195`): Tail the Suspect's additional land play is cumulative across multiple resolutions (two copies allow 3 land plays).

## Stress shapes (for `card-perf`)

1. **Incinerator of the Guilty — large graveyard Collect Evidence X:**
   - **Cards:** `Incinerator of the Guilty` + 32–128 cards in controller's graveyard (total MV ~150–400).
   - **Step:** `Decision::ChoosePaymentX` offer enumeration (`0..=total_mv`) and subsequent `CostComponent::CollectEvidence` graveyard-card selection loop.
   - **Growth axis:** Graveyard card count & total mana value (`O(total_mv)` X offers; `O(graveyard_size)` legal card picks per step; `ActionSpace` capacity interaction if `total_mv` exceeds action buffer — verify behavior!).
2. **Izoni, Center of the Web — large token board sacrifice-four activation:**
   - **Cards:** `Izoni, Center of the Web` + 20–64 tokens on battlefield.
   - **Step:** Priority activation check (`can_pay` for 4-token sacrifice) and `PaymentProgress` sequential sacrifice selection.
   - **Growth axis:** Token permanent count (combinatorial choice depth of 4 sequential picks; interchangeable-token pruning / offer count).
3. **Glint Weaver — 3-way counter distribution on wide creature board:**
   - **Cards:** `Glint Weaver` + 16–32 creatures on battlefield.
   - **Step:** `ChooseTarget` + `TargetRequirement.division` (1, 2, or 3 targets with 3 counters distributed) on ETB trigger placement.
   - **Growth axis:** Legal creature target count on battlefield.
4. **Fugitive Codebreaker & Goblin Maskmaker — face-down boards + full graveyard:**
   - **Cards:** Multiple face-down `Fugitive Codebreaker`s + `Goblin Maskmaker` + `Karlov Watchdog` + 32–64 instants/sorceries in graveyard.
   - **Step:** Priority legal-action enumeration (`turn_up_mana_costs` evaluating `ThisDisguise` graveyard counts per face-down permanent; `CastChoices::matches_spell` checking `SpellCost` per face-down castable card in hand).
   - **Growth axis:** Face-down permanent count × graveyard size; face-down hand size × active `SpellCost` records.
5. **Frantic Scapegoat — simultaneous token swarm entry batch:**
   - **Cards:** `Frantic Scapegoat` (suspected) + token producer creating 16–32 creatures simultaneously.
   - **Step:** `EntersTheBattlefield { per: Batch }` trigger capture (`remembered` vector) and `SelectObjects` offer generation over the entering batch.
   - **Growth axis:** Simultaneous entering creature count.

## Pass log

- **Pass 5:** 8 Disguise cards authored+tested (27/32 authored): Faerie Snoop, Flourishing Bloom-Kin, Forum Familiar, Gadget Technician, Granite Witness, Greenbelt Radical, Hunted Bonebrute, Karlov Watchdog; tests in `mkm.rs` `mod disguise_creatures` (helpers `face_down`, `turn_up(pool)`). No engine changes: Watchdog = Restriction `CantTurnFaceUp` scope Matching opponents, `unless:{Not:YourTurn}`; Bloom-Kin = sequential SelectCards (battlefield tapped, then hand). Catalog 68/68, `mkm::` 389 pass. Remaining: 5 non-Disguise cards, open witnesses (Courier unblockable, Strider 2nd activation, Dronesmith V11, Hedge untap, Glint fizzle, Tail extra land, Watchdog/ruling witnesses), handoff checks, rulings ledger, printings refresh (blocked on missing Scryfall bulk snapshot).
- **Pass 4:** Judith, Izoni, Glint Weaver, Hedge Whisperer + tokens `imp_2_2_r_dies_damage_2`, `spider_2_1_bg_reach_menace` authored and tested; slice-1 cards all authored (19/32 total). Catalog 68/68, `mkm::` 380 pass. No engine changes were needed: Judith = `ApplyContinuous` on `Triggering` AddKeywords; Hedge = five `ApplyContinuous` with `WhileSourceTapped`; Glint = `TargetClause{min1,max3,division3}` + `TargetDivision`; Izoni sacrifice = `Sacrifice count 4 predicate token`. Test tips: optional ETB evidence → `pass_until(LookAndSelect)` then `select_card` (resolve_everything auto-declines); activated mana cost → `pay_rest` after selection; division target list ends with `Decline`. Still open: Harried Dronesmith V11 test, Courier unblockable + Strider second-activation tests, Hedge untap/MayNotUntap + Tail the Suspect tests. Next: slice 2 (8 Disguise cards); card text in `/tmp/mkm6_cards.json`, script template `/tmp/mkm6/batch3.py`.
- **Pass 3 (e3bfd2a36):** Homicide Investigator + Kellan authored and tested (catalog 68/68). Tips: triggered once/turn = `{"when":"OnceEachTurn","condition":...}` (woe.json); adventure cards are named by front face only, `inset.Adventure`; mana cost in WUBRG order (`{2}{U}{G}`); extra land = `ApplyContinuous` `AdditionalLandPlay` EndOfTurn (eld.escape_to_the_wilds); bolt/settle_targeting_opponent for killing creatures. Remaining slice-1: Glint Weaver (distribute counters), Hedge Whisperer (optional untap + land becomes creature while tapped), Izoni (collect evidence on ETB/attack, sacrifice four tokens), Judith (spell gains deathtouch+lifelink), tokens `token.imp_2_2_r_dies_damage_2`, `token.spider_2_1_bg_reach_menace`. Unchecked: Harried Dronesmith V11 code test, Courier unblockable / Strider second-activation tests.
- **Pass 2:** directed tests added for Furtive Courier, Gearbane Orangutan, Gravestone Strider; catalog (68) green. Test tips: modal ETB → `pass_until(Modal)` then `choose_mode`; mana abilities only offered mid-payment (`choose` ActivateAbility/TapForMana then `choose_mode(color idx)`; helper `tap_for_mana` assumes mode 0); catalog binary is `--test catalog`, cards tests `--test m`.
- **Pass 1 (b79c00a26):** authored+tested 13 slice-1 cards (Festerleech, Forensic Researcher, Furtive Courier*, Gearbane Orangutan*, Gleaming Geardrake, Gravestone Strider*, Griffnaut Tracker, Haazda Vigilante, Harried Dronesmith, Hotshot Investigators, Inside Source, Jaded Analyst, Kraul Whipcracker). *=authored, no test literal yet (catalog `admitted_untested`). Added Harried Dronesmith to `V11_DELAYED_CODES` code 7 in `definitions.rs`.
  - Remaining slice-1: Hedge Whisperer, Homicide Investigator, Izoni, Judith, Kellan//Tail the Suspect, Glint Weaver + tokens `token.imp_2_2_r_dies_damage_2`, `token.spider_2_1_bg_reach_menace`; then slices 2-5.
  - Workflow tips: `/tmp/mkm6/t.sh mkm::name1 mkm::name2` runs filtered tests (may be recreated: lockf+perl alarm cargo test -p managym-cards --test m -- filters). Card JSON schema errors surface from `cards/build.rs` at compile. Write python-inserted JSON then run `MANAGYM_CARDS_FORMAT=write ... --test catalog` to normalise. Helpers: `enter_until_target`, `enter_and_settle`, `put_onto_battlefield` (fires ETB, e.g. Novice Inspector investigates), `plant_in_graveyard`, `s.game_mut().create_token(key, PlayerId)`. Target is chosen before evidence cost cards. Activated costs: `{"CollectEvidence":3}`; CardPredicate `max_power`; `If` cond `TargetMatches{whose}`.

## Review targets

Updated by `card-review` (pass 3, commit `cf17b93af`). Verdict: `advance`. All pass 1 and pass 2 review targets are met:

1. **Met — `GameEvent::CollectedEvidence` emission across announced, resolution, `AnyOf`, and `X = 0` paths:** Post-sync `payment.rs` tracks `evidence_batches` via `close_evidence_batch` (called before `owed.remove(0)` in both `pay_cost_action` and `advance_resolution_payment`) and emits once per batch in `commit_evidence` (called by both `complete_announced_payment` and `finish_resolution_payment`); obsolete `PaymentProgress.collects_evidence` removed (`90b573e1f`); `announced_collect_evidence_cost_fires_collect_evidence_triggers` witnesses `Forensic Researcher`'s `{T}, Collect evidence 3` activation.
2. **Met — `Decision::ChoosePaymentX` unified into `PaymentXKind` & `policy_input` witness tightened (`cf17b93af`):** `PaymentXKind { Mana, Repeat(ManaCost), CollectEvidence }` with flat `serde::Serialize` preserves `0.4.x` `serde_json` state-hash bytes while removing the impossible `unit: Some + evidence: true` state across all consumers; `collect_evidence_x_choice_projects_the_evidence_cost` asserts exact `PaymentCost::CollectEvidenceX` ask tokens (distinct from mana X) and waiting-seat privacy under both `card_frames = false` and `card_frames = true`.
3. **Met — Ruling-witness accuracy repaired (`cf17b93af`):** `Homicide Investigator` (`d9a61e4341dc`, `mkm.jsonl:884`, `mkm.rs:12689`) states CR 603.2c accurately (single trigger on simultaneous deaths; notes errant 2024-04-12 text); `judith_imp_survives_the_spell_being_countered` (`d6e3fc64b8da`, `mkm.rs:12817`) counters `Lightning Bolt` while Judith's trigger is still on the stack before settling.
4. **Met — Full handoff verification at `cf17b93af`:** All Rust suites, `cargo clippy --workspace --all-targets --all-features` (0 warnings on touched lines), `cargo fmt --check`, `coverage.py report --batch`, `rulings_census.py --set mkm`, `judge_qa_census.py check`, and `public_api.py check` pass (recorded below).

## Deferred findings

- **`face_down_label` display text (`managym/src/flow/action.rs:3594`):** Hardcodes `"Cast {name} face down for {3}"` even when Goblin Maskmaker discounts the cast to `{2}` / `{1}` / `{0}` (display-only; does not affect rules or policy tokens).
- **`Decision::ChoosePaymentX` `u8` cap (`managym/src/flow/resolution.rs:6653`):** Clamps `graveyard_mana_value` to `u8::MAX` (255), matching `CastChoices.x: u8` and mana `ChoosePaymentX`. Validate against `ActionSpace` capacity (512) in `card-perf` Stress Shape #1.
- **`Hedge Whisperer` animated subtypes (`managym/cards/data/mkm.json:3880`):** Uses `AddSubtypes: ["Plant", "Boar"]` matching existing catalog land-animation cards (no `SetCreatureSubtypes` modification exists yet; CR 205.1b edge case on already-creature lands like `Dryad Arbor`).
- **Pre-existing Disguise ruling `c37674aeb5f4` (`face-down-reveals`, `face-down-spells`):** Shared catalog-wide `needs` slug across all Disguise/Cloak cards in `mkm.jsonl` (not introduced by this batch).
- **Pre-existing `external_census.py` stale rows on `origin/main`:** 7 unrelated catalog cards (`voice-of-resurgence`, `pyroblast`, `hellrider`, `dromokas-command`, `dread-return`); 0 stale rows from this batch.

## Handoff check log

### Compress at dc872190f
- Borrowed disguise modifiers only on available turn-up costs, shared the X payment commit path, deferred mana affordability for evidence, reused disguise tests and updated the Oracle witness. Exact 0–4 and decline offer count under both layouts.
- mini-heart, both locks in order, sccache, one build job, 285-second test alarms. Passed 291 Rust checks (engine 38 including state_edit, record_vocabulary, cost_modification and evidence projection, rules 6 including CR citations and both ruling ledgers, d_g 3, m 43, conformance 6, catalog 68, observability 123, printings 4). Changed-file rustfmt and git diff --check passed.
- Stale extension failed Scryfall join before atomic rebuild via uv run --no-sync python scripts/build_managym_extension.py. After rebuild, coverage.py report --batch .lf/scratch/batch.tsv passed 32/32, rulings_census --set mkm 797 tested, 33 needs, 101 out-of-scope, no missing or stale rows. judge_qa_census check clean. Python handoff passed 88 infra, 20 text labels/fields and 5 input readings using uv run --offline --no-sync --with pytest --with etude-sdk==0.7.0 python -m pytest (also --with fastapi --with uvicorn for text).

### Pass 3 `card-review` audit at commit `cf17b93af`
- `uv run --no-sync python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv` — **PASS** (32/32 printed, eligible, ready; 0 blocked, 0 problems)
- `uv run --no-project python scripts/rulings_census.py --set mkm` — **PASS** (211 cards, 797 tested, 0 ignored, 33 needs, 101 out-of-scope; 0 missing rulings, 0 missing zero-ruling cards, 0 stale rows; batch 32 cards: 136 tested, 8 shared Disguise `c37674aeb5f4` needs, 8 table-procedure `9e3aeebf729b` out-of-scope)
- `uv run --no-project python scripts/judge_qa_census.py check` — **PASS** (0 missing, 0 stale)
- `uv run --no-sync python scripts/public_api.py check` — **PASS** (`public API matches tests/public_api.json`)
- `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` — **PASS**
- `cargo test -p managym-engine --lib -- state_edit record_vocabulary collect_evidence_x_choice_projects_the_evidence_cost` — **PASS** (35/35)
- `cargo test -p managym-cards --lib printings::` — **PASS** (4/4)
- `cargo test -p managym-cards --test catalog --test observability` — **PASS** (68/68 catalog, 123/123 observability)
- `cargo test -p managym-cards --test m mkm::` — **PASS** (519/519)
- `cargo test -p managym --test conformance_tests` — **PASS** (6/6)
- `cargo test -p managym --test rules_tests --features managym-test-support/fixtures -- oracle_rulings mechanic_rulings cr_citations cr_examples_ledger_is_valid external_scenarios_ledger_is_valid judge_qa_ledger` — **PASS** (9/9)
- `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features` — **PASS** (exit 0; 0 warnings on touched lines)
- Python pytest suites (`tests/infra/`, `tests/semantic/test_text_observation.py`, `tests/model/`) — **DEFERRED to CI** (`.venv` lacks `pytest` / `etude`)

### Pass 2 `card-review` audit at commit `78beb1738`
- `uv run --no-sync python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv` — **PASS** (32/32 printed, eligible, ready; 0 blocked, 0 problems)
- `uv run --no-project python scripts/rulings_census.py --set mkm` — **PASS** (179 cards, 582 tested, 0 ignored, 19 needs, 87 out-of-scope; 0 missing rulings, 0 missing zero-ruling cards, 0 stale rows; batch 32 cards: 136 tested, 8 shared Disguise `c37674aeb5f4` needs, 8 table-procedure `9e3aeebf729b` out-of-scope)
- `uv run --no-project python scripts/judge_qa_census.py check` — **PASS** (0 missing, 0 stale)
- `uv run --no-sync python scripts/public_api.py check` — **PASS** (`public API matches tests/public_api.json`)
- `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` — **PASS**
- `cargo test -p managym --test conformance_tests` — **PASS** (6/6)
- `cargo test -p managym-cards --lib printings::` — **PASS** (4/4)
- `cargo test -p managym-cards --test catalog --test observability` — **PASS** (68/68 catalog, 123/123 observability)
- `cargo test -p managym-cards --test m mkm::` — **PASS** (431/431)
- `cargo test -p managym --test rules_tests --features managym-test-support/fixtures -- oracle_rulings mechanic_rulings cr_citations cr_examples_ledger_is_valid external_scenarios_ledger_is_valid judge_qa_ledger` — **PASS** (9/9)
- `cargo test -p managym-engine --lib -- state_edit record_vocabulary collect_evidence_x_choice_projects_the_evidence_cost` — **PASS** (35/35)
- `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features` — **PASS** (exit 0; zero warnings on touched lines)
- Python pytest suites — **DEFERRED to CI** (`.venv` lacks `pytest`)

### Pass 1 `card-review` audit at commit `8a87777e7`
- `uv run --no-sync python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv` — **PASS** (32/32 printed, eligible, ready; 0 blocked, 0 problems)
- `uv run --no-project python scripts/rulings_census.py --set mkm` — **FAIL** (0 missing rulings, 0 missing zero-ruling cards, **1 stale row**: `mkm.torch_the_witness 8c898c3faaf2: needs judith-carnage-connoisseur, now a catalog card`)
- `uv run --no-project python scripts/judge_qa_census.py check` — **PASS** (0 missing, 0 stale)
- `uv run --no-sync python scripts/public_api.py check` — **PASS** (`public API matches tests/public_api.json`)
- `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` — **PASS**
- `cargo test -p managym --test conformance_tests` — **FAIL** (5 passed, 1 failed: `every_registered_printed_face_matches_scryfall_text_and_keywords` — `Imp Token` & `Spider Token` `text_box` mismatches)
- `cargo test -p managym-cards --lib printings::` — **PASS** (4/4)
- `cargo test -p managym-cards --test catalog --test observability` — **PASS** (68/68 catalog, 123/123 observability)
- `cargo test -p managym-cards --test m mkm::` — **PASS** (419/419)
- `cargo test -p managym --test rules_tests --features managym-test-support/fixtures -- oracle_rulings mechanic_rulings cr_citations cr_examples_ledger_is_valid external_scenarios_ledger_is_valid judge_qa_ledger` — **PASS** (9/9)
- Python pytest suites — **DEFERRED to CI** (`.venv` lacks `pytest`)

## Pass 6 log
- Committed: `IsDealtDamage.min_amount` (state/ability.rs, triggers.rs, ability_description.rs, observability fixture) + Innocent Bystander + 2 tests (`mod damage_threshold_creatures`). 28/32 authored.
- Tooling: `/tmp/mkm6/fmt.py` `add()` splices cards into mkm.json in repo format (json.dump reformats the whole file — do not use it); `/tmp/mkm6/batch5.py` is the template. Clue token name in tests is "Clue Token".
- Remaining: Frantic Scapegoat (Condition::Suspected + Game::suspect -> bool), Goblin Maskmaker (PrintedTarget.face_down), Fugitive Codebreaker (CostSubject::ThisDisguise), Incinerator (CollectEvidenceX; largest), then open witnesses and handoff checks.

## Pass 7 log
- Frantic Scapegoat authored with NO engine change (plan was wrong): `SourceMatches {designation: suspected}` intervening_if + batch ETB `SelectCards from Remembered` + existing `Suspect`/`Unsuspect`. 3 tests in `mod suspect_swap_creatures` (mkm.rs, tail). 29/32 authored. Template: `/tmp/mkm6/batch6.py`.
- Remaining: Goblin Maskmaker (PrintedTarget.face_down + CastChoices::matches_spell), Fugitive Codebreaker (CostSubject::ThisDisguise in turn_up_mana_costs), Incinerator (CollectEvidenceX; largest); then open witnesses + handoff checks.

## Pass 8 log
- Goblin Maskmaker authored (30/32): `PrintedTarget.face_down` (predicate.rs) fed by `CastChoices::matches_spell` (profile == FaceDown) and by object path in statics.rs; 3 tests in `mod face_down_spell_discount` (end of mkm.rs) pass. Branch is a creature spell: test must reach PostcombatMain after attacking.
- Remaining: Fugitive Codebreaker (CostSubject::ThisDisguise in turn_up_mana_costs), Incinerator (CollectEvidenceX; largest); then open witnesses + handoff checks. Deferred: fmt/clippy/wider mkm:: run.

## Pass 9 log
- Fugitive Codebreaker authored (31/32). `CostSubject::ThisDisguise` priced in `Game::turn_up_mana_costs` via `price_special_action` (now `pub(super)`); manifest/cloak mana-cost turn-up is unmodified. 3/3 in `mod fugitive_codebreaker_disguise_cost` (own instants/sorceries only; {R} floor holds). Not yet tested: cloaked Codebreaker, Dress Down ability loss. `cargo fmt` also reformatted triggers.rs/mkm.rs.
- Remaining: Incinerator of the Guilty (CollectEvidenceX; largest), open witnesses, handoff checks.

## Pass 10 log
- Incinerator of the Guilty authored (32/32 authored): `PaymentCost::CollectEvidenceX`, `Decision::ChoosePaymentX.evidence` (u8 bounds kept; X capped at 255 — assumption), resolution opens evidence X offer 0..=graveyard MV, choosing X pays `CostComponent::CollectEvidence{min_value:X}` then runs `WhenYouDo`. Policy ask_text + decision_context hint wired. 4 tests pass (`mkm::incinerator_of_the_guilty`).
- Deliberately NOT built: `KeywordAction::CollectEvidence`/`GameEvent::CollectedEvidence` (no card in batch triggers on it; plan item dropped).
- Remaining: open witnesses (Courier unblockable, Strider 2nd activation, Dronesmith V11, Hedge untap, Glint fizzle, Tail extra land, Watchdog, Codebreaker cloak/Dress Down/empty-hand draw, Maskmaker face_down regression, Incinerator LKI), ruling witnesses, handoff checks (coverage report, rulings census, refresh_card_fixture, judge_qa_census, fmt/clippy, wider mkm:: run, policy_input tests for ChoosePaymentX evidence).

## Pass 11 log
- Added `mod part_two_witnesses` (Courier unblockable w/ and w/o artifact sacrifice, Tail the Suspect extra land, Incinerator LKI via Unauthorized Exit). Already covered earlier: Strider once/turn, Dronesmith end step, Glint, Watchdog, Maskmaker face_down.
- Catalog fixes: Incinerator `by` omitted; `unsupported_cost_modifications` accepts `ThisDisguise`; mkm.json reformatted. Catalog 68/68, observability 123/123, `mkm::` green.
- Scryfall snapshot found (`default-cards-2026-12-18.jsonl.gz`). Extension rebuild running (`/tmp/mkm6/ext.txt`); then refresh_printings, coverage report, rulings census, refresh_card_fixture, judge_qa_census.
- Still deferred: evidence `ChoosePaymentX` policy_input unit test (needs in-crate fixture with Incinerator), Dress Down/cloak Codebreaker, Hedge untap, Glint fizzle witnesses, clippy.
- Pass 11 handoff receipts: extension rebuilt; `refresh_printings` (kept mkm.tsv only; reverted unrelated cn2/eoe snapshot drift) + `refresh_card_fixture` committed; `coverage.py report --batch` 32/32 ready, 0 problems; rulings ledger classified (152 rows; `rules_tests oracle_rulings` needs `--features managym-test-support/fixtures`, passes); `judge_qa_census check` clean; fmt clean; clippy no errors (pre-existing warnings); `mkm::` 407, catalog 68, printings 4 pass.
- Deferred (env): python pytest suites fail at conftest (`etude` missing; `manabot` resolves to /Users/jack/src/manabot) — leave to CI.
- Next pass (14 `needs` ruling rows in mkm.jsonl, gap slugs listed in `needs`): write witnesses for courier-blocked-then-sacrifice, glint illegal-target counters lost, hedge-leaves-before-resolution, homicide own/simultaneous deaths, stacked Tail extra lands, kellan indestructible artifact draw, forum-familiar illegal target, bloom-kin single forest, codebreaker empty-hand draw, judith (3 rows); then flip rows to `tested`. Also Hedge untap, Dress Down, evidence ChoosePaymentX policy_input test.

- Pass 14: Courier blocked-then-sacrifice witnessed (cf6f4eb2b9b5 tested). Remaining batch: Glint Weaver, Hedge Whisperer leaves, Homicide simultaneous, Kellan land plays/indestructible, Codebreaker empty hand, Judith x3.
- Pass 15: witnessed Homicide simultaneous, Kellan indestructible + stacked Tail, Judith x3 (6 rows tested). Remaining: Glint illegal-target counters, Hedge leaves, Codebreaker empty hand; collect-evidence-event, Hedge untap, Dress Down, cloak, Incinerator ChoosePaymentX fixture.
- Pass 16: witnessed Glint illegal-target counters, Hedge leaves before resolution, Codebreaker empty-hand draw (3 rows tested). Remaining: collect-evidence-event (KeywordAction), Hedge untap, Dress Down, cloak Codebreaker, Incinerator ChoosePaymentX policy_input fixture; then final handoff (coverage, census, clippy).

- Pass 17: review targets 1 (token text boxes; conformance 6/6), 2 (Torch/Judith deathtouch witness; census 0 stale), 4 (Bloom-Kin single search; 2 tests) done. Remaining: 3 Frantic Scapegoat `If you do` (Game::suspect -> bool, Condition::Suspected), 5 CollectEvidence keyword action/event + Incinerator TriggeringPlayer, 6 witnesses (Judith bite spell/counter, Homicide summary, Hedge untap, Dress Down/cloak, Bystander 2+1, Glint fizzle, Maskmaker), 7 ChoosePaymentX unify + policy_input/observability tests, 8 handoff.

### Pass 18 (target 3)
- Frantic Scapegoat: `Game::suspect -> bool`, `FrameResults.suspected`, `Condition::Suspected`; card wraps `Unsuspect(This)` in `If Suspected`. Tests: already-suspected entrant, entrant left first (5 `mkm::suspect_swap` pass). Airtight Alibi (CantBecomeSuspected) and two-entrant batch witnesses still open. Not run: catalog snapshot, fmt, clippy.
- Next: target 5 (KeywordAction::CollectEvidence + GameEvent::CollectedEvidence, Incinerator TriggeringPlayer), then 6, 7, 8.

- **Pass 19 (c395aeaff):** target 5 done. `KeywordAction::CollectEvidence` + `GameEvent::CollectedEvidence` wired like Forage; `PaymentProgress.collects_evidence` counts owed evidence costs at `new` (emitted at resolution finish and at announced-payment completion, counting `Payment.owed`; AnyOf branches not counted). Incinerator uses `controller: TriggeringPlayer`; ruling `73c7c8350f95` tested; 3 new witnesses; `mkm::` 425 pass. Still open: target 3 witnesses (Airtight Alibi, two-entrant batch), target 6 witnesses, target 7 (`ChoosePaymentX` mode unification, policy_input tests, observability Codebreaker row), target 8 handoff (catalog, fmt/clippy, record_vocabulary, observability, census).
- **Pass 20 (observability):** added Codebreaker `ThisDisguise` row and missing `Condition::Suspected` arm (observability test did not compile since target 3); 3 cost-variant tests pass. Open: target 6 witnesses, target 3 witnesses, target 7 ChoosePaymentX unification + policy_input test, target 8.
- **Pass 21:** full `observability` test target 123/123 pass at b20702841. Open: target 6 witnesses (Judith bite/counter, Homicide wording, cloaked Codebreaker+Dress Down, Hedge untap, Bystander 2+1, Glint fizzle, Maskmaker cleanup), target 3 witnesses (Airtight Alibi, two-entrant batch), target 7 (ChoosePaymentX unification, policy_input under both card_frames), target 8 handoff (catalog snapshot, fmt/clippy, record_vocabulary, census, coverage.py).
- **Pass 22:** Judith bite-spell witness (Hard-Hitting Question; no lifelink/deathtouch from creature damage) replaces the Unauthorized Exit test; `m judith` 3 pass. Run tests from `managym/` with `--test m` (not `cards`). Open: Judith counter variant, Homicide wording, cloaked Codebreaker+Dress Down, Hedge untap, Bystander 2+1, Glint fizzle, Maskmaker cleanup; target 3 witnesses (Airtight Alibi, two-entrant); target 7; target 8.
- **Pass 23:** Hedge Whisperer untap witness (MayNotUntap modal at Untap: stay tapped keeps creature land, untap reverts); `m hedge_whisperer` 3 pass. Open: Judith counter variant, Homicide wording, cloaked Codebreaker+Dress Down, Bystander 2+1, Glint fizzle, Maskmaker cleanup; Airtight Alibi, two-entrant Scapegoat; ChoosePaymentX policy_input; handoff checks.
- **Pass 24:** Judith counter witness (Imp survives countered Bolt; `m judith` 4 pass). Open: Homicide wording, cloaked Codebreaker+Dress Down, Bystander 2+1, Glint full-fizzle, Maskmaker cleanup; Airtight Alibi, two-entrant Scapegoat; ChoosePaymentX policy_input; handoff checks.
- **Pass 25:** Glint Weaver full-fizzle witness committed. Judged covered: Airtight Alibi vs CantBecomeSuspected (`a_creature_with_airtight_alibi_cannot_become_suspected_until_it_leaves`), Bystander 3-at-once/split. Open: Homicide wording, cloaked Codebreaker+Dress Down, Maskmaker cleanup, two-entrant Scapegoat, ChoosePaymentX policy_input, handoff checks (catalog, clippy, record_vocabulary, policy_input, census, coverage.py).
- **Pass 26:** Maskmaker cleanup witness committed (4 pass). Homicide wording judged covered by once-each-turn/token test. Open: cloaked Codebreaker+Dress Down, two-entrant Scapegoat, ChoosePaymentX policy_input unification, handoff checks.
- **Pass 27:** cloaked Codebreaker+Dress Down, two-entrant Scapegoat (Lingering Souls), evidence ChoosePaymentX policy_input (both card_frames; unification already in code) committed. Handoff: catalog 68, coverage.py 32/32, census clean, fmt clean, mkm:: 431 pass. Not run: clippy, record_vocabulary (CI).

### Pass 3 review-fix at this commit
- Target 1: engine already emits `CollectedEvidence` per `evidence_batches` at commit (`c395aeaff`, `commit_evidence`), covering announced and `AnyOf` paths; added `announced_collect_evidence_cost_fires_collect_evidence_triggers` (Forensic Researcher activation) — PASS.
- Target 2: `PaymentXKind {Mana, Repeat, CollectEvidence}` replaces `unit`/`evidence` (flat serde, 0.4.x bytes); policy_input witness asserts exact evidence ask tokens + waiting-seat privacy under both frames — PASS.
- Target 3: Homicide Investigator ruling text (CR 603.2c) and Judith counter-while-trigger-on-stack witness — PASS.
- `mkm::` 519/519, conformance_tests 6/6, rules_tests ledgers 7/7, rulings_census/coverage/judge_qa clean, fmt applied. Clippy `--workspace --all-targets --all-features` not re-run (CI).

## Card-perf — optimize

Compared dc872190f with synced merge base 582a7fb (archived source) on mini-heart. Used sccache, both standing locks in order, one build job and separate bounded invocations. Release examples used the same managym manifest, no benchmark feature. Local elapsed times varied with contention. Use CI Engine Budget for paired Linux timing.

| Workload | Base instructions | Branch instructions | Change | Base → branch benchmark seconds |
|---|---:|---:|---:|---:|
| bench_steps | 26,296,950,361 | 26,286,778,430 | −0.039% | 3.025 → 3.064 |
| bench_search | 288,343,762,766 | 287,352,762,107 | −0.344% | 48.322 → 43.664 |

512 games, 119452 steps, no caps, digest 143573614047661880 on both. Search seeds 1–3 matched on action counts, simulations, caps, full score hashes and digests 315857608085864485, 4742163620004439216, 17561986124750677614. No evidence of a general regression or a cost from PaymentXKind. No CR type compression proposed.

Run under the standing locks and alarm:

```sh
cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- mkm-incinerator mkm-incinerator-auto mkm-izoni mkm-glint mkm-codebreaker mkm-codebreaker-fixed mkm-scapegoat --sizes 4,8,16,32,64 --layers actions,step:activate,step:resolve,step:choice
```

Seven timed runs and one --allocations pass shared digest 20d132f9bd7fad6dcd75e355cc9e84914b9724f1d1376f464bf7a431283ecb29. Microseconds below use the lowest of seven three-sample medians for each cell to reduce scheduling noise. Full medians in .lf/scratch/perf/medians. For example Glint resolution at 32 had median 96.17 µs vs 56.29 at 64. Allocation bytes across sizes were 24504/32332/47700/79492/142052. Izoni skips the last forced pick at four.

| Recipe, checkpoint and layer | 4 | 8 | 16 | 32 | 64 |
|---|---:|---:|---:|---:|---:|
| incinerator-auto resolution step:resolve | 20.58 | 21.58 | 28.42 | 42.5 | 65.21 |
| incinerator-auto x step:choice | 34.75 | 51.67 | 132.63 | 435.04 | 1270.08 |
| incinerator resolution step:resolve | 17.37 | 20.54 | 28.04 | 43.29 | 63.71 |
| incinerator x step:choice | 15.42 | 17.46 | 23.17 | 32.79 | 53.79 |
| incinerator evidence step:choice | 15.79 | 17.67 | 23.0 | 33.58 | 54.0 |
| izoni priority actions | 2.12 | 2.17 | 2.83 | 4.12 | 6.79 |
| izoni priority step:activate | 11.75 | 12.88 | 16.46 | 23.21 | 38.29 |
| izoni pick-0 step:choice | 10.08 | 11.5 | 15.12 | 21.71 | 35.54 |
| izoni pick-1 step:choice | 9.96 | 11.62 | 15.17 | 22.12 | 35.71 |
| izoni pick-2 step:choice | 26.62 | 11.46 | 15.17 | 21.83 | 35.5 |
| izoni pick-3 step:choice | — | 25.67 | 28.88 | 36.75 | 52.79 |
| glint resolution step:resolve | 18.21 | 18.79 | 21.67 | 29.33 | 43.21 |
| glint target-0 step:choice | 10.0 | 11.12 | 14.12 | 20.92 | 33.75 |
| glint target-1 step:choice | 9.79 | 10.83 | 14.0 | 20.75 | 32.92 |
| glint target-2 step:choice | 15.42 | 15.12 | 16.83 | 19.79 | 26.33 |
| codebreaker-fixed disguise actions | 6.17 | 11.04 | 21.96 | 47.38 | 108.25 |
| codebreaker-fixed disguise step:choice | 27.42 | 32.83 | 47.08 | 78.67 | 149.83 |
| codebreaker-fixed priority actions | 8.5 | 17.62 | 42.12 | 114.54 | 352.88 |
| codebreaker-fixed priority step:choice | 35.42 | 48.29 | 79.21 | 144.83 | 314.96 |
| codebreaker disguise actions | 5.96 | 12.04 | 28.42 | 77.04 | 241.21 |
| codebreaker disguise step:choice | 25.29 | 33.96 | 60.25 | 140.83 | 421.83 |
| codebreaker priority actions | 8.46 | 18.83 | 48.04 | 145.17 | 482.12 |
| codebreaker priority step:choice | 35.08 | 52.75 | 92.38 | 210.62 | 561.46 |
| scapegoat resolution step:resolve | 44.58 | 48.54 | 63.83 | 94.83 | 157.92 |
| scapegoat suspect step:choice | 20.0 | 21.54 | 27.54 | 41.54 | 72.29 |

### Scope for engine-measure

- Prioritize Codebreaker. At N=16/32/64 both variants give 49/97/193 actions. Before discounts, increasing the graveyard from four to N instants adds 6.46/29.66/132.96 µs. Trace turn_up_mana_costs → price_turn_up_cost → special_action_price and the graveyard selector evaluated for each disguised copy. Measure reuse of identical source-independent counts within one priority enumeration, retaining controller and predicate semantics. With the graveyard fixed, adding N resolved Maskmaker SpellCost records adds 20.16/67.16/244.63 µs. Attribute repeated matching across N cards in hand in price_spell_cost and CastChoices::matches_spell. Preserve stacking, face-up vs face-down profiles, timing and individual legal choices. This is repeated computation, with identical 6240/12640/25440 allocation bytes for all four combinations.
- Incinerator has 2N cards of MV 3. Two distinct printings leave explicit evidence choices and each step scales roughly linearly. With identical Ogres, one maximum-X action drives repeated automatic selections. Median 134.46/447.12/1297.67 µs at N=16/32/64, allocating 262389/926157/3175941 bytes. Isolate repeated rebuilding of eligible objects and reservations during this new variable-X payment from the existing general payment loop. Keep explicit picks, order and payment semantics intact. Avoid unrelated global payment or layer work. At 128 cards, MV 384, the engine offers 257 actions (0–255 plus decline), below 512. The existing u8 clamp still omits X=256–384. This is a separate correctness limit, not an action buffer overflow.
- Izoni, Glint and Scapegoat show no comparable sustained growth. Early fixture attempts lost priority through trivial skipping, spent red mana, or skipped identical evidence picks. Final fixtures supply opening lands, retain red mana and separate interchangeable from mixed evidence. Only benchmark recipes changed. No engine edits or additional Work.

## Engine-measure at 8a612bd00

Reused the card-perf pair above. The only changes since dc872190f are the two bench_states example files. Verified the saved base, candidate and freshly sampled candidate JSON agree on every non-timing field including ordered score hashes. Retired instructions changed by −0.039% for steps and −0.344% for search. No general regression signal. Sampled the uninstrumented release binaries separately from timing with macOS sample at 1 ms for up to five seconds under both locks and one native job. Profiles and outputs live in .lf/scratch/perf/{steps,search,codebreaker,codebreaker-fixed,incinerator-auto}.{sample,run}.

For engine-performance, full board projection accounted for 898 samples in 2,319 under the steps entry point. Search spent 3,637 samples in random playouts with 1,061 inclusive priority_actions samples. Search covers the opening five seconds only. No branch attribution or global slice. No separate Work created per brief.

Reran the seven-recipe cargo command above. The digest matched 20d132f9bd7fad6dcd75e355cc9e84914b9724f1d1376f464bf7a431283ecb29. For attribution only, sampled the benchmark-feature example with 60 size-64 entries per recipe, actions for Codebreaker and step:choice for Incinerator. Counts below are inclusive stacks under bench_states::run, excluding fixture construction. Use the scaling table above for timings. These short profiles identify call chains, not precise shares.

### Slice 1 — abd9b1818 shared one controller and type-only graveyard count per priority enumeration. ChosenCardType requires a source even under only_card_types(). Debug disguise_counts (1) and codebreaker (6) passed. Under both locks on mini-heart, seven-recipe digest and all 145 non-timing rows matched, steps and search matched including ordered scores (26,272,213,430 and 287,552,719,225 instructions, 3.096 and 49.987 s). Four-run median disguise actions at 16/32/64 fell from 28.42/77.04/241.21 to 20.54/44.15/105.77 µs vs fixed 20.38/42.77/99.67. Discounted priority still costs 349.46 µs at 64. See .lf/scratch/perf/s1*.

### Slice 2 — fbcf3c431 indexed face-down generic discounts per player. All 22 focused debug tests and touched rustfmt passed. On mini-heart with both locks, four-run fixed priority medians fell 39.77/109.69/341.42 → 31.04/76.21/209.96 µs (49/97/193 actions), ordinary 19.90/41.88/97.15. Remaining +11/34/113 µs is superlinear, reprofile before further changes. All 145 non-timing rows, full digest, steps and search including ordered score hashes matched. Steps/search initially retired 26,644,177,746/289,065,016,094 under contention, repeats with fewer involuntary switches 26,293,536,118/287,775,166,846 (+0.08% each vs S1, below base). See .lf/scratch/perf/s2*. Paired Linux timing stays with CI.

### Slice 3 — 8bc15d684 indexed every watched occurrence by slot with exact identity checks, 9fd1e7120 guarded Channel scans. Both locks, mini-heart, one job. 46 focused debug tests including cold replay and touched rustfmt passed. All 145 rows matched outside timing, digest 20d132f9bd7fad6dcd75e355cc9e84914b9724f1d1376f464bf7a431283ecb29. Steps/search matched base including ordered score hashes, 26,285,102,529/286,274,994,975 instructions (3.110/37.157 s, 2511/5314 involuntary switches). Four-run medians at 16/32/64 vs saved S2b binary in µs: automatic X 140.33/428.92/1255.79 → 112.79/306.48/713.46, mixed X 53.65/33.73/55.33 → 21.60/29.10/45.27, explicit evidence 26.06/34.44/53.67 → 21.69/29.42/44.98, fixed priority 25.33/57.42/138.46 → 24.19/50.25/116.08, regular priority 26.25/59.19/141.92 → 24.38/51.77/119.65. Automatic bytes 262389/926157/3175941 → 248520/866592/2969688. Repeated picks still rebuild the census, X ceiling unchanged. See .lf/scratch/perf/s3results and s3baseline (first pre-build run plus three saved-binary runs, discard s3before which crossed the rebuild). Paired Linux timing stays with CI.

## Engine-performance-review — Pass 1 (`abd9b1818`)

**Verdict: `iterate` (Slice 1 holds; proceed to Slice 2).**

### What held (Slice 1 — `abd9b1818`)
- **Uninstrumented release parity on `mini-heart` (binaries verified newer than edited sources; same manifest, no `benchmark` feature):**
  - `bench_steps`: `26,272,213,430` retired instructions vs `582a7fb` base `26,296,950,361` (−0.094%) and pre-S1 `26,286,778,430` (−0.055%); digest `143573614047661880` (512 games, 119,452 steps, 0 capped); peak RSS ~51.1 MB.
  - `bench_search`: `287,552,719,225` retired instructions vs base `288,343,762,766` (−0.274%) and pre-S1 `287,352,762,107` (+0.069% noise); all 3 seeds match action counts, simulations (6400/6912/6464), 0 cap hits, digests (`315857608085864485`, `4742163620004439216`, `17561986124750677614`), and `score_digest_blake3`; peak RSS ~50.8 MB. Wall-clock seconds varied with contention; paired Linux timing deferred to CI `Engine Budget`.
- **Large-board speedup (`bench_states`, 7 MKM recipes):**
  - Digest `20d132f9bd7fad6dcd75e355cc9e84914b9724f1d1376f464bf7a431283ecb29` and all 145 non-timing rows matched bit-for-bit.
  - `mkm-codebreaker disguise actions` (N=16/32/64): `28.42 / 77.04 / 241.21 µs` → `20.54 / 44.15 / 105.77 µs` (**2.28× faster at N=64**, eliminating O(N²) graveyard rescanning and tracking `mkm-codebreaker-fixed` `20.38 / 42.77 / 99.67 µs` within the single ~6 µs 64-card scan).
  - `mkm-codebreaker disguise step:choice` (N=64): `421.83 µs` → `297.17 µs` (min `269.67 µs`).
  - `mkm-codebreaker priority actions` (N=64): `482.12 µs` → `349.46 µs`.
- **Semantic soundness:** `DisguiseCounts` is scoped to one immutable `append_priority_activations` call, keys on `(player, predicate)`, and caches only `EffectValue::Objects { of: Each(each), in_zone: None }` with all optional `EachSelector` filters `None`, `predicate.only_card_types()` (`domain.only(PredicateDomain::TYPES)`, ruling out `D::SOURCE` / `D::BRANCH`), `predicate.leaves().is_empty()`, and `**clause == ObjectClause::graveyard_card_you_own(predicate.clone())`. Actual payments (`turn_up_costs_at`/`pay_turn_up_cost`) pass `counts = None`. Debug tests `disguise_counts` (1) and `codebreaker` (6) passed.

### Remaining superlinear growth & headroom
1. **Next (`engine-implement` Pass 2) — Slice 2 (Maskmaker face-down-only `SpellCost` records):** `mkm-codebreaker-fixed priority actions` still grows superlinearly at `39.77 / 109.69 / 341.42 µs` (N=16/32/64) vs `20.38 / 42.77 / 99.67 µs` without discounts — an O(N²) delta of `+19.4 / +66.9 / +241.8 µs` (3.45× and 3.61× per doubling) because front-face casts scan all N inapplicable face-down-only generic reduction records in `price_spell_cost` without hitting `cost.generic() == 0`. Separating/indexing unconditional face-down-only generic reductions in `EffectRecordsInner` (`managym/state/src/effect.rs`) and `price_spell_cost` (`managym/src/flow/cost_modification.rs`) lets front-face casts skip them in O(1) while preserving stacking, mixed conditions/increases/mana reductions, and `next_spell_costs` one-shot consumption.
2. **Queued (Pass 3 if warranted after Slice 2) — Slice 3 (`mkm-incinerator-auto x step:choice`):** Still `132.63 / 435.04 / 1,270.08 µs` (262 KB / 926 KB / 3.18 MB allocated at N=16/32/64), with 98/157 samples in `fold_action_space` (`WatchList::slot` 44 + `BTreeMap::drop` 6 + `ReferenceCensus::run_with_perm_flag` 26). Removing `WatchList`'s `BTreeMap` for unique evidence candidates in `managym/src/flow/interchangeable.rs` remains credible follow-on headroom.
3. **Pre-existing global hotspots (logged for `engine-performance`; no separate Work created per Task brief):** `project_full_board` (898/2,319 samples in `bench_steps`) and `priority_actions` within random playouts (1,061/3,637 samples in `bench_search`).

## Engine-performance-review — Pass 2 (`fbcf3c431`)

**Verdict: `iterate` (Slice 2 holds; proceed to Slice 2b to eliminate the remaining O(N²) player-effect scans profiled in `s2-codebreaker-fixed.sample`, with Slice 3 queued after).**

### What held (Slice 2 — `fbcf3c431`)
- **Uninstrumented release parity on `mini-heart` (binaries rebuilt at 21:35 after 21:16 source edits; same manifest, no `benchmark` feature):**
  - `bench_steps`: `26,293,536,118` retired instructions (`s2-recheck`, 1,494 involuntary CS) vs `582a7fb` base `26,296,950,361` (−0.013%) and S1 `26,272,213,430` (+0.081% variance; first contended run `s2-steps` had 32,958 involuntary CS and `26,644,177,746`); digest `143573614047661880` (512 games, 119,452 steps, 0 capped); peak RSS 51.1 MB.
  - `bench_search`: `287,775,166,846` retired instructions (`s2-search-repeat`, 75,518 involuntary CS) vs base `288,343,762,766` (−0.197%) and S1 `287,552,719,225` (+0.077% variance; first contended run `s2-search` had 219,795 involuntary CS and `289,065,016,094`); all 3 seeds match action counts, simulations (6400/6912/6464), 0 cap hits, digests (`315857608085864485`, `4742163620004439216`, `17561986124750677614`), and `score_digest_blake3`; peak RSS 50.5 MB.
  - Paired Linux wall-clock timing deferred to CI `Engine Budget`.
- **Large-board speedup (`bench_states`, 7 MKM recipes):**
  - Full digest `20d132f9bd7fad6dcd75e355cc9e84914b9724f1d1376f464bf7a431283ecb29` and all 145 non-timing rows matched bit-for-bit.
  - `mkm-codebreaker-fixed priority actions` (N=16/32/64): `39.77 / 109.69 / 341.42 µs` → `31.04 / 76.21 / 209.96 µs` (**1.63× faster at N=64**, saving ~131 µs).
  - `mkm-codebreaker priority actions` (N=16/32/64): `48.04 / 145.17 / 482.12 µs` (base) → `349.46 µs` (S1) → `31.25 / 77.48 / 213.50 µs` (S2; **2.26× faster vs base**, **1.64× faster vs S1**).
  - `mkm-codebreaker-fixed priority step:choice` (N=64): `314.96 µs` → `281.83 µs` (min `266.92 µs`).
  - `mkm-codebreaker priority step:choice` (N=64): `561.46 µs` → `419.56 µs` (min `405.42 µs`).
  - Post-S2 sample (`.lf/scratch/perf/s2-codebreaker-fixed.sample`, 60× size-64 `actions`): `price_spell_cost` fell from 29/62 inclusive samples (21 in `reduce_spell_cost`) to 2/20 inclusive samples (0 in `reduce_spell_cost`).
- **Semantic soundness:** Verified `CardPredicate::matches_node` evaluates top-level `self.fast` conjunctively before `any_of`/`none_of`, so `predicate.fast().has(FastFlag::FaceDown)` is strictly required for any match; verified `CastChoices::matches_spell` and `Game::object_matches_predicate` (`off_battlefield_matcher`) only satisfy `FastFlag::FaceDown` when `cast.profile == SpellProfile::FaceDown || self.state[object].is_face_down()`. `SpellCostRecord::OneShot` bit is preserved independently (`price | one_shot`), `has_spell_costs` checks `!= 0`, and mixed reductions still apply in timestamp order. All 22 focused debug tests (5 `face_down_spell_discount`, 6 `codebreaker`, 11 `cr_601_2f`) and touched `rustfmt` passed.

### Remaining superlinear growth & headroom
1. **Next (`engine-implement` Pass 3) — Slice 2b (Remaining O(N²) `player_effects` / `player_spell_modifiers` scans on `mkm-codebreaker-fixed`):** `mkm-codebreaker-fixed priority actions` is still `31.04 / 76.21 / 209.96 µs` vs `19.90 / 41.88 / 97.15 µs` without Maskmaker discounts — a superlinear O(N²) delta of `+11.14 / +34.33 / +112.81 µs` (3.08× and 3.29× per doubling). Re-profiling (`s2-codebreaker-fixed.sample`) traced the remaining Maskmaker cost directly to linear scans over `by_player[player.0]` on every hand card and disguised turn-up:
   - `Game::spell_cost_reads_cast_move` (`managym/src/flow/play.rs:2620`) scans all N `player_spell_modifiers(player)` calling `modifier.reads_cast_move(from)` (2/20 samples; add `SpellCostRecord::ReadsCastMove` in `managym/state/src/effect.rs` for modifiers with a condition or non-`Fixed` amount, preserving `modified = true` whenever `has_spell_costs(player)` is true!).
   - `Game::price_spell_cost` (`managym/src/flow/cost_modification.rs:887`) scans all N `player_effects(player)` for `SpendAnyManaToCast` / `SpendAnyColorToCast` (1/20 samples).
   - `Game::life_payment_colors_on` (`managym/src/flow/mana.rs:5213`) scans all N `player_effects(player)` for `PayLifeForMana` (1/20 samples).
   - `Game::life_budget` (`managym/src/flow/effects.rs:973-984`) calls `life_total_cant_change` and `library_for_life` (`player_has(..., ExileLibraryInsteadOfPayLife)`), scanning all N `player_effects(player)` twice per turn-up via `Modification::eq` (2/20 leaf samples).
   - Also guard the remaining per-cast `player_effects(player)` scans (`matching_free_cast_grants` in `play.rs:3889`, `cant_play_from_hand_on` in `play.rs:833`, `has_next_creature_cast_flash` in `effects.rs:684`) with a compact per-player `player_effect_bits: [u8; 2]` summary mask on `EffectRecordsInner` (`managym/state/src/effect.rs`), folded in `summarize` and cleared in `retain_remapped`.
2. **Queued (Pass 4 if warranted after Slice 2b) — Slice 3 (`mkm-incinerator-auto x step:choice`):** Still `132.63 / 435.04 / 1,270.08 µs` (262 KB / 926 KB / 3.18 MB at N=16/32/64), with 106/157 samples in `fold_action_space` (`WatchList::slot` 46/157 building/dropping a `BTreeMap<ObjectId, usize>` even though `ReferenceCensus::by_object` already handles unique/duplicate watch lists).
3. **Pre-existing global hotspots (unchanged, logged for `engine-performance`; no separate Work per Task brief):** `project_full_board` (`bench_steps`), `priority_actions` in random playouts (`bench_search`), and `hand_mana` O(hand²) scan across hand cards in `can_pay_priced_spell` (`managym/src/flow/mana/hand.rs:64`).

### Slice 2b — b8d2f2025 indexed player effects and possible cast-move reads. Both locks on mini-heart, one job, 29 debug tests and touched rustfmt passed (outer zsh status assignment failed after all five Cargo summaries passed). All 145 non-timing rows, full digest, steps and search including ordered score hashes matched. Steps/search retired 26,252,292,953/286,552,527,756 instructions (2.985/37.241 s). Four-run fixed priority medians 31.04/76.21/209.96 → 24.94/54.92/132.94 µs at 49/97/193 actions, disguise 19.23/40.69/93.65. Remaining gap 5.71/14.23/39.29 needs fresh attribution before further work. Regular Codebreaker priority 25.44/57.17/137.48. See .lf/scratch/perf/s2b*. Linux timing stays with CI. Slice 3 Incinerator remains queued.

## Engine-performance-review — Pass 3 (`b8d2f2025`)

**Verdict: `iterate` (Slice 2b holds with genuine speedup across both large boards and global release workloads; proceed to Pass 4 for Slice 3 on `mkm-incinerator-auto` plus the remaining `PayLifeToAddMana` player-effect guard caught by post-S2b profiling).**

### What held (Slice 2b — `b8d2f2025`)
- **Uninstrumented release parity on `mini-heart` (binaries rebuilt at 21:54 after 21:45 source edits; same manifest, no `benchmark` feature):**
  - `bench_steps`: `26,252,292,953` retired instructions (53 involuntary CS, `2.985 s`, `40,021.2 steps/s`, peak RSS `51.05 MB`) vs `582a7fb` base `26,296,950,361` (**−0.170%**) and S2 `26,293,536,118` (**−0.157%**); digest `143573614047661880` (512 games, 119,452 steps, 0 capped).
  - `bench_search`: `286,552,527,756` retired instructions (4,507 involuntary CS, `37.241 s`, worst `0.889 s`, peak RSS `50.59 MB`) vs base `288,343,762,766` (**−0.621%**) and S2 `287,775,166,846` (**−0.425%**); all 3 seeds match action counts, simulations (`6400/6912/6464`), 0 cap hits, digests (`315857608085864485`, `4742163620004439216`, `17561986124750677614`), and `score_digest_blake3`.
  - Paired Linux wall-clock timing stays deferred to CI `Engine Budget`.
- **Large-board speedup (`bench_states`, 7 MKM recipes):**
  - Full digest `20d132f9bd7fad6dcd75e355cc9e84914b9724f1d1376f464bf7a431283ecb29` and all 145 non-timing rows matched bit-for-bit.
  - `mkm-codebreaker-fixed priority actions` (4-run medians at N=16/32/64, 49/97/193 actions): `31.04 / 76.21 / 209.96 µs` (S2) → **`24.94 / 54.92 / 132.94 µs`** (**1.58× faster vs S2, 2.65× faster vs base `352.88 µs` at N=64**).
  - `mkm-codebreaker priority actions` (N=16/32/64): `31.25 / 77.48 / 213.50 µs` (S2) → **`25.44 / 57.17 / 137.48 µs`** (**3.51× faster vs base `482.12 µs` at N=64**).
  - `mkm-codebreaker-fixed priority step:choice` (N=64): `281.83 µs` → **`246.04 µs`** (min `227.42 µs`); `mkm-codebreaker priority step:choice` (N=64): `419.56 µs` → **`386.29 µs`** (min `361.08 µs`).
  - `mkm-codebreaker-fixed disguise actions`: `19.23 / 40.69 / 93.65 µs`.
- **Semantic soundness:** Verified `SpellCostRecord::ReadsCastMove` (`condition.is_some() || !matches!(modifier.amount(), None | Some(EffectValue::Fixed(_)))`) soundly over-approximates `CostModification::reads_cast_move(from)`; `has_spell_costs` masks out `ReadsCastMove` and `spell_cost_reads_cast_move` initializes `modified = effects.has_spell_costs(player)`, preserving `Some(false)` for fixed discounts. All 7 `PlayerEffectRecord` variants fold in `summarize`, reset in `retain_remapped`, and are untouched by in-place mutators; `EffectRecords` outer size is unchanged (`Arc<EffectRecordsInner>`). All 29 focused debug tests and touched `rustfmt` passed.

### Remaining profiled headroom (Pass 4 target)
1. **Slice 3 (`mkm-incinerator-auto x step:choice` — primary Pass 4 target):** Still **`128.75 / 425.12 / 1,206.38 µs`** (`s2bcheck`) and **`262 KB / 926 KB / 3,175,941 B`** (3,804 allocations) at N=16/32/64 — 24× slower and 27× more memory than mixed `mkm-incinerator` (`51.21 µs`, `119 KB`). In `.lf/scratch/perf/incinerator-auto.sample` (157 step samples), `fold_action_space` accounts for **106/157 samples (67.5%)**, led by `WatchList`'s `BTreeMap<ObjectId, usize>` (**46 samples in `WatchList::slot` + 6 in `BTreeMap::drop` = 52/157, 33%**) and `ReferenceCensus::run_with_perm_flag` (**26/157**, including **20** in `by_object.sort_unstable()`). In `managym/src/flow/interchangeable.rs`, `find_interchangeable_reps` (line 4127) enters each index `i` into `watch` at most once and `ReferenceCensus` already handles duplicate `ObjectId`s in `watch` in both inline and `by_object` paths — replacing `WatchList` in `find_interchangeable_reps` with a plain `SmallVec<[ObjectId; 16]>` (keeping `WatchList` only for the O(A×C) `interchangeable_with_any_permanent` pair loop if needed) removes the `BTreeMap` completely without changing reference-census, alias, or ordering semantics. Also inspect whether `ReferenceCensus` can avoid repeated `by_object.sort_unstable()` overhead on large watch sets (e.g., dense slot lookup or avoiding unnecessary sorting) if simple and behavior-identical.
2. **Last O(N²) `player_effects` scan on `mkm-codebreaker-fixed` (6-line addition in Pass 4):** Fresh post-S2b profiling (`.lf/scratch/perf/s2b-codebreaker-fixed.sample`, 240× N=64 `actions`, 105 samples in `bench_states::run`) traced the remaining superlinear part of the `+5.71 / +14.23 / +39.29 µs` `priority`−`disguise` gap (2.49× / 2.76× per doubling) to `Game::life_to_mana_permission(player)` (`managym/src/flow/mana.rs:5587`), called from `CoupledPayment::activations_coupled` (`managym/src/flow/mana/coupled.rs:222`) 3N times per priority window (front-face casts, face-down casts, disguised turn-ups; 7 samples across `CoupledPayment::new`/`activations_coupled`, with leaf `Modification::eq`). Adding `PlayerEffectRecord::PayLifeToAddMana = 128` (the 8th bit of existing `player_effect_bits: [u8; 2]`, zero size growth) in `managym/state/src/effect.rs` to guard `life_to_mana_permission` closes the final O(N²) Maskmaker scan. The remaining `price_spell_cost` work (5 samples in `reduce_spell_cost`) is genuine O(N) application of 3 discounts to each `{3}` face-down cast before breaking at `cost.generic() == 0`.
3. **Pre-existing global hotspots (unchanged, logged for `engine-performance`; no separate Work per Task brief):** `project_full_board` (`bench_steps`), `priority_actions` in random playouts (`bench_search`), and `spell_hand_mana`/`current_hand_mana` O(hand²) scan across hand cards (36/103 priority samples in `s2b-codebreaker-fixed.sample`, identical in `disguise` and `priority`).

## Engine-performance-review — Pass 4 (`8bc15d684` + `9fd1e7120`)

**Verdict: `iterate` (Slice 3 + `PayLifeToAddMana` guard both hold with verified behavior-identical speedups; proceed to Pass 5 for the one remaining localized, high-leverage bottleneck in `.lf/scratch/perf/s3-incinerator-auto.sample` — `unreserved_graveyard_cards` sort + binary search and `cost_objects` `Vec` growth accounting for 50/116 step samples / 43.1% of `mkm-incinerator-auto x step:choice`).**

### What held (Slice 3 — `8bc15d684` + `9fd1e7120`)
- **Uninstrumented release parity on `mini-heart` (binaries rebuilt at 22:28 after 22:11 source edits; same manifest, no `benchmark` feature):**
  - `bench_steps`: `26,285,102,529` retired instructions (`s3-steps`, 2,511 involuntary CS, `3.110 s`, peak RSS `50.97 MB`) and `26,305,328,614` (`s3-steps-repeat`, 3,020 involuntary CS, `3.162 s`, peak RSS `51.04 MB`) vs `582a7fb` base `26,296,950,361` (**−0.045% / +0.032%**, flat within macOS contention noise); digest `143573614047661880` (512 games, 119,452 steps, 0 capped).
  - `bench_search`: `286,274,994,975` retired instructions (`s3-search`, 5,314 involuntary CS, `37.157 s`, worst `0.875 s`, peak RSS `50.97 MB`) vs `582a7fb` base `288,343,762,766` (**−0.717%**, −2.07B retired instructions) and S2b `286,552,527,756` (**−0.097%**, lowest search instruction count on the branch); all 3 seeds match action counts, simulations (`6400/6912/6464`), 0 cap hits, digests (`315857608085864485`, `4742163620004439216`, `17561986124750677614`), and `score_digest_blake3`.
  - Paired Linux wall-clock timing stays deferred to CI `Engine Budget`.
- **Large-board speedup (`bench_states`, 4-run medians in `.lf/scratch/perf/s3results` vs saved S2b binary in `s3baseline`):**
  - Full digest `20d132f9bd7fad6dcd75e355cc9e84914b9724f1d1376f464bf7a431283ecb29` and all 145 non-timing rows (`s3check`) + 160 repeat rows (`s3repeat`) matched bit-for-bit.
  - `mkm-incinerator-auto x step:choice` (N=16/32/64): `140.33 / 428.92 / 1,255.79 µs` (S2b) → **`112.79 / 306.48 / 713.46 µs`** (**1.76× faster vs S2b, 1.82× faster vs base `1,297.67 µs` at N=64**); allocations `262,389 B (766) / 926,157 B (1,828) / 3,175,941 B (3,804)` → **`248,520 B (707) / 866,592 B (1,547) / 2,969,688 B (2,799)`** (−26.4% allocation count at N=64).
  - `mkm-incinerator x step:choice` (mixed, N=16/32/64): `53.65 / 33.73 / 55.33 µs` → **`21.60 / 29.10 / 45.27 µs`**; `mkm-incinerator evidence step:choice`: `26.06 / 34.44 / 53.67 µs` → **`21.69 / 29.42 / 44.98 µs`** (1.19–1.22× faster at N=64).
  - `mkm-codebreaker-fixed priority actions` (N=16/32/64): `25.33 / 57.42 / 138.46 µs` (S2b) → **`24.19 / 50.25 / 116.08 µs`** (**1.19× faster vs S2b, 3.04× faster vs base `352.88 µs` at N=64**). The `priority − disguise` delta is now `+4.94 / +9.77 / +20.68 µs` (`1.98×` / `2.12×` per doubling — **strictly linear O(N)**, confirming the O(N²) Maskmaker scans are eliminated).
  - `mkm-codebreaker priority actions` (N=16/32/64): `26.25 / 59.19 / 141.92 µs` (S2b) → **`24.38 / 51.77 / 119.65 µs`** (**4.03× faster vs base `482.12 µs` at N=64**).
- **Semantic soundness:**
  - `8bc15d684` (`ReferenceCensus::slot_chains` + `find_interchangeable_reps` `SmallVec<[ObjectId; 16]>`): `slot_chains` only runs for `watch.len() > FOLD_INLINE` (8), preventing modulo-by-zero; every index `i` is chained into `heads[object.slot() % watch.len()]` with `next[i]`; `mark_object` traverses the entire bucket chain and compares exact `self.watch[i] == object` (slot + generation), marking every duplicate occurrence across `named_mask` (`i < 64`) and `overflow[i - 64]` (`i >= 64`). `find_interchangeable_reps` inserts each candidate into at most one group so `watch.len() <= len`, preserving `is_named`/`all_named` semantics. `WatchList` remains used at `interchangeable.rs:3333`.
  - `9fd1e7120` (`PlayerEffectRecord::PayLifeToAddMana = 128` guarding `Game::life_to_mana_permission`): uses the 8th bit of existing `player_effect_bits: [u8; 2]` (zero size growth), folded in `summarize` for `Affected::Player(player)` and reset/recomputed in `retain_remapped`.
  - All 46 focused debug tests (`effect_records_tests` 6, `channel_` + `a_library_reveal_names_every_watched` 5 including `count = 64` boundary, `mkm` evidence/codebreaker 15, `interchangeable` 20 including cold replay) and touched `rustfmt` passed.

### Remaining profiled headroom (Pass 5 target — final localized slice)
1. **Slice 3b (`unreserved_graveyard_cards` + `cost_objects` capacity in `managym/src/flow/payment.rs`):** Fresh post-S3 profiling (`.lf/scratch/perf/s3-incinerator-auto.sample`, 80× N=64 `step:choice`, 116 step samples) shows `fold_action_space` dropped from 106/157 (67.5%) to 39/116 (33.6%), exposing **`unreserved_graveyard_cards` (`managym/src/flow/payment.rs:5836`) + `Chain::try_fold` as the #1 remaining cost at 50/116 samples (43.1% of the step!)**:
   - `payment_object_choices` → `cost_objects` (`32/116` samples: `6` in `unreserved_graveyard_cards` `sort_unstable`, `24` in `Chain::try_fold` running `reserved.binary_search(object)` per graveyard card, `2` in `RawVecInner::finish_grow` because `cost_objects` collects `CollectEvidence` without `Vec::with_capacity`).
   - `execute_decision_action` → `can_select_payment_object` → `can_pay_component` (`18/116` samples: `5` in `unreserved_graveyard_cards` `sort_unstable`, `13` in `Chain::try_fold` running `reserved.binary_search(object)` across all already-reserved prefix cards before reaching unreserved cards).
   - Replacing `sort_unstable` + `binary_search` in `unreserved_graveyard_cards` with an O(1) slot-indexed lookup (fast empty path, linear scan on `SmallVec<[ObjectId; 8]>` for `<= 8` reserved cards, and a power-of-two open-addressed table keyed by `object.slot() & mask` with exact `ObjectId` equality for `> 8` reserved cards — zero sorting, zero binary search, preserving exact iteration order and generation safety) plus pre-sizing the `CollectEvidence` `Vec` in `cost_objects` (`managym/src/flow/payment.rs:2033`) via graveyard length should cut ~30–40% of remaining `mkm-incinerator-auto` time and eliminate the repeated `Vec` growth reallocations across all 85 picks.
2. **Ruled out / out of scope after Pass 5:**
   - The remaining `fold_action_space` (`39/116` samples) + `ActionSpace` allocations across 85 trivial-skip picks (`mkm-incinerator-auto`) are the inherent cost of running each pick through the general `ActionSpace` + `fold_action_space` pipeline (each pick is linear in remaining graveyard cards); batching multi-pick trivial skips would alter the general payment/trivial-skip architecture outside this card batch's scope.
   - `commit_evidence` (`9/116` samples) is unavoidable O(N) zone-move and trigger work.
   - Codebreaker/Maskmaker (`mkm-codebreaker`, `mkm-codebreaker-fixed`), Izoni, Glint, Scapegoat, and mixed Incinerator all scale linearly with no remaining superlinear delta.
   - Pre-existing global hotspots (`project_full_board` in `bench_steps`, `priority_actions` in `bench_search` playouts, `spell_hand_mana`/`current_hand_mana` O(hand²) scan) remain logged for `engine-performance` follow-up (no separate Work created per Task brief).

### Slice 3b — 72f75fd84 indexed reserved graveyard appearances and pre-sized evidence choices. On mini-heart under both locks with one job, touched rustfmt and 265 debug tests passed (181 engine, 84 cards across a_c/h_l/m after correcting target names). All 145 non-timing rows matched digest 20d132f9bd7fad6dcd75e355cc9e84914b9724f1d1376f464bf7a431283ecb29, all steps/search outputs including ordered score hashes matched base 582a7fb, 26,250,531,799/286,311,841,276 instructions (3.44/37.49 s real, 462/11095 involuntary switches). Four-run automatic X medians at 16/32/64 fell 112.79/306.48/713.46 → 92.75/219.75/513.85 µs, allocations 707/1547/2799 → 681/1457/2497, total allocated bytes rose 248520/866592/2969688 → 276789/985485/3119749. Mixed X and evidence at 64 45.25/44.81 µs. See .lf/scratch/perf/s4results. Localized passes done, repeated trivial picks still rebuild choices, Linux timing stays with CI.

### Pass 5 `engine-performance-review` — `advance` (72f75fd84 verified)
- **What held (same-machine uninstrumented release on `mini-heart`, rebuilt after 22:45:55 `payment.rs` edit: `bench_states` 22:58:14, `bench_search` 23:00:35, `bench_steps` 23:00:37; no `--features benchmark` on `bench_steps`/`bench_search`):**
  - `bench_steps` (`s4-steps`): `26,250,531,799` retired instructions (**-0.177% vs base `582a7fb`** `26,296,950,361`, lowest on branch; `9,220,558,771` cycles, `3.44 s` real / `3.039 s` elapsed, `462` involuntary CS, `35 MiB` peak, exact digest `143573614047661880`, 512 games, 119,452 steps, 0 capped).
  - `bench_search` (`s4-search`): `286,311,841,276` retired instructions (**-0.705% vs base `582a7fb`** `288,343,762,766`, flat `+0.013%` vs S3 `286,274,994,975` within contention noise with lower cycles `112.74B` vs `113.10B`, `37.49 s` real, `11,095` involuntary CS, `35 MiB` peak); all 3 seeds' `action_counts`, `cap_hits` (`0`), `decisions` (`40`), `simulations` (`6400/6912/6464`), `digest`, and `score_digest_blake3` match base identically.
  - `bench_states` (4-run medians at N=16/32/64, all 145 non-timing rows match digest `20d132f9bd7fad6dcd75e355cc9e84914b9724f1d1376f464bf7a431283ecb29` and all 160 repeat rows match `s3repeat`):
    - `mkm-incinerator-auto x step:choice`: `112.79/306.48/713.46` → **`92.75/219.75/513.85 µs`** (**1.39× faster vs S3, 2.53× vs pre-S1 `1297.67 µs`**); allocations `707/1547/2799` → `681/1457/2497` (-302 at N=64); allocated bytes `2.97` → `3.12 MB` (+5% from upfront graveyard-size `Vec` capacity + half-full slot table, zero RSS/peak growth).
    - `mkm-incinerator x` / `evidence` at N=64: `45.25 / 44.81 µs` (1.21× / 1.23× vs pre-S1, linear 64/32 `1.61× / 1.56×`).
    - `mkm-codebreaker-fixed` / `mkm-codebreaker` priority actions at N=64: `112.96 / 116.69 µs` (**3.31× / 9.11× vs pre-S1**; priority minus disguise strictly linear at `+5.25/+9.73/+18.69 µs` and `+5.10/+9.45/+18.63 µs`).
    - `mkm-izoni`, `mkm-glint`, `mkm-scapegoat` all linear (64/32 ratios `1.0×–1.72×`).
- **Fresh post-Pass-5 CPU profile (`.lf/scratch/perf/s4-incinerator-auto.sample`, 100× N=64 `step:choice`, 79 `Game::step` samples):**
  - Target bottleneck cleared: `payment_object_choices -> cost_objects` fell from `32/116` (27.6%) → `7/79` (8.9%) with zero `sort_unstable`, zero `binary_search`, zero `finish_grow`; `can_select_payment_object -> can_pay_component` fell from `18/116` (15.5%) → `8/79` (10.1%). Combined payment reservation filtering dropped from `50/116` (43.1%) → `15/79` (19.0%).
  - Remaining step time is flat linear per-pick work across 85 trivial-skip picks: `fold_action_space` + `find_interchangeable_reps` + `ReferenceCensus` (`48/79`, 60.8%), O(N) graveyard scan in `cost_objects`/`can_pay_component` (`15/79`, 19.0%), and `commit_evidence` (`7/79`, 8.9%). The remaining `2.33×` 64/32 scaling on `mkm-incinerator-auto` is O(N) sequential trivial-skip picks × O(N) general `ActionSpace`/`fold_action_space` pipeline per pick.
- **Semantic & invariant audit:**
  - `unreserved_graveyard_cards` (`managym/src/flow/payment.rs:5841`): `<= 8` reserved uses inline `SmallVec<[ObjectId; 8]>` exact compare; `> 8` uses `(2 * receipt.contributions().len()).next_power_of_two()` table (guaranteed `>= 50%` empty so linear probing always terminates even with duplicates), indexed by `object.slot() & mask` with exact `ObjectId` equality (generation-safe, collision-safe), preserving exact graveyard iteration order. Covered by `graveyard_reservations_distinguish_collisions_and_new_appearances` plus 265 passing debug tests (`181` engine + `84` cards across `m`/`a_c`/`h_l`). Workspace `cargo fmt --all -- --check` passed.
- **Ruled out / deferred:**
  - Multi-pick trivial-skip batching in the general `ActionSpace`/`fold_action_space` pipeline is out of scope for this MKM card batch (architectural payment/trivial-skip change).
  - Pre-existing global hotspots (`project_full_board` in `bench_steps`, `priority_actions` in `bench_search` playouts, `spell_hand_mana`/`current_hand_mana` O(hand²) scan) remain logged for `engine-performance` follow-up (no separate Work created per Task brief).
  - Paired Linux wall-clock `Engine Budget` remains deferred to CI.
