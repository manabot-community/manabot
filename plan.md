# Plan: WOE 8 — WOE creatures part 4 of 4 (26 cards)

- **Task:** `c793e9` (`c793e995-68a0-89e8-81f2-d41d6c667700`)
- **Base commit:** `f5ae88ace7b9311e201aca97b51baa508ae19722` (`main`)
- **Reconciliation on `main`:** 0 of 26 assigned Oracle IDs are admitted in `managym/cards/data/` or `managym/cards/src/printings/`. All 26 are unbuilt WOE first-printing cards (56 WOE cards currently in `managym/cards/data/woe.json`; this batch adds 26 to reach 82). None of the 26 are blocked by cross-engine refactors.
- **Limited closure:** Not applicable to this Task — WOE is not closing on this batch (other WOE batches remain outside `c793e9`, and `woe` is not yet a closing Limited target).
- **Batch manifest:** `.lf/scratch/batch.tsv` (26 rows, all unblocked).

## Operating constraints (carry through every pass)

- **Native build & test serialization (mini-heart + sccache):**
  Prefix every native build, measurement, test, and extension rebuild with **both locks in this exact order** (reversing deadlocks concurrent checkouts; release both locks between commands):
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 <cmd>
  ```
- **Bounded macOS execution (no GNU `timeout`):**
  Keep each test run under 5 minutes. Place `perl -e 'alarm 290; exec @ARGV' --` **after** the two `lockf` commands and `env CARGO_BUILD_JOBS=1`, immediately before the test binary (or pre-build with `cargo test --no-run` under the same locks first). When one test binary serves several focused filters, run them together in one bounded command and record the matched checks.
- **Python & Scryfall snapshot:**
  Run all Python via `uv run`. Use the local verified Default Cards snapshot (quoted!):
  `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  Rebuild this checkout's extension before running `refresh_printings.py`, `coverage.py`, `rulings_census.py`, or `judge_qa_census.py check`.
