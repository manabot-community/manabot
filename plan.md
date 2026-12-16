# Standard staples batch 2 (Task 73728a)

Implements the 20 missing Standard tournament maindeck staples tracked in `.lf/scratch/batch.tsv` across seven existing set files (`big`, `blb`, `dsk`, `kld`, `lci`, `mkm`, `otj`), two new emblems (`emblem.ral_crackling_wit`, `emblem.kaito_bane_of_nightmares`), and one new predefined token (`token.map`).

All 20 cards are unadmitted at base commit `ee2a5f30894d09551d3d1992f8d57ace23db6635`. None are blocked. This is a cross-set Standard cohort rather than a Limited-set closure, so Step 6 (Limited collation / trophy-corpus closure) does not apply.

## Shared mechanisms

### 1. Explore (`CR 701.44`) & Map token (`CR 111.10s`)

- **CR rule & noun:**
  - `CR 701.44a–d` (**explore**): the exploring permanent's controller reveals the top card of their library; if it is a land card, they put it into their hand; otherwise they put a +1/+1 counter on the exploring permanent and may put the revealed card into their graveyard. A permanent still explores even if some actions are impossible (`701.44b`, e.g., empty library still puts a +1/+1 counter) or if it has left the battlefield (`701.44c`, using LKI for object and controller, placing no counter). Multiple simultaneous explorers resolve one at a time in APNAP controller-choice order (`701.44d`).
  - `CR 111.10s` (**Map** token): colorless `Artifact — Map` token with `"{1}, {T}, Sacrifice this token: Target creature you control explores. Activate only as a sorcery."`
- **Engine precedents:**
  - **Phase:** `crates/engine/src/game/effects/explore.rs` (`Effect::Explore`, `Effect::ExploreAll`, `add_explore_counter` checking phased-in permanent + incarnation pin before counter placement via replacement pipeline, `WaitingFor::DigChoice` for top-vs-GY). Tests: `explore_departed_explorer.rs` (bounced in response, stolen then bounced via thief LKI, departed explorer triggers), `explore_all_doubler_ordering.rs`, `issue_735_amalia_power_threshold.rs` (Amalia power `< 20` vs `== 20` exact check, Amalia survives).
  - **Forge:** `forge-game/src/main/java/forge/game/ability/effects/ExploreEffect.java`, `forge-game/src/main/java/forge/game/trigger/TriggerExplores.java`, `forge-gui/res/tokenscripts/c_a_map_sac_explore.txt`. Note: Forge prompts GY-vs-top *before* placing the +1/+1 counter; follow `CR 701.44a` order (counter first, then GY-vs-top choice), matching Phase and XMage.
  - **XMage:** `Mage/src/main/java/mage/abilities/effects/keyword/ExploreSourceEffect.java`, `ExploreTargetEffect.java`. Tests: `Mage.Tests/.../keywords/ExploreTest.java` (`exploreLandToHand`, `exploreNonlandToTop`, `exploreNonlandToGraveyard`, `exploreEmptyLibrary`, `exploreTarget`, `exploreTwice`, `exploreXTimes`).
- **Single owner:**
  - `Effect::Explore { what: ObjectSelector }` in `managym/state/src/ability.rs` (verb over `ObjectSelector`, mirroring `Effect::Connive { what }`).
  - `GameEvent::Explored { permanent: ObjectId, controller: PlayerId, revealed: Option<CardDefId> }` in `managym/src/flow/event.rs` (hooks future `TriggerCondition::Explores` cleanly without inventing a second event).
  - `FrameCompletion::Explore` in `managym/src/flow/decision.rs` owns counter-batch → optional graveyard move continuation and multi-explorer APNAP tail (`CR 701.44d`).
  - `token.map` in `managym/cards/data/tokens.json` (`scryfall_id: "64839118-09d2-4645-9d3c-f80755ac781f"`, `tlci`).
- **Managym choice & execution:**
  - Resolve explorer `ObjectId`s like `Effect::Connive` (`This` retains departed `frame.source_ref()`, `Triggering` uses `select_one_or_lki`, `Remembered` reads exact bindings, `_` uses `self.select`). Determine each explorer's controller from the live permanent or departed LKI (`CR 701.44c`).
  - When top card exists, emit `GameEvent::CardRevealed`, call `remember_decklist(controller, &[top])`, and record `top` in `known_library_mut(controller)` so **both** viewers see the revealed card.
  - Land branch: move `top` to `Hand` via `ProposedEvent::ZoneMove` (`LibraryDeparture::Top`, `reveal: true` updating `known_hand`), then emit `GameEvent::Explored`.
  - Empty-library branch: if `explorer` is live and phased in on the battlefield (same incarnation), run `ProposedEvent::AddCounters(PlusOnePlusOne, 1)` through the replacement pipeline, then emit `GameEvent::Explored`.
  - Nonland branch: first run `ProposedEvent::AddCounters(PlusOnePlusOne, 1)` (if live & phased in) via replacement pipeline; on completion, prompt `controller` with `Decision::SelectCards` over `[top]` (`SelectionOrigin::LibraryTop`, `min: 0`, `max: 1`, `effects: [Move { what: Selected, to: Graveyard }]`, `if_declined: []`) — never reuse `Decision::Surveil` (CR 701.25 is private look and triggers surveil) or `Modal`. Under `skip_trivial`, `[SelectCard(top), Decline]` always presents both choices. Emit `GameEvent::Explored` after `SelectCards` finishes (whether moved or left on top).
  - Zero overhead on non-Explore boards: no new `Permanent` field, no new `BoardFeature`, no new `Decision` code.
- **Consumer projection:**
  - `Observation` & `known_decklist`: `CardRevealed` updates `known_library` (retained on decline so repeated explores see the known top card) and `known_hand` (on land), plus `known_decklist` admission of revealed definitions; `SelectCards` surfaces the revealed card cleanly.
  - `PolicyInput`: `Effect::Explore` reaches catalog program tokens (`observability.rs` witness); `SelectCards` projects the revealed card node and `SelectCard`/`Decline` edges without changing policy columns or frozen vocabulary (`test_pinned_pilot.py` zero drift).
  - `text_observation` & `Academy`: `ability_description.rs` renders `Explore` in card/ability text; `SelectCards` prompt names the revealed card for graveyard vs top; `token.map` renders as a Map artifact token with sorcery-speed activated ability.
