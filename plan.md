# Standard staples batch 3 (`cbd5da`)

19 assigned identities in `.lf/scratch/batch.tsv` across six first-printing sets (`hob`, `lci`, `blb`, `woe`, `dsk`, `otj`). One card (`hob.kili_the_resourceful`, listed as "Kili the Resourceful" in the ASCII census) is already admitted, tested in `hob.rs`, and has all 6 Oracle rulings `tested` in `oracle_rulings/hob.jsonl`. The remaining 18 cards unlock with four clean engine additions (two history-tracked CR facts + one damage transform + one simultaneous-batch controller binding + one counter kind); 14 cards compose purely from existing primitives (`Offspring`, `Adventure`, `ManifestDread`, `OpeningHandReveal`, `SpellTargetQuantifier::Only`, `TargetRelation::DistinctFromEarlier`, `UntilYourNextEndStep`, `AttackedKind::Player`, `ManaRestriction`, `token.vampire_1_1_w_lifelink`).

No Limited set closes in this batch (`lci`, `blb`, `woe`, `dsk`, `otj` are partial Standard staples sets; `hob` is already closed). No `review.jsonl` edits are needed (planning fields on admitted cards are inert and pruned by the coverage Wave; leave `review.jsonl` untouched unless filing a bug Task). No symbols are deleted.

## Shared mechanisms