- **Pre-push Rust checks:**
  Run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` after the last Rust edit before each push. Because slices 4–6 add variants/fields to cross-crate Rust enums/structs (`SourceRelation`, `ObjectProperty`, `CardData`), compile all targets via `cargo clippy --workspace --all-targets --all-features` (no `-D warnings`) before the first push.
- **Compatibility & scope:**
  Preserve 0.4.x compatibility, both `card_frames` settings of the single graph policy input, exact legal offers, hidden information, replay, and unaffected digests. Leave `.lf/wave/coverage/review.jsonl` untouched. No additional Work or workspaces.

---

## Shared mechanisms

All 21 cards in `slice-1` compose from existing primitives (plus `token.sorcerer_role`). Five cards require small, local shared mechanisms (slices 2–6); none require cross-engine solver, turn-scheduling, or replay refactors.

### 1. Multi-host `Effect::CreateToken` `attach_to` (+ `token.wicked_role`, `token.sorcerer_role`) — unlocks Twisted Sewer-Witch (and Unassuming Sage)

- **CR rule & noun:** CR 303.7 (Role tokens — colorless Enchantment — Aura Role tokens with `enchant creature`), CR 303.4f–g (Aura token created attached to an object without targeting bypasses hexproof/shroud, and isn't created if it can't legally enchant that object), CR 704.5y (Role SBA: when a player controls 2+ Roles on the same permanent, all except the newest timestamp go to graveyard; simultaneous ties let that player choose which to keep), CR 608.2c / 614.1 (creating tokens for each matching permanent in one instruction).
- **External engines:**
  - **Phase:** No Role-batch attachment precedent in `crates/engine/src/game/effects/`.
  - **Forge:** `forge-gui/res/cardsfolder/t/twisted_sewer_witch.txt` chains `DB$ RepeatEach | RepeatCards$ Creature.Rat+YouCtrl | RepeatSubAbility$ DBToken` with `DBToken: DB$ Token | TokenScript$ role_wicked | AttachedTo$ Remembered`.
  - **XMage:** `Mage.Sets/src/mage/cards/t/TwistedSewerWitch.java` loops over `FilterControlledCreaturePermanent(SubType.RAT)` calling `RoleType.WICKED.createToken(permanent, game, source)` (no dedicated test in `single/woe/`).
- **Single owner:** `Effect::CreateToken` (`attach_to: Option<AttachHost>`) in `managym/src/flow/resolution.rs`. Currently `Game::attach_host` (`resolution.rs:8741`) calls `.first()` on `self.selected_permanents(selector, frame)` and drops all remaining hosts. Replace `attach_host` with `attach_hosts(host, frame) -> Vec<AttachmentTarget>`, returning every selected permanent for `AttachHost::Permanent(selector)` and emitting one `ProposedEvent::CreateTokens` per host in the **same** simultaneous `event_batch` (`entry.attached_to = Some(host)`). Single-target selectors (`Target`, `ClauseTarget`, `This`) produce 0 or 1 hosts identically to before; `ObjectSelector::Each { clause: Rat you control }` creates one Wicked Role per Rat simultaneously, letting `enter_attached_choice` (`proposed_event.rs:4177`) suppress only illegal hosts (e.g. protection from enchantments, CR 303.4g) while attaching the rest.
- **Tokens:**
  - `token.sorcerer_role` in `managym/cards/data/tokens.json` (omit `scryfall_id` because `twoe/15` `6b8a810b-8538-41c3-a792-dbd1a1845faa` is a flip token already owned by `token.monster_role` and `scryfall.rs` enforces unique IDs): Enchant creature, +1/+1, grants `"Whenever this creature attacks, scry 1."` Register `"token.sorcerer_role": "Sorcerer"` in `managym/cards/tests/fixtures/explicit_token_names.json`.
  - `token.wicked_role` in `managym/cards/data/tokens.json` (`scryfall_id: "a9b7040e-cd24-42cc-b043-9af8c557da6a"`, front face of `twoe/17` Wicked // Cursed): Enchant creature, +1/+1, `"When this Aura is put into a graveyard from the battlefield, each opponent loses 1 life."` (`TriggerCondition::Dies` on `This`, matching `woe.syr_ginger_the_meal_ender`). Register `"token.wicked_role": "Wicked"` in `explicit_token_names.json`.
- **Managym choice & hot path:** Zero AST/state size change; zero overhead for single-host `CreateToken`. Simultaneous batch creation preserves exact CR 614/616 token-doubler replacement semantics and CR 704.5y Role-SBA tie choices.
- **Consumer projection:** Unchanged — Role tokens are ordinary Aura Role permanents already projected in `Observation`, `PolicyInput` (both `card_frames` settings), `text_observation`, and `Academy`.
- **Rust fixture scenarios:**
  - Twisted Sewer-Witch creates a Rat token and attaches a Wicked Role to that Rat AND every other Rat you control (including a Rat with hexproof/shroud, CR 303.4f).
  - Rat with protection from enchantments receives no Wicked Role (CR 303.4g), while other Rats still do.
  - Rat already carrying another Role you control puts the older Role into the graveyard via SBA (CR 704.5y); if that older Role was a Wicked Role, each opponent loses 1 life.
  - Doubling Season doubles each Rat's Wicked Role creation, offering the controller the CR 704.5y tie choice on each Rat, and the discarded Wicked Role drains each opponent for 1.
  - Wicked Role dying when its enchanted Rat dies triggers each opponent losing 1 life.

### 2. Resolution-locked `Modification::SpellCost` generic amounts — unlocks Will, Scion of Peace

- **CR rule & noun:** CR 608.2h (value `X` required by a resolving effect is determined once as the spell or ability resolves), CR 601.2f (total cost reductions apply only to generic mana unless colored symbols are specified; multiple reductions stack; mana value is unaffected per CR 202.3).
- **External engines:**
  - **Phase:** `crates/engine/src/game/casting_costs.rs` evaluates recorded `accepted_cost_reductions` with fixed generic amounts.
  - **Forge:** `forge-gui/res/cardsfolder/w/will_scion_of_peace.txt` captures `SVar:X:Count$LifeYouGainedThisTurn` via `SetChosenNumber$ X` on `AB$ Effect`, then reads `Amount$ Num` (`Count$ChosenNumber`) on the static `Mode$ ReduceCost`.
  - **XMage:** `Mage.Sets/src/mage/cards/w/WillScionOfPeace.java` locks `xValue = watcher.getLifeGained(controllerId)` inside `WillScionOfPeaceEffect::init()`. `Mage.Tests/src/test/java/org/mage/test/cards/single/woe/RowanScionOfWarTest.java` (Will's exact life-lost twin) exercises: single-color reduction, multicolor W+U spell reduced only once, off-color spell unreduced, life gained *after* activation does not increase X, life lost does not subtract from life gained, activating twice after gaining more life stacks `{X1} + {X2}` (not `{X2} + {X2}`), colored pips unreduced.
- **Single owner:** `Modification::resolve` in `managym/state/src/effect.rs` (currently line 730 clones `Self::SpellCost(modifier)` without resolving `ManaAmount::Generic(EffectValue)`). For `Modification::SpellCost`, resolve `CostChange::Increase(ManaAmount::Generic(v))` and `CostChange::Reduce { amount: ManaAmount::Generic(v), minimum_mana }` by replacing `v` with `EffectValue::Fixed(resolve(v).max(0))` at resolution time (CR 608.2h). Keep `Modification::NextSpellCost` dynamic so `tmt.don_and_raph_hard_science`'s granted affinity continues evaluating artifact count at cast time (CR 702.41a). Existing `SpellCost` callers (`msh`, `thb`) already pass `Fixed(1)` / `Fixed(2)` and keep identical behavior and digests.
- **Managym choice & hot path:** No new enum variant, no state footprint change, and cast-time pricing becomes *faster* because the resolved `SpellCost` holds `EffectValue::Fixed(x)` (no dynamic turn-history lookup per candidate spell during legal-action enumeration).
- **Consumer projection:** `Modification::SpellCost` is already projected to `Observation` (`PlayerEffectData`), `PolicyInput` (both `card_frames` settings), `text_observation` (`ability_description.rs:5996`), and `Academy` (`Plate.svelte:42`) — and now displays/encodes the exact locked-in `{X}` discount. `EffectValue::TurnHistory { who: You, count: LifeGained }` is already tracked by `HistoryReads` (`PlayerHistoryFact::LifeGained`).
- **Rust fixture scenarios (mirroring XMage `RowanScionOfWarTest` + Will's 4 Oracle rulings):**
  - Reduces white spells and blue spells by `{X}`; reduces a white-and-blue multicolor spell only once; does not reduce a green/black/red/colorless spell.
  - Reduces only generic mana, never colored pips; does not change spell mana value (verified with Stormkeld Prowler / Talion).
  - Counts total life gained this turn ignoring life lost (gained 3, lost 3 -> `{3}` reduction).
  - X is locked at resolution: gaining more life after Will resolves does not raise the existing discount.
  - Untapping Will after gaining more life and activating a second time stacks `{X1} + {X2}` (not `2 * X2`).
  - Sorcery-speed restriction enforced; discount persists for the rest of the turn even if Will leaves the battlefield.

### 3. Chosen-number spell power/toughness matching (`SourceRelation::PowerEqualsChosenNumber`, `SourceRelation::ToughnessEqualsChosenNumber`) — unlocks Talion, the Kindly Lord

- **CR rule & noun:** CR 607.2d (linked "as enters, choose a number" ability), CR 208.1–208.3 (power and toughness; a noncreature permanent has no P/T, and a noncreature object not on the battlefield has P/T only if printed — e.g., a Vehicle spell on the stack has P/T, while an Instant/Sorcery/Enchantment without printed P/T has none), CR 208.2a / 604.3 (characteristic-defining abilities apply on the stack), CR 202.3e (announced X counts toward a spell's mana value on the stack; cost increases/reductions do not alter mana value).
- **External engines:**
  - **Phase:** `crates/engine/src/game/filter.rs` (`QuantityRef::ChosenNumber` L3931) compares mana value, power, and toughness separately against a chosen number (no Talion-specific fused matcher).
  - **Forge:** `forge-gui/res/cardsfolder/t/talion_the_kindly_lord.txt` uses `K:ETBReplacement:Other:ChooseNumber` (`Min$ 1 | Max$ 10`) and `T:Mode$ SpellCast | ValidCard$ Card.cmcEQChosen,Card.powerEQChosen,Card.toughnessEQChosen` (three composable predicates OR'd together).
  - **XMage:** `Mage.Sets/src/mage/cards/t/TalionTheKindlyLord.java` (`TalionTheKindlyLordPredicate`) checks `getManaValue() == value || getPower().getValue() == value || getToughness().getValue() == value` (no dedicated `single/woe/` test). Note XMage shortcut: noncreature spells yield `0` P/T; managym must gate on `has_pt` per CR 208.3 so noncreature spells without printed P/T never falsely match even if a future card chooses `0`.
- **Single owner:** `SourceRelation` in `managym/state/src/predicate.rs` (alongside existing `SourceRelation::ManaValueEqualsChosenNumber`). Append `PowerEqualsChosenNumber` and `ToughnessEqualsChosenNumber` to `SourceRelation`. Extend `SourceRelation::matches` to accept `pt: impl FnOnce() -> Option<(i32, i32)>` (returning `Some((power, toughness))` when on battlefield as a creature or off battlefield with creature type or printed `power`/`toughness` per CR 208.3, and `None` otherwise; contextual CDAs already run in `Game::object_matches_predicate` via `off_battlefield_pt`). Compose Talion's trigger with `any_of: [ManaValueEqualsChosenNumber, PowerEqualsChosenNumber, ToughnessEqualsChosenNumber]`. Update `layers.rs` (`reads_fields` -> `POWER` / `TOUGHNESS`) and `ability_description.rs`.
- **Managym choice & hot path:** `SourceRelation` is a `Copy` 1-byte enum inside `Option<SourceRelation>` on `CardPredicate` (0 bytes added to `CardPredicate <= 240`). Entry choice `ValueChoiceKind::Number { min: 1, max: 10 }` already exists (`trk.nyota_uhura`) and uses the existing `Decision::ChooseEntryValue` offer path.
- **Consumer projection:** `ValueChoice::Number(u32)` is already projected across `Observation` (`CardData.chosen`), `PolicyInput` (`policy_input/replacements.rs:135`), `text_observation` (`execution_note.rs:308`), and `Academy` (`bindings.rs:1714`). Appending the two `SourceRelation` variants adds their catalog tokens (`managym.catalog_tokens`), `ability_description.rs` prose, and `observability.rs` witness automatically; no runtime observation schema change.
- **Rust fixture scenarios:**
  - Entry choice offers all 10 integers `1..=10` inclusive (witnessing boundary choices `1` and `10`), and opponents cannot respond to the choice (CR 614.1c).
  - Opponent casts a spell matching only mana value, only power, or only toughness -> opponent loses 2 life and Talion's controller draws 1 card; your own spells do not trigger Talion.
  - Opponent casts a spell matching multiple fields (e.g. MV 2, 2/2 when 2 is chosen) -> triggers only **once**.
  - Cost reduction/increase (e.g. Will, Scion of Peace or Thalia) does not change mana value for Talion.
  - X spell (`{X}{R}{R}` with X=2, chosen number 4) triggers Talion on MV=4; with X=1 (MV=3) does not.
  - Vehicle spell on the stack with printed P/T matching chosen number (CR 208.3) triggers Talion; CDA creature spell (e.g. Regal Bunnicorn on stack) uses CDA P/T (CR 208.2a/604.3).
  - Fork/replay/viewer-observation check confirming chosen number appears in both `card_frames` layouts, `text_observation`, and `Observation`.

### 4. Unique-name permanent predicate (`SourceRelation::SharesNameWithAnotherPermanentYouControl`) — unlocks Yenna, Redtooth Regent

- **CR rule & noun:** CR 201.2 / 201.2a (two objects have the same name if they share at least one name; an object with no name — e.g. a face-down permanent — does not have the same name as any other object), CR 608.2b (target legality rechecked on resolution), CR 707.2 / 707.9b (token copy with `Nonlegendary` exception; copies of the copy also aren't legendary), CR 303.4f–g (non-cast Aura token copy chooses a legal object to enchant without targeting; not created if nothing legal).
- **External engines:**
  - **Phase:** `crates/engine/src/game/filter.rs` has `FilterProp::SameName` / `SameNameAsParentTarget` / `SameNameAsExiledBySource` (no "another permanent you control" predicate).
  - **Forge:** `forge-gui/res/cardsfolder/y/yenna_redtooth_regent.txt` uses `ValidTgts$ Enchantment.YouCtrl+doesNotShareNameWith OtherYourBattlefield` + `AB$ CopyPermanent | NonLegendary$ True | RememberTokens$ True` + conditional `DB$ Untap` / `DB$ Scry` on `ConditionPresent$ Card.Aura`.
  - **XMage:** `Mage.Sets/src/mage/cards/y/YennaRedtoothRegent.java` uses `YennaRedtoothRegentPredicate` checking `battlefield.getActivePermanents(controlled).noneMatch(p -> !p.getId().equals(candidate.getId()) && CardUtil.haveSameNames(p, candidate))`, `CreateTokenCopyTargetEffect().setPermanentModifier(removeSuperType(LEGENDARY))`, and checks `getAddedPermanents()` for `SubType.AURA` (no dedicated `single/woe/` test).
- **Single owner:** `SourceRelation::SharesNameWithAnotherPermanentYouControl` in `managym/state/src/predicate.rs` (right beside `SourceRelation::NamesakeOfLegendaryYouControl`). Add `another_permanent_you_control_named: Option<&'a dyn Fn(Option<ObjectId>, &str) -> bool>` on `PredicateSource` (returning `true` iff `!name.is_empty()` and some battlefield permanent `other_id` controlled by `source.controller` with `Some(other_object) != candidate` has `board.view(other_id).name == name`). **Critical wiring:** populate this closure in **both** `with_predicate_source` (`statics.rs:2228`) **and** `permanent_matches_predicate_on_board` (`statics.rs:3919`, reusing the already-borrowed `board: &LayerBoard` so targeting and resolution rechecks never deadlock/recurse). Compose Yenna's target spec via `none_of: [{ source_relation: "SharesNameWithAnotherPermanentYouControl" }]`. Update `layers.rs` (`NAME`) and `ability_description.rs`.
- **Managym choice & hot path:** Zero bytes added to `CardPredicate`. Closure runs only when `SharesNameWithAnotherPermanentYouControl` is evaluated (zero cost for all other predicates/cards). Existing `Effect::CreateTokenCopy` with `CopyException::Nonlegendary` and `proposed_event.rs:4148` (`enter_attached_choice`) already handle nonlegendary token copies and CR 303.4f–g Aura attachment!
- **Consumer projection:** No new runtime state; catalog tokens, `ability_description.rs`, and `observability.rs` cover the new `SourceRelation` variant automatically.
- **Rust fixture scenarios:**
  - Can target an enchantment you control with a unique name among permanents you control; cannot target an enchantment sharing a name with another permanent you control (even a non-enchantment permanent with the same name, e.g., a creature copy of it).
  - Can target an enchantment sharing a name with a permanent an *opponent* controls.
  - Rechecks target legality on resolution (CR 608.2b): if another same-named permanent enters under your control in response, the ability fizzles.
  - Copies a legendary enchantment without the Legendary supertype (no legend rule), and a copy of that token copy is also nonlegendary (CR 707.9b).
  - Copies an Aura: controller chooses what the Aura token copy enchants without targeting (bypasses hexproof/shroud, CR 303.4f), untaps Yenna, and scries 2; if no legal host exists, Aura copy isn't created (CR 303.4g) and Yenna neither untaps nor scries.
  - Copies an enchantment that is itself a copy (copies its copy values), ignores counters/tapped/non-copy effects, sets `{X}` to 0, and triggers ETB / "as enters" abilities of the copy (covering all 5 Yenna Oracle rulings).

