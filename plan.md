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

1. **Close cache & mana-profile invalidation gaps on new AST variants:**
   - `managym/src/flow/layers.rs` (`ReadSet::value`): add `EffectValue::DamageDealtThisTurn { .. } => self.state.history.include(HistoryReads::DAMAGE_DEALT_LOG)` alongside `TurnHistory`/`AttackedThisTurn`, with a directed unit test confirming layer-cache invalidation when damage is logged.
   - `managym/src/flow/mana/profile.rs` (`BoardArithmeticProfile::of`): match `DamageTransform::Add(value) | DamageTransform::AtLeast(value)` so mana profiling tracks values read by a damage floor.
   - `managym/src/flow/proposed_event.rs` (`damage_replacement_candidates` / `damage_transform_applies`): pass `controller: PlayerId` into `damage_transform_applies` instead of re-reading `self.source_controller(replacement_source)` so continuous `Modification::Replacement` floors match `apply_damage_transform`.
2. **Render `damage_dealt_this_turn` in Academy UI:**
   - Display non-empty `player.damage_dealt_this_turn` on `academy/ui/src/lib/board/Plate.svelte` (including its accessible plate label, matching `text_observation.py` wording) so Temple of Power's 4-damage threshold is visible to human players, and add a Vitest assertion in `academy/ui/src/lib/board/Plate.svelte.test.ts`.
3. **Convert 7 false `needs` ruling rows to `status: "tested"` with direct Rust witnesses (all required mechanics and cards are already admitted):**
   - `lci.ojer_axonil_deepest_might` `1acc2e0abe23`: divide `Twin Bolt` (`dtk.twin_bolt`) 1 to opponent + 1 to creature -> opponent takes 4, creature takes 1.
   - `lci.ojer_axonil_deepest_might` `5279a0bb6340`: shrink Ojer Axonil with `Moment of Craving` (`-2/-2`) before `Lightning Bolt` -> opponent takes 3 (no replacement).
   - `blb.emberheart_challenger` `87b1c5f8a9bb`: copy a spell you control onto `Emberheart Challenger` via `CopySpell { targets: MayChooseNew }` (e.g., `Leyline of Resonance`) -> triggers Valiant when untargeted this turn, does not re-trigger on a second targeting.
   - `dsk.leyline_of_resonance` `5a00b6d74647`: verify Leyline's copy allows keeping the original target or choosing a new legal target, and verify CR 115.9c (a two-target spell targeting two *different* creatures you control does NOT trigger Leyline, while targeting the same creature twice DOES).
   - `woe.scalding_viper` `a99db7b1f640`: opponent casts `Rolling Thunder` (`tmp.rolling_thunder`, `{X}{R}{R}`) with X=1 (MV 3, triggers 1 damage) vs. X=2 (MV 4, does not trigger).
   - `blb.sunspine_lynx` `8a1510f24e75`: cast `Providence` (`emn.providence`, `SetLifeTotal(26)`) under `Sunspine Lynx` at 20 life -> stays 20 (and at 28 life -> drops to 26).
   - `blb.sunspine_lynx` `1578dd9f4d27`: verify non-prevention damage replacement `Ancient Adamantoise` (`fin.ancient_adamantoise`, `RedirectToSource`) still redirects damage under `Sunspine Lynx`.
4. **Add missing XMage/Forge/plan edge-case witnesses:**
   - **Ojer Axonil (`lci.rs`, XMage `OjerAxonilDeepestMightTest`):** `Giant Growth` (4 -> 7) lifts a 5-damage red noncombat spell (e.g., `Rolling Thunder` X=5) to 7; non-red noncombat damage is neither floored nor counted by `Temple of Power` and the log clears on turn rollover; `Observation::for_player` / `PolicyInput` witness for `damage_dealt_this_turn`.
   - **Emberheart Challenger (`blb.rs`, XMage `ValiantTest`):** (a) previous controller targets (triggers), opponent steals (`Act of Treason`) and targets -> triggers for new controller; (b) blink with `Ephemerate` (`mh1.ephemerate`) -> new object triggers again (CR 400.7); (c) targeted while abilities stripped by `Witness Protection` (`snc.witness_protection`) still counts after Aura is removed (proves CR 603.2 event history vs. `OnceEachTurn`); (d) opponent targeting activated ability followed by own spell triggers Valiant.
   - **Lavaspur Boots (`otj.rs`):** opponent targets equipped creature with a spell -> Ward `{1}` triggers and counters unless `{1}` is paid (replace debug-string check).
   - **Rockface Village (`blb.rs`):** assert restricted `{R}` cannot pay for an activated ability (including its own `{R}, {T}` activation, matching the test comment).

## Deferred findings

- `managym/src/agent/ability_description.rs`: `replacement_description` falls through to `"has ModifyDamage"` for `DamageTransform::AtLeast` (and `Add`); replacement choice prompts in `proposed_event.rs` already read cleanly.
- `managym/src/flow/damage.rs` (`record_damage_dealt_by`): builds 5 `CardPredicate` values per damage event when `DAMAGE_DEALT_LOG` is active; reading effective `Colors` directly would avoid those allocations on Ojer stress boards.
- `managym/cards/data/lci.json`: `Ojer Axonil`'s `ModifyDamage` recipient has a redundant `"whose": {"controlled_by": "Opponent"}` with `"permanents": None`, and `Temple of Power` authors unconditional `{T}: Add {R}` in `activated_abilities` rather than `mana_abilities`.
- `managym/cards/tests/cards/dsk.rs`: `leyline_of_resonance_copies_only_single_creature_spells_you_control` (ruling `fd9f6a1c7d72`) could additionally assert a cast-triggered ability like Prowess does not trigger on the copy.
- `academy/ui`: `node_modules` is absent in this worktree, so Vitest for `badges.test.ts` and `Plate.svelte.test.ts` runs in CI (or after `npm ci`).
