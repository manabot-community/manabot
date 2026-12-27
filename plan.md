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

Updated after `card-review` pass 2 (at `440c7ce9f`, verdict: **`advance`** — nothing to change on the concept review page; no new concept added and all cross-consumer checks pass):

- **All Pass 1 review targets met at `440c7ce9f`:**
  1. **CR 201.2b split-name matching in `SourceRelation::SharesNameWithAnotherPermanentYouControl`:** `managym/src/flow/statics.rs` (`with_namesakes::other_named`) now uses `shares_name_with(&board.view(id).name, name)` and captures `controller`, dropping the redundant `PlayerId` parameter from `PredicateSource::other_permanent_named` (`managym/state/src/predicate.rs`). Witnessed by `woe::yenna_redtooth_regent_refuses_rooms_sharing_an_unlocked_door_name` (DSK `Roaring Furnace // Steaming Sauna`, 1 vs 2 unlocked doors).
  2. **All 5 remaining upstream-engine & CR mechanism edge-case witnesses added in `managym/cards/tests/cards/woe.rs`:**
     - `woe::yenna_redtooth_regent_namesake_need_not_be_an_enchantment` (CR 201.2 non-enchantment namesake via `RemoveTypes([Enchantment])`)
     - `woe::yenna_redtooth_regent_fizzles_when_a_namesake_appears_in_response` (CR 608.2b resolution recheck with flash `Nowhere to Run`)
     - `woe::yenna_redtooth_regent_aura_copy_with_no_legal_host_is_not_created` (CR 303.4g no legal Aura host leaves Yenna tapped with no token created)
     - `woe::will_scion_of_peace_stacks_both_activations_discounts` (XMage `RowanScionOfWarTest` `{X1} + {X2} = 5` vs `2 * X2 = 8` on `Zetalpa, Primal Dawn`)
     - `woe::talion_reads_a_cda_creature_spells_power_on_the_stack` (CR 604.3 `Regal Bunnicorn` CDA `*/*` on stack)
  3. **Post-edit extension rebuild & full handoff gate sweep verified at `440c7ce9f`:**
     - `managym/_managym.cpython-313-darwin.so` rebuilt after `440c7ce9f` (`Dec 27 00:13`).
     - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`: clean.
     - Rust tests: `woe::` (600/600), `conformance_tests` (6/6), `printings::` (4/4), `catalog` (66/66), `observability` (120/120), `rules_tests` (554 passed, 1 ignored, incl. `oracle_rulings_ledger`, `mechanic_rulings_ledger`, `judge_qa_ledger`, `cr_examples_ledger`, `external_scenarios_ledger`).
     - Python & census checks: `coverage.py report --batch .lf/scratch/batch.tsv` (26/26 Ready, 0 problems), `rulings_census.py --set woe` (1254 tested, 0 ignored, 22 needs, 93 out-of-scope; 0 missing/stale), `judge_qa_census.py check` (0 missing/stale), `public_api.py check` (clean), pytest (`test_check_scryfall.py`, `test_card_coverage_audit.py`, `test_text_observation.py`, `test_pinned_pilot.py`, `test_input_readings.py`, `test_game_state_edits.py`: 377/377 passed).
     - Deferred to CI: `npm --prefix academy/ui run check && npm --prefix academy/ui test` (`academy/ui/node_modules` absent locally).

## Deferred findings

For `ship-review` / separate follow-ups (do not block `c793e9`):
- `interchangeable.rs:647` conservatively marks every object in `damage_received_this_turn` in `ReferenceCensus` instead of folding twins with equal damage totals in `same_permanent_state_cheap` (sound today; revisit only if search folding shows a hot spot).
- `TurnState::damage_received_this_turn` (`managym/src/flow/turn.rs:754`) uses default `ObjectId` serialization (slot-only) on debug `TurnState` dumps, whereas `CanonicalTurn` (`managym/src/state/hash.rs:118`) already uses `exact` (entity + incarnation); add `impl ExactIds for Arc<T>` and `serialize_with` when convenient.
- `layers.rs:4436` leaves `other_permanent_named: None` in `Eval` (matching `legendary_name_you_control: None`); wire when a static ability needs board-name comparisons.
- `AttachHost::Player` in `resolution.rs:8770` still uses `selected_player` (singular); broaden when a multi-player Aura-token batch card arrives.
- `npm --prefix academy/ui run check && npm --prefix academy/ui test` cannot run locally while `academy/ui/node_modules` is absent; verify in CI after landing the `badges.ts` / `badges.test.ts` update.

## Pass 5 result (card-implement)
- Talion Vehicle P/T witness added (commit "Witness Talion matching a Vehicle..."); extension rebuilt; test_check_scryfall + coverage_audit 88 pass; coverage report 0 problems.
- Remaining review item 1: Tangled Colony wither/-1/-1 counters; Will second activation stacking/sorcery-speed/persists after leaving; Yenna non-enchantment same name, CR 608.2b fizzle, shroud host, no legal host. Then rerun the gate list in Review targets.

## Pass 6 result
- Will: added persists-after-leaving/second-activation and sorcery-speed tests (7 will_scion tests pass in s_z). Stacking by value not distinguishable with Serra Angel (3 generic); skipped.
- Remaining: Tangled Colony wither/-1/-1 counters; Yenna non-enchantment same name, CR 608.2b fizzle, Aura token on shroud host, Aura token with no legal host; then rerun Review-targets gate list (all woe::, rules_tests).

## Pass 7 result
- Tangled Colony: wither damage (2 Rats from Gray Ogre) and non-damage -1/-1 counters (0 Rats) tests added. Yenna: Aura token on a shroud host (CR 303.4f) added.
- Not covered: Yenna non-enchantment same name, CR 608.2b fizzle, Aura token with no legal host (no card in pool makes these cheap to stage); Will stacking by value.
- Gates: woe:: 594 pass, cargo fmt --check clean, coverage report 26/26 ready, no problems.
- rules_tests (needs --features managym-test-support/fixtures with -p managym -p managym-test-support): 554 pass.
- Pass 8: fixed CR 201.2b split-name matching (other_named); added Room, non-enchantment, fizzle, no-host, Will stacking, Talion CDA tests. Gates green.

## Compress handoff
Test-only pass after 440c7ce9f. Reused bargain, targeting and ability helpers, shared Will, Pacifism and Colony setup, restored unrelated tests to base order and removed one redundant Catapult test covered by the two timing cases. The Sweettooth Witch case also asserts Tough Cookie leaves play. No catalog, engine or binding change. Ordered native locks, sccache and one build job on mini-heart.
- cargo test -p managym-engine --lib state_edit passed 29/29 (missing from previous record).
- cargo test -p managym-cards --test s_z woe:: passed 599/599.
- coverage.py report --batch .lf/scratch/batch.tsv reported no problems across 26 cards. WOE rulings census had zero missing and stale, 22 set-wide needs unchanged. rules_tests oracle_rulings passed 1/1.
- Remaining handoff checks stand from 440c7ce9f. Academy UI remains deferred to CI.

## Card perf — 714ae35f3 vs workspace base 4914cc4c6

Local arm64 mini-heart, release workspace defaults, one Cargo job under native build lock (16 GiB host). Base from git archive of managym and content. Discarded a failed branch compile that reused the base state crate, cleaned release packages and rebuilt from this checkout. Compare uninstrumented binaries with /usr/bin/time -l. CI Engine Budget owns paired Linux timing.

Replay stress with cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- --sizes 4,8,16 --layers actions,step,observe woe-sewer woe-yenna woe-will woe-talion woe-colony. The per-cast and per-activation probes hold repetitions at one so the slope reflects the board. Observation is the native bench_states layer. This run does not measure Python policy encoding. Initial sewer setup with token Rats queued Mentor triggers during setup and exhausted the resolution helper at 16. Discarded that run. Typhoid Rats leave the first token entry to the measured ETB. The engine sorts Roles by timestamp and removes older copies in replaced_roles (CR 704.5z), so there are no per-host tie prompts to drive.

### Results and routing

Recipes committed at e0174cd18. cargo fmt --all -- --check passed. Stress digest e8154f126ebe18cabe4d9bff577d9522096e3e3e3f59625c523534b0e91e50b7. Median of three in microseconds, setup and fork excluded.

| Operation | 4 | 8 | 16 |
|---|---:|---:|---:|
| Sewer-Witch trigger through SBA |114.04|161.33|272.58|
| First ensuing choice |28.83|39.42|65.92|
| Yenna priority actions |2.08|2.25|2.75|
| Yenna activate into target list |15.79|21.96|43.75|
| Pacifism copy to host choice |32.08|30.92|38.12|
| Will N discounts × N Divinations, actions |3.42|5.58|11.42|
| Will cast |28.17|33.54|47.00|
| Talion opponent cast |24.67|27.46|34.88|
| Colony damage and deaths |37.04|40.62|56.96|
| Colony trigger |32.83|43.58|67.12|
| Colony post-burst observation |6.04|7.83|11.62|

Sewer-Witch rebuilt four boards at each size, found 32/52/92 triggers and retained 6/10/18 Wicked Roles. Talion found exactly 4/8/16 triggers. Colony produced 12/20/36 Rats. Will offered 7/11/19 actions. Extended Will actions took 3.17/5.71/11.21/25.29 µs at 4/8/16/32. Both axes grow here. Keep any investigation of existing generic cost traversal separate from the branch's resolution-time lock.

Uninstrumented curated workload, base → branch, retired instructions:
- bench_steps 25,650,238,394 → 25,690,275,540 (+0.156%). Reverse order repeat 25,674,368,516 → 25,723,317,884 (+0.191%). All 512 games, 119452 steps, zero capped, digest 143573614047661880.
- bench_search 287,912,337,166 → 288,570,401,553 (+0.229%). Seeds 1/2/3 digests 315857608085864485 / 4742163620004439216 / 17561986124750677614. Per-seed action counts, simulations, cap hits and full BLAKE3 score digests matched.

Route optimize. Scope engine-measure to Yenna's new other_named closure in managym/src/flow/statics.rs and its predicate call in managym/state/src/predicate.rs. Repeat at 4/8/16/32 gave 16.83/21.12/43.71/111.92 µs for step:activate, while allocated bytes grew 20191/30062/51386/93463. Each unique candidate exhausts a fresh scan of all controlled permanents, O(M × P). Measure building name multiplicities once per target enumeration only on demand, using current layered names, distinct object identities, split names under CR 201.2b and excluding the candidate. Include non-enchantments in the census. Preserve live rechecks at resolution. Avoid an unconditional layer cache or board scan.

The small positive curated deltas warrant remeasurement after that change. No absent-mechanic board scan identified. Damage recording and reference census are reader-gated, the name scan is relation-specific and the multi-host batch already existed on base. Isolate the branch's extra predicate callback and empty history reads before assigning the instruction difference to them. No CR type size identified as causal and no semantic compression proposed. Keep received damage distinct from marked damage and damage dealt. No pre-existing global hotspot isolated in this run.
Automatic command review rejected force-removing the scratch base archive (rm -f style commands prohibited). Moved that copy and benchmark binaries to temporary storage at /var/folders/9y/l3mpfvy16wg4yfxlrv7l72000000gp/T/woe-perf.m3FYVm6EEJ. Measurement logs remain under .lf/scratch/perf.

## Engine measure — f68129f3e after sync to 008d0a315

One optimization slice for Yenna. Retain the earlier card-perf pair above for historical comparison. NameId and predicate dispatch changed during sync, so the comparison for the next step is against 008d0a315 (second parent), with f68129f3e as the before-optimization control.

### Release evidence

Local mini-heart, workspace defaults, no benchmark feature, sccache, both native locks, CARGO_BUILD_JOBS=2 with --jobs 1 for this 16 GiB host. Separate target directories for archived base and checkout. Candidate then base, one /usr/bin/time -l run each, profiles collected separately. Contention makes elapsed time unsuitable for speed claims.

| Workload | Base retired instructions | Candidate | Change | Real seconds base → candidate |
|---|---:|---:|---:|---:|
| bench_steps |25,932,777,209|25,785,946,766|−0.57%|3.47 → 3.28|
| bench_search |273,967,866,789|273,556,810,141|−0.15%|42.66 → 35.94|

All non-timing JSON fields matched, including full score hashes and action counts. Steps ran 512 games, 119452 steps, zero capped, digest 143573614047661880. Search seed digests 315857608085864485 / 4742163620004439216 / 17561986124750677614. No curated regression established. The earlier small positive deltas did not recur.

Separate 3 s, 1 ms sample profiles of bench_steps found permanent_data and project_full_board at 123/64 leaf samples on base and 141/60 on candidate (2168/2164 main-thread samples). Shared projection cost is already filed for engine-performance in acb5d1. No branch-specific absent-mechanic work isolated there.

### Slice 1 complete — a65baa5a6

Yenna indexes layered name parts per offer and rechecks live at resolution. 18 focused debug tests passed (Yenna and The Apprentice's Folly). Against f68129f3e on mini-heart, 300-trial release medians at 4/8/16/32/64 went from 9.29/12.46/20.33/40.67/103.33 to 9.38/12.92/19.96/35.08/68.04 µs. NameId::parts leaf samples fell from 336 to 11. Both stress digests below matched, extended activation 16.21/17.62/29.96/42.46 µs (no consistent small-board win). Curated non-timing fields matched, steps −0.046% instructions (3.28 → 3.23 s), search +0.066% (35.94 → 38.53 s). Logs in .lf/scratch/measure/opt-*. No further slice.

### Stress controls

Ran .lf/scratch/measure/stress.sh (cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml with the host job override). At 4/8/16, actions, step and observe across all five WOE boards reproduced card-perf digest e8154f126ebe18cabe4d9bff577d9522096e3e3e3f59625c523534b0e91e50b7. Median µs for Sewer-Witch trigger 104.62/142.92/239.87, Yenna activation 13.38/16.21/24.33, Will cast 30.79/39.38/58.17, Talion cast 24.08/25.67/32.67, Colony damage 35.46/40.17/56.38 and Colony trigger 30.04/39.38/61.42.

Extended actions and step at 4/8/16/32 for Yenna and Will produced digest 9d29ab8a11aacddd516b14fb47ddc0a0c394abb8ed130445a5822125e5bb0402. Yenna activation took 14.08/16.33/24.12/45.42 µs. Will actions took 2.79/4.83/9.92/23.79 µs while both discounts and spells grew. No profile isolates a branch regression in generic cost traversal. Keep the plan to one slice.

## Engine performance review — Pass 1 (`a65baa5a6`, verdict: `iterate`)

### What held
- **Semantics & digests:** `a65baa5a6` preserves exact CR 201.2b split-name matching, live resolution rechecks, and all digests across `bench_steps` (`143573614047661880`), `bench_search` (`315857608085864485` / `4742163620004439216` / `17561986124750677614` + full BLAKE3 score digests), and `bench_states` (`e8154f12...`, `9d29ab8a...`).
- **Curated workloads (`008d0a315` → `f68129f3e` → `a65baa5a6`, uninstrumented release, `/usr/bin/time -l`):**
  - `bench_steps`: `25,932,777,209 → 25,785,946,766 → 25,773,960,046` retired instructions (−0.612% vs base, −0.046% vs head).
  - `bench_search`: `273,967,866,789 → 273,556,810,141 → 273,736,318,159` retired instructions (−0.085% vs base, +0.066% vs head).
- **Other WOE stress boards (`woe-sewer`, `woe-will`, `woe-talion`, `woe-colony`):** No branch-introduced superlinear hotspot. `TurnState::damage_received_this_turn` and `ReferenceCensus` are reader-gated (`HistoryMask::DAMAGE_RECEIVED_AMOUNT`), `woe-talion` and `woe-colony` scale linearly, and `woe-will`'s N discounts × N Divinations growth is dual-axis generic cost traversal (not a branch regression). Pre-existing `Observation::permanent_data` / `project_full_board` hotspot is already tracked in `acb5d1`.

### What did not hold (why `iterate`)
1. **Unaddressed regression on `woe-yenna` `priority` `actions`:**
   - `extended.jsonl` → `opt-extended.jsonl` (4/8/16/32): `1.88 / 1.38 / 1.50 / 1.75 µs` → **`2.62 / 2.00 / 3.54 / 4.75 µs`** (**2.7x slower at size 32**; `states.jsonl` → `opt-states.jsonl` at 4/8/16: `1.50 / 1.33 / 1.46` → `1.67 / 1.96 / 2.58 µs`). `probe` also regressed slightly at 4/8 (`9.29 → 9.38`, `12.46 → 12.92 µs`).
   - **Cause:** `TargetNames::sole_owner` builds the entire `BTreeMap` on the **first** `other_named` call, even when `targets_available` (every priority step while Yenna is in play, plus `begin_activation_targets`) and `enough_targets` only inspect the first legal candidate.
2. **Large easy headroom still sitting in `opt-yenna.sample`:**
   - `with_namesakes` is still **454 / 1054 samples (43% of `Env::step`, 70% of `Game::step`)** at `n = 64`: 237 samples in `activate_ability_action` (two single-target checks: `targets_available` 138 + `enough_targets` 99) and 216 samples in `pending_choice_action_space` (map build 129 + lookups 87).
   - **Cause:** `NameId` (`managym/state/src/symbol.rs:369-380`) implements `Ord` and `Hash` via `self.as_str()` (so persisted/hashed structures stay intern-order-independent), while `PartialEq`/`Eq` compare its raw `u32`. Keying `TargetNames` with `BTreeMap<NameId, Option<ObjectId>>` (and `BTreeSet<NameId>`) turns every B-tree comparison into `NameId::cmp` → 2× `NameId::as_str()` + `_platform_memcmp` (`memcmp` 101 + `DYLD-STUB$$memcmp` 19 + `NameId::as_str` 94 + `NameId::cmp` 69 + `BTreeMap::insert_recursing` 14 leaf samples).

### Slice 2 complete — 059796308

Deferred the owner index to candidate two and sorted ephemeral raw keys. 18 focused debug tests and fmt passed. On mini-heart vs f68129f3e, extended priority actions tied at 4/8 and improved at 16/32 (1.88/1.38/1.46/1.50 µs), activation probe medians 9.25/11.88/16.88/25.88/44.75 µs at 4–64 (300 each, smallest margin 42 ns). Size 64 with_namesakes 44/554 Env::step samples with no string comparison or as_str below it. All non-timing fields and digests matched, including both stress sets. Steps/search 25,767,077,874/273,670,244,548 instructions (−0.639%/−0.109% vs 008d0a315, −0.073%/+0.041% vs f68129f3e), 3.20/36.12 s. Evidence in .lf/scratch/measure/keys-* alongside opt-* from pass 1. No planned slice remains.

## Engine performance review — Pass 2 (`059796308`, verdict: `advance`)

### What held
- **Both Pass 1 issues resolved:**
  - `woe-yenna` `priority` `actions` regression eliminated: `extended.jsonl` → `opt-extended.jsonl` → `keys-extended.jsonl` at 4/8/16/32 went `1.88/1.38/1.50/1.75` → `2.62/2.00/3.54/4.75` → **`1.88/1.38/1.46/1.50 µs`** (1.00×/1.00×/0.97×/0.86× vs `f68129f3e`); `states.jsonl` at 4/8/16 went `1.50/1.33/1.46` → `1.67/1.96/2.58` → **`1.54/1.29/1.38 µs`**.
  - `probe` (300-trial release median, `woe-yenna` activation) improves at every size and scales linearly (~0.59 µs/permanent): `9.29/12.46/20.33/40.67/103.33` (`f68129f3e`) → `9.38/12.92/19.96/35.08/68.04` (`a65baa5a6`) → **`9.25/11.88/16.88/25.88/44.75 µs`** (`059796308`, **2.31× faster at `n = 64`**).
  - `keys-yenna.sample` (`n = 64`): `with_namesakes` dropped from `1082/1968` (55.0% of `Env::step`) on `f68129f3e` and `454/1054` (43.1%) on `a65baa5a6` to **`44/554` (7.9% of `Env::step`, 20.7% of `Game::step`)**, with **zero** `NameId::cmp`, `NameId::as_str`, or `memcmp` samples below `with_namesakes`.
- **Curated workloads (`008d0a315` → `f68129f3e` → `059796308`, mini-heart uninstrumented release, `/usr/bin/time -l`):**
  - `bench_steps`: `25,932,777,209 → 25,785,946,766 → 25,767,077,874` retired instructions (**−0.639% vs base**, −0.073% vs `f68129f3e`; `3.47 → 3.28 → 3.20 s`), exact digest `143573614047661880` and all non-timing fields matching.
  - `bench_search`: `273,967,866,789 → 273,556,810,141 → 273,670,244,548` retired instructions (**−0.109% vs base**, +0.041% vs `f68129f3e` inlining noise; `42.66 → 35.94 → 36.12 s`), exact per-seed digests (`315857608085864485` / `4742163620004439216` / `17561986124750677614`), action counts, simulations, cap hits, and full BLAKE3 score digests matching.
- **Semantics & invariants:** `NameId::raw(self) -> u32` is confined to ephemeral exact-equality binary searches inside stack-scoped `TargetNames` (single controller, immutable `&self` target list); ordering, serialization, and hashes remain spelling-based. `dedup_by` preserves exact 1/2/3+-owner, multi-part (CR 201.2b), and empty-name semantics; `Asker::Frame` keeps resolution rechecks live. Both `bench_states` digests (`e8154f12...`, `9d29ab8a...`) and all `work` counters match identically. `cargo fmt --check` and `scripts/public_api.py check` pass.

### Ruled out / deferred
- **No remaining worthwhile headroom on this branch:** `with_namesakes` is down to 7.9% of `Env::step` at `n = 64`; remaining sample weight in `keys-yenna.sample` is pre-existing global engine work (`Observation::try_build` / `permanent_data` 339/554 = 61.2%, tracked in `acb5d1`; generic target-iterator/layer/predicate dispatch ~92/554 = 16.6%; `fold_action_space` 43/554 = 7.8%). All other WOE stress cohorts (`woe-sewer`, `woe-will`, `woe-talion`, `woe-colony`) show no branch-introduced superlinear growth or `work` regressions.
- **Deferred to later steps / CI:** paired Linux timing (`Engine Budget` CI), full suite / `academy/ui` npm checks, and rebuilding `managym/_managym.cpython-313-darwin.so` (still from `00:13:43` before sync/optimization commits) before running Python gates.