### 5. Per-permanent turn damage received total (`ObjectProperty::DamageDealtThisTurn` + pool-gated `TurnState::damage_received_this_turn`) — unlocks Tangled Colony

- **CR rule & noun:** CR 120.3 (damage dealt to a permanent: marked damage on creatures, `-1/-1` counters via wither/infect CR 120.3d, loyalty/defense removal CR 120.3c/h), CR 701.15a (regeneration removes marked damage without erasing damage dealt this turn), CR 608.2h / 400.7 (last known information on dies trigger).
- **External engines:**
  - **Phase:** `crates/engine/src/game/player_damage_history.rs` (pool-gated `ReaderScan` per CR 608.2i) and `crates/engine/src/game/filter.rs` (`damage_dealt_this_turn` turn log).
  - **Forge:** `forge-gui/res/cardsfolder/t/tangled_colony.txt` uses `SVar:X:Count$TotalDamageReceivedThisTurn`, backed by `AbilityUtils.java:2402` summing `Card.getDamageReceivedThisTurn()`.
  - **XMage:** `Mage.Sets/src/mage/cards/t/TangledColony.java` attaches `TangledColonyWatcher` (`Map<MageObjectReference, Integer>`) keyed by exact incarnation (`MageObjectReference`), explicitly noting in comments that marked damage is wrong after regeneration (no dedicated `single/woe/` test).
- **Single owner:**
  - **State (`managym/src/flow/turn.rs`, `history_reads.rs`, `damage.rs`):** Add `HistoryReads::DAMAGE_RECEIVED_AMOUNT` (following the exact `b6f1b64cd` `HistoryReads::DAMAGE_DEALT_LOG` pattern). Store per-incarnation totals in `TurnState` — **zero bytes added to `Permanent` (ceiling `<= 176`) or `PermanentLki`**. To stay within `TrackedState <= 4136` with 0 inline growth, group `damage_dealt_this_turn` and `damage_received_this_turn: Vec<(ObjectId, u32)>` under one `Option<Arc<TurnDamageLog>>` (or add `Option<Arc<Vec<(ObjectId, u32)>>>` if `TrackedState` has >= 8 bytes headroom; verify with `cargo check` compile-time `size_of` asserts!). In `flow/damage.rs`, whenever positive damage is dealt to `ProposedDamageTarget::Object(object_ref)` and `pool_history_reads.reads(HistoryReads::DAMAGE_RECEIVED_AMOUNT)`, increment the entry for `object_ref` regardless of whether damage was marked, dealt as `-1/-1` counters (wither/infect), or dealt to a noncreature permanent! Because it is keyed by exact `ObjectId` and cleared only at end-of-turn cleanup, it survives regeneration AND departure (dies LKI) automatically.
  - **Rules AST (`managym/state/src/ability.rs`, `flow/resolution.rs`, `layers.rs`, `ability_description.rs`):** Append `ObjectProperty::DamageDealtThisTurn`. In `resolution.rs`, both `permanent_property` (via `live_permanent(id).object`) and `departed_property` (via `lki.object` — pass `&TurnState` or `self` to `departed_property`) read `turn.damage_received_by(object)`. Register `ObjectProperty::DamageDealtThisTurn` in `history_reads.rs` (`HistoryReads::DAMAGE_RECEIVED_AMOUNT`), `layers.rs`, `ability_description.rs`, and `observability.rs`.
- **Managym choice & hot path:** Pool-gated via `HistoryReads::DAMAGE_RECEIVED_AMOUNT` — zero runtime work, zero allocations, and zero serialized bytes in games without a reader (preserving every existing benchmark and replay digest). CoW `Arc` gives O(1) search forks even when active.
- **Consumer projection (all active consumers, omitted when 0 / inactive so unaffected digests never move):**
  - `Observation` (`PermanentData` / `CardData`): additive `damage_received_this_turn: u32` (`#[serde(default, skip_serializing_if = "crate::state::is_zero")]`), populated only when `game.pool_history_reads.reads(HistoryReads::DAMAGE_RECEIVED_AMOUNT)` (or `turn.damage_received_by(object) > 0`, which is only non-zero when the read bit is active).
  - `Experience` (`managym/src/experience.rs`) + regenerated protocol schema (`export_experience_protocol`).
  - Python bindings (`managym/src/python/bindings.rs`) + `tests/public_api.json` + `state_edit` / `external_position` / `conformance/differential.rs`.
  - `PolicyInput` (`policy_input/words.rs`, `policy_input/coverage.rs`, `policy_input/runtime_facts.rs` / permanent facts): emit permanent fact `(TextTerm::DamageReceivedThisTurn, number(amount))` only when `reads.reads(HistoryReads::DAMAGE_RECEIVED_AMOUNT)` and `amount > 0` — verify both `card_frames` settings!
  - `text_observation` (`manabot/env/text_observation.py` or equivalent label tables): render `damage received this turn: N` when non-zero; pass `test_text_observation.py`.
  - `Academy` (`academy/ui/src/lib/types.ts` + card/permanent component + Vitest test): display `"N damage dealt this turn"` when `damage_received_this_turn > 0` and omit when absent/0.