- **Rust fixture scenarios to reproduce:**
  1. Explore revealing a land → moves to hand, no +1/+1 counter, no GY prompt, both viewers see `known_hand` + `known_decklist`.
  2. Explore revealing a nonland → puts +1/+1 counter first (works with counter doubler/Solemnity), then offers `[SelectCard(top), Decline]`; choosing GY bins it; declining leaves it on top (known to both viewers), and an immediate second explore reveals the exact same card again.
  3. Explore with empty library → no reveal, still puts +1/+1 counter.
  4. Departed explorer (Amalia bounced/destroyed in response before trigger resolves) → still explores, land goes to hand, nonland puts no counter on anything, still offers GY choice (`CR 701.44c`).
  5. Phased-out explorer → still reveals/moves, gets no counter (`CR 702.26b` + `CR 701.44a`).
  6. Noncreature exploring permanent (e.g., animated permanent animated off or Amalia turned noncreature) → still explores and can receive a +1/+1 counter (while Map's targeted ability still fizzles if target ceases to be a creature).
  7. No priority window between reveal, counter placement, GY choice, and Amalia's power-20 check (`CR 701.44a` + `CR 608.2h`).
  8. Amalia power `< 20`, `== 20` (wipes all other creatures, Amalia survives; also hitting 20 *via* the explore +1/+1 counter), `> 20` (nothing destroyed), and LKI power `== 20` after Amalia left the battlefield before resolution (destroys all creatures on battlefield).
  9. Map token: sorcery-speed restriction, `{1}, {T}, Sacrifice` cost, targets creature you control, fizzles if target leaves or becomes illegal.

### 2. Impending (`CR 702.176a`)

- **CR rule & noun:**
  - `CR 702.176a` (**impending**): keyword representing four abilities:
    1. Stack static (alternative cost): *"You may choose to pay [cost] rather than pay this spell's mana cost."*
    2. Entry replacement: *"If you chose to pay this permanent's impending cost, it enters with N time counters on it."*
    3. Battlefield static (Layer 4): *"As long as this permanent's impending cost was paid and it has a time counter on it, it's not a creature."* (Removes `Creature` card type and all creature subtypes per `CR 205.3d`.)
    4. Battlefield end-step trigger: *"At the beginning of your end step, if this permanent's impending cost was paid and it has a time counter on it, remove a time counter from it."*
  - Note: pinned `MagicCompRules_20261106.txt` `CR 702.176a` does **not** have the older "loses impending" clause; both the static and end-step trigger simply gate on `CastWithKeyword(Impending)` AND `Counters(Time) >= 1`.
- **Engine precedents:**
  - **Phase:** `crates/engine/src/game/casting.rs` (`AlternativeCastKeyword::Impending`), `crates/engine/tests/integration/overlord_impending_offer_2859.rs` (both normal and impending affordable → engine surfaces `AlternativeCastChoice::Impending`; committing impending spends `{1}{B}`, enters with 5 time counters, not a creature).
  - **Forge:** `forge-gui/res/cardsfolder/o/overlord_of_the_balemurk.txt` (`K:Impending:5:1 B`).
  - **XMage:** `Mage/src/main/java/mage/abilities/keyword/ImpendingAbility.java` (alternative cost + ETB counters + Layer-4 type/subtype removal + end-step counter removal). Tests: `Mage.Tests/.../keywords/ImpendingTest.java` (`testCastRegular`, `testCastImpending`, `testImpendingRemoveCounter`, `testCastImpendingRemoveAllCounters`, `testCastImpendingHexmage`, `testCastImpendingSolemnity`). (Note: XMage's tests assert the older `loses impending` behavior; follow pinned `CR 702.176a` for expected outcomes while still reproducing the Hexmage and Solemnity scenarios.)
- **Single owner:**
  - `PlayKeyword::Impending` in `managym/state/src/permission.rs` (appended to `PlayKeyword` + `PlayKeyword::ALL`; preserves existing ordinals).
  - `AlternativeCost::Impending(ManaCost)` in `managym/state/src/card.rs` (maps `keyword() -> Some(PlayKeyword::Impending)`, offered alongside normal cast just like `Evoke`/`Dash`/`Surge`).
  - `SpellEntry.cast_keyword` in `managym/state/src/permanent.rs` already stores `Option<PlayKeyword>` (zero new `Permanent` fields, already preserved on stack spell copies, absent on battlefield clones, already hashed in `interchangeable.rs:settled_spell_entry_key`).
  - Fix `proposed_event.rs:entry_condition` to check `entry.spell.as_ref().is_some_and(|s| s.was_cast_with(*keyword))` for `Condition::CastWithKeyword(keyword)` so **copied** permanent spells on the stack (where `payment` is `None` but `cast_keyword` is `Some(PlayKeyword::Impending)`, `CR 707.10`) satisfy `EntersWithCounters` just like cast spells.
  - The three resulting Impending abilities on `Overlord of the Balemurk` compose directly from existing AST primitives:
    - `replacement_effects`: `EntersWithCounters { on: This, kind: Time, count: 5, condition: Some(CastWithKeyword(Impending)) }`
    - `statics`: `Continuous { scope: This, condition: Some(AllOf([CastWithKeyword(Impending), Compare(Property(This, Counters(Time)) >= 1)])), modifications: [RemoveTypes([Creature])] }`
    - `abilities`: `Triggered { BeginningOf(End, You), intervening_if: AllOf([CastWithKeyword(Impending), Compare(Property(This, Counters(Time)) >= 1)]), program: [RemoveCounters(This, Time, 1)] }`
  - Zero overhead on non-Impending boards; Layer 4 vs Layer 6 (`Dress Down` / `Humility`) works automatically via `CR 613.6`.
- **Consumer projection:**
  - `Observation`: cast offer routes include `"with impending"` (`flow/action.rs`); on battlefield `permanent.cast_with == Some("Impending")`, `types` omits `"Creature"` (and `subtypes` omits `"Avatar"`, `"Horror"`) while time counters > 0, and `counters` carries `time`.
  - `PolicyInput`: `PlayKeyword::Impending` registered automatically via `PlayKeyword::ALL` in `record_vocabulary.rs`; permanent facts emit `CastWith(Impending)` + `Time` counters + layered types; card program tokens encode all 4 Impending abilities directly.
  - `text_observation` & `Academy`: `ability_description.rs` (`play_keyword_words`) and `execution_note.rs` map `PlayKeyword::Impending` → `"impending"`; cast offer names the impending cost; Academy shows `Enchantment` (noncreature), `time` counter badge, and `cast_with` note.
- **Rust fixture scenarios to reproduce:**
  1. Cast normally for `{3}{B}{B}` → enters as 5/5 Enchantment Creature — Avatar Horror with 0 time counters; ETB mills 4 and may return non-Avatar creature or planeswalker from GY.
  2. With both `{3}{B}{B}` and `{1}{B}` payable, both cast options are offered; choosing Impending spends `{1}{B}` and spell on stack is still a creature spell (sorcery timing, counterable by creature-spell counterspell like `Long River's Pull` without gift).
  3. Impending-cast resolves → enters with 5 time counters, `types == [Enchantment]` (not Creature, no Avatar/Horror subtypes), cannot attack/block or be targeted by creature removal, still triggers ETB mill+return.
  4. End step countdown → removes 1 time counter on controller's end steps only (not opponent's); when last time counter is removed, immediately becomes 5/5 Enchantment Creature — Avatar Horror and can attack next turn (no summoning sickness if controlled since turn start).
  5. Counters removed early (e.g., counter removal) or prevented on entry (e.g., `Solemnity`-like counter prevention) → immediately a creature with 0 time counters; end-step trigger does not fire while at 0 time counters (`CR 702.176a` intervening-if).
  6. Re-adding a time counter later to an impending-cast Overlord → stops being a creature again and resumes end-step removal (`CR 702.176a`).
  7. Battlefield clone entering as a copy of an impending-cast Overlord → enters with 0 time counters and IS a creature (ruling #5); stack copy of an impending-cast spell → enters with 5 time counters and is NOT a creature (`CR 707.10`).
  8. Overlord's ETB/attack trigger can return a pre-existing non-Avatar creature or planeswalker from GY (not only cards milled this way), cannot return an Avatar creature card, and may be declined.

### 3. Case & Solved designation (`CR 720.3`, `CR 702.169`)

- **CR rule & noun:**
  - `CR 720.3a`: *"To solve — [Condition]"* means *"At the beginning of your end step, if [condition] and this Case is not solved, this Case becomes solved."* (Intervening-if checked at trigger and resolution.)
  - `CR 720.3b` (**solved** designation): a permanent designation — neither an ability nor part of copiable values; once solved, stays solved until leaving the battlefield (`CR 400.7`).
  - `CR 720.3c`, `CR 702.169a–d`: *"Solved — [Ability text]"* gates static (`As long as this Case is solved`), triggered (`triggers only if this Case is solved`), or activated (`Activate only if this Case is solved`) abilities.
- **Engine precedents:**
  - **Phase:** `crates/engine/src/game/effects/solve_case.rs` (`Effect::SolveCase`, marks layers full), `crates/engine/tests/integration/case_solve_condition.rs` (auto-solves at end step when condition met; stays unsolved when unmet).
  - **Forge:** `forge-gui/res/cardsfolder/c/case_of_the_uneaten_feast.txt` (`DB$ AlterAttribute | Attributes$ Solved`, `IsPresent$ Card.Self+!IsSolved`, `Activation$ Solved`, `AB$ Animate` granting graveyard cast permission to current graveyard creatures), `forge-game/src/main/java/forge/game/trigger/TriggerCaseSolved.java`.
  - **XMage:** `Mage/src/main/java/mage/abilities/common/CaseAbility.java` (`CaseSolveAbility` with compound `condition && UNSOLVED` intervening-if, `SolvedSourceCondition`, `SolveEffect` checking `!permanent.isSolved()`).
- **Single owner:**
  - `Designation::Solved` (bit 3, `"solved"`) in `managym/state/src/permanent.rs` (`PermanentDesignations(u8)` — compact 1-byte bitfield already on `Permanent`, zero added struct size, non-copiable, cleared on zone exit, hashed in `interchangeable.rs`).
  - `Effect::Solve { what: ObjectSelector }` in `managym/state/src/ability.rs` (verb over `ObjectSelector`, mirroring `Effect::Harness { what }` and `Effect::Suspect { what }`; calls `Game::solve(id)` which sets `Designation::Solved` and evicts derived caches via `edit_permanent`, no-op if already solved).
  - `Condition::SourceSolved` in `managym/state/src/ability.rs` (mirrors `Condition::SourceHarnessed`; reads `ContextRead::SourceRecordedState` in `layers.rs` / `statics.rs`).
  - `Case of the Uneaten Feast`'s Solved activated ability composes directly via `Effect::GrantPlay` over `ObjectSelector::Each { clause: { zones: [Graveyard], whose: { owned_by: You }, card_type: Creature } }` with `until: PlayDuration::UntilEndOfTurn`: `CR 611.2c` locks the set of affected creature cards in your graveyard at resolution time so creatures put into your graveyard *later* in the turn do NOT gain the cast permission.
- **Consumer projection:**
  - `Observation`: `permanent.designations` iterates `Designation::ALL`, emitting `"solved"` automatically (zero schema change).
  - `PolicyInput`: add `TextTerm::Solved` in `policy_input/words.rs` mapped in `policy_input/mod.rs` (`Designation::Solved => TextTerm::Solved`, appended at end so frozen ordinals don't shift); `Effect::Solve` witness in `observability.rs`.
  - `text_observation`: `manabot/semantic/text_observation.py` renders `permanent.designations` automatically (add `"Solved": "solved"` label entry alongside `Harnessed`/`Suspected`/`Prepared` and verify in `test_text_observation.py`).
  - `Academy`: `academy/ui/src/lib/board/badges.ts` iterates `p.designations` (add `Solved: 'Solved'` badge label + unit test in `badges.test.ts`).
- **Rust fixture scenarios to reproduce:**
  1. Unsolved Case cannot activate its `Solved` ability; gaining `< 5` life does not trigger `To solve` at end step.
  2. Gaining `>= 5` life triggers `To solve` at beginning of your end step (not opponent's); resolving sets `Designation::Solved` and retains initial creature-ETB lifegain trigger.
  3. Intervening-if re-check on resolution (`To solve` condition met at trigger time vs unmet at resolution — test with a general condition fixture or counter/state change so the Case stays unsolved if condition stops holding).
  4. Once solved, stays solved across subsequent turns (even when 0 life gained) and does not re-trigger `To solve`; leaving and re-entering resets to unsolved (`CR 720.3b`, `CR 400.7`).
  5. Solved designation is non-copiable: a Clone copying a solved Case enters unsolved; a solved Case becoming a copy of another permanent stays solved.
  6. Solved activation (`Sacrifice this Case`): creature cards already in your graveyard when it resolves may be cast from graveyard until end of turn; a creature card milled/discarded *after* the ability resolves cannot be cast (`CR 611.2c`); permission expires at end of turn.

### 4. Storm static-grant multiplicity (`CR 702.40b`)

- **CR rule & noun:**
  - `CR 702.40a–b` (**storm**): *"If a spell has multiple instances of storm, each triggers separately."*
- **Engine precedents:**
  - **Phase:** `crates/engine/tests/integration/granted_storm_snapshot.rs` (cast-time snapshot of granted Storm before spell enters cast ledger so spell doesn't count itself), `chatterstorm_storm.rs`.
  - **Forge:** `forge-gui/res/cardsfolder/r/ral_crackling_wit.txt` (`STWit: Mode$ Continuous | Affected$ Instant.YouCtrl,Sorcery.YouCtrl | AffectedZone$ Stack | AddKeyword$ Storm`).
  - **XMage:** `Mage/src/main/java/mage/abilities/keyword/StormAbility.java`, `Mage.Tests/.../keywords/StormTest.java` (`testStorm1x`..`4x`, `testNoStorm`, `testStormSpellCountered`, `testStormAndFlashback`, `testStormYawgmothsWill`).
- **Single owner:**
  - `Game::spell_storm_instances(object, controller) -> u8` helper in `managym/src/flow/statics.rs` (called from `play.rs:4137` alongside `NextSpellHasStorm`), counting:
    - `u8::from(self.state[object].keywords.has(Keyword::Storm))` (printed Storm)
    - `+ u8::from(spent.keywords_gained().has(Keyword::Storm))` (mana-granted)
    - `+ count of Modification::AddKeywords(k)` on `object` where `k.has(Keyword::Storm)`
    - `+ count of functioning StaticAbility::KeywordGrant` (battlefield + command-zone emblems, gated by `BoardFeature::SpellKeywordGrant`) matching `StaticScope::SpellsYouControl(predicate)` whose `keywords.has(Keyword::Storm)`
    - `+ granted_storm.len()` (`Modification::NextSpellHasStorm`, already counted per effect)
  - Existing `SpellOnStack.storm: u8` and `triggers.rs:3402` (`for _ in 0..storm`) already emit `storm` separate Storm triggers — only the collapsing `spell_keywords(...).has(Keyword::Storm)` boolean in `play.rs:4137` lost multiplicity.
  - Hot-path fast path: guarded by `self.may_have_board_feature(BoardFeature::SpellKeywordGrant)` so boards without spell-keyword grants pay zero static scans.
  - New emblem `emblem.ral_crackling_wit` in `managym/cards/data/emblems.json` using `StaticAbility::KeywordGrant { scope: SpellsYouControl { card_types_any: [Instant, Sorcery] }, keywords: [storm] }`.
- **Consumer projection:**
  - `Observation`, `PolicyInput`, `text_observation`, `Academy`: emblems and `StaticAbility::KeywordGrant(Storm)` already project end-to-end; `SpellOnStack.storm` count and each individual Storm trigger on the stack already project identically to printed Storm.
- **Rust fixture scenarios to reproduce:**
  1. Ral's `-10` draws 3 cards and creates `emblem.ral_crackling_wit`; casting a subsequent instant/sorcery copies it for each prior spell cast this turn (including spells cast from outside hand, countered spells, and opponent's spells), and storm copies do not count as cast spells for later storm spells (rulings #1, #4).
  2. Two Ral emblems (or one Ral emblem + a printed-Storm spell like `Grapeshot`/`Flusterstorm`, or Ral emblem + `Storm, Force of Nature`) trigger Storm *twice* separately (`CR 702.40b`, ruling #2).
  3. Countering the original spell does not counter the Storm trigger or its copies; copies must be countered individually (ruling #5, XMage `testStormSpellCountered`).
  4. Ral's noncreature-cast trigger resolves before the triggering spell and still puts a loyalty counter on Ral even if that spell is countered (ruling #3); `+1` creates `token.otter_1_1_ur_prowess`; `-3` draws 3 then discards 2.

### 5. `GiftKind::TappedFish` (`CR 702.174f`, `702.174j`, `702.174m`)

- **CR rule & noun:**
  - `CR 702.174f`: *"Gift a tapped Fish"* means the promised opponent creates a tapped 1/1 blue Fish creature token (`token.fish`, already in `tokens.json`).
  - `CR 702.174j, m`: on instants/sorceries, gift happens before other effects on resolution (never if countered or all targets illegal), and alternate gift targets (`WhenKicked::Instead`) are chosen only if the gift was promised.
- **Engine precedents:**
  - **Phase:** `crates/engine/src/game/effects/gift_delivery.rs` (gift delivered before primary spell effects; fizzle suppresses gift).
  - **Forge:** `forge-game/src/main/java/forge/game/cost/CostPromiseGift.java`, `forge-gui/res/cardsfolder/i/into_the_flood_maw.txt`, `l/long_rivers_pull.txt`.
  - **XMage:** `Mage/src/main/java/mage/abilities/keyword/GiftAbility.java`, `Mage.Tests/.../keywords/GiftTest.java` (`testLongRiversPull` casting on noncreature `Ponder` only by promising gift, `testGift`, `testNoGift`).
- **Single owner:**
  - Append `GiftKind::TappedFish` to `GiftKind` in `managym/state/src/card.rs` (`delivery_effect` returns `Effect::CreateToken { token: "token.fish", count: 1, tapped: true, .. }`, `name()` returns `"a tapped Fish"`). Add witness to `managym/src/agent/record_vocabulary.rs`.
  - Both `Into the Flood Maw` and `Long River's Pull` compose with existing `AdditionalCost::Gift(...)` + `Program::Modes { modes: [without_gift, with_gift], when_kicked: Some(WhenKicked::Instead) }` (already excluded from modal-spell triggers like Riku in `zones.rs:2509` and `modes.rs:29`).
- **Consumer projection:**
  - `Observation`, `PolicyInput`, `text_observation`, `Academy`: `GiftKind` already projects via `AnnouncedPrintedCost::Gift`, `action.rs:583`, `execution_note.rs:419`, and `record_vocabulary.rs:1044`; adding `TappedFish` extends all of them automatically with zero column/schema changes.
- **Rust fixture scenarios to reproduce:**
  1. `Into the Flood Maw` ungifted bounces opponent's creature (no Fish created); gifted creates tapped 1/1 blue Fish for opponent *before* bouncing opponent's noncreature nonland permanent (and cannot target the Fish token just created).
  2. `Into the Flood Maw` castable when opponent controls only an artifact/enchantment (no creatures) *only* via the promised-gift route (`CR 702.174m`).
  3. Countered or illegal-target fizzle of gifted `Into the Flood Maw` / `Long River's Pull` gives no gift (no Fish / no card draw, `CR 702.174j`).
  4. Copying a gifted `Into the Flood Maw` / `Long River's Pull` copies the promised gift to the same opponent (`CR 707.10`, ruling #7).
  5. `Long River's Pull` ungifted counters creature spell (no draw); gifted counters noncreature spell (XMage `testLongRiversPull`) and opponent draws before spell is countered.

## Slices (riskiest primitive first)

### `slice-1-explore` (3 cards in `lci` + `token.map`) — DONE (commit below). Deviation: explore is authored as a composition of existing effects (Reveal LibraryTop → If CardsThisWayMatch Land → Move to Hand / PutCounters + May Move to Graveyard) instead of a new `Effect::Explore`; no engine type added. Departed-explorer LKI (701.44c) and phased-out cases are not separately witnessed; rulings census + printings refresh deferred to final slice. Helper `settle_to_choice`/`map_explore` live in lci.rs.
- **Mechanism:** Explore (`CR 701.44`) + `token.map` (`CR 111.10s`).
- **Cards:** `.lf/scratch/batch.tsv` rows with `slice == slice-1-explore`.
- **Deleted symbols:** none.
- **Authoritative rulings:** 24 WotC rulings across the 3 `lci` cards (7 shared Explore/Map rulings on Sentinel & Spyglass Siren + 10 on Amalia). All in-scope and directly witnessed by the 9 Explore/Map/Amalia scenarios above (deduplicating shared witnesses cleanly across the `lci` rulings ledger).
- **Test roots & focused commands:**
  - `(cd managym && CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test h_l lci:: --test observability --test catalog)`
  - `(cd managym && CARGO_BUILD_JOBS=2 cargo test -p managym-engine --lib record_vocabulary)`

### `slice-2-impending` (1 card in `dsk`)
- **Mechanism:** Impending (`CR 702.176a`) — `PlayKeyword::Impending`, `AlternativeCost::Impending(ManaCost)`, `proposed_event.rs:entry_condition` fix for `Condition::CastWithKeyword` on copied spells.
- **Cards:** `.lf/scratch/batch.tsv` row with `slice == slice-2-impending`.
- **Deleted symbols:** none.
- **Authoritative rulings:** 5 WotC rulings on `Overlord of the Balemurk`, all 5 in-scope and witnessed directly in `dsk.rs`.
- **Test roots & focused commands:**
  - `(cd managym && CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test d_g dsk:: --test observability --test catalog)`
  - `(cd managym && CARGO_BUILD_JOBS=2 cargo test -p managym-engine --lib record_vocabulary)`

### `slice-3-case-solved` (1 card in `mkm`)
- **Mechanism:** Case & Solved (`CR 720.3`, `CR 702.169`) — `Designation::Solved`, `Effect::Solve { what }`, `Condition::SourceSolved`, `TextTerm::Solved`, `text_observation.py` + `academy/ui/src/lib/board/badges.ts`.
- **Cards:** `.lf/scratch/batch.tsv` row with `slice == slice-3-case-solved`.
- **Deleted symbols:** none.
- **Authoritative rulings:** 9 WotC rulings on `Case of the Uneaten Feast`, all 9 in-scope (note: static/triggered `Solved —` forms in rulings #7/#9 can be witnessed via a direct rules test in `managym/tests/rules/` or `mkm.rs` alongside Case of the Uneaten Feast's activated form!).
- **Test roots & focused commands:**
  - `(cd managym && CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test m mkm:: --test observability --test catalog)`
  - `uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field or designation" -q`
  - `(cd academy/ui && npm test -- badges.test.ts)`

### `slice-4-storm-gift` (3 cards in `blb` + `emblem.ral_crackling_wit`)
- **Mechanism:** Storm static-grant multiplicity (`CR 702.40b`) + `GiftKind::TappedFish` (`CR 702.174f`).
- **Cards:** `.lf/scratch/batch.tsv` rows with `slice == slice-4-storm-gift`.
- **Deleted symbols:** none.
- **Authoritative rulings:** 21 WotC rulings (5 on Ral, 8 on Into the Flood Maw, 8 on Long River's Pull). Commander-only gift kinds (`Gift an Octopus`, `Gift an extra turn`) noted in ruling #3 are in-scope for the 2-player subset (or classify the permanent-gift / Commander-gift informational summary rulings carefully per existing `blb.jsonl` convention — check `blb.jsonl` for existing Gift rulings like `Cruelclaw's Heist` to reuse exact summaries!).
- **Test roots & focused commands:**
  - `(cd managym && CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test a_c blb:: --test observability --test catalog)`

### `slice-5-composition` (12 composing cards across `big`, `blb`, `dsk`, `kld`, `lci`, `otj` + `emblem.kaito_bane_of_nightmares` + full handoff checks)
- **Cards:** `.lf/scratch/batch.tsv` rows with `slice == slice-5-composition`.
- **Deleted symbols:** none.
- **Non-trivial Phase/Forge/XMage & CR scenarios to reproduce:**
  - **Kaito, Bane of Nightmares** (`dsk` + `emblem.kaito_bane_of_nightmares`): reproduce Phase `kaito_integration.rs` + XMage `NinjutsuTest.java` scenarios — Ninjutsu during declare blockers (enters tapped & attacking returned attacker's defender as 3/4 hexproof Ninja creature, NOT declared attacker so attack triggers don't fire, enters with 4 loyalty), Ninjutsu during first-strike damage step (deals regular combat damage), Ninjutsu during combat damage / end of combat (no damage), revealed from hand and leaves hand before resolution -> doesn't enter, not a creature on opponent's turn, loses creature type & dies to 0-loyalty SBA when loyalty hits 0, combat/spell damage while creature does NOT remove loyalty counters, can still activate loyalty abilities while creature (`CR 606.2`), `+1` emblem buffs Ninjas, `0` Surveil 2 + draw if opponent lost life this turn (even if opponent also gained more life), `-2` tap + 2 stun counters (stun replacement removes counter instead of untapping). (Ruling #7 opponent lost game in multiplayer: `out-of-scope`.)
  - **Floodpits Drowner** (`dsk`): reproduce Phase `floodpits_drowner.rs` — ETB taps + stun counter; activated `{1}{U}, {T}` uses `Move { what: Union([This, Target]), to: Library }` shuffling BOTH owners' libraries (including when Target is stolen/owned by different player); illegal target before resolution fizzles ability so Floodpits Drowner is NOT shuffled (ruling #1); Drowner leaving before resolution still shuffles legal target (`CR 608.2c`).
  - **Enduring Curiosity** (`dsk`): dies while creature → returns as noncreature Enchantment losing `Cat`/`Glimmer` subtypes (ruling #1) with combat-damage draw trigger still active; dies while already noncreature Enchantment → stays in graveyard; token copy dies → does not return (ruling #2); nontoken Clone copying Enduring Curiosity dies as creature → returns as enchantment only (ruling #3).
  - **Lively Dirge** (`otj`): reproduce XMage `SpreeTest.java` (mode 1 only `{1}{B}+{1}`, mode 2 only `{1}{B}+{2}`, both modes `{1}{B}+{1}+{2}` in printed order so mode 2 can immediately return the creature tutored by mode 1 without opponent response window — ruling #4, cost reduction applies to total cost, free-cast still requires choosing ≥1 mode & paying mode cost — ruling #12, mana value on stack is always 2 — ruling #11, `{X}` creature in GY has MV 0 — ruling #9, total MV budget `<= 4` with up to 2 creatures, cannot pick same mode twice, copy keeps chosen modes).
  - **Starscape Cleric** (`blb`): reproduce XMage `OffspringTest.java` (without Offspring = one 2/1; with Offspring = 2/1 + 1/1 token copy; countered spell = no token; original leaves before Offspring ETB resolves = still creates 1/1 token copy; loses abilities before ETB = no trigger; copying another creature = 1/1 copy of that; multiple lifelink creatures dealing combat damage simultaneously trigger life-loss once per creature — ruling #3; can't block).
  - **Shoot the Sheriff** (`otj`): destroys non-outlaw creature; rejects Assassin, Mercenary, Pirate, Rogue, and Warlock creatures (single or multi-outlaw); outlaw is not a creature type (`CR 700.12`). (Ruling #1 deputy flavor joke: `out-of-scope`.)
  - **Harvester of Misery** (`big`): Menace; ETB gives other creatures `-2/-2` until EOT without affecting creatures entering or animating later in the turn (ruling #1); hand-zone discard activation `{1}{B}, Discard this card: Target creature gets -2/-2 until EOT`.
  - **Blooming Marsh & Concealed Courtyard** (`kld`): enters untapped as 1st/2nd/3rd land, tapped as 4th+ land; simultaneous entry with other lands does not count the simultaneously entering lands (ruling #1); dual mana `{B}/{G}` and `{W}/{B}` verified via real cost payment.
  - **Blazemire Verge & Thornspire Verge** (`dsk`): primary mana always available; secondary mana available only when controlling matching basic land subtype (including dual/triome lands with those subtypes).
  - **Greedy Freebooter** (`lci`): dies → scry 1 + create `token.treasure`.
- **Test roots & focused commands:**
  - `(cd managym && CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test a_c --test d_g --test h_l --test m --test n_r --test catalog --test observability)`
- **Final slice handoff checks** (`docs/development.md#card-batch-handoff-checks`):
  1. Rebuild & atomically install extension: `uv run python scripts/build_managym_extension.py`
  2. Format catalog: `(cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog)`
  3. Refresh printings & Scryfall fixture:
     - `uv run python scripts/cards/refresh_printings.py`
     - `uv run python scripts/refresh_card_fixture.py` (or `--bulk <path>`)
  4. Rust handoff suite (from `managym/`, `CARGO_BUILD_JOBS=2`, serialized under `/usr/bin/lockf -k /tmp/manabot-native-build.lock`):
     - `cargo test --test conformance_tests`
     - `cargo test -p managym-cards --lib printings::`
     - `cargo test -p managym-cards --test catalog`
     - `cargo test --test rules_tests oracle_rulings`
     - `cargo test --test rules_tests mechanic_rulings -- --nocapture`
     - `cargo test --test rules_tests cr_citations`
     - `cargo test -p managym-engine --lib state_edit`
     - `cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-engine -p managym-cards --lib --test observability -E 'test(record_vocabulary) | test(effect_execution) | test(observability::every_effect_variant_reaches_the_learning_tokens)'`
  5. Python handoff suite (from repo root):
     - `uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
     - `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
     - `uv run --no-project python scripts/rulings_census.py` (or `--set big --set blb --set dsk --set kld --set lci --set mkm --set otj`)
     - `uv run --no-project python scripts/judge_qa_census.py check`
     - `uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
     - `uv run --extra dev pytest tests/model/test_input_readings.py tests/model/test_admission.py tests/model/test_pinned_pilot.py tests/model/test_policy_programs.py -q`
     - `uv run python scripts/public_api.py check`
     - `uv run --no-project python scripts/card_tests.py`

## Stress shapes

For `card-perf` (`bench_states` across sizes `4, 8, 16` + non-mechanic `bench_steps` / `bench_search` vs synced base `b9700ccbfd9f38be0d54b6849f12a1501a523beb`):

1. **Ral emblem Storm stack growth** — **Cards:** `Ral, Crackling Wit` (`emblem.ral_crackling_wit`, 1–2 emblems) + cheap instants (`Opt`/`Shock`). **Step:** spell cast / Storm trigger resolution (`play.rs:spell_storm_instances` + `triggers.rs`). **Growth axis:** `N` prior spells cast this turn × number of Storm emblems (copies on stack grow linearly in `N × emblems`).
2. **Lifegain + Explore trigger board** — **Cards:** `Amalia Benavides Aguirre` + `Case of the Uneaten Feast` + `Starscape Cleric` + creature entries / Map tokens. **Step:** creature entry → lifegain trigger → `Effect::Explore` (`SelectCards` top-vs-GY) → layer P/T recomputation & power-20 check. **Growth axis:** `N` creatures / lifegain triggers on battlefield.
3. **Lively Dirge graveyard total-MV subset selection** — **Cards:** `Lively Dirge` (mode 2) + `N` creature cards (MV 1–4) in graveyard. **Step:** resolution `SelectCards` with `max: 2`, `max_total_mana_value: 4`. **Growth axis:** `N` eligible creatures in graveyard.
4. **Impending layer-4 board** — **Cards:** `N` impending-cast `Overlord of the Balemurk` permanents with time counters. **Step:** layer rebuild (`CastWithKeyword(Impending)` + `Counters(Time) >= 1` → `RemoveTypes([Creature])`) and end-step counter removal triggers. **Growth axis:** `N` impending permanents on battlefield.
5. **Non-mechanic baseline guard** — ordinary boards without Explore, Impending, Case, or `BoardFeature::SpellKeywordGrant` must short-circuit all new paths with zero extra layer rebuilds or static scans.

## Card perf — optimize Impending

Measured engine `3ae53119a4` against the synced Workspace and merge base `b9700ccbfd`. Commit `7bc46eb401` adds only the missing benchmark recipes and checks. All raw data below lives under `.lf/scratch/perf/`.

### Ordinary games

Mac arm64, Rust 1.98.1, two Cargo jobs, serialized builds and runs. Same workspace default members on both revisions, release `--example bench_steps --example bench_search` without benchmark instrumentation. Measured the executables once per revision with `/usr/bin/time -l`. Rejected an initial cached candidate before timing because Cargo still referenced the base archive. Rebuilt all workspace crates and checked distinct executable hashes and candidate dependency paths. Use separate Cargo target directories when reproducing across source archives.

| Measure | Base | Branch | Retired instruction change |
|---|---:|---:|---:|
| Steps, instructions | 25,891,802,151 | 25,834,888,997 | −0.220% |
| Steps/s | 62,296.3 | 62,516.0 | |
| Search, instructions | 311,480,093,590 | 311,572,698,678 | +0.030% |
| Search total / worst reply, s | 24.573 / 0.606 | 24.681 / 0.619 | |

512 games, 119,452 steps, zero capped games, digest `143573614047661880` on both. Search seeds 1–3 each ran 40 decisions, 6,400 / 6,912 / 6,464 simulations, zero cap hits. Digests `315857608085864485`, `4742163620004439216`, `17561986124750677614`, full score hashes and action counts matched. Logs in `{base,head}/bench_{steps,search}.{jsonl,time}`. No evidence of an avoidable ordinary-board scan. The shared keyword visitor still exits before the static scan without SpellKeywordGrant, and Explore and Solve run only on their effect arms. Solved uses the existing designation byte. Use CI Engine Budget for paired Linux timing.

### Constructed states

`CARGO_BUILD_JOBS=2 /usr/bin/lockf -k /tmp/manabot-native-build.lock cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- ral-storm ral-double-storm amalia-explore lively-dirge impending-overlords --sizes 4,8,16`

Each cell below is median microseconds from `states.jsonl`. All 465 work rows matched a second run via `uv run --no-project --python 3.13 python scripts/stress_states.py --suites standard_staples` (5/5 passed). Combined digest `47b33764d3fef46b4c0282963cab3b604c9d903d8826f2d00de5b462719121ad`. Debug `cargo test --locked --manifest-path managym/Cargo.toml --features benchmark --example bench_states staples_reach_their_choices -- --test-threads 2` passed at every default size.

| Checkpoint / operation | 4 | 8 | 16 |
|---|---:|---:|---:|
| Ral, one emblem, cast Opt | 17.04 | 11.79 | 12.79 |
| Ral, one emblem, resolve Storm | 10.50 | 13.25 | 20.29 |
| Ral, two emblems, cast Opt | 12.62 | 12.75 | 13.58 |
| Two emblems, first / second Storm trigger | 13.17 / 11.25 | 16.83 / 15.50 | 24.96 / 23.33 |
| Amalia, creature entry / Case life gain | 11.33 / 9.46 | 11.58 / 11.29 | 13.29 / 16.00 |
| Amalia, Explore / power-20 wipe | 18.29 / 13.75 | 18.21 / 16.83 | 20.58 / 24.67 |
| Lively Dirge, open return choice | 8.29 | 8.79 | 11.71 |
| Dirge, first / second pick | 6.96 / 11.17 | 7.67 / 11.58 | 9.83 / 13.83 |
| Impending, end-step trigger creation | 7.67 | 12.08 | 18.75 |
| Impending, cold characteristics / one counter removal | 4.29 / 13.67 | 8.12 / 21.67 | 18.38 / 38.38 |
| Impending, resolution search (8 simulations) | 476.46 | 983.71 | 2915.17 |
| Impending, last-response choice / vector | 41.08 / 36.54 | 99.17 / 94.12 | 350.08 / 371.79 |

Each Storm trigger makes N copies, rebuilding once. Case sees one entry, then 5 / 9 / 17 life-gain listeners match, with one rebuild for Explore and one for the wipe. Dirge offers 5 / 9 / 17 actions including decline, then 2 / 3 / 5 after Gray Ogre. First-pick search grows from 20 to 36 to 68 simulations, with 47 / 85 / 162 rebuilds. The picks themselves show no subset explosion.

### Scope for engine-measure

Focus on `impending-overlords`, especially `last-response/step:choice`, `last-response/vector` and `resolution/search`. With Lightning Bolt still available, a pass resolves one trigger and rebuilds once. Spending that response lets trivial skipping resolve all N independent triggers, each taking one Overlord from five time counters to four. The debug test verifies both outcomes. Rebuilds are 4 / 8 / 16 over a board of N Overlords and one Mountain. Separate `--allocations` data in `alloc.jsonl` shows 165,847 / 510,899 / 1,830,643 bytes for the last response versus 27,084 / 53,352 / 105,888 for one cold board. Resolution search rebuilds 41 / 69 / 125 times at a fixed eight simulations. This is a superlinear new-card workload even though the nightly ceilings pass.

Measure invalidation for the Overlord's self-scoped time-counter predicate in `cards/data/dsk.json`. `flow/game.rs::change_counters` advances the counters revision, `flow/layers.rs` records a counters read, and `flow/statics.rs::DerivedCache::invalidate` evicts the full board on overlap. Investigate reusing the board when only a presence test reads the changed counter and its truth is unchanged. Keep exact counts, last-counter transitions, unrelated count-sensitive effects, cast provenance, intervening conditions, priority and separate trigger resolutions intact. No CR type expansion was implicated and no compact encoding is proposed. Keep global search changes outside this measurement.

## Review targets

None remaining from pass 5. Compression uses the existing child scope for Explore and shares the spell keyword source scan.

## Deferred findings

- All catalog Explore instructions name a single permanent. The two-controller test covers distinct counters, APNAP order and replay. Choosing the order among several explorers controlled by one player remains outside this batch. The stolen Amalia test changes control before triggering, not during resolution.
- **`GameEvent::Explored`:** No catalog card triggers on explore yet; add when the first `TriggerCondition::Explores` card is authored.
- **`mkm.jsonl` `cdbbf6893f0c` (non-monotonic `To solve` resolution-time recheck):** `Case of the Uneaten Feast`'s `LifeGained >= 5` is monotonic within a turn; revisit when a non-monotonic Case is authored.
- **`blb.starscape_cleric` inherited Offspring self-reference `needs` (`610998937818`):** Shared with `blb.darkstar_augur` (`offspring-self-reference-card`); separate outcome.
- **`dsk.kaito_bane_of_nightmares` multiplayer ruling (`7acadbcd75a4`):** Properly scoped to 2-player games; separate outcome if multiplayer is added.

## Handoff checks

Tested commit `3ae53119a42c3bd69d512f18917bf9a1b814a519` (compress). The detailed pass log below records prior revisions.

- Rebuilt and atomically installed the CPython 3.13 extension with `scripts/build_managym_extension.py`. Refreshed printings and the offline Scryfall snapshot (5,194 printings in 255 sets). Neither changed tracked data.
- All 194 focused card tests passed after the Map fixture paid its generic mana explicitly. The first attempt stopped at a pending mana choice. The Gift copy witness uses Fork and checks the Fish before the original fizzles. The Overlord timing test now funds the spell during combat.
- 59 focused engine tests passed including state_edit (26), record_vocabulary, effect_execution, keyword grants, nested frames, projected runtime effects, Connive and two-controller Explore.
- Rust handoff passed under the native build lock with two build jobs and two test threads. Conformance 6, printings 4, catalog 57, observability 114, Oracle rulings 1, mechanic rulings 2, CR citations 3.
- Python handoff passed. Scryfall and coverage audit 80, text observation labels and fields 20, input readings 5. Public API matches tests/public_api.json.
- Batch report passed for all 20 assigned cards across five slices, 0 blocked, 0 problems. The unrelated TRK trophy corpus notice is informational.
- Rulings snapshot `2026-12-15T22:00:32.554+00:00` covered 4,995 cards with 11,397 tested, 0 ignored, 145 needs, 452 out of scope. No missing rulings, missing zero-ruling cards or stale rows. Judge Q&A had no missing or stale ledger rows.
- Academy badges passed 30 tests with `npm test -- src/lib/board/badges.test.ts --maxWorkers=1 --minWorkers=1` after an offline install. Vite warned about the missing generated .svelte-kit/tsconfig.json.
- Card test discovery passed under the native build lock. I interrupted the initial unlocked invocation when I saw that discovery runs Cargo. Existing unused-import warnings were confined to unrelated test files.
- Logs are local in .lf/scratch/compress-*.log.

## Previous handoff (review pass 5)

Verified at `8b4aaea85b` (review pass 5):
- Extension `managym/_managym.cpython-313-darwin.so` rebuilt at `8b4aaea85b`.
- `coverage.py report --batch .lf/scratch/batch.tsv` exits 0 (20/20 ready, 0 problems).
- `scripts/rulings_census.py`: 0 missing rulings, 0 missing zero-ruling cards, 0 stale rows (11,397 tested, 0 ignored, 145 needs, 452 out-of-scope across 4,995 cards).
- `scripts/judge_qa_census.py check`: 0 missing ledger rows, 0 stale ledger rows.
- `scripts/public_api.py check`: matches `tests/public_api.json`.
- `scripts/card_tests.py`: passes.
- Rust: `oracle_rulings` (1/1), `mechanic_rulings` (2/2), `cr_citations` (3/3), `conformance_tests` (6/6), `printings::` (4/4), `catalog` (pass), `observability` (114/114), `state_edit` (26/26), `record_vocabulary` (4/4), `effect_execution` (24/24), `a_c blb::` (65/65), `h_l lci::` (41/41), `s_z trk::janeway_` (pass).
- Python pytest (133/133): `test_check_scryfall.py`, `test_card_coverage_audit.py`, `test_input_readings.py`, `test_admission.py`, `test_pinned_pilot.py`, `test_policy_programs.py`, `test_text_observation.py -k "label or every_observed_field"`.
- Deferred to CI: `academy/ui/src/lib/board/badges.test.ts` (vitest; no `academy/ui/node_modules`).

## Pass log
- slice-2-impending built (commit above): Overlord of the Balemurk, PlayKeyword/AlternativeCost::Impending, entry_condition fix. Tested hard vs impending cast + end-step counter removal. NOT yet tested: stack-copy of impending spell (CR 707.10), clone-on-battlefield (ruling #5), Hexmage/Solemnity scenarios, ETB mill+return witness. Add in final slice with rulings census. Printings refresh/coverage.py still deferred.
- slice-3-case-solved built: Designation::Solved, Effect::Solve, Condition::SourceSolved, TextTerm::Solved, Case of the Uneaten Feast (mkm). Python/Academy designation rendering is generic (no edits needed). Tests: solve at own end step with >=5 life, not on opponent's turn, stays solved, graveyard permission locked to cards present. NOT tested: clone copying solved Case (non-copiable), intervening-if recheck at resolution, rulings census. Next: slice-4-storm-gift (blb + emblem.ral_crackling_wit).
- slice-4-storm-gift built (commit after 3f331f882b): GiftKind::TappedFish, Game::spell_storm_instances (each granting static is its own storm instance), blb Ral/Into the Flood Maw/Long River's Pull, emblem.ral_crackling_wit. Finding: when the unpromised branch has no legal target the gift is forced (CR 702.174m) so no promise question is asked. Tests in blb.rs (7 new) pass; catalog/observability/record_vocabulary pass. NOT done: copy-of-gifted-spell, Ral noncreature-trigger-with-countered-spell, rulings census, printings refresh, coverage.py. Next: slice-5-composition (12 cards + Kaito emblem + handoff checks); split if it is too big.
- slice-5 SPLIT (pass 5, no code yet; research only). Slice 5 is too big for one window: 5a = lands + simple cards (Blooming Marsh, Concealed Courtyard, Blazemire Verge, Thornspire Verge, Greedy Freebooter, Shoot the Sheriff, Harvester of Misery, Starscape Cleric); 5b = Floodpits Drowner, Enduring Curiosity, Lively Dirge; 5c = Kaito + emblem.kaito_bane_of_nightmares; then final handoff checks.
  - First printings (Scryfall, fetched via curl; python urllib lacks certs): Blooming Marsh = **kld** 90da33d4-fe9c-42fe-b326-2fe337dc3ecd (#243); Concealed Courtyard = **kld** c8769e97-aee8-4466-a9d7-0f4245ae4a97 (#245); Blazemire Verge dsk d151c8e2-d715-470d-868a-f45191db9fa0; Thornspire Verge dsk 7e1cdc03-6faa-4138-9a52-caafbe34fb59; Greedy Freebooter lci 692fe4e8-13b4-4bec-938e-a8073a7fbd71; Shoot the Sheriff otj 180d6528-c524-4bb8-8a72-b3775cd2c177; Harvester of Misery big a3012af9-621d-4fae-b00d-079a89ae35fe; Starscape Cleric blb 53a938a7-0154-4350-87cb-00da24ec3824; Floodpits Drowner dsk a6a62aa3-8edb-4000-8ebd-15ec4b00eed7; Enduring Curiosity dsk 8616629e-08f9-41ad-bfec-f86c8096f1cb; Lively Dirge otj 0c35a0d3-12f7-46f3-a6b3-02a490d45ca0; Kaito dsk 55a14f30-4ff9-4472-90a6-c3139f1c18e5.
  - Oracle corrections: Blooming Marsh/Concealed Courtyard = "enters tapped unless you control two or fewer other lands" (not turn-count); Verges: primary `{T}: Add X` unconditional, second ability "Activate only if you control a [Swamp or Mountain | Mountain or Forest]" (Blazemire B primary/R secondary; Thornspire R primary/G secondary).
  - Authoring templates: lands w/ EntersTappedUnless Condition::Compare Objects(Each clause) — dft.json Country Roads / fra.json Dedicated Commons (dual = one ChooseOne mana ability; use `op: Le, right: 2` on controlled lands); conditional activation = `restrictions.condition` (state/src/card.rs ActivationRestrictions); Offspring = additional_costs Offspring + ETB trigger intervening_if OffspringPaid + CreateTokenCopy SetBasePt 1/1 (blb Darkstar Augur); can't block = statics Restriction CantBlock (dka Gravecrawler); lifegain trigger = when GainsLife who You (dka Drogskol Reaver).
- slice-5a built (pass 6): Blooming Marsh, Concealed Courtyard (kld), Blazemire/Thornspire Verge (dsk), Greedy Freebooter (lci), Shoot the Sheriff (otj), Harvester of Misery (big), Starscape Cleric (blb). All composed from existing effects; tests pass, catalog clean. Added `lands_ignore_simultaneous_entrants` support helper. Deferred: ruling witnesses (Harvester leaves-before-resolution etc.), census. Next: 5b (Floodpits Drowner, Enduring Curiosity, Lively Dirge), then 5c Kaito + emblem, then handoff checks.
- slice-5b built (pass 7): Floodpits Drowner, Enduring Curiosity (dsk), Lively Dirge (otj). Drowner shuffles via ShuffleIntoLibrary player=OwnerOf(Union[This,Target]). Tests pass, catalog clean. Deferred witnesses: Curiosity nontoken-Clone case, Dirge cost reduction/free-cast/copy, X-creature MV 0, same-mode-twice. Next: 5c Kaito + emblem.kaito_bane_of_nightmares (emblems.json), then handoff checks.
- slice-5c built (pass 8): Kaito, Bane of Nightmares (dsk) + emblem.kaito_bane_of_nightmares. Composed from existing effects: ninjutsu Move tapped+attacking, Continuous static gated by AllOf[YourTurn, SourceMatches with_counter loyalty]. "Draw for each opponent who lost life" encoded as one draw if any opponent lost life (1v1; multiplayer per-opponent count out of scope). Tests: 6 pass (ninjutsu entry, combat damage keeps loyalty, creature only on own turn, +1 emblem buff, 0 draw gate, -2 stun). Deferred witnesses: first-strike/end-of-combat ninjutsu, leaves-hand-before-resolution, hexproof, loyalty-0 death. Next: final handoff checks (extension rebuild, printings + Scryfall fixture refresh, coverage.py report --batch, rulings census, Python/npm checks).
- handoff-pass-9 (steps 1-3 done, commit "Refresh printings and Scryfall fixtures..."): extension rebuilt; refresh_printings + refresh_card_fixture ran clean after fixing dsk.overlord_of_the_balemurk `scryfall_id` (slice 2 had authored the Oracle ID instead of printing 9b911653-7b96-4cf3-a907-13c5c53a14f7; the refresh scripts read definitions from the installed extension, so rebuild before refresh). `coverage.py report --batch` exits 0 (20/20 ready, no problems). NEXT (pass 10): rulings census. `scripts/rulings_census.py --set big --set blb --set dsk --set kld --set lci --set mkm --set otj` reports 106 missing rulings (83 unique hashes) and 3 missing zero-ruling cards (dsk.blazemire_verge, dsk.thornspire_verge, lci.greedy_freebooter -> append to dsk.none.txt / lci.none.txt). Stubs saved at .lf/scratch/ruling-stubs.jsonl (54 prefilled from shared text; verify them, they point at hob/sos/blb tests). Needs witnesses: Harvester (later entrants unaffected), Ral (trigger resolves before spell even if countered), Starscape Cleric (separate lifelink triggers), Curiosity (token/clone/subtype), Drowner (illegal target -> no shuffle), Kaito (first-strike/end-of-combat ninjutsu, leaves hand, loyalty creature, opp-lost-life incl. gain+loss), Overlord (copy of impending, any non-Avatar creature/PW returnable, cast-for-impending stays a creature spell), Blooming Marsh/Courtyard (first-three-lands rule), plus Lively Dirge (14), Case of the Uneaten Feast (9), Amalia (10), Spyglass Siren/Sentinel (7 each), Shoot the Sheriff (4) not yet read. Then Python handoff checks (step 5 list above) and Rust handoff suite.

- Pass 10: rulings census closed (0 missing); Kaito now a creature-only on your turn (SetTypes); all Rust+Python handoff checks green.

- Pass 11: review targets 1 (explore via optional SelectCards from LibraryTop; no prompt on empty library; Effect::Explore unification NOT done, deliberately -- 3 JSON copies remain), 2 (storm instances counted per source + two-emblem test), 3 (layers cast_with reads spell entry; Academy `Cast with` badge + badges.test.ts, vitest unavailable here; opponent end-step impending test; stack-copy/Solemnity tests NOT done), 4 (ShuffleIntoLibrary dedup, no new witness), 5 (ruling rows fixed; gifted-spell-copy witness NOT done) landed. Remaining: target 6 witnesses (SourceSolved static + zone-leave reset in mkm.rs, Kaito gain+loss & loyalty-0 in dsk.rs, Lively Dirge MV cap in otj.rs, Sentinel attack / Map sorcery+fizzle in lci.rs), impending stack-copy test, then rerun handoff checks and record SHA.

- Pass 12: target 6 witnesses landed (mkm SourceSolved static + zone-leave reset; dsk Kaito gain+loss and zero-loyalty death on either turn [he is a creature only with loyalty counters, so he dies on own turn too]; otj Dirge second three-drop rejected; lci Sentinel attack Map, Map sorcery timing, Map fizzle on departed target). Remaining: impending stack-copy test (dsk), Solemnity/counter-removal tests, gifted-spell-copy witness (blb), then final checks (catalog format, coverage.py --batch, rulings census, handoff suite, vitest badges.test.ts needs node_modules) and record tested SHA under ## Handoff checks.

- Pass 13: impending stack-copy test (dsk) and gifted-spell-copy witness (blb, ruling e5b49e1a42c7 row for Flood Maw repointed) landed. Solemnity is not a card in the catalog, so that test is dropped. Remaining: final checks only (catalog format, coverage.py --batch, rulings census, handoff suite, vitest if installable) and record SHA under ## Handoff checks.

- Pass 15: targets 2 and 3 landed (Gift ruling summaries incl. hob shared hashes, long_rivers_pull/kaito witnesses repointed; Ral +1/-3, Overlord counters-zero creature witness, mkm solved-Case static driven via real Solve). Remaining: Overlord attack trigger + Avatar-exclusion witness (dsk.rs), target 1 (Effect::Explore unification: mirror Connive across state/src/ability.rs, flow/{event,decision,resolution}.rs plus policy_input/record_vocabulary/ability_description/heuristic/triggers touchpoints), then target 4 final handoff.

- Pass 16: Explore unified as `Effect::Explore { what }` (CR 701.44a-c): resolution expands to Reveal + If(land -> hand; else counter on `what` + optional graveyard SelectCards), so no new frame/event/decision (deliberate departure from mirroring Connive: nothing consumes an `Explored` event yet). Amalia, token.map, Captain Janeway moved off the JSON copies. h_l (lci), s_z (trk), catalog green. `settle_to_choice` kept (the optional graveyard choice is real). NOT done: Overlord attack-trigger/Avatar witness (dsk.rs), 701.44c controller-change witness. Remaining: those two witnesses, then target 4 (extension rebuild, catalog format check, coverage.py --batch, rulings census, full Rust+Python handoff suite, record tested SHA under ## Handoff checks).

## Handoff checks (pass 17)
- Tested at 09838051e9: observability (114), h_l explore/amalia/map tests, data_files_are_canonical, test_check_scryfall (35) all pass; extension rebuilt.
- Explore now resolves explorers and runs each under its live/LKI controller via ForPlayer-style resolve_for/RestoreController (APNAP). Limitation: with several explorers `what` is re-read per step; no card does this. No Amalia control-change witness (no steal helper found) — left to review.
- Deferred to CI: Academy vitest (no node_modules), full Rust/Python suites.

## Pass 18 (Explore counter, fallback)
Single-explorer Explore now targets the counter by identity (`remember_exact` + `ObjectSelector::Remembered`), so controller-relative selectors no longer re-read under `resolve_for`. Witness: `a_stolen_amalia_explores_for_her_new_controller` (lci.rs). Known limit: with several explorers in one instruction the counter step still reuses `what`; no printed Explore card does that, and a `FrameCompletion::Explore` mirroring Connive would fix it. Academy vitest deferred to CI.