### 1. Damage floor replacement (`DamageTransform::AtLeast`)
- **CR rule & noun:** CR 614.1a (replacement effect modifying damage), CR 616.1 (affected player orders multiple applicable replacement effects, rechecking applicability after each), CR 120.8 (zero damage is not dealt and cannot be replaced). Noun: damage replacement minimum (`DamageTransform::AtLeast(Box<EffectValue>)`).
- **Other engines:**
  - **Phase:** `crates/engine/src/game/replacement.rs` (`DamageModification::SetToSourcePower`, lines 3877–3889; `CommuteClass::NonCommuting`, line 17209; tests `damage_applier_set_to_source_power_replaces_when_less` and `damage_applier_set_to_source_power_no_change_when_greater`, lines 34109–34147). Note Phase checks `amount < source_power` only in the applier rather than in applicability discovery, which can spuriously offer Ojer Axonil in CR 616.1 ordering when `amount >= power`.
  - **Forge:** `forge-game/src/main/java/forge/game/replacement/ReplaceDamage.java` (`DamageAmount$ LTX` comparison in `canReplace`, lines 54–89) + `ojer_axonil_deepest_might_temple_of_power.txt` (`ValidSource$ Card.RedSource+YouCtrl | IsCombat$ False | ValidTarget$ Opponent | DamageAmount$ LTX`, `X = Count$CardPower`).
  - **XMage:** `Mage.Sets/src/mage/cards/o/OjerAxonilDeepestMight.java` (`OjerAxonilDeepestMightReplacementEffect`, lines 88–154) checks `event.getAmount() > 0 && event.getAmount() < ojer.getPower().getValue()` inside `applies()` and sets `event.setAmount(power)` inside `replaceEvent()`. Tests in `Mage.Tests/src/test/java/org/mage/test/cards/single/lci/OjerAxonilDeepestMightTest.java` (11 scenarios: bolt face 3->4, opponent's bolt untouched #12066, own face untouched, creature untouched, combat damage untouched, triggered noncombat damage replaced, 5 >= 4 untouched, Giant Growth 4->7 lifts Lava Axe 5->7, non-DFC clone dies and stays in graveyard CR 712.14a, emblem damage).
- **Single owner:** `DamageTransform` in `managym/state/src/card.rs` (alongside `Add(Box<EffectValue>)`, `Double`, `Triple`, `Prevent`), evaluated by `managym/src/flow/proposed_event.rs`.
- **Managym choice:** Add `DamageTransform::AtLeast(Box<EffectValue>)` (`prevents() => false`). Thread current `amount: i32` into `damage_transform_applies` so `AtLeast(value)` applies iff `amount > 0 && amount < floor` (evaluating `value` from the replacement source and controller). In `apply_damage_transform`, set `*amount = floor` when `*amount > 0 && *amount < floor`. Return `None` in `duplicate_fold_key` and `false` in `fold_duplicate_candidates` `pool_is_safe` whenever `AtLeast` is present (non-commuting, matching Phase `CommuteClass::NonCommuting`), so affected-player CR 616.1 ordering stays complete and rechecks applicability after each chosen replacement (e.g. `2 -> double -> 4` drops Ojer; `2 -> +1 -> 3 -> Ojer -> 4` vs `2 -> Ojer -> 4 -> +1 -> 5`).
- **Consumer projection:** Purely a rules-AST `DamageTransform` variant (no new runtime state). Register witness in `managym/src/agent/record_vocabulary.rs`, describe in `managym/src/agent/ability_description.rs` and `proposed_event.rs` replacement choice label, verify `observability.rs` and `tests/model/test_effect_vocabulary.py`. No new `Observation` or `PolicyInput` column; `Academy` renders the replacement ordering prompt through the shared choice label.
- **Test scenarios:** Reproduce all XMage `OjerAxonilDeepestMightTest` scenarios + CR 616.1 ordering with `Add` (+1) and `Double` (both orders chosen by opponent, including `Double` making `AtLeast` inapplicable) + power reduced below damage before resolution + negative/zero power never raising damage + divided damage (unmodified split, then floor per opponent portion) + non-DFC clone dying stays in graveyard (CR 712.14a).

### 2. Turn noncombat/filtered damage dealt history (`EffectValue::DamageDealtThisTurn` & `TurnState::damage_dealt_this_turn`)
- **CR rule & noun:** CR 120.2 / 120.2b (damage dealt by a source controlled by a player, checking characteristics at the moment damage was dealt), CR 608.2h (last known information if the source leaves or changes control/color afterward). Noun: `EffectValue::DamageDealtThisTurn { by: Actor, kind: DamageKind, source: Box<CardPredicate> }` backed by `TurnState::damage_dealt_this_turn: EcoVec<RecordedDamageDealt>`.
- **Other engines:**
  - **Phase:** No precedent in `crates/engine/src/game/ledger.rs` for source-filtered damage-dealt sums.
  - **Forge:** `ojer_axonil_deepest_might_temple_of_power.txt` (`SVar:X:Count$NonCombatDamageThisTurn Card.Red+YouCtrl Any`) queries the game's per-turn damage log across all recipients, matching source color and controller at damage time.
  - **XMage:** `OjerAxonilDeepestMight.java` (`TempleOfPowerWatcher`, lines 192–251) watches `DAMAGED_PLAYER` and `DAMAGED_PERMANENT` for `!isCombatDamage()`, resolves `sourceObject` and `sourceControllerId` from live permanent, battlefield LKI, stack spell, stack LKI, or command object, checks `getColor().isRed()`, and sums `event.getAmount()` per `sourceControllerId`. Tested in `OjerAxonilDeepestMightTest.testTransform`.
- **Single owner:** `TurnState::damage_dealt_this_turn` in `managym/src/flow/turn.rs` (written in one place: `Game::commit_damage` in `managym/src/flow/damage.rs`, gated by `HistoryReads::DAMAGE_DEALT` in `managym/src/flow/history_reads.rs`). Separate from `combat_hit_sources` (which answers `DealtCombatDamageBy` recipient-specific combat hits) and `PlayerTurnHistory::noncombat_damage_taken` (which counts damage received by a player) — do not overload either.
- **Managym choice:**
  - Add `EffectValue::DamageDealtThisTurn { by: Actor, kind: DamageKind, source: Box<CardPredicate> }` in `managym/state/src/ability.rs` (scanned as `HistoryReads::DAMAGE_DEALT` in `history_reads.rs`).
  - Record `RecordedDamageDealt { controller: PlayerId, combat: bool, amount: u32, source: DamageSourceSnapshot }` (reusing `CardTypes`, `Colors`, `subtypes`, `supertypes`, `is_legendary`, `token`, `definition: Option<CardDefId>` — captured from live permanent view, departed `PermanentLki`, stack spell, or retained base printing via the same authority as `damage_source_in_scope`) in `TurnState::damage_dealt_this_turn: EcoVec<RecordedDamageDealt>` (`#[serde(skip_serializing_if = "EcoVec::is_empty")]`, cleared on turn end). Zero allocations and zero hash drift on any deck without `HistoryReads::DAMAGE_DEALT`. Keep `size_of::<GameState>() <= 4096` and `TrackedState <= 4136` (`EcoVec` is 8 bytes).
  - Include in `state/hash.rs` (when non-empty), `conformance/differential.rs`, and `interchangeable.rs`.
- **Consumer projection:** Project per-player recorded damage-dealt facts (following `combat_damage_sources` on `PlayerData`):
  - `Observation` (`PlayerData` in `managym/src/agent/observation.rs`, `observation_json.rs`, `experience.rs`, `python/bindings.rs`): `damage_dealt_this_turn` entries `(definition: Option<i32>, combat: bool, amount: u32, colors: u8)` (omitted when empty in JSON; viewer-safe because dealt damage sources are public/revealed when dealing damage).
  - `PolicyInput` (`managym/src/policy_input/{words.rs, runtime_facts.rs, coverage.rs}`): add `TextTerm::DamageDealtThisTurn` fact rows on player nodes (covered in `coverage.rs` and `policy_input/tests.rs`; zero fixed column changes, pinned pilots untouched).
  - `text_observation` (`manabot/semantic/text_observation.py`): render per-player damage-dealt summary alongside `combat_damage_sources` when non-empty.
  - `Academy` (`academy/ui/src/lib/types.ts` + player/board badge or inspect): type and display non-empty `damage_dealt_this_turn` so Temple of Power's threshold progress is visible in the browser UI.
- **Test scenarios:** Single red spell >= 4 to player; multiple red sources summing to 4 across creatures and players (ruling `d5e0be0d498a`: 3 to creature + 1 from red artifact to creature); source dies or changes control or changes color after dealing damage still counts (ruling `ea89c3004017`); combat damage by red creature does NOT count; colorless/non-red noncombat damage does NOT count; prevented damage (0 dealt) does NOT count; Ojer-replaced damage (2->4) counts as 4; resets next turn; projection parity across `Observation`, `PolicyInput`, `text_observation`, and `Academy`.

### 3. First time targeted this turn (`TriggerCondition::BecomesTargeted { first_this_turn: bool }`)
- **CR rule & noun:** CR 603.2 / 603.2e (triggered ability event condition "for the first time each turn", distinct from CR 603.2i / "triggers only once each turn"), CR 115.1 (becoming a target via cast, activation, trigger, spell copy, or retarget), CR 400.7 (new object after zone change). Noun: `first_this_turn: bool` on `TriggerCondition::BecomesTargeted`, matching `BecomesTapped { first_this_turn }` and `PutsCountersOn { first_this_turn }`.
- **Other engines:**
  - **Phase:** `crates/engine/src/game/triggers.rs` (`GameEvent::BecomesTarget`, `ControlledCreatureEvent::BecameTarget`, line 19755). No first-time-per-controller watcher precedent.
  - **Forge:** `forge-game/src/main/java/forge/game/trigger/TriggerBecomesTarget.java` (`FirstTime` and `Valiant` params, lines 66–76) + `emberheart_challenger.txt` (`T:Mode$ BecomesTarget | ValidTarget$ Card.Self | ValidSource$ SpellAbility.YouCtrl | Valiant$ True`).
  - **XMage:** `Mage/src/main/java/mage/abilities/common/ValiantTriggeredAbility.java` + `NumberOfTimesPermanentTargetedATurnWatcher` (keyed by permanent incarnation `MageObjectReference` + targeting controller, recorded unconditionally even if creature lacks Valiant or changes control). Full suite in `Mage.Tests/src/test/java/org/mage/test/cards/abilities/keywords/ValiantTest.java` (10 tests!).
- **Single owner:** `TurnState::targeted_this_turn: EcoVec<(ObjectId, PlayerId)>` (sorted & deduplicated by `(ObjectId, PlayerId)`, matching `TurnState::counters_put_this_turn`, gated by `HistoryReads::TARGETED_THIS_TURN`), updated inside `Game::emit_targeted` (`managym/src/flow/play.rs:4235`, which already covers casts, activations, triggers, spell copies, and `retarget.rs`).
- **Managym choice:**
  - Add `#[serde(default, skip_serializing_if = "std::ops::Not::not")] pub first_this_turn: bool` to `TriggerCondition::BecomesTargeted`. Do NOT use `OnceEachTurn` (which would mis-handle lost abilities, control changes, and trigger doublers like Roaming Throne!).
  - On `GameEvent::PermanentTargeted`, add `prior_targeters: u8` (2-bit seat mask: bit `seat` set if `(permanent_object, PlayerId(seat))` was already in `TurnState::targeted_this_turn` before this event). Record `(permanent_object, by_controller)` in `TurnState::targeted_this_turn` inside `emit_targeted` right after computing `prior_targeters` (only when `pool_history_reads.reads(HistoryReads::TARGETED_THIS_TURN)`).
  - In `triggers.rs`, `BecomesTargeted { by, first_this_turn: true, .. }` checks that no seat `s` with `by.includes(source_controller, PlayerId(s))` has bit `s` set in `prior_targeters`. This cleanly supports Valiant (`by: You`), Kira (`by: AnyPlayer`), and opponent-only first-target (`by: Opponent`).
  - Include `targeted_this_turn` in `state/hash.rs`, `conformance/differential.rs`, and `interchangeable.rs` (matching `counters_put_this_turn`).
- **Consumer projection:** Mirror `counters_put_this_turn` / `opponent_counters_put_this_turn` on `PermanentData`:
  - `Observation` (`managym/src/agent/observation/permanent.rs`, `observation.rs`, `observation_json.rs`, `experience.rs`, `python/bindings.rs`): `targeted_this_turn: bool` (by permanent's controller) and `opponent_targeted_this_turn: bool` (by opponent of permanent's controller), omitted when false in JSON.
  - `PolicyInput` (`managym/src/policy_input/{words.rs, mod.rs, coverage.rs}`): add `TextTerm::TargetedThisTurn` fact row on permanent nodes when true (no fixed columns, pinned pilots untouched).
  - `text_observation` (`manabot/semantic/text_observation.py`): show `"targeted by controller this turn"` / `"targeted by opponent this turn"` alongside `counters_put_this_turn`.
  - `Academy` (`academy/ui/src/lib/types.ts`, `academy/ui/src/lib/board/badges.ts` + tests): add optional booleans and inspect badge text matching `counters_put_this_turn`.
- **Test scenarios:** Reproduce all 10 XMage `ValiantTest` scenarios (first own spell triggers; second own spell doesn't; opponent spell doesn't; opponent spell then own spell triggers; opponent ability then own spell triggers; next turn triggers again; previous controller targets then steal then new controller targets triggers again; new controller targeted earlier before stealing then steals and targets again does NOT trigger; blinked creature is new ObjectId and triggers again; targeted while losing abilities via Dress Down/ability-loss then regains abilities and targeted again does NOT trigger) PLUS WotC rulings: retargeted spell triggers Valiant (`65e5bcb0c58a`), copied spell on stack triggers Valiant (`87b1c5f8a9bb`), Valiant resolves before the targeting spell (`e95f335ca261`), exiled land follows normal land timing (`dd16f53faa64`), and trigger doubler (Roaming Throne naming Mouse) doubles Valiant on the first targeting.

### 4. Simultaneous per-player damage (`BoundController::AffectedPlayer`) & Rev counter (`CounterKind::Rev`)
- **CR rule & noun:**
  - `BoundController::AffectedPlayer`: CR 120.4 / 608.2c (a single instruction "deals damage to each player equal to the number of [X] that player controls" deals all damage simultaneously in one batch, not sequentially per player).
  - `CounterKind::Rev`: CR 122.1 (named counter with no intrinsic rules meaning; Chainsaw counts it).
- **Other engines:**
  - **Phase:** Generic counter kinds; simultaneous batch damage.
  - **Forge:** `sunspine_lynx.txt` sets `DamageMap$ True` on `RepeatEach` specifically to commit all players' damage in one simultaneous damage event; `chainsaw.txt` uses `CounterType$ REV`.
  - **XMage:** `SunspineLynx.java` computes per-player nonbasic counts up front before dealing damage; `Chainsaw.java` uses `CounterType.REV`.
- **Single owner:** `BoundController` in `managym/state/src/ability.rs` (evaluated in `managym/src/flow/resolution.rs` via `GameValueEnv.affected_player`); `CounterKind` in `managym/state/src/permanent.rs`.
- **Managym choice:**
  - Add `BoundController::AffectedPlayer` (`Needs::AFFECTED`, described as `" that player controls"` in `ability_description.rs`, witness in `record_vocabulary.rs`). In `Effect::DealDamage`, evaluate `amount` per recipient when `affected_player` is bound (passing `affected_player: match affected { Affected::Player(p) => Some(p), _ => None }` into `GameValueEnv`) so `Sunspine Lynx` emits ONE simultaneous `event_batch` of `[Damage(P0, n0), Damage(P1, n1)]` with `Sunspine Lynx` as the single source!
  - Append `CounterKind::Rev` at the end of `CounterKind` (`name() => "rev"`, `ALL`, `record_vocabulary.rs`). Sparse counter rows carry it automatically through `Observation`, `PolicyInput`, `text_observation`, and `Academy`.
- **Consumer projection:** `BoundController::AffectedPlayer` is AST-only (no runtime state); `CounterKind::Rev` flows through existing sparse counter projection (`PermanentData.counters`, `PolicyInput` counter program facts, `text_observation`, `Academy` `tellCounter`). Verify `observability.rs`, `record_vocabulary`, `test_effect_vocabulary.py`, and `test_pinned_pilot.py`.
- **Test scenarios:**
  - `Sunspine Lynx`: deals simultaneous damage equal to each player's own nonbasic count (0 for basics-only, both players simultaneously in one batch — verify `Per::Batch` trigger fires once and simultaneous replacements see both); blocks life gain while resolving other effects (`ee42eb398a51`); blocks setting life total higher (`8a1510f24e75`); stops prevention including protection damage prevention while protection still blocks targeting (`eabe39f220d7`); does not stop non-prevention replacements like `RedirectToSource` or `AtLeast` (`1578dd9f4d27`).
  - `Chainsaw`: ETB deals 3 to up to one target creature (may decline / 0 targets); grouped simultaneous deaths (`Wrath of God` / multi-combat death) add only 1 rev counter (`Per::Batch`); equipped creature gets `+X/+0` from rev counters (updates dynamically as rev counters increase, disappears on unequip); `Equip {3}`.

## Slices

Card assignments live in `.lf/scratch/batch.tsv`. Execute slices in order (riskiest primitive first):

### `slice-0-admitted`
- Already admitted at HEAD (`hob.kili_the_resourceful`), tested in `managym/cards/tests/cards/hob.rs`, 6/6 rulings `tested` in `managym/tests/fixtures/oracle_rulings/hob.jsonl`. No code edits; included in `.lf/scratch/batch.tsv` for batch completeness.

### `slice-1-ojer-damage-floor-and-history`
- Implement Mechanisms 1 & 2 (`DamageTransform::AtLeast` + `EffectValue::DamageDealtThisTurn` / `TurnState::damage_dealt_this_turn` + `Observation`/`PolicyInput`/`text_observation`/`Academy` projection).
- Author `lci.ojer_axonil_deepest_might` in `managym/cards/data/lci.json` with back face `Temple of Power` and all directed + XMage + CR 616.1 + Oracle ruling witnesses in `managym/cards/tests/cards/lci.rs`.
- **Test roots & filters:**
  - `(cd managym && CARGO_BUILD_JOBS=2 cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-cards --test h_l -E 'test(lci::ojer_axonil)' --test observability)`
  - `(cd managym && CARGO_BUILD_JOBS=2 cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-engine --lib -E 'test(proposed_event) | test(record_vocabulary) | test(policy_input) | test(size_of)')`

### `slice-2-valiant-first-targeted`
- Implement Mechanism 3 (`TriggerCondition::BecomesTargeted { first_this_turn }` + `TurnState::targeted_this_turn` + `prior_targeters` on `GameEvent::PermanentTargeted` + `Observation`/`PolicyInput`/`text_observation`/`Academy` projection).
- Author `blb.emberheart_challenger` in `managym/cards/data/blb.json` with all 10 XMage `ValiantTest` scenarios + 4 WotC ruling witnesses + Roaming Throne doubler test in `managym/cards/tests/cards/blb.rs`.
- **Test roots & filters:**
  - `(cd managym && CARGO_BUILD_JOBS=2 cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-cards --test a_c -E 'test(blb::emberheart_challenger)' --test observability)`
  - `(cd managym && CARGO_BUILD_JOBS=2 cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-engine --lib -E 'test(trigger) | test(policy_input) | test(interchangeable)')`

### `slice-3-per-player-batch-and-rev`
- Implement Mechanism 4 (`BoundController::AffectedPlayer` + `CounterKind::Rev`).
- Author `blb.sunspine_lynx` in `managym/cards/data/blb.json` and `dsk.chainsaw` in `managym/cards/data/dsk.json` with directed + ruling witnesses in `managym/cards/tests/cards/{blb,dsk}.rs`.
- **Test roots & filters:**
  - `(cd managym && CARGO_BUILD_JOBS=2 cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-cards --test a_c -E 'test(blb::sunspine_lynx)' --test d_g -E 'test(dsk::chainsaw)' --test observability)`

### `slice-4-composing-staples` (final slice)
- Author all 14 pure-composition cards across `managym/cards/data/{lci,blb,woe,dsk,otj}.json` with directed tests in `managym/cards/tests/cards/{lci,blb,woe,dsk,otj}.rs`.
- **Non-trivial Forge/XMage & rules scenarios to reproduce:**
  - `lci.preacher_of_the_schism`: tie triggers BOTH abilities (`e03d58de8625`); attacking planeswalker/battle does NOT trigger middle ability (`c798e1276032`) while still triggering last ability if you have most/tied life; life-total changes before resolution do NOT stop either trigger (`7e595a7058a5`, `8e9e39d83324`); uses `token.vampire_1_1_w_lifelink`.
  - `blb.rockface_village`: `{R}` restricted to creature spells only (`SpendPredicate::Spell(CardPredicate::creature())`), cannot pay for noncreature spell or activated ability (including its own `{R}, {T}` activation); sorcery-only pump gives `+1/+0` and haste to Lizard/Mouse/Otter/Raccoon you control only.
  - `blb.hired_claw`: attacking with 2+ Lizards triggers only once (`Per::Batch`); activated ability checks opponent `LifeLost >= 1` even if opponent gained more life than they lost (`ad8579d81ddf`), and once each turn.
  - `blb.manifold_mouse`: Offspring `{2}` creates 1/1 token copy on ETB (verify existing Offspring rules + 2 Mice both triggering beginning-of-combat); beginning-of-combat trigger targets Mouse on trigger and chooses double strike OR trample on resolution (`Effect::ChooseOne`, not modal at trigger time).
  - `lci.inti_seneschal_of_the_sun`: attack trigger is optional discard + reflexive `WhenYouDo` trigger (target chosen only AFTER discarding, opponent can respond to reflexive trigger, `cbe627c1ff54`); discarding 2+ cards simultaneously exiles only 1 card (`Per::Batch`); exiled card playable until your next end step (including when discarded on opponent's turn -> lasts through your turn until your end step; when discarded during your own end step -> lasts until your NEXT turn's end step; exiled land follows normal land timing, `ca2714c00267`).
  - `woe.hearth_elemental`: front face cost reduction counts instants, sorceries, AND cards with an Adventure in your graveyard (an Adventure creature card in graveyard counts once, not twice); `Stoke Genius` discards empty hand safely and still draws 2, exiles on adventure resolution, lets you cast `Hearth Elemental` from exile.
  - `woe.callous_sell_sword`: enters with +1/+1 counters for each creature (including tokens) that died under YOUR control this turn (not opponent's); `Burn Together` enforces `DistinctFromEarlier` (cannot target same creature twice); illegal target 1 skips both damage and sacrifice (`bbbe51dd3391`); illegal target 2 skips damage but STILL sacrifices target 1 (`cbb7abac16f6`).
  - `woe.scalding_viper`: opponent casting spell with MV <= 3 triggers 1 damage to caster; X spell uses chosen X for MV on stack (`a99db7b1f640`: `{X}{R}` with X=2 triggers, X=3 does not); `Steam Clean` bounces nonland permanent and exiles on resolution.
  - `dsk.get_out`: mode 1 counters creature or enchantment spell only; mode 2 chooses 1 OR 2 targets (`min: 1, max: 2`) owned by you including a permanent you own controlled by opponent (`02d968c68667`).
  - `blb.eddymurk_crab`: cost reduction counts instant and sorcery cards in your graveyard; enters untapped on your turn and tapped on opponent's turn (`EntersTappedUnless(Condition::YourTurn)`); ETB taps 0, 1, or 2 target creatures.
  - `dsk.turn_inside_out`: `+3/+0` until EOT + delayed death trigger (`Dies` + `remember: Target` + `expiry: ThisTurn`) -> `ManifestDread`; if creature dies next turn or leaves without dying (exile/bounce), no manifest dread.
  - `dsk.leyline_of_resonance`: opening-hand placement in starting-player order (`fd918095d73c`); copies instant/sorcery targeting ONLY a single creature you control (including a multi-target spell where ALL targets point to the same creature you control — CR 115.9c, `5a00b6d74647`, and copy allows changing any subset of targets); does NOT trigger if spell also targets a second permanent/player or targets opponent's creature; copy is not cast (`fd9f6a1c7d72` — does not re-trigger prowess/Leyline); copy preserves X, modes, and additional costs.
  - `dsk.razorkin_needlehead`: first strike during your turn only (not opponent's turn); deals 1 to opponent on each card drawn; putting card into hand without "draw" (e.g. tutor/impulse/look-put) does NOT trigger (`51a7c1e5c377`).
  - `otj.lavaspur_boots`: equipped creature gets `+1/+0`, haste, and `Ward {1}` (opponent targeting equipped creature gets ward trigger and must pay `{1}` or spell/ability is countered); `Equip {1}`.
- **Test roots & filters:**
  - `(cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog)`
  - `(cd managym && CARGO_BUILD_JOBS=2 cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-cards --test a_c --test d_g --test h_l --test n_r --test s_z --test catalog --test observability)`
- **Final-slice handoff checks (`docs/development.md#card-batch-handoff-checks`):**
  1. Rebuild native extension atomically: `/usr/bin/lockf -k /tmp/manabot-native-build.lock uv run python scripts/build_managym_extension.py`
  2. Refresh printings & Scryfall snapshot:
     - `uv run python scripts/cards/refresh_printings.py`
     - `uv run python scripts/refresh_card_fixture.py`
  3. Close Oracle rulings ledger (`oracle_rulings/{lci,blb,woe,dsk,otj}.jsonl` and `*.none.txt`):
     - `uv run --no-project python scripts/rulings_census.py --set lci --set blb --set woe --set dsk --set otj --dump-missing`
     - Verify `uv run --no-project python scripts/rulings_census.py` exits 0 with 0 missing / 0 stale.
  4. Check newly qualified judge Q&As: `uv run --no-project python scripts/judge_qa_census.py check` (add any newly qualified rows + witnesses).
  5. Rust handoff checks (under host build lock, `CARGO_BUILD_JOBS=2`):
     - `(cd managym && cargo test --test conformance_tests)`
     - `(cd managym && cargo test -p managym-cards --lib printings::)`
     - `(cd managym && cargo test -p managym-cards --test catalog)`
     - `(cd managym && cargo test --test rules_tests oracle_rulings)`
     - `(cd managym && cargo test --test rules_tests mechanic_rulings -- --nocapture)`
     - `(cd managym && cargo test --test rules_tests cr_citations)`
     - `(cd managym && cargo test -p managym-engine --lib state_edit)`
  6. Python & Academy checks:
     - `uv run --extra dev python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`
     - `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv` (must exit 0!)
     - `uv run python scripts/public_api.py check`
     - `(cd academy/ui && npm test)` (for `badges.test.ts` / `Inspect.svelte.test.ts` updates from Slices 1 & 2)

## Authoritative rulings plan (99 total; 6 already closed on `hob.kili_the_resourceful`)

- **Zero-ruling cards (4, add to `<set>.none.txt`):** `blb.rockface_village`, `blb.eddymurk_crab`, `otj.lavaspur_boots`, `dsk.chainsaw`.
- **Reused ledger hashes (66 rows across `blb.manifold_mouse` [9], `blb.emberheart_challenger` [1], `woe.hearth_elemental` [12], `woe.callous_sell_sword` [12], `woe.scalding_viper` [12], `dsk.turn_inside_out` [16], `dsk.leyline_of_resonance` [4]):** Reuse exact shared `summary` from existing `oracle_rulings/*.jsonl`; verify whether each reused `test` or `needs` applies to the card's setup (prefer card-specific witnesses where straightforward, keep existing shared witnesses/needs/out-of-scope where identical, e.g., `dsk.turn_inside_out` shares all 16 manifest dread dispositions with `dsk.manifest_dread` cards, `blb.manifold_mouse` shares Offspring dispositions with `blb.darkstar_augur`, `woe.*` Adventures share the 12 Adventure dispositions).
- **New rulings requiring direct Rust witnesses (27 rows across 10 cards):**
  - `lci.preacher_of_the_schism` (4): `7e595a7058a5`, `8e9e39d83324`, `c798e1276032`, `e03d58de8625` -> `cards::lci::preacher_of_the_schism_*`
  - `blb.hired_claw` (1): `ad8579d81ddf` -> `cards::blb::hired_claw_*`
  - `blb.emberheart_challenger` (3 new + 1 reused `dd16f53faa64`): `65e5bcb0c58a`, `87b1c5f8a9bb`, `e95f335ca261` -> `cards::blb::emberheart_challenger_*`
  - `blb.sunspine_lynx` (4): `1578dd9f4d27`, `8a1510f24e75`, `eabe39f220d7`, `ee42eb398a51` -> `cards::blb::sunspine_lynx_*`
  - `lci.inti_seneschal_of_the_sun` (2): `ca2714c00267`, `cbe627c1ff54` -> `cards::lci::inti_*`
  - `dsk.get_out` (1): `02d968c68667` -> `cards::dsk::get_out_*`
  - `woe.callous_sell_sword` (2 new): `bbbe51dd3391`, `cbb7abac16f6` -> `cards::woe::callous_sell_sword_*`
  - `dsk.leyline_of_resonance` (2 new): `5a00b6d74647`, `fd9f6a1c7d72` -> `cards::dsk::leyline_of_resonance_*`
  - `woe.scalding_viper` (1 new): `a99db7b1f640` -> `cards::woe::scalding_viper_*`
  - `dsk.razorkin_needlehead` (1): `51a7c1e5c377` -> `cards::dsk::razorkin_needlehead_*`
  - `lci.ojer_axonil_deepest_might` (6): `1acc2e0abe23`, `2b3f5f290cd4`, `5279a0bb6340`, `d5e0be0d498a`, `ea89c3004017`, `f4b455236883` -> `cards::lci::ojer_axonil_*`

## Stress shapes

For `card-perf` (`bench_states` across sizes `4, 8, 16` + non-mechanic `bench_steps`/`bench_search` check):

1. **Leyline of Resonance stack-copy fanout:**
   - **Cards:** `Leyline of Resonance` (`N` copies) + `N` creatures you control + single-target instant (`Giant Growth` / `Turn Inside Out`).
   - **Step:** Cast instant targeting one creature you control; resolve `N` `CopySpell` triggers with `MayChooseNew`.
   - **Growth axis:** `N` stack copies x `N` retarget candidates (`O(N^2)` total retarget offers across the sequence, `O(N)` per offer); verify `SpellTargetFilter::Matches { Only }` stays `O(targets)` per cast.
2. **Ojer Axonil damage-replacement ordering & turn damage log:**
   - **Cards:** `Ojer Axonil, Deepest Might` (plus non-legendary copies or `Mechanized Warfare` / `Solphim`) + `Temple of Power` + `N` red noncombat damage events (`Razorkin Needlehead` / `Hired Claw` / `Scalding Viper`).
   - **Step:** (a) Resolve `N` red noncombat pings to an opponent under `AtLeast` + another damage replacement; (b) priority checks while `Temple of Power` scans `TurnState::damage_dealt_this_turn` of length `N`.
   - **Growth axis:** `damage_dealt_this_turn` log length `N` per turn (must be strictly gated by `HistoryReads::DAMAGE_DEALT` so non-Ojer boards pay 0); replacement candidate list length when `AtLeast` disables duplicate folding.
3. **Valiant per-turn targeting history:**
   - **Cards:** `Emberheart Challenger` + `N` creatures targeted by spells/abilities in one turn.
   - **Step:** Target `N` creatures and project `Observation` / `PolicyInput`.
   - **Growth axis:** `TurnState::targeted_this_turn` length `N` (keep sorted for `O(log N)` binary search per permanent, strictly gated by `HistoryReads::TARGETED_THIS_TURN` so non-Valiant boards pay 0).
4. **Manifold Mouse combat triggers & Offspring board:**
   - **Cards:** `N` `Manifold Mouse` (original + Offspring tokens) + `N` other Mice.
   - **Step:** Beginning of combat triggers `N` targeted `ChooseOne` (double strike / trample) abilities.
   - **Growth axis:** `N` simultaneous triggers x `N` Mouse targets x 2 resolution choices (`O(N)` offers per trigger).
5. **Sunspine Lynx simultaneous nonbasic damage:**
   - **Cards:** `Sunspine Lynx` + `N` nonbasic lands per player.
   - **Step:** ETB resolves one simultaneous `DealDamage` batch with `BoundController::AffectedPlayer`.
   - **Growth axis:** `N` nonbasic lands per player scanned once per player (`O(N)`).
6. **Get Out multi-target bounce:**
   - **Cards:** `Get Out` + `N` owned creatures/enchantments.
   - **Step:** Cast mode 2 (`min: 1, max: 2` owned creatures/enchantments).
   - **Growth axis:** `N` candidates per sequential target pick (verify linear offer count, not `O(N^2)`).

## Progress
- Pass 1 (committed): Mechanism 1 `DamageTransform::AtLeast` engine + rules tests (cr_614_replacement.rs). Applicability takes `amount` (threaded through `damage_replacements`). Remaining for slice-1: Mechanism 2 (`damage_dealt_this_turn` + projection), Ojer card + tests in lci.rs. Then slices 2, 3, 4.
- Pass 2 (no code): surveyed Mechanism 2. Finding: `HistoryReads::DAMAGE_DEALT` (bit 2) is already the per-permanent `has_dealt_damage_this_turn` flag (coverage.rs maps it to `HasDealtDamageThisTurn`), so the plan's "gated by DAMAGE_DEALT" is wrong — append a new object bit (`DAMAGE_DEALT_LOG = 18` in `object_history_bits!`) and map it in `policy_input/coverage.rs` (OBJECT_MASK test fails otherwise). Record in `Game::commit_damage` (`flow/damage.rs:189`) after the player/object branches, with `source` snapshot taken there; `source: None` damage is never red-sourced. Touch points mirror `combat_hit_sources`: `flow/turn.rs` (field+clear ~1330), `state/hash.rs`, `conformance/differential.rs`, `flow/interchangeable.rs`, `agent/observation.rs` (~2002), `experience.rs`, `python/bindings.rs`, `policy_input/runtime_facts.rs`. Next pass: engine half first (bit, field, record, EffectValue + eval, rules test), commit; then projection + Ojer card.

- Pass 3 (committed): Mechanism 2 engine half. `DAMAGE_DEALT_LOG=18`, `TurnState::damage_dealt_this_turn: EcoVec<RecordedDamageDealt{controller,combat,amount,colors}>` (colors captured at damage time via spell_matches_predicate), `EffectValue::DamageDealtThisTurn{who,kind,color}` (simplified from plan's CardPredicate: color is the only filter Ojer needs), eval in flow/value.rs, hash, differential subsequence check, ability_description, policy-input player rows (`TextTerm::DamageDealtThisTurn`) + coverage map. Tests pass: differential damage_dealt_log, coverage, value witnesses. Remaining for slice-1: Observation/PlayerData `damage_dealt_this_turn` (+ coverage.rs ~295 field table, observation_json, experience.rs, python/bindings.rs), `manabot/semantic/text_observation.py`, Academy types.ts; then `lci.ojer_axonil_deepest_might` + witnesses in cards/tests/cards/lci.rs (eval of the value is only exercised there). Then slices 2-4. Deferred: observability.rs, test_effect_vocabulary.py.


## Pass 4
Projected `damage_dealt_this_turn: Vec<(combat, color bits, amount)>` into Observation/Experience/bindings/pyi/text_observation/types.ts/coverage/observability/public_api.json (committed). Not yet run: native rebuild + Python tests (test_text_observation, public_api, authored_match_parity). Next: Ojer card (re-read Temple of Power Oracle first) + witnesses.

- Pass 5 (committed): Temple of Power Oracle (Scryfall) = "dealt 4 or more NONCOMBAT damage this turn", {2}{R},{T}, sorcery timing — plan.md and Forge/XMage agree; lci research file was wrong. Authored `lci.ojer_axonil_deepest_might` (+ back face) in lci.json; 2 witnesses pass (floor 3->4 to opponent; Temple threshold 3 no / 3+3 yes). Remaining slice-1: witnesses for own-face/opponent-source/creature untouched, combat excluded, prevented damage, LKI source (ruling ea89c3004017), sum across sources (d5e0be0d498a), dies->returns tapped transformed, CR 616.1 ordering with Add/Double, Oracle rulings jsonl entries for the 6 rulings. Then deferred checks (native rebuild, test_text_observation, public API, authored_match_parity, effect_vocabulary). Slices 2-4 follow.
- Pass 6 (committed 2f68e515ab): slice-1 closed. 8 new Ojer/Temple witnesses in lci.rs (own face/foreign source/creature, combat excluded, prevented via Pyroclasm on pro-red Ogre, LKI via Viashino Pyromancer, sum via 2 Shocks, dies->tapped transformed, Clone copy stays dead, CR 616.1 order vs Torbran 14/15). Rulings in oracle_rulings/lci.jsonl: 4 tested, `1acc2e0abe23` (needs chandras-pyrohelix) and `5279a0bb6340` (needs a power-reduction card) classified `needs`. Checks passed: native rebuild, test_text_observation + public_api (236), test_pinned_pilot + test_admission, conformance/authored_match_parity (RUL5_PARITY_OK). `tests/model/test_effect_vocabulary.py` does not exist (stale ref in scripts/verify_plan.py:612) — skip. `coverage.py report --batch` fails by design until printings are refreshed (needs Scryfall default-cards bulk; network works) and slices 2-4 are built; run refresh_printings + rulings census once at final handoff. Next: slice 2 (Valiant `first_this_turn` on BecomesTargeted: Emberheart Challenger) then 3, 4.

## Pass 7 (slice 2) — done in this commit
- Valiant mechanism + Emberheart Challenger built; 7 witnesses in `blb.rs` `emberheart_challenger` (first/second own targeting, later turn, opponent targeting neither triggers nor counts, resolves before the spell, stolen-then-targeted, Redirect retarget, per-seat observation).
- Not reproducible with current catalog/harness (no seat-1 abilities that target, no blink with clean ObjectId, Roaming Throne naming needs choice): XMage "opponent ability then own", "previous controller then steal", "blink new ObjectId", Roaming Throne doubler. Left for final-handoff if a fixture appears.
- Rulings `65e5bcb0c58a 87b1c5f8a9bb e95f335ca261 dd16f53faa64` not yet in `oracle_rulings/blb.jsonl`; write them after printings refresh (tests: retarget → `a_retargeted_spell_triggers_valiant`, resolves-before → `valiant_resolves_before_the_spell_that_targeted`).
- TS vitest for badges not run (no node_modules here).
- Next: slice 3 (AffectedPlayer binding + Rev counter), then slice 4, then final handoff.

## Pass 8 (slice 3) — committed e175154980
- `BoundController::AffectedPlayer` (+ `GameValueEnv.affected_player`, per-recipient `DealDamage` amount for `Players` recipients) and `CounterKind::Rev` (appended). Authored `blb.sunspine_lynx` (statics via `PlayerHas` CantGainLife + `DamageCantBePrevented(Any)`) and `dsk.chainsaw`. Catalog test (57) and observability (114) and 5 card witnesses pass; definitions.rs value-slot walker taught `AtLeast` (fixes slice-1 Ojer) and Players-recipient damage amounts.
- Not yet run: engine lib tests (`record_vocabulary`, `policy_input`, `ability_description`, `size_of`) — the run was started but not confirmed; rerun first next pass. Also unrun: native rebuild + test_pinned_pilot/public_api (CounterKind::Rev / BoundController variants may need token_renames or public_api.json updates).
- Missing witnesses: Chainsaw equip +X/+0 (needs equip helper), Lynx life-gain block (use a lifegain card), rulings `ee42eb398a51 8a1510f24e75 eabe39f220d7 1578dd9f4d27`, Chainsaw/Lynx rulings rows after printings refresh.
- Next: verify lib tests + Python checks, add equip/lifegain witnesses, then slice 4 (14 composing cards).

## Pass 9 (slice 3 close) — committed
- Native rebuild, test_admission, test_pinned_pilot (5) and `public_api.py check` pass: no token_renames/public_api drift from `CounterKind::Rev` / `BoundController::AffectedPlayer`.
- Added Chainsaw equip +X/+0 witness and Lynx life-gain-block witness (7 slice-3 tests pass). Nextest cold build under host contention took ~25 min; budget for it.
- Remaining Lynx/Chainsaw ruling witnesses (`ee42eb398a51 8a1510f24e75 eabe39f220d7 1578dd9f4d27`) + rows: do at final handoff after printings refresh.
- Next: slice 4 (14 composing cards); split into two passes (lci/blb: Preacher, Rockface, Hired Claw, Manifold Mouse, Inti; woe/dsk/otj: rest).

- Pass 10 (slice 4a): lci/blb half built — Preacher, Inti, Hired Claw, Manifold Mouse, Rockface Village with directed tests (lci.rs, blb.rs), catalog+scryfall tests green. Findings: five_color_setup is pool-funded (pool empties between steps; set_player_mana_pool before checking activations); Hired Claw trigger is per source (two Claws ping twice, so use another Lizard for the batch witness); simultaneous triggers prompt OrderTriggers; warm builds take ~4s. Next: slice 4b (woe/dsk/otj: Hearth Elemental, Callous Sell-Sword, Scalding Viper, Get Out, Eddymurk Crab, Turn Inside Out, Leyline of Resonance, Razorkin Needlehead, Lavaspur Boots).
- Pass 11 (slice 4b, committed): authored Hearth Elemental, Callous Sell-Sword, Scalding Viper, Get Out, Turn Inside Out, Leyline of Resonance, Razorkin Needlehead, Eddymurk Crab, Lavaspur Boots from existing vocabulary only (no engine changes). 14 witnesses pass. Not covered: Scalding Viper X-spell ruling a99db7b1f640 (needs X-choice driver), Leyline multi-target/new-target subset ruling 5a00b6d74647 + copy-not-cast fd9f6a1c7d72, Get Out opponent-controlled owned permanent 02d968c68667, Razorkin non-draw ruling 51a7c1e5c377, Lavaspur ward payment, Turn Inside Out leave-without-dying. Next: final handoff (printings/fixture refresh, coverage.py report --batch, rulings census rows incl. 4a + Lynx/Chainsaw/Emberheart, judge QA census, handoff checks); optionally strengthen uncovered witnesses first. Scryfall JSON for 4b at .lf/scratch/slice4b_scryfall.json.

## Review targets

Pass 1, pass 2, and pass 3 targets are all met. Commit `5fbf3a1564` adds the Ojer/Temple black-damage and turn-rollover `Observation` witness (`lci.rs`), the Emberheart Challenger stolen/stripped/activated-ability Valiant witnesses (`blb.rs`), and the Brigid's Command single-creature Leyline witness (`ecl.rs`). All cross-consumer handoff checks pass on `5fbf3a1564`:
- `coverage.py report --batch .lf/scratch/batch.tsv`: 19/19 Ready, 0 Blocked, 0 Problems.
- `rulings_census.py --set lci --set blb --set woe --set dsk --set otj --set hob`: 1195 tested, 0 ignored, 38 needs (0 card-specific needs in this batch), 33 out-of-scope; 0 missing, 0 stale.
- `judge_qa_census.py check`: 0 missing, 0 stale (56 in-scope mined).
- `public_api.py check`: matches `tests/public_api.json`.
- Python pytest (Scryfall, coverage audit, admission, pinned pilot, text observation): 299 passed.
- Rust handoff & card suites: `conformance_tests` (6/6), `oracle_rulings` (1/1), `mechanic_rulings` (2/2), `cr_citations` (3/3), `printings::` (4/4), `catalog` (57/57), `state_edit` (26/26), `observability` + all 18 batch card test suites (171/171), and engine lib tests (`record_vocabulary`, `policy_input`, `ability_description`, `size_of`, `damage_dealt`, `proposed_event`, `interchangeable`, `differential`) all pass.

## Compress handoff (08e8e9f9f1)

- Preserved the ordered damage log and exact targeting pairs. The damage log uses the effective source colors already used for protection. Observation and policy projection share TurnState::damage_totals. Fixed amounts are evaluated once per damage batch per source. Academy shows damage in the existing player status list.
- Preserved Temple of Power's activated ability indices. Ojer's recipient now specifies only the opponent. No printing identity, Scryfall text or ledger row changed, so the existing printing and snapshot refresh remains current.
- Expanded existing scenarios for Ojer's black damage and grouped totals, Leyline copies and prowess, Valiant after targeted and untargeted theft in the same turn, opposing Ballista targeting first, Hired Claw with enough mana for another activation, both Manifold Mouse choices, and Inti's next main phase.
- Rebuilt the native extension with scripts/build_managym_extension.py. All checks below passed on this tree.
- Rust nextest ci under the host lock (2 jobs, 2 test threads): 40 engine tests including state_edit, differential, damage, history and policy coverage. 124 card tests including printings::, catalog and focused cases in a_c, d_g, h_l, n_r, s_z. 15 conformance_tests and rules_tests including oracle_rulings, mechanic_rulings, cr_citations and damage floor/replacement. Existing unused import warnings in nec.rs and one.rs.
- coverage.py report --batch .lf/scratch/batch.tsv: all 19 printed, eligible and ready, 0 blocked, no problems. rulings_census.py for lci blb woe dsk otj hob: 1195 tested, 38 needs, 33 out of scope, 0 ignored, 0 missing and 0 stale. judge_qa_census.py check: 56 in scope, 0 missing and 0 stale.
- Pytest test_check_scryfall.py, test_card_coverage_audit.py and test_input_readings.py: 85 passed. test_text_observation.py -k "label or every_observed_field": 20 passed.
- Academy npm ci, svelte-kit sync, npm test -- --maxWorkers=2 --minWorkers=1 src/lib/board/Plate.svelte.test.ts src/lib/board/badges.test.ts: 47 passed. git diff --cached --check passed before commit.

## Deferred findings

- `managym/src/agent/ability_description.rs`: `replacement_description` falls through to `"has ModifyDamage"` for `DamageTransform::AtLeast` (and `Add`); replacement choice prompts in `proposed_event.rs` already read cleanly.

## Card-perf on engine 08e8e9f9f1 — optimize

### Curated games without the batch

Before sync, 776c884c9a was both the lf workspace base and merge base with origin/main. Built the base from a temporary archive of managym and content. Same Apple Silicon Mac, two Cargo jobs, locked workspace defaults on both sides, no benchmark feature. Ran each release binary directly under `/usr/bin/time -l` in base / head / head / base order. Per-revision pairs below are in run order. Retired instructions include startup and warmup. Use CI Engine Budget for paired Linux time.

| Workload | Base instructions | Head instructions | Mean change | Base then head wall metrics |
|---|---:|---:|---:|---|
| bench_steps | 25,873,143,668 / 25,903,354,747 | 25,955,212,830 / 25,978,418,415 | +0.303% | 55,512 / 51,175.5 vs 52,864 / 62,411.9 steps/s |
| bench_search | 311,201,243,927 / 311,351,818,603 | 311,458,574,783 / 311,502,645,030 | +0.066% | 26.620 / 26.407 vs 31.897 / 26.508 s total, 0.638 / 0.624 vs 0.667 / 0.611 s worst |

All four runs reproduced managym/perf/baseline.json. Steps 119,452 over 512 games, zero capped, digest 143573614047661880. Search seeds 1/2/3 produced 315857608085864485 / 4742163620004439216 / 17561986124750677614. All 40 action counts per seed, full BLAKE3 score hashes and 6,400 / 6,912 / 6,464 simulations matched, zero caps. The slower first head search was not repeated in reverse order.

### Stress shapes

`cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- leyline-retarget ojer-history ojer-order tyrant-doublers valiant-history manifold-combat sunspine-entry get-out-targets --sizes 4,8,16`. Same run with `--allocations` for separate allocation traffic. Both digests 319e095510e3eaa30984ba70cb9434d11c69922dd5a26ac41516004f08922cf7. 543 rows each. `uv run --no-project --python 3.13 python scripts/stress_states.py --suites staples` passed 8/8. Times below are medians in microseconds per operation. Every triple is N=4/8/16. Search uses four worlds with a four-step horizon per action, so the number of legal actions matters.

| Board and operation | µs | Work |
|---|---|---|
| leyline-retarget, original target / retarget | 10.83/12.96/18.33 and 10.83/11.79/17.33 | 4/8/16 triggers at cast. All N copies offered N-1 changes plus keep. One board rebuild per retarget |
| ojer-history, final ping / order / Temple actions | 12.62/12.71/12.96 and 8.29/7.62/8.42 and 0.50/0.50/0.50 | 2 choices with Torbran on each ping, 4/8/16 logged events, transform offered at priority |
| ojer-order, show choices / choose floor | 12.67/26.08/29.04 and 9.17/17.25/43.63 | 5/9/17 choices with 4/8/16 identical doublers. Search 348/852/3420 µs |
| tyrant-doublers, resolve automatically | 9.75/16.88/43.12 | Same ping and doublers without Ojer, no ordering prompt |
| valiant-history, observe / next equip | 3.25/3.96/5.63 and 5.08/6.08/8.04 | Lavaspur Boots on 4/8/16 distinct targets including Emberheart, 3 priority actions. Observe before equipping 2.04/2.75/4.00 |
| manifold-combat, target / keyword | 10.33/14.54/26.13 and 12.17/16.58/25.96 | Paid offspring. Each of N triggers has 8/16/32 targets, 2 modes, one board rebuild at keyword choice |
| sunspine-entry, enter / resolve trigger | 14.79/18.04/25.42 and 11.42/17.17/22.83 | One trigger, both seats lost 4/8/16, zero board rebuilds on damage |
| get-out-targets, first / second pick | 4.42/5.63/7.33 and 7.96/8.25/16.92 | N first targets, N-1 remaining plus stop. No pair enumeration |

Leyline and Mouse expose quadratic total options across N decisions by rule. The individual decisions stay within linear growth. Leyline's Only matcher checks one subject then equality across the submitted targets. Search at retarget took 490/1389/3834 µs for 16/32/64 simulations, Mouse targeting 223/552/1698 µs for 32/64/128. Every rollout starts from a distinct choice. Keep all these choices.

### Card-perf controls

**Excluded shared cost.** In tyrant-doublers, step:resolve allocation bytes on base were 32,219/88,763/310,907 vs 32,259/88,835/311,043 on head. Ran the control alone in the base archive with only the two assertions referring to new history fields omitted from the cohort. Identical control digest b7cfeb8daf885a9ab913f77f9be2eea96f8a300f1bb21fd37e6c1bdec7780ffd. Recollecting candidates inside member_question on every automatic application predates this batch. Filed engine-performance Work 75ff04 under engine for that forced chain. Saved and verified locally, Linear sync pending after mini timed out. Existing b9f979 covers wide replacement search in general.

The separate Python-enabled Rust policy-viewers layer projected both seats at all sizes. Built with features benchmark,python and macOS dynamic lookup. Valiant before equip took 13.67/17.54/25.88 µs and after N targets 18.33/22.88/32.42 µs. Temple after N pings took 15.08/14.92/20.75 µs. Raw release results, allocation rows, policy rows, the automatic control pair and stress runner summary are in .lf/scratch/card-perf/.

Benchmark-only commit ea948e2625. Final release replay matched the recorded digest and the stress runner passed 8/8 again. Focused debug nextest ci passed 3/3 (suite registry, unique names and staples checkpoints at all default sizes). rustfmt and git diff --cached --check passed. No engine edits.

## Engine measurement after sync at 2fd3073dc9

The earlier card-perf comparison remains the pre-sync control. Sync brought in engine and catalog changes, so the current pair is Work base and merge base `b9700ccbfd` against `2fd3073dc9`. Use this head for comparisons before and after each optimization. No engine code changed in this step.

Both releases used the same Apple Silicon Mac, Rust 1.98.1, `CARGO_BUILD_JOBS=2`, the native build lock and `cargo build --locked --release --manifest-path managym/Cargo.toml --example bench_steps --example bench_search` at workspace defaults. Base used a temporary `git archive` of managym and content. Ran the binaries serially under `/usr/bin/time -l` in base/head/head/base order. Retired instructions include startup and warmup. Other builds were active on this host. Wall times varied enough that the small differences in work cannot establish a wall-time win.

| Workload | Base instructions | Head instructions | Mean change | Base then head wall metrics |
|---|---:|---:|---:|---|
| bench_steps | 25,889,253,602 / 25,857,553,679 | 25,981,854,983 / 25,953,337,978 | +0.364% | 57,676.7 / 64,104.1 vs 64,278.1 / 61,623.8 steps/s |
| bench_search | 311,396,659,534 / 311,432,488,366 | 311,379,653,028 / 311,350,868,241 | −0.016% | 25.283 / 30.409 vs 25.228 / 25.035 s total, 0.591 / 0.750 vs 0.625 / 0.605 s worst |

Both pairs and the separate head profiles reproduced the behavior in `managym/perf/baseline.json`. All 512 games finished, 119,452 steps, digest 143573614047661880. Search digests by seed were 315857608085864485, 4742163620004439216 and 17561986124750677614. The full score BLAKE3 hashes, 40 action counts per seed, 6,400 / 6,912 / 6,464 simulations and zero cap hits match the archived card-perf base.

### Where release time went

Separate 1 ms macOS sample runs, excluded from the timed pairs. Counts are inclusive, overlap and are estimates. See `.lf/scratch/engine-measure/` for raw profiles, `summarize.py`, paired output and `check.py`.

- Steps had 710/1,509 samples in observation construction (`try_build`), 163 in `permanent_data`, 33 in `player_data` and 3 in the new `damage_totals` collection path. Search had 7,515/7,546 in `action_playout`, 2,291 in `priority_actions`, 705 in `evaluate_board`, 465 in `payment_sources`, only 2 in `try_build` and none in `damage_totals`. The 10 s search window covers early decisions. No evidence of an additional layer rebuild or payment search caused by these cards.
- To amplify observation cost separately, `view.rs` adds one `observation_for_player` per seat after each step of the same 512 games and the ordinary extra warmup game. Both releases retained the step count and digest. Base/head/head/base totals were 53,792,466,860 / 54,055,868,449 / 54,030,399,835 / 53,773,923,376 instructions. The mean branch difference grew from 94.2 million to 259.9 million instructions with the extra views. This includes all projection, destruction and startup costs. In the separate head profile 10/2,547 samples passed through `damage_totals` or its iterator collection. The low sample counts locate avoidable work but give a poor estimate of the potential gain.
- Release disassembly (`xcrun llvm-objdump --disassemble --demangle` on head `bench_steps`) shows `player_data` calling both `damage_totals` and `Vec::from_iter` unconditionally at 0x100620248 and 0x100620254. An empty map has no heap allocation. In `permanent_data` one length check at 0x1006236ac branches to two zero stores at 0x100623768, skipping both targeting searches. Leave those reads alone. Policy input already gates the damage read by pool.

### Constructed boards and attribution

Reused card-perf's eight states in the same order with `cargo run --locked --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- leyline-retarget ojer-history ojer-order tyrant-doublers valiant-history manifold-combat sunspine-entry get-out-targets --sizes 4,8,16`, then the binary with `--allocations`. Both runs matched the archived 543 work rows and digest `319e095510e3eaa30984ba70cb9434d11c69922dd5a26ac41516004f08922cf7`. Triples are sizes 4/8/16. Allocation traffic is bytes per operation, separate from the median timings.

| State and operation | µs | Allocated bytes |
|---|---:|---:|
| Leyline retarget choice | 49.67 / 16.04 / 19.96 | 37,086 / 57,837 / 99,751 |
| Temple priority actions after N pings | 0.58 / 0.62 / 0.62 | 232 / 232 / 232 |
| Ojer ordering observation | 10.92 / 14.62 / 25.79 | 24,414 / 34,690 / 55,242 |
| Ojer order search | 363 / 913 / 3,775 | 1,093,188 / 4,077,431 / 23,075,142 |
| Ojer floor first, finish doubles | 11.04 / 18.33 / 50.21 | 30,859 / 87,755 / 310,603 |
| Tyrants alone, finish doubles | 11.00 / 18.67 / 46.21 | 32,323 / 88,899 / 311,107 |
| Valiant observe after N targets | 3.50 / 3.75 / 5.00 | 9,712 / 14,051 / 23,044 |
| Mouse choose target | 13.04 / 17.29 / 26.29 | 37,874 / 60,272 / 101,484 |
| Sunspine resolve damage | 12.75 / 16.67 / 25.67 | 27,960 / 43,232 / 73,776 |
| Get Out second target | 8.92 / 8.67 / 10.00 | 18,067 / 22,574 / 31,832 |

Leyline's small timing cell was noisy. Work stayed at one board rebuild per retarget, with all N choices for each copy. Mouse kept 2N targets per trigger, Sunspine had zero rebuilds on damage, Get Out kept the stop action. No new repeated layer work surfaced.

Two scratch probes linked against the same uninstrumented release library as the curated examples (`rustc -O`, workspace fixtures and mimalloc). They reconstruct the Ojer order checkpoint at 1 damage and 1,000,000 life per seat. Their root state digests match each other at every size. Instruction totals include setup. Profiles are separate runs at N=16.

- **Search.** `order.rs` ran 128 seeds starting at 23 with `flat_mc_scores(4, 1, seed, 4)`. 0.875 / 2.014 / 8.347 billion instructions, 20 / 36 / 68 simulations per seed, all reaching the short horizon. Capped scores alone cannot validate the outcomes. Of 2,232 samples, 1,232 included `collect_replacements`, 483 included a memory move within playout collection, and only 17 involved bound values. Of the 1,231 collection samples under `action_playout`, 1,050 were in subsequent random steps. This combines wide search with the forced chain already measured without Ojer. Keep those general costs with engine-performance Work `b9f979` and `75ff04` respectively. No change to automatic application, source matching or the search loop here. In particular, deleting the floor's pool veto in `fold_duplicate_candidates` would remove offered identities, change action-indexed random streams and alter the digest. Keep every source distinct.
- **Next observed choice.** `next.rs` forks each first doubling separately and steps once, stopping at 2 damage while the floor still applies. Each of N first doubles must expose N next choices. Across 1,024 sweeps the full process retired 1.213 / 3.017 / 9.427 billion instructions, with 13.16 / 18.61 / 29.42 µs per fork and step. Of 1,497 samples, 1,051 were in observation construction, 726 in `project_decision`, 652 in replacement serialization and 108 in replacement collection. The saved `ojer-recipes.jsonl.gz` shows 219 / 383 / 711 execution tokens in the initial order frame. Each Tyrant has the same 36 effect tokens after its option and source fields. At 16, the next prompt repeats that payload 15 times. This is a cost of projecting the new mixed prompt across the N branches. Search playouts skip this projection.

### Engine implementation plan

Take one slice at a time. Keep every legal action in order, every observation and source join, recorded histories, `skip_trivial`, debug assertions and all behavior digests. No new schema, state cache or benchmark baseline. Remeasure against the unmodified head above for each slice, including both curated release workloads and the eight-state digest. Revert a miss or any behavioral shift.

1. Done `fba5d21f61` — encode adjacent equal replacement effects once. Debug nextest 14/14. Against 2fd3073dc9 the next prompt at N=4/8/16 used 10.28/25.11/37.83% fewer instructions, order/observe took 8.17/9.29/12.25 µs with +992 bytes of temporary allocation per repeated run and unchanged distinct-effect control bytes. Matched all 9 saved Ojer captures, both probe digests at all sizes, all 543 work rows and digest, and curated steps/search counts, digests and full scores (25,986,812,896 / 311,394,614,548 instructions). Evidence in `.lf/scratch/engine-prompt/`.
2. Done `0e6f0042b4` — bypass grouping for empty damage logs. Debug nextest 7/7. Against 2fd3073dc9, extra-view instructions fell 0.1532% (53,956,124,695 / 53,964,501,738, both below both controls). Steps −0.0844% within the earlier spread, search +0.0199% on one run. No overall throughput claim. Matched steps and search digests, scores, counts, cap hits, 9 complete Ojer captures and all 543 work rows and digest. Ojer and Valiant history observation allocations unchanged. Evidence in `.lf/scratch/engine-empty/`.

For the probes, rebuild the ordinary release examples **before** linking, since the feature build replaces `libmanagym.rlib`. From the repo root set `deps=$PWD/managym/target/release/deps` and compile `next.rs` or `order.rs` with `/usr/bin/lockf -k /tmp/manabot-native-build.lock rustc -O --edition=2021 -L dependency="$deps" --extern managym="$deps/libmanagym.rlib" .lf/scratch/engine-measure/next.rs -o <temporary-binary>`. Run under `/usr/bin/time -l` with arguments `N 1024` for next or `N 128` for order. For `view.rs` add the release `--extern rand` and `--extern rand_chacha` arguments from `view.sh`. Save new results separately.

### Engine performance review (`0e6f0042b4`) — advance

Independent verification on the same Apple Silicon Mac, uninstrumented release workspace defaults (`CARGO_BUILD_JOBS=2`, `RAYON_NUM_THREADS=2`), raw artifacts in `.lf/scratch/engine-review/`.

- **What held (curated & probes, matching digests):**
  - `bench_steps` (2 runs): `25,953,567,130` / `25,921,264,535` retired instructions (mean `25.937B`, `62,644.5` / `61,774.4` steps/s) — **−0.116%** vs pre-opt `2fd3073dc9` (`25.968B`) and **+0.247%** vs base `b9700ccbfd` (`25.873B`). Exact baseline match: 512 games, 119,452 steps, 0 capped, digest `143573614047661880`.
  - `view` (2 runs, 3x observations): `53,960,529,917` / `53,930,522,312` retired instructions (mean `53.946B`) — **−0.181%** vs `2fd3073dc9` (`54.043B`) and **+0.302%** vs `b9700ccbfd` (`53.783B`). Disassembly of `Observation::player_data` confirms a single `cbz` at `0x10072028c` bypasses both `damage_totals` and `Vec::from_iter` on empty logs; fresh `view.sample` (2,947 samples) shows **0** samples in `damage_totals` (down from 10/2,547) and **0** in `targeted_by`.
  - `bench_search` (2 runs): `311,412,012,319` / `311,486,875,137` retired instructions (mean `311.449B`, **+0.011%** vs base `311.415B` — flat within run-to-run spread; wall `25.947s / 0.614s` and contended `40.959s / 1.274s`). Exact match on all 3 seeds, digests, action counts, simulations, cap hits, and BLAKE3 score hashes.
  - `next.rs` (`N = 4 / 8 / 16`, 1,024 sweeps): `1,087,886,006` / `2,256,330,882` / `5,864,872,550` retired instructions (**−10.29% / −25.21% / −37.79%** vs `2fd3073dc9`), exact digest match at every size. Fresh `next.sample` (1,215 samples) confirms `ReplacementEffect::Serialize` dropped from **43.6%** (`652/1,497`) to **10.7%** (`130/1,215`: only Ojer's single `AtLeast` effect at 91 samples and one shared `Twinflame Tyrant` `Double` via `rules_tokens` at 41 samples).
- **Semantic & debug invariants:** 111/111 debug `cargo nextest` tests (`effect_execution`, `differential`, `record_vocabulary`, `cr_614`, batch card suites), 5/5 `temple_of_power` tests (incl. `temple_of_power_ignores_combat_damage`), 2/2 `policy_input::coverage` tests, and all compile-time `size_of` ceilings pass. All 543 `bench_states` work rows (`319e095510e3eaa30984ba70cb9434d11c69922dd5a26ac41516004f08922cf7`) and all 9 complete `ojer-recipes.jsonl` captures match unchanged.
- **Superlinear `bench_states` cells accounted for:** `ojer-order/order/step:choice` (10.07x alloc), `ojer-order/order/vector` (8.57x), and `ojer-order/order/search` (21.11x alloc, 10.19x time) mirror the non-Ojer control `tyrant-doublers/resolution/step:resolve` (9.62x alloc) and trace to pre-existing forced-chain candidate re-collection (`75ff04`) and wide replacement search (`b9f979`). `leyline-retarget/retarget/search` (7.47x time, 6.29x alloc) and `manifold-combat/target/search` (7.46x time, 8.98x alloc) reflect `O(N)` distinct choices x 4 simulations on `O(N)` boards while per-decision `step:choice`/`observe` stay linear (`1.70x–2.69x`).
- **Ruled out (no worthwhile batch headroom remaining):**
  - Remaining `+0.247%` `bench_steps` (`+64M`) / `+0.302%` `view` (`+162M`) vs `b9700ccbfd` decomposes into ~`15M` catalog startup (18 added cards) + ~`49M` per 1x observation pass (~`411` instructions/obs = `+0.19%` per step) from the required public-API `PlayerData.damage_dealt_this_turn: Vec<...>` and `PermanentData` targeting booleans (`tests/public_api.json` locks the field types; boxing or dropping them breaks the contract).
  - Eliminating the `+992` B temporary `Vec` in `OrderReplacement` via `extend_from_within` is negligible (`rules_tokens` is 3.4% of `next.sample`, dominated by `TokenWriter`'s global `TokenPath` hash map).
  - Deduplicating identical doublers in `fold_duplicate_candidates` under `AtLeast` violates CR 616.1 source-distinct choices and shifts digests/rollout streams.
  - Pre-existing global hotspots (`member_question` forced chains `75ff04`, wide replacement search `b9f979`, `TokenWriter` `TokenPath` SipHash, `Observation::permanent_data`) remain outside this card batch; CI `Engine Budget` provides paired Linux wall-time verification.