- **Rust fixture scenarios:**
  - Tangled Colony dies to 4 combat/spell damage -> creates 4 1/1 black Rat tokens with `"This token can't block"` (each unable to block).
  - Tangled Colony dies with 0 damage dealt (e.g. Murder or -2/-2) -> creates 0 tokens.
  - Tangled Colony takes 2 damage from Shock, then 3 combat damage -> creates 5 Rat tokens (accumulates across events in the same turn).
  - Tangled Colony takes 2 damage from a wither/infect source (`-1/-1` counters, 0 marked damage) and dies -> creates 2 Rat tokens (CR 120.3d).
  - Tangled Colony takes 2 damage, regenerates (removing marked damage, CR 701.15a), then is destroyed by Murder the same turn -> still creates 2 Rat tokens.
  - Damage taken on a previous turn resets at cleanup and does not count when Tangled Colony dies on the next turn.
  - End-to-end projection test across `Observation`, `PolicyInput` (both `card_frames` settings), `text_observation`, and `Academy` JSON.

---

## Slices

### `slice-1` — DONE in commits `e5506d309` + the follow-up (21 cards + `token.sorcerer_role`), 1 finding

All 21 cards authored in `woe.json` with passing `woe::` tests in `managym/cards/tests/cards/woe.rs` (153 pass, 1 ignored). Not yet done for slice-1: Oracle rulings ledger entries, printings refresh, handoff checks (all deferred to the final slice-6 pass).
- **Territorial Witchstalker:** resolved — engine was correct; declarations are offered one creature at a time, so the test now walks the declaration (`walk_attack_declaration`) and checks the stalker was asked. No engine change.
- **Troyan:** restriction encoded as `Spell{any_of:[min_mana_value 5, has_x_in_mana_cost]}` and a note added to `definitions.rs::mana_value_restricted_mana_is_pooled_before_casting` (X spells always qualify, so payability stays monotone). Gold costs must be written in canonical order (`{3}{W}{G}`, `{1}{U}{G}`).
- Authoring tip: Scryfall ids for each card are in `/tmp/woe8_sid.json` (regenerable); refresh_printings must still confirm them (Storyteller Pixie / Wildwood Mentor / Yenna picked 313/322/219 — verify they are the main-frame printings).

---

### `slice-2` — DONE (Twisted Sewer-Witch; `Game::attach_hosts` emits one `CreateTokens` per host; `token.wicked_role` already existed). 3 `woe::twisted` tests pass. Catalog test not yet run (deferred to slice-6). Note: Tattered Ratter is not a Rat; tests use Burglar Rat.

---

### `slice-3` — Resolution-locked `Modification::SpellCost` + **Will, Scion of Peace**  
**DONE** (commit above; ran woe::will 2 passed; deferred: tmt::don_and_raph, catalog, MV-unchanged/untap-stack/sorcery-only witnesses)

- **Card (1):** `4ecb8653-db8c-468a-853d-420ff62a7a8a` — **Will, Scion of Peace** (`woe.will_scion_of_peace`)
- **Engine & catalog edits:**
  - `managym/state/src/effect.rs`: in `Modification::resolve`, resolve `Modification::SpellCost`'s `CostChange::Increase(ManaAmount::Generic(v))` and `CostChange::Reduce { amount: ManaAmount::Generic(v), minimum_mana }` into `EffectValue::Fixed(resolve(v).max(0))` (CR 608.2h). Leave `Modification::NextSpellCost` dynamic.
  - `managym/cards/data/woe.json` + `managym/cards/tests/cards/woe.rs`: author Will, Scion of Peace and directed tests (white/blue/multicolor-once/off-color, generic-only, MV unchanged, life gained minus life lost ignored, locked-in at resolution, untap + second activation stacks `{X1}+{X2}`, sorcery-only, persists after Will leaves).
- **Deleted symbols:** none.
- **Test roots & focused filters:**
  - `cargo test -p managym-cards --test s_z woe::will_scion_of_peace`
  - `cargo test -p managym-cards --test tmt tmt::don_and_raph` (verify `NextSpellCost` dynamic affinity unchanged)
  - `cargo test -p managym-cards --test catalog`

---

### `slice-4` — `SourceRelation::{PowerEqualsChosenNumber, ToughnessEqualsChosenNumber}` + **Talion, the Kindly Lord**

- **Card (1):** `a019e34d-00c4-4687-9d41-fe550bf1dbdc` — **Talion, the Kindly Lord** (`woe.talion_the_kindly_lord`)
- **Engine & catalog edits:**
  - `managym/state/src/predicate.rs`: append `PowerEqualsChosenNumber` and `ToughnessEqualsChosenNumber` to `SourceRelation`; pass `Option<(i32, i32)>` (respecting CR 208.3 `has_pt`) into `SourceRelation::matches`; update `reads_source` / `type_fields_only` if needed.
  - `managym/src/flow/layers.rs`: map both variants in `reads_fields` (`POWER` / `TOUGHNESS`).
  - `managym/src/agent/ability_description.rs`: describe both variants cleanly.
  - `managym/cards/tests/cards/observability.rs`: verify both reach catalog learning tokens.
  - `managym/cards/data/woe.json` + `managym/cards/tests/cards/woe.rs`: author Talion, the Kindly Lord and directed tests (1..=10 bounds, MV/power/toughness matching, single trigger when multiple match, cost mod doesn't affect MV, X spell MV includes X, Vehicle spell printed P/T on stack, CDA spell on stack, noncreature spell without P/T).
- **Deleted symbols:** none.
- **Test roots & focused filters:**
  - `cargo test -p managym-cards --test s_z woe::talion_the_kindly_lord`
  - `cargo test -p managym-cards --test observability`
  - `cargo test -p managym-cards --test catalog`

---

### `slice-5` — `SourceRelation::SharesNameWithAnotherPermanentYouControl` + **Yenna, Redtooth Regent**
**DONE** (4 `woe::yenna` tests pass; closure is `PredicateSource::other_permanent_named(controller, candidate, name)`, wired in `with_predicate_source` + `permanent_matches_predicate_on_board`; mana cost canonical `{2}{W}{G}`; deferred to slice-6: resolution recheck CR 608.2b, no-host Aura (CR 303.4g), copy-of-copy/X=0 witnesses, observability+catalog tests.)

- **Card (1):** `0adede77-5181-4190-8066-4797cefe0189` — **Yenna, Redtooth Regent** (`woe.yenna_redtooth_regent`)
- **Engine & catalog edits:**
  - `managym/state/src/predicate.rs`: append `SharesNameWithAnotherPermanentYouControl` to `SourceRelation` and add `another_permanent_you_control_named: Option<&'a dyn Fn(Option<ObjectId>, &str) -> bool>` on `PredicateSource` (CR 201.2a: empty name matches nothing).
  - `managym/src/flow/statics.rs`: wire `another_permanent_you_control_named` in **both** `with_predicate_source` and `permanent_matches_predicate_on_board` (using the borrowed `board: &LayerBoard`).
  - `managym/src/flow/layers.rs`: map to `NAME`.
  - `managym/src/agent/ability_description.rs`: describe the relation.
  - `managym/cards/data/woe.json` + `managym/cards/tests/cards/woe.rs`: author Yenna, Redtooth Regent and directed tests (unique-name target allowed, duplicate-name target forbidden, opponent's same-named permanent allowed, resolution recheck CR 608.2b, legendary copy becomes nonlegendary + copy-of-copy stays nonlegendary, Aura copy attaches bypassing hexproof/shroud + untaps Yenna + scries 2, Aura copy with no legal host suppressed without untap/scry, copy-of-copy/ETB/X=0 rulings).
- **Deleted symbols:** none.
- **Test roots & focused filters:**
  - `cargo test -p managym-cards --test s_z woe::yenna_redtooth_regent`
  - `cargo test -p managym-cards --test observability`
  - `cargo test -p managym-cards --test catalog`

---

### `slice-6` — `ObjectProperty::DamageDealtThisTurn` + pool-gated `damage_received_this_turn` + **Tangled Colony** + Handoff Checks
**PASS 1 DONE (engine core + card):** `ObjectProperty::DamageDealtThisTurn`, `HistoryReads::DAMAGE_RECEIVED_AMOUNT`, `TurnState.damage_received_this_turn` (`Option<Arc<Vec<(ObjectId,u32)>>>`, hash + interchangeable wired), `departed_property` now `&self` (reads LKI object). Card `woe.tangled_colony` ({1}{B} 3/2, printing 77111ce8…); 2 `woe::tangled` tests pass (bolt=3 rats, Go for the Throat=0). Still TODO: size_of check (TrackedState<=4136 passed cargo check, not run), projections (Observation/experience/policy_input/text_observation/Academy/bindings/public_api.json), wither/regen/cumulative/turn-reset witnesses, then all handoff checks below.

**PASS 2 DONE (commit 2957bab5f):** `damage_received_this_turn` (u32, omitted when 0) projected to Observation/observation_json/experience(.rs,.py,projection)/bindings/.pyi/protocol schema/public_api.json/PolicyInput (`TextTerm::DamageReceivedThisTurn`, coverage + runtime_facts)/text_observation/Academy types.ts; woe.json canonical-formatted. Witnesses added: cumulative (5 Rats) and cleanup reset via `observed`. Passing: `woe::` 230, observability 119, policy_input 199, ability_description 66, catalog (after canonical write), pytest protocol/public_api/text_observation/input_readings/game_state_edits. **Still TODO:** wither/infect + regeneration Tangled Colony witnesses (no cheap wither/regen test card found); Academy UI card renderer + Vitest (types.ts only so far); size_of run; remaining handoff checks: `tmt::don_and_raph`, rulings ledger (woe.jsonl/woe.none.txt, 58 rulings), `refresh_printings`, `refresh_card_fixture`, clippy+fmt, `coverage.py report --batch`, `test_check_scryfall`, conformance_tests, rules_tests (note: `cr_510_combat_damage.rs` needs a feature for Scenario::snapshot), Will/Talion/Yenna witnesses, `npm --prefix academy/ui run check && test`, bounded seeded QA/perf. Run cargo tests via a bash script (zsh does not word-split `$t`); extension build needs no `perl alarm` (takes ~2 min after lock).

- **Card (1):** `3f01c327-ba50-4fc3-a930-fa1fb02e34b9` — **Tangled Colony** (`woe.tangled_colony`)
- **Engine, projection & catalog edits:**
  - `managym/state/src/ability.rs`: append `ObjectProperty::DamageDealtThisTurn`.
  - `managym/src/flow/history_reads.rs`: add `HistoryReads::DAMAGE_RECEIVED_AMOUNT` mapped from `ObjectProperty::DamageDealtThisTurn`.
  - `managym/src/flow/turn.rs` + `game.rs` + `damage.rs`: store per-`ObjectId` turn damage totals in `TurnState` (grouped with `damage_dealt_this_turn` under `Option<Arc<TurnDamageLog>>` if needed to keep `TrackedState <= 4136` with 0 inline growth; `Permanent <= 176` untouched), incremented on every positive `ProposedDamageTarget::Object` damage event (marked, wither/infect, noncreature) when `DAMAGE_RECEIVED_AMOUNT` is read, cleared at turn cleanup.
  - `managym/src/flow/resolution.rs`: read `turn.damage_received_by(object)` in both `permanent_property` and `departed_property`.
  - `managym/src/flow/layers.rs` + `agent/ability_description.rs`: handle `ObjectProperty::DamageDealtThisTurn`.
  - End-to-end consumer projections (additive, omitted when 0):
    - `managym/src/agent/observation/permanent.rs`, `observation.rs`, `observation_json.rs`, `experience.rs`, `python/bindings.rs`, `flow/external_position/`, `flow/identity.rs`, `conformance/differential.rs`, `tests/public_api.json`, experience protocol schemas (`export_experience_protocol`).
    - `managym/src/policy_input/{words,coverage,runtime_facts}.rs` (verify both `card_frames` settings).
    - `manabot/` text observation renderer & `tests/semantic/test_text_observation.py`.
    - `academy/ui/src/lib/types.ts` + card/permanent renderer + Vitest test.
  - `managym/cards/data/woe.json` + `managym/cards/tests/cards/woe.rs`: author Tangled Colony and directed tests (combat/spell damage, 0 damage death, cumulative damage across events, wither/infect `-1/-1` damage, regeneration clearing marked damage then death, turn reset, plus Observation / PolicyInput / text_observation projection test).
- **Deleted symbols:** none.
- **Test roots & focused filters:**
  - `cargo test -p managym-cards --test s_z woe::tangled_colony`
  - `cargo test -p managym --test rules_tests` (focused damage-history & policy-input tests)

#### Final card-batch handoff checks (run on `slice-6` after all 26 cards & rulings are authored)

1. **Format & workspace Clippy (under ordered locks):**
   - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
   - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`
2. **Rebuild native extension & refresh printings / Scryfall fixture (under ordered locks for build):**
   - `uv run python scripts/build_managym_extension.py`
   - `uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
   - `uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
3. **Author Oracle rulings (`managym/tests/fixtures/oracle_rulings/woe.jsonl` & `woe.none.txt`):**
   - `uv run --no-project python scripts/rulings_census.py --set woe --dump-missing`
   - Populate all 58 rulings across the 18 cards with rulings and append the 8 zero-ruling keys to `woe.none.txt`.
4. **Rust handoff checks (in `managym/`, under ordered locks + `perl -e 'alarm 290; exec @ARGV' --`):**
   - `cargo test -p managym --test conformance_tests`
   - `cargo test -p managym-cards --lib printings::`
   - `cargo test -p managym-cards --test catalog`
   - `cargo test -p managym-cards --test observability`
   - `cargo test -p managym --test rules_tests oracle_rulings mechanic_rulings cr_citations`
   - `cargo test -p managym-engine --lib state_edit`
   - `cargo test -p managym-cards --test s_z woe::`
5. **Python, protocol & Academy handoff checks (from repo root):**
   - `uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
   - `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
   - `uv run --no-project python scripts/rulings_census.py --set woe`
   - `uv run --no-project python scripts/judge_qa_census.py check` (link any newly in-scope Q&A)
   - `uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
   - `uv run --extra dev pytest tests/model/test_input_readings.py tests/env/test_game_state_edits.py -q`
   - Regenerate experience protocol schema & run Academy UI unit/type checks (`npm --prefix academy/ui run check && npm --prefix academy/ui test`) for `damage_received_this_turn`.
6. **Bounded seeded QA & performance check:**
   - Bounded seeded play exercising all 26 WOE cards in both payment modes (few seeds per mode, bounded by `perl -e 'alarm 290; exec @ARGV' --` under ordered locks) + fork/replay/both `card_frames` layout checks.
   - Bounded perf check on `bench_steps` / `bench_search` and stress boards below.

---

## Authoritative Oracle rulings plan

Fetched from Scryfall (`2026-12-24`) for all 26 cards: **18 cards with 58 total rulings**, **8 cards with 0 rulings**.

### Zero-ruling cards (`managym/tests/fixtures/oracle_rulings/woe.none.txt`, 8 cards)
- `woe.tangled_colony`
- `woe.tanglespan_lookout`
- `woe.tattered_ratter`
- `woe.territorial_witchstalker`
- `woe.toadstool_admirer`
- `woe.unassuming_sage`
- `woe.voracious_vermin`
- `woe.wildwood_mentor`

### Cards with rulings (`managym/tests/fixtures/oracle_rulings/woe.jsonl`, 18 cards / 58 rulings)

| Card | Rulings | Planned dispositions & witnesses |
|---|---:|---|
| `woe.stormkeld_prowler` | 1 | `tested`: X spell MV includes chosen X (`cards::woe::stormkeld_prowler_counts_x_in_mana_value`). |
| `woe.storyteller_pixie` | 1 | `tested`: Adventure spell vs Adventurer permanent spell (`cards::woe::storyteller_pixie_triggers_on_adventure_not_creature`). |
| `woe.sweettooth_witch` | 4 | 3 `tested` (non-token Food like Tough Cookie, Food is artifact type not creature type, single Food can't pay two costs); 1 `out-of-scope` (`"Whatever you do, don't eat the delicious cards."` — flavor joke/informational note). |
| `woe.syr_armont_the_redeemer` | 8 | 7 `tested` (Role characteristics, same-player Role SBA, simultaneous Doubling Season tie choice, different-player Roles coexist, illegal-target fizzle creates no Role, protection-from-enchantments suppresses Role creation, non-targeting Role bypasses hexproof/shroud — reuse existing `woe` Role witnesses only where they verify the exact ruling, plus Syr Armont-specific witness); 1 `out-of-scope` (catalog list of 6 WOE + 1 Commander Role names — informational note). |
| `woe.talions_messenger` | 1 | `tested`: reflexive trigger chooses target after discard and allows responses (`cards::woe::talions_messenger_reflexive_trigger_targets_after_discard`). |
| `woe.talion_the_kindly_lord` | 3 | 3 `tested`: 1 and 10 inclusive bounds, cost mods don't alter MV, X spell MV includes chosen X (`cards::woe::talion_the_kindly_lord_*`). |
| `woe.tenacious_tomeseeker` | 6 | 6 `tested`: Adventurer in graveyard is not instant/sorcery; bargain definition; optional additional cost makes spell bargained; at most one permanent sacrificed; spell copy stays bargained while permanent copy isn't; permanent spell can be bargained without ETB targets (`cards::woe::tenacious_tomeseeker_*` + shared bargain witnesses where exact). |
| `woe.totentanz_swarm_piper` | 1 | `tested`: simultaneous death with other nontoken creatures triggers for each (`cards::woe::totentanz_triggers_for_each_simultaneous_nontoken_death`). |
| `woe.troublemaker_ouphe` | 5 | 5 `tested`: same 5 bargain rulings as Tenacious Tomeseeker (with Troublemaker Ouphe witness for permanent-spell bargain without ETB targets). |
| `woe.troyan_gutsy_explorer` | 2 | 2 `tested`: `{G}` and `{U}` can be spent on two different qualifying spells; mana can pay non-X colored pips of an `{X}` spell (`cards::woe::troyan_gutsy_explorer_*`). |
| `woe.tuinvale_guide` | 5 | 4 `tested` (trigger-style vs static celebration, 2+ threshold doesn't scale further, departed nonland permanents still count); 1 `out-of-scope` (`"Each celebration ability has a different effect."` — informational flavor/ability-word note, verify against existing `woe.jsonl` celebration entries). |
| `woe.twisted_sewer_witch` | 8 | Same 8 Role rulings as Syr Armont (7 `tested` — Twisted Sewer-Witch directly witnesses non-targeting hexproof/shroud attachment, protection suppression, Role replacement SBA, and Doubling Season tie choice — plus 1 `out-of-scope` informational list of Role types). |
| `woe.unruly_catapult` | 3 | 2 `tested` (untap trigger resolves before triggering spell even if countered; player can activate Catapult again before spell resolves); 1 `out-of-scope` (Two-Headed Giant multiplayer rule). |
| `woe.verdant_outrider` | 1 | `tested`: activating after already blocked by power <= 2 doesn't unblocked it (`cards::woe::verdant_outrider_activation_after_block_keeps_blocked`). |
| `woe.warehouse_tabby` | 2 | 2 `tested`: enchantment token (Role) triggers on going to graveyard before ceasing; leaving simultaneously with an attached Aura doesn't trigger unless destroyed by the same effect (`cards::woe::warehouse_tabby_*`). |
| `woe.wicked_visitor` | 2 | 2 `tested`: same 2 enchantment-to-graveyard rulings witnessed on Wicked Visitor (`cards::woe::wicked_visitor_*`). |
| `woe.will_scion_of_peace` | 4 | 4 `tested`: X locked at resolution; MV unchanged; reduces generic only; ignores life lost (`cards::woe::will_scion_of_peace_*`). |
| `woe.yenna_redtooth_regent` | 5 | 5 `tested`: copies printed values only (not tapped/counters/Auras/non-copy effects); copies copy-values if target is a copy; `{X}` is 0; ETB and "as enters" abilities work on copy; copy of the token also isn't legendary (`cards::woe::yenna_redtooth_regent_*`). |

*(During `slice-6`, check existing `managym/tests/fixtures/oracle_rulings/woe.jsonl` summaries for shared Role, Bargain, Food, and Celebration ruling texts so identical ruling hashes share identical `summary` strings as enforced by `oracle_rulings_ledger.rs`.)*

---

## Stress shapes

Boards that can grow copies, choices, or per-step work (for `card-perf`):

1. **Multi-host Role creation & SBA tie burst (`Twisted Sewer-Witch` + N Rats + `Doubling Season` + `Warehouse Tabby` / `Wicked Visitor` / `Wildwood Mentor`):**
   - **Step:** Resolution of Twisted Sewer-Witch's ETB trigger -> `CreateToken` multi-host batch -> SBA Role deduplication (`CR 704.5y`) -> cascading enchantment-graveyard & token-ETB triggers.
   - **Growth axis:** `N` Rats on the battlefield (`N = 10, 20, 40`). Produces `N` simultaneous `ProposedEvent::CreateTokens` (`2N` with Doubling Season), `N` Role-SBA tie choices, and `O(N)` Aura layer entries + trigger evaluations.
2. **Repeated unique-name Aura copying (`Yenna, Redtooth Regent` + mana untappers + `M` enchantments among `P` controlled permanents):**
   - **Step:** Priority / legal-action target enumeration (`permanent_matches_predicate_on_board` evaluating `SharesNameWithAnotherPermanentYouControl`) and `enter_attached_choice` (`CR 303.4f`) across legal hosts.
   - **Growth axis:** `P` controlled permanents × `M` candidate enchantments (each priority step checks uniqueness across controlled permanents) and `C` legal Aura hosts on entry.
3. **Stacked locked-in spell discounts (`Will, Scion of Peace` + untap loop + `H` white/blue spells in hand):**
   - **Step:** Legal-cast & mana-payability enumeration across `K` stacked `Modification::SpellCost` records on the player.
   - **Growth axis:** `K` stacked `SpellCost` records × `H` spells in hand (because each record is locked to `EffectValue::Fixed(x)`, cost evaluation stays `O(K)` integer adds without turn-history re-scans).
4. **High-volume opponent casts against chosen-number watchers (`Talion, the Kindly Lord` × `K` clones + storm/cheap-spell turn):**
   - **Step:** `SpellCast` trigger matching evaluating `any_of: [ManaValueEqualsChosenNumber, PowerEqualsChosenNumber, ToughnessEqualsChosenNumber]`.
   - **Growth axis:** `K` Talions × `S` opponent spells cast (including X spells and CDA creatures on the stack).
5. **High damage-event count & token burst (`Tangled Colony` + `D` damage instances + token doubler -> death):**
   - **Step:** Damage recording into `TurnState::damage_received_this_turn` across `D` damage events (including wither/infect & regeneration) followed by `X` Rat tokens created on death and projected in `Observation`/`PolicyInput`.
   - **Growth axis:** `D` distinct damaged objects in a turn (when `HistoryReads::DAMAGE_RECEIVED_AMOUNT` is active) and `X` simultaneous Rat token entries on death.

**PASS 3 DONE:** Fixed Talion's `scryfall_id` (held the Oracle ID; now printing 62a6b452 woe 215), rebuilt extension, ran `refresh_printings` (woe.tsv +26, cn2.tsv) and `refresh_card_fixture`. Ledger: `woe.none.txt` +8; `woe.jsonl` +48 rows (tested via existing witnesses, 2 `needs` bargain-conditional-targets, 1 Two-Headed Giant out-of-scope). **14 rulings still lack a witness** (census lists them): talion 97f551 (X MV) + 9a8151 (bounds 1/10); tomeseeker 320c99 (Adventurer in graveyard); totentanz c7d3f5 (simultaneous death); troyan f73a06 (two spells); catapult c50916, d83fbc; outrider 853eac (activate after blocked); tabby 8b5d3b / visitor 5e2fc9 (Aura leaves together); will cc2326 (life lost ignored), e4163f (MV unchanged); yenna 61d0d0 (copy of copy), 9300c4 (ETB on copy). Next: write those witnesses in woe.rs, then clippy/fmt, conformance_tests, rules_tests, coverage report, Academy npm checks, QA/perf. Summaries for new rows were auto-cut from the first sentence of the ruling; reread if needed.

**PASS 4 DONE:** 12 witnesses added in woe.rs (Talion X MV + 1..10 bounds, Tomeseeker Adventurer, Totentanz simultaneous, Catapult x2, Outrider blocked, Tabby/Visitor Aura, Will x2, Yenna ETB on copy), ledger +14 rows (12 tested, 2 `needs`: troyan f73a06 restricted-mana-two-spells-witness, yenna 61d0d0 copy-of-copy-enchantment-witness). `rulings_census` woe + catalog: 0 missing. Ran `s_z -- woe::` (all pass). Still deferred: Troyan two-spell witness (needs restricted pool payment across two casts), Yenna copy-of-copy (Estrid's Invocation setup), TrackedState size check, fmt/clippy, conformance_tests, rules_tests, coverage.py report --batch, test_check_scryfall, Academy npm checks, bounded QA/perf.

## Pass 13 result
- `cargo fmt --all` leaves no diff; `--check` passes. `cargo clippy --workspace --all-targets --all-features` compiles all targets (warnings only, none in woe-touched code checked). Locks add ~5 min wait per command.
- Next: TrackedState size check, conformance_tests + rules_tests, coverage.py report --batch, test_check_scryfall, academy/ui check+test, bounded QA/perf; then Troyan f73a06 / Yenna 61d0d0 witnesses.

## Pass 14 result
- coverage report --batch: 0 problems. test_check_scryfall: 36 pass after fixing Talion cost ({2}{U}{B}, was hybrid); extension rebuilt; woe:: 295 pass.
- academy/ui: node_modules missing (svelte-kit not found) -> deferred to CI.
- Remaining: TrackedState size check, conformance_tests + rules_tests, QA/perf, Troyan f73a06 / Yenna 61d0d0 witnesses (still needs rows).

## Pass 15 result
- refresh_card_fixture: no diff. conformance_tests found Talion text_box used full name vs Oracle "Talion"; fixed, 6/6 pass.
- rules_tests needs `--features fixtures` (not run). Still open: Troyan f73a06 (needs restricted-pool two-spell manual payment), Yenna 61d0d0 (needs copy-of-copy enchantment setup) stay `needs`; TrackedState size check, QA/perf, academy npm -> CI.

---

## Review targets

Updated after `card-review` pass 2 (`56c74ef3e`):

- **Met since pass 1 (keep green):**
  - Target 1 (`woe.none.txt` duplicate `woe.gruff_triplets`): fixed in `e6ae707e1`; `scripts/rulings_census.py --set woe` (0 missing/stale) and `cargo test --test rules_tests oracle_rulings mechanic_rulings cr_citations` (6/6) both pass.
  - Target 2 core (`turn.rs` sorted `damage_received_this_turn`, `academy/ui/src/lib/board/badges.ts` + `badges.test.ts`, `catalog_history_readers` in `history_reads.rs`, `PolicyInput` both `card_frames` layouts in `56c74ef3e`): fixed.
  - Target 5 hygiene (`cn2.tsv` restored, unused `StepKind` import removed, debug `eprintln!` removed): fixed.

Concrete remaining blocking items for the next `implement` pass:

1. **Close scriptable `needs` rulings & replace hollow Oracle ruling witnesses (`woe.jsonl` + `woe.rs`):**
   - `woe.troyan_gutsy_explorer` (`f73a066fd4bf`, currently `needs`, and `362b7e5bc9dd`, hollow witness): use `s.game_mut().mana_payment[0] = ManaPayment::Manual; s.game_mut().mana_floats[0] = ManaFloats::All; s.game_mut().scenario_refresh_priority().unwrap(); tap_for_mana(&mut s, troyan);` (same pattern as `managym/cards/tests/cards/fem.rs:197-200`) to float Troyan's restricted `{G}{U}` at priority, then cast two qualifying spells spending `{U}` on one and `{G}` on the other — e.g. `Mockingbird` (`{X}{U}`, X=0 -> `{U}`) and `Pest Infestation` (`{X}{X}{G}`, X=0 -> `{G}`), which simultaneously witnesses `{X}` spells with MV < 5 paying non-X colored pips (`362b7e5bc9dd`) and splitting `{G}`/`{U}` across two spells (`f73a066fd4bf`). Mark `f73a066fd4bf` `tested`.
   - `woe.yenna_redtooth_regent` (`61d0d0fa470f`, currently `needs`): cast `Honor of the Pure`, cast `Estrid's Invocation` (`c18.estrids_invocation`) entering as a copy of `Honor of the Pure`, destroy the original `Honor of the Pure` (`Disenchant`) so player 0 controls only the copy, then activate Yenna targeting `Estrid's Invocation`; assert the token enters as `Honor of the Pure` with Estrid's upkeep trigger (CR 707.9b) and mark `61d0d0fa470f` `tested`.
   - `woe.warehouse_tabby` (`343c0fddc345`) & `woe.wicked_visitor` (`af4957c3bb0b`): witness an **enchantment token** (e.g. a Role token sent to graveyard via Role replacement SBA or `Disenchant`) triggering both cards before ceasing to exist (current test only destroys nontoken `Pacifism`).
   - `woe.talions_messenger` (`f0bd7aab15ff`): assert that no target is chosen at attack-trigger time, that the reflexive trigger goes on the stack after discard with a priority response window, and that discarding 0 cards (empty hand / no discard) creates no reflexive trigger.
   - `woe.yenna_redtooth_regent` (`966b25132cb9`): tap, put a counter on, or apply a non-copy continuous modification to the original enchantment and assert the token copy has none of them.
   - `woe.syr_armont_the_redeemer` & `woe.twisted_sewer_witch` (`0698bf585d51`): point both rows to a real hexproof/shroud Role attachment witness (`cards::woe::asinine_antics_attaches_a_role_to_a_hexproof_creature`, `cards::woe::not_dead_after_all_role_ignores_hexproof`, or the new Twisted Sewer-Witch shroud-Rat test) instead of `monstrous_rage_and_royal_treatment_replace_the_same_players_role`.
2. **Add missing upstream-engine & CR mechanism edge-case tests (`woe.rs`):**
   - **Tangled Colony (XMage `TangledColony.java`, CR 120.3d / 701.19a):** wither/infect `-1/-1` counter damage (`ecl.spinerock_tyrant` 6/6 wither or `som.skithiryx_the_blight_dragon` 4/4 infect) creates matching Rats; regenerating (`tsp.swarmyard` or `plc.dawn_charm`) clears marked damage yet destroying it later the same turn still creates Rats for the earlier damage.
   - **Will, Scion of Peace (XMage `RowanScionOfWarTest`):** multicolor W+U spell (`c16.ishai_ojutai_dragonspeaker` `{2}{W}{U}` or `dft.guidelight_pathmaker` `{4}{W}{U}`) reduced only once; untapping (`fin.magic_damper` `{U}`) and activating a second time after gaining more life stacks `{X1} + {X2}` (not `2 * X2`); cannot activate at instant speed / opponent's turn; discount persists after Will leaves the battlefield.
   - **Talion, the Kindly Lord (Forge / CR 208.3 / 604.3):** Vehicle spell on the stack (`dft.apocalypse_runner` `{2}{B}{R}` 6/5 — distinct MV 4, P 6, T 5) matches printed P/T and independently witnesses power-only vs toughness-only matching; CDA creature spell on the stack (`woe.regal_bunnicorn`) matches CDA P/T; controller's own spells do not trigger Talion.
   - **Yenna, Redtooth Regent (Forge / CR 201.2 / 608.2b / 303.4f–g):** a non-enchantment permanent sharing the enchantment's name makes it illegal; CR 608.2b target recheck fizzles when a same-named flash enchantment (`dsk.nowhere_to_run`) enters under your control in response; CR 303.4f Aura token copy attaches to a shroud creature (`until_end_of_turn(..., Modification::GrantKeyword(Keyword::Shroud))` or `mrd.lightning_greaves`); CR 303.4g Aura token copy with no legal host is not created and Yenna neither untaps nor scries.
   - **Twisted Sewer-Witch (CR 303.4f / 704.5y):** shroud Rat receives a Wicked Role; replacing an existing Wicked Role on a Rat triggers the 1-life drain; Wicked Role dying when its Rat dies triggers the 1-life drain (and Doubling Season excess Wicked Roles drain opponent).
   - **Totentanz, Swarm Piper:** actually kill a token creature in `totentanz_makes_a_rat_when_a_nontoken_creature_dies_but_not_a_token` and assert no Rat token is created.
3. **Complete `text_observation` render assertion, rebuild stale native extension, & re-run handoff gates:**
   - (DONE in this pass: render assertion committed; native .so rebuild still pending) Add a `render_decision` assertion for non-zero `damage_received_this_turn` (and omission when 0) in `tests/semantic/test_text_observation.py` (next to `has_dealt_damage_this_turn` at line 2869).
   - Rebuild `managym/_managym*.so` via `uv run python scripts/build_managym_extension.py` under the ordered native locks (currently stale at `15:58`, older than `e6ae707e1`'s `turn.rs` edit at `16:32`).
   - Re-run `cargo fmt --all -- --check`, `cargo test --test rules_tests oracle_rulings mechanic_rulings cr_citations`, `cargo test -p managym --test conformance_tests`, `cargo test -p managym-cards --test s_z woe::`, `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`, `uv run --no-project python scripts/rulings_census.py --set woe`, `uv run --no-project python scripts/judge_qa_census.py check`, and `uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field or damage_received" -q`.

Pass 4 (done, this commit): item 1 Troyan witnesses (`troyan_mana_may_be_split_across_two_x_spells`, `f73a066fd4bf` + `362b7e5bc9dd` tested); census 0 missing/stale, 20 `needs` remain. Next: Yenna Estrid copy (`61d0d0fa470f`), then hollow witnesses, edge groups, .so rebuild + gates.

## Deferred findings

For `ship-review` / separate follow-ups (do not block `c793e9`):
- `interchangeable.rs:647` conservatively marks every object in `damage_received_this_turn` in `ReferenceCensus` instead of folding twins with equal damage totals in `same_permanent_state_cheap` (sound today; revisit only if search folding shows a hot spot).
- `TurnState::damage_received_this_turn` (`managym/src/flow/turn.rs:754`) uses default `ObjectId` serialization (slot-only) on debug `TurnState` dumps, whereas `CanonicalTurn` (`managym/src/state/hash.rs:118`) already uses `exact` (entity + incarnation); add `impl ExactIds for Arc<T>` and `serialize_with` when convenient.
- `layers.rs:4436` leaves `other_permanent_named: None` in `Eval` (matching `legendary_name_you_control: None`); wire when a static ability needs board-name comparisons.
- `AttachHost::Player` in `resolution.rs:8770` still uses `selected_player` (singular); broaden when a multi-player Aura-token batch card arrives.
- `npm --prefix academy/ui run check && npm --prefix academy/ui test` cannot run locally while `academy/ui/node_modules` is absent; verify in CI after landing the `badges.ts` / `badges.test.ts` update.

## Review-fix pass 1 (done)
Targets 1, 5 and most of 2 landed: duplicate gruff_triplets removed (rulings gates pass), cn2.tsv restored, StepKind import dropped, damage_received sorted order, badges.ts/test, DAMAGE_RECEIVED_AMOUNT catalog witness.
Remaining: target 2 e2e projection witness (Observation/PolicyInput both card_frames/text_observation); target 3 (close Troyan f73a066fd4bf + Yenna 61d0d0fa470f needs rulings, replace 5 hollow witnesses); target 4 (edge-case tests in managym/cards/tests/cards/woe.rs). Then rebuild extension and rerun handoff checks.

## Pass 19 result
- (a) done in 56c74ef3e: `input_projects_damage_received_this_turn_when_the_roster_reads_it` (managym/src/policy_input/tests.rs) passes; Observation field already covered by observability.rs. Run engine lib tests with `cargo test -p managym-engine --lib <name>` from `managym/` (~4 min build).
- Still open: (b) Troyan two-spell witness (needs manual-pay harness: tap_for_mana then cast two X/MV>=5 spells, spend G on one and U on the other; `play::tap_for_mana`, `pay_rest` in managym/tests/support/play.rs), Yenna copy-of-copy witness (needs an enchantment that copies); hollow witnesses (Talion's Messenger reflexive trigger, Warehouse Tabby, Wicked Visitor, Syr Armont, Twisted Sewer-Witch); (c) target-4 edge tests; (d) coverage.py / rulings_census / managym-cards cargo test / fmt / ruff.

## Pass 20 result
- No commit. Tried Troyan two-spell witness (f73a066fd4bf) in managym/cards/tests/cards/woe.rs; reverted (red).
- Findings: with mana in the pool, `cast_card` goes straight to a ManaSpend decision (labels "Spend {G} (expires at step end)"), and Troyan's ability is not offered at priority (`tap_for_mana` before casting fails). With 10 `force_permanent_on_battlefield(0,"Forest")` + Troyan on an unfunded setup, `cast_card(Stormkeld Vanguard)` finds no cast action (only PassPriority) — likely the force-placed Forests/Troyan are not yet offering mana or `five_color_unfunded_setup` with "Forest" listed resets library count to 4. Next: copy the working fixture from `krark_clan_ironworks_stays_offered_after_the_cost_is_covered` (5dn.rs:102: `put_onto_battlefield`, `scenario_refresh_priority`, `cast_card`, then `tap_for_mana` during payment) using Sol Ring/Forests listed in setup names, and inspect `s.action_space()` after `scenario_refresh_priority`.
- Still open: Yenna 61d0d0 copy-of-copy, hollow witnesses, target-4 edge tests, (d) handoff checks.

## Pass 21 result
- No commit (tree clean). Handoff checks green: `coverage.py report --batch` (26/26 ready, Problems None), `rulings_census.py --set woe` (0 missing/stale; 19 `needs` set-wide), `cargo fmt --check`, ruff.
- Troyan probe: Troyan's restricted mana is not offered at priority; `cast_card` with Troyan + 4 Forests completes payment itself (Vanguard lands on Stack), so the two-spell witness needs a manual ManaSpend walk (restricted mana pooled during payment). f73a066fd4bf and Yenna 61d0d0fa470f stay `needs` (ledger-legal); hollow witnesses and target-4 edge tests remain optional follow-ups.

## Pass 6 result
- 0835aaeae: Role-token death witness (Tabby/Visitor), shroud Rat + hexproof Syr Armont Role witnesses; rows 343c/af49/0698 (Armont, Sewer-Witch) repointed. Census 0 missing/stale.
- Still open: Talion's Messenger reflexive (f0bd), Yenna non-copy modification (966b) + token Estrid upkeep trigger assert, six edge groups (Tangled Colony, Will, Talion, Yenna, Sewer-Witch, Totentanz token), .so rebuild + gates (s_z woe::, coverage.py, judge_qa_census, text_observation pytest). Note: settle picks target index 0; force extra creatures after the ETB resolves.

## Pass 7 result
- Talion's Messenger reflexive witness (`talions_messenger_chooses_its_counter_target_only_after_the_discard`): attack trigger has no target; target asked after loot resolves; f0bd row repointed. Census clean.
- Still open: Yenna non-copy modification (966b) + token Estrid upkeep trigger assert; six edge groups (Tangled Colony, Will, Talion, Yenna, Sewer-Witch, Totentanz token); .so rebuild + gates (s_z woe::, coverage.py --batch, judge_qa_census, text_observation pytest).
Pass 9 (commit above): Totentanz token death witness. Remaining: Tangled Colony, Will, Talion, Sewer-Witch, Yenna upkeep carry-over; .so rebuild; gates.

Pass 10: Tangled Colony regenerate-then-destroy witness committed. Remaining: Colony wither/infect (needs combat harness), Will multicolor/stacking, Talion Vehicle/CDA/own spells, Sewer-Witch Wicked drain, Yenna upkeep carry-over; .so rebuild; gates.
