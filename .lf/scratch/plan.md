# Crucible 3 — Layers, Combat, and Trigger History (51 Cards)

**Task:** `3b9533` (`3b95334f-4bf5-8a4e-8343-73f46c667700`)  
**Base:** `2b1b662959d6d7e415afa111813345e335499054` (0.4.0 patch-clean; preserve 0.4.x compatibility; do not break `scripts/pinned_pilot.py`, public API, or `scripts/engine_budget.py`)  
**Host & build discipline:** `mini-heart.local` (16 GiB RAM, 335 GiB free disk, `/opt/homebrew/bin/sccache` 0.21.0 at 10 GiB cache). Queue every Rust build or test and every extension rebuild separately with `/usr/bin/lockf -k /tmp/manabot-cube-native.lock env CARGO_BUILD_JOBS=1` followed by the command, e.g. `cargo test ... -- --test-threads 2` or `uv run python scripts/build_managym_extension.py`. Wait in the foreground on the blocking lock without polling. Sibling builds are normal. Keep tests bounded and release the lock between commands. Use `uv run` for every Python command and `uv run --no-project python` for standalone checks.  
**Scope:** Exact 51 missing Crucible identities from `.lf/wave/coverage/targets/crucible.tsv` (confirmed 51/51 missing in `uv run --no-project python scripts/cards/coverage.py report --set crucible --missing --catalog-json .lf/scratch/catalog_snapshot.json`; Crucible total missing = 102, cleanly partitioned with Crucible 4's 51 cards). Plus 8 new tokens in `managym/cards/data/tokens.json` and 1 new set file `managym/cards/data/40k.json` (`tests/cards/40k.rs` mounted as `mod _40k;` in `managym/cards/tests/a_c.rs`). Crucible is a Cube target, so Limited booster/trophy closure does not apply.

---

## Landing direction

Land after review and required checks pass. This supersedes the brief's hold. Resolve review findings, fix failing checks, resync when needed and verify the final revision before landing. Keep all 51 assigned identities, the CR, correctness, composability, policy, verification and performance gates, and the shared native build lock.

## Review targets

First reproduce the bound-seat bug with a failing regression. Vary the bound seat while holding the board fixed and verify both the chosen and unchosen cases. Fix rules and policy visibility before Academy presentation. Keep all 51 cards and patch compatibility. Repeat full review after the three targets below, then run performance, QA and landing gates.

Decision pass 5 (`e1a9ecce9`) returned `iterate` (`.lf/scratch/concept-review.html`). Pass 4's two live gate failures and flag-preservation bug are now fixed (`d028551c4`, `e1a9ecce9`, `.so` rebuild): `observability` (111/111), `conformance_tests` (6/6), `catalog` (57/57), `rules_tests` ledgers (6/6), `rulings_census.py` (0 missing/0 stale), `judge_qa_census.py` (0 missing/0 stale), `public_api.py check`, `coverage.py --set crucible --missing` (0 missing), and 287 Python cross-consumer tests (`test_check_scryfall.py`, `test_card_coverage_audit.py`, `test_text_observation.py`, `test_pinned_pilot.py`, `test_admission.py`, `test_input_readings.py`) all pass live. Complete the remaining 3 concrete targets in one pass (do not skip Target 1 — `zen.vines_of_vastwood` actively exercises `OpponentsOf(frame.controller)`):

1. **Preserve bound seat identity & expose permanent-scoped `CantBeTargetedBy` across consumers:**
   - Bound seat identity for `SourceQuality::Player(PlayerId)` and `SourceQuality::OpponentsOf(PlayerId)` is still erased in `managym/state/src/card.rs:3582-3583` (`"player"` / `"your opponents"`) and `card.rs:3642-3643` (`QualityLeaf::Variant(...)`):
     - Fix `managym/src/agent/heuristic/combat.rs:96-107` and `managym/src/agent/observation.rs:2350-2359` so *True-Name Nemesis*'s `Protection(Player(seat))` identifies the protected seat and `protected_from` honors it against the chosen opponent's blockers (currently `SourceQuality::from_wire_name("player")` returns `None`, so the combat heuristic ignores TNN's protection).
     - Fix `managym/src/agent/ability_description/static_ability.rs:70-97` so *Vines of Vastwood* (`OpponentsOf(seat)`) does not print ungrammatical/seat-blind `"This permanent can't be the target of spells or abilities from your opponents sources"`, and capitalize `"Creatures you control..."` for *Autumn's Veil*.
   - Expose permanent-scoped `StaticAbility::CantBeTargetedBy` (e.g., *Thrun, Breaker of Silence* and *Vines of Vastwood*) in `managym/src/policy_input/mod.rs:891-902` (alongside `HexproofFrom`/`Protection`/`Landwalk`) and on `PermanentData` (`managym/src/agent/observation/permanent.rs`, `observation.rs`, `observation_json.rs`, `python/bindings.rs`, `managym/__init__.pyi`, `managym/experience*.py`, `manabot/semantic/text_observation.py`, `academy/ui/src/lib/board/badges.ts` & `types.ts`, plus `uv run python scripts/public_api.py record` for the additive 0.4.x field).
2. **Close `PolicyInput` dual-layout `.admit()` & bounded board-cost measurement gaps:**
   - Assert `.admit().unwrap()` across both `for card_frames in [false, true]` in both `policy_input::tests::nullhide_ferox_activation_is_an_offer_in_the_opponents_input` and `policy_input::tests::true_name_nemesis_chosen_player_is_an_answer_edge_to_that_seat` (`managym/src/policy_input/tests.rs:3224-3281`), and run `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib policy_input::tests::nullhide_ferox` and `policy_input::tests::true_name_nemesis` under the shared native build lock.
   - Run the bounded absent-vs-present board-cost measurement (*Nullhide Ferox* `shared_activations` and affected `## Stress shapes` via `scripts/stress_states.py` or bounded `bench_steps` comparison against base `d3fab6436`) under the shared native build lock and record the exact command and numbers in `plan.md`.
3. **Close the final 4 card/ruling witnesses honestly & rebuild `.so` after final Rust edits:**
   - *Ghyrson Starn* (`managym/cards/tests/cards/40k.rs`): add the self-1-damage negative control by shrinking Ghyrson to 1 power (`m11.diminish` or `until_end_of_turn` with `Modification::SetBasePt { power: 1, toughness: 1 }`) and confirming Ghyrson dealing 1 damage does not trigger itself.
   - *Delney* `11fd09b2ebe4` (`managym/tests/fixtures/oracle_rulings/mkm.jsonl:27`): replace the last `APPROXIMATE` witness with a direct independent-choices witness using a power-≤-2 modal/targeted ETB creature already in the catalog (`eld.charming_prince`, `snc.gala_greeters`, or `bro.loran_of_the_third_path`), choosing distinct modes or targets for the two trigger occurrences.
   - *Delney* `85d3f9ec0943` (`managym/tests/fixtures/oracle_rulings/mkm.jsonl:31`): change to `status: "needs", needs: ["turned-face-up-trigger"]` (the engine has no `TriggerCondition::TurnedFaceUp` yet, and `delney_doubles_triggers_for_a_manifest_by_its_face_down_power` tests *Weftstalker Ardent*'s power-2 entry trigger rather than turning a creature face up).
   - *Goldspan Dragon* (`managym/cards/tests/cards/khm.rs:950`): add a witness where Goldspan Dragon attacks to create a Treasure and that Treasure is actually sacrificed to pay 2 mana of one color for a cast spell that resolves.
   - After all Rust edits land (note `managym/_managym*.so` currently predates `e1a9ecce9` by 1 minute), rebuild via `/usr/bin/lockf -k /tmp/manabot-cube-native.lock env CARGO_BUILD_JOBS=1 uv run python scripts/build_managym_extension.py` and re-run `observability`, `conformance_tests`, `rules_tests`, `catalog`, `test_check_scryfall.py`, `test_card_coverage_audit.py`, `test_text_observation.py`, `test_pinned_pilot.py`, `test_admission.py`, `test_input_readings.py`, and `scripts/public_api.py check`.

## Deferred findings

Below the `## Review targets` bar; carry forward for `ship-review`:

- `TrackedState::move_object` (`flow/game.rs:2373`): `CardsInLibrary` shares `revisions.hand`, so mill/scry/fetch invalidates layer caches on boards reading only `CardsInHand` (e.g. *Lupine Prototype*); split `revisions.library` only if Layer Budget shows churn.
- `PolicyInput` `ValueChoice::Player` (`policy_input/replacements.rs:116`) reuses `AnswerLabel::Opponent` edge label (target seat node is exact); add/rename `AnswerLabel::Player` on the next policy-input vocabulary update.
- `PendingEvent.entry_otherwise` is a single `Option<ZoneType>` (assumes at most one `EnterOrZone` payment replacement per entry event; speculative).
- `The Wandering Emperor` uses player-held `PlayerHas { modification: LoyaltyAtInstantSpeed(SourceRelation::This) }` instead of permanent-scoped `StaticContinuous { scope: This }` (works and respects `LoseAllAbilities`, minor extra player-modification entry).
- `scripts/card_tests.py` requires `cargo-nextest` (absent on `mini-heart`); validate via targeted `cargo test` roots locally and CI `Rust Tests`.

---

## Execution order for Slice 4 and review

Work in this checkout only. Use the foreground build queue above for each command. Treat the Slice 4 list below as scope across independent passes.

1. Fix 66ef54 here first. Unignore and reproduce `m11::autumns_veil_protects_a_creature_that_enters_afterwards`. Apply the targeting rule dynamically to creatures currently controlled by the resolving spell's controller until end of turn (CR 611.2c, ruling 3e242c77ee7d). Verify later entrants, gaining and losing control, expiry and an unaffected legal target or spell.
2. Begin Nullhide Ferox with a failing opponent-activation scenario. Trace shared activation permission through offer generation, legality, ActionSpace and both PolicyInput layouts. Verify the activating player pays and controls the ability while the source retains its controller. Include a controller-only negative control. Avoid scanning opposing permanents on ordinary boards and measure absent/present costs against main.
3. Implement captured defender for Myr Battlesphere in its own pass.
4. Implement the player-target predicate for Dawn Charm separately.
5. Implement permanent-scoped loyalty timing for The Wandering Emperor separately.
6. Finish the remaining Slice 4 combat and win/loss checks, then Slices 5–7. Before review replace all three approximate witnesses in questions.md with direct Delney independent-choice and face-up cases and Gala Greeters simultaneous entry.
7. Keep per-commit CR citations, interacting and negative tests, cost evidence, policy visibility and shared rules requirements throughout. Retain every original handoff gate including extension rebuild, fixture and ledger refreshes, pinned pilot, card tests, seeded play, card-perf and QA.

## Kickoff audit summary

- **51 unique identities verified under `uv`:** 0 already admitted, 0 missing from `crucible.tsv` or `crucible.jsonl`, 0 missing subtypes in `managym/state/src/subtype.rs`.
- **First-printing sets (39):** 38 existing (`aer`, `all`, `atq`, `avr`, `blb`, `c13`, `c14`, `emn`, `grn`, `isd`, `khm`, `lci`, `ltr`, `m10`, `m11`, `m15`, `m20`, `m21`, `mh1`, `mh2`, `mh3`, `mkm`, `mmq`, `moc`, `mom`, `mrd`, `nec`, `neo`, `one`, `otj`, `plc`, `snc`, `som`, `stx`, `ulg`, `woe`, `wwk`, `zen`) + 1 new (`40k` for *Ghyrson Starn, Kelermorph*).
- **Tokens (12 referenced):** 4 reused (`token.squirrel_1_1_g`, `token.treasure`, `token.wolf_2_2_g`, `token.bat`), 8 new to add in `managym/cards/data/tokens.json`:
  - `token.angel_4_4_w_flying` (4/4 W Angel, flying — *Geist of Saint Traft*)
  - `token.golem_4_4_rw` (4/4 RW Golem artifact creature — *General Ferrous Rokiric*)
  - `token.dinosaur_0_0_g_trample` (0/0 G Dinosaur, trample, `base_pt` overridden — *Ghalta and Mavren*)
  - `token.vampire_1_1_w_lifelink` (1/1 W Vampire, lifelink — *Ghalta and Mavren*; existing is WB)
  - `token.dragon_spirit_5_5_r_flying` (5/5 R Dragon Spirit, flying — *Goro-Goro and Satoru*)
  - `token.myr_1_1` (1/1 colorless Myr artifact creature — *Myr Battlesphere*)
  - `token.samurai_2_2_w_vigilance` (2/2 W Samurai, vigilance — *The Wandering Emperor*)
  - `token.eldrazi_spawn` (0/1 colorless Eldrazi Spawn creature with `"Sacrifice this token: Add {C}."` — *Writhing Chrysalis*)
- **Authoritative rulings & external ledgers:** 149 Wizards rulings across the 51 cards (39 cards with rulings, 12 with zero rulings; local Scryfall bulk + rulings snapshots available at `d518ea-sos-1-secrets/.cache/scryfall/`). `external_scenarios.jsonl` has 1 matching `needs` row: Phase's `suppress_triggers_does_not_block_transform_on_reentry` (CR 712.14a, `needs: ["doorkeeper-thrull"]`). `cr_examples.jsonl` has 1 matching row: *Platinum Angel* CR 810.8a (`out-of-scope: multiplayer`).
- **Existing engine capabilities verified against code (not ledger tags):**
  - Already built and reusable directly: `StaticAbility::Vanishing(u8)` (entry counters + upkeep + sacrifice triggers), `CounterKind::Shield` + `ReplacementEffect::ShieldDestruction`, `ReplacementEffect::Regenerate` + `Effect::Destroy.cant_regenerate`, `StaticAbility::SuppressEntersTriggers`, `Modes.unchosen_this_turn`, `Modification::CantLoseAndOpponentsCantWin` (`fdn.herald_of_eternal_dawn` precedent), `ReplacementEffect::DiscardedInstead`, `ReplacementEffect::ActiveIf` + `DrawInstead` (`isd.laboratory_maniac` precedent), `Restriction::CantActivateNonmanaAbilities` (already scans off-battlefield sources in `statics.rs:2762`), `StaticAbility::HexproofFrom(SourceQuality::Monocolored)`, `ObjectSelector::CounteredAbilitySources` + `EffectDuration::WhileSourceOnBattlefield` (already checks CR 611.2b in `effects.rs:90`), `TriggerCondition::State`, `TriggerCondition::While`, `TriggerCondition::BecomesTargeted { spell: Some(_) }`, `TriggerCondition::Casts { who: Any, nth: Some(2) }` (already counts per-caster in `triggers.rs:4543`), `TriggerCondition::DealsCombatDamage { per: Batch }`, `Modification::SetTypes` (already strips replaced category subtypes per CR 205.1a/205.3d in `layers.rs:4693`), `sba.rs:456-499` (noncreature combat removal & illegal Equipment detachment), `ArithmeticOp::Max` (negative life clamp for *Death's Shadow*), `AddOneColorManaValue` with `SpendPredicate::Spell` (`Instant`/`Sorcery`).
- **Real engine gaps & latent bug found during code audit:**
  1. Targeting & countering prohibitions (`can_be_countered` ignores countering source; no non-hexproof `CantBeTargetedBy` supporting spells-only / effect-controller-relative opponents / nongreen; `SourceQuality::ChosenColor` not resolved in `ApplyContinuous`; no `ValueChoiceKind::Player` / `SourceQuality::ChosenPlayer`).
  2. Battlefield-entry replacements (`Containment Priest` non-cast exile, `Lake of the Dead` sacrifice-or-graveyard, `Phylactery Lich` `CounterKind::Phylactery` + as-enters counter on another permanent, `Mockingbird` `SourceRelation::ManaValueAtMostManaSpentToCast`).
  3. **Latent bug in `triggers.rs:2729`:** `for_each_covering_additional_trigger` returns early when `lookup_current_permanent(source.object)` is `None`, so dies/LTB triggers of departed creatures are never doubled by `Delney` or `Harmonic Prodigy` (and simultaneous departures need pre-departure doubler lookup). Plus `SourceRelation::Other` for *Harmonic Prodigy*, `DealsDamage.max_amount` + damaged permanent/player recipient binding for *Ghyrson Starn*, and `TurnCount::NontokenCreaturesDied` for *Gadrak*.
  4. `ActivationRestrictions.any_player_may_activate` (*Nullhide Ferox*), captured `AttackTarget` + `ObjectSelector::AttackedBy` (*Myr Battlesphere*), `TargetSpec.targets_player` (*Dawn Charm*), permanent-scoped `Modification::LoyaltyAtInstantSpeed` (*The Wandering Emperor*), and `sba.rs` removing an attacked planeswalker from combat when it stops being a planeswalker (*Swift Reconfiguration*, CR 506.4).

---

## Shared mechanisms

### 1. Targeting & Countering Prohibitions + Protection from Chosen Player/Color

- **Cards unlocked:** *Autumn's Veil*, *Vines of Vastwood*, *Thrun, Breaker of Silence*, *True-Name Nemesis*, *Mother of Runes* (plus *Great Sable Stag* exercises multi-color protection alongside it).
- **Engine precedents:**
  - **Phase:** `crates/engine/src/game/targeting.rs` (`StaticMode::CantBeTargeted { who }`, `transient_cant_be_targeted_prohibits`, tests `L7350–7470` verifying non-hexproof targeting prohibitions and controller-relative `Opponents` scope); `crates/engine/src/game/static_abilities.rs` (`ProtectionTarget::ChosenPlayer`, `ProtectionSourceRef` owner fallback for controller-less objects at `L2721–2745`, tests `L4577–4953`).
  - **Forge:** `forge-gui/res/cardsfolder/{a/autumns_veil.txt, v/vines_of_vastwood.txt, t/thrun_breaker_of_silence.txt, t/true_name_nemesis.txt}` — separates `Mode$ CantTarget` (with `ValidSource`, `ValidSA`, and `Activator$ Player.Opponent` relative to effect controller) from `Hexproof`, uses `Event$ Counter` with `ValidCause$ Spell.Blue,Spell.Black`, and uses `ChoosePlayer` (`Choices$ Player`, not `Opponent`) for `True-Name Nemesis`.
  - **XMage:** `Mage.Tests/src/test/java/org/mage/test/cards/single/m11/AutumnsVeilTest.java` (`test_BlueCounter`, `test_WhiteCounter` — blue counter fails while white *Mana Tithe* still counters) and `.../counterspell/AutumnsVeilTest.java`.
- **CR rules & nouns:** CR 101.2 (can't beats can), CR 115.1 (targeting legality), CR 611.2c (rule-changing continuous effect applies dynamically to objects entering/cast later this turn), CR 701.6a (can't be countered by matching spell), CR 702.11 (hexproof vs non-hexproof targeting prohibitions), CR 702.16a/b/k (protection from a player; owner as fallback controller when an object has no controller), CR 109.4 (choosing any player, including yourself).
- **Single owner:**
  - `SourceQuality` (`managym/state/src/card.rs`): add `NotColor(Color)`, `ChosenPlayer`, and `#[author(runtime)] Player(PlayerId)`. Extend `with_entry_choice` to bind `ChosenPlayer -> Player(p)` and `ChosenColor -> Color(c)`. Resolve `GrantStatic(Protection(ChosenColor))` in `ApplyContinuous` (`flow/resolution.rs:3022`) from `frame.chosen_value` (*Mother of Runes*).
  - `ValueChoiceKind` / `ValueChoice` (`state/src/card.rs`, `state/src/permanent.rs`): add `ValueChoiceKind::Player` and `ValueChoice::Player(PlayerId)` (keep `Opponent` intact for 0.4.x compatibility; offer both seats for `Player`).
  - `StaticAbility::CantBeTargetedBy { by: Actor, spells_only: bool, abilities_only: bool, qualities: Vec<SourceQuality> }` (or compact `TargetProhibition` struct shared by `StaticAbility::CantBeTargetedBy` and `Modification::CantBeTargetedBy` on both permanents and players — hot-path: checked only inside `target_is_legal` when `view.static_abilities` or `player_effects(permanent.controller)` is non-empty, zero allocation). Crucially: (a) NOT matched by `LoseKeywords(Hexproof)` in `layers.rs:4817` (Thrun stays untargetable under hexproof-removal, only loses it to `LoseAllAbilities`); (b) when stored as a `ContinuousEffect` record (`Modification::CantBeTargetedBy`), `by` is evaluated relative to **`effect.controller`** (not `permanent.controller`), fixing *Vines of Vastwood* on an opponent's creature; (c) when applied to `Players(You)` as a rule-changing effect with `affected_permanents: Option<CardPredicate>` (or `StaticAbility::PermanentsCantBeTargetedBy`), it covers creatures you control dynamically for the rest of the turn without granting an ability (*Autumn's Veil*, CR 611.2c). Existing `StaticAbility::AbilitiesCantTarget` stays intact for 0.4.x patch compatibility and delegates to the same matcher helper.
  - `UncounterableSpells` (`state/src/card.rs`): add `#[serde(default, skip_serializing_if = "Option::is_none")] pub by_spells: Option<Vec<SourceQuality>>` (default `None` = can't be countered by anything). Thread `countering_source: Option<&TargetingSource>` into `can_be_countered_by` in `flow/resolution.rs:1780` so *Autumn's Veil* blocks only blue/black **spells**, allowing abilities from blue/black sources and non-U/B spells to counter.
- **Consumer projection:**
  - `Observation` / `ObservationJson`: `ValueChoice::Player` projects as player reference (viewer-safe seat/player ID, never exposing hidden info); `SourceQuality::Player`/`NotColor` and `CantBeTargetedBy` project through existing continuous-effect/static fact rows and `ability_description`.
  - `PolicyInput` (both card layouts): register all new enum variants/fields in `record_vocabulary.rs`, `effect_execution.rs` (`EXECUTION_TEXT`), and `observability.rs`; player-choice offers reuse existing `Decision::ChooseValue` offer edges.
  - `text_observation` & `Academy`: readable labels in `ability_description` and Python label tables (`tests/semantic/test_text_observation.py`).
  - `known_decklist`: unaffected (all public board/stack state).
- **Rust fixtures to reproduce:**
  - *Autumn's Veil*: blue/black counterspell resolves without countering (secondary effect like draw still happens); red/white counterspell (*Mana Tithe*/*Pyroblast*) still counters; blue/black *ability* still counters and still targets; creatures entering *after* Veil resolves are protected from U/B spells (including controller's own U/B spells); Veil itself can be countered by a blue spell; already-targeted creature becomes illegal target on U/B spell resolution; Aura spell blocked while Aura put onto battlefield without casting still attaches.
  - *Vines of Vastwood*: cast on opponent's creature stops opponent from targeting their own creature while caster still can; kicked grants +4/+4; copy on stack is kicked while permanent clone is not.
  - *Thrun*: cannot be countered; cannot be targeted by nongreen opponent spells or abilities; CAN be targeted by green opponent spells/abilities and your own nongreen spells; NOT stripped by "loses hexproof"; indestructible only on your turn.
  - *True-Name Nemesis*: can choose opponent OR yourself; DEBT enforced against chosen player's permanents, spells, abilities, and graveyard/exile cards owned by chosen player; cannot be blocked by chosen player's creatures; non-chosen player unaffected.
  - *Mother of Runes*: color chosen at resolution (not activation); full DEBT until end of turn; drops existing Auras/Equipment of chosen color on SBA.

---

### 2. Battlefield-Entry Replacements & Entry-Time Counter / Spent-Mana Copy

- **Cards unlocked:** *Containment Priest*, *Lake of the Dead*, *Phylactery Lich*, *Mockingbird* (and verified alongside *Living Conundrum* empty-library draw skip).
- **Engine precedents:**
  - **Phase:** `crates/engine/src/game/replacement.rs` (`enter_wasnt_cast_exile_global_replacement` at `L38288`, `enter_exile_redirect_sends_creature_token_batch_to_exile` at `L38357`, `enter_exile_redirect_keeps_noncreature_token_batch` at `L38372`); `triggers.rs` (`a_waiting_state_trigger_does_not_trigger_again` at `L31932`).
  - **Forge:** `forge-gui/res/cardsfolder/{c/containment_priest.txt, l/lake_of_the_dead.txt, p/phylactery_lich.txt, m/mockingbird.txt}`; `forge-gui-desktop/src/test/java/forge/game/replacement/SimultaneousEntryReplacementTest.java` (simultaneous entrants don't see each other's replacements/choices).
  - **XMage:** `Mage.Tests/src/test/java/org/mage/test/cards/single/m21/ContainmentPriestTest.java` (flash in response to reanimation/Aether Vial vs cast creature).
- **CR rules & nouns:** CR 614.1c ("as [this] enters" / "if [this] would enter ... instead"), CR 614.12 (prospective battlefield characteristics including continuous effects, excluding simultaneous entrants), CR 122.1 (placing counters as a replacement), CR 603.8 (state trigger), CR 707.2 / 707.9b (copy replacement with exceptions), CR 601.2h (total mana spent to cast).
- **Single owner:**
  - `ReplacementEffect::ExileIfWouldEnter { scope: EntryScope, nontoken_only: bool, unless_cast: bool }` (or generalized `EnterZoneInstead { scope: EntryScope, nontoken_only: bool, unless_cast: bool, to: ZoneType }`) in `state/src/card.rs`, evaluated in `flow/proposed_event.rs` during `battlefield_entry_replacements` using CR 614.12 prospective characteristics (`battlefield_entry_face` + static type-changing continuous effects like *March of the Machines* / God devotion), checking `!entry.was_cast` (cast from hand, graveyard, exile, etc. all set `was_cast = true`, while put-onto-battlefield/reanimate/flicker/Aether Vial set `was_cast = false`). Never applies to simultaneous entrants entering alongside the source (CR 614.12).
  - `ReplacementEffect::EnterOrZone { cost: PaymentCost, otherwise: ZoneType }` (for *Lake of the Dead*, and directly reusable by *Mox Diamond* / *Lotus Vale* / *Scorched Ruins*): before entering, if player can pay `cost` (sacrifice a Swamp), offer choice to pay or decline (or mandatory decision with accept/decline); if paid, sacrifice executes and land enters; if declined or unable to pay, redirect the `ProposedEvent::ZoneMove` directly to `otherwise` (owner's graveyard) without ever entering the battlefield (no ETB triggers).
  - `CounterKind::Phylactery` (appended at end of `CounterKind` enum in `state/src/permanent.rs` to preserve discriminants) + `ReplacementEffect::AsEntersPutCounter { on: ObjectClause, kind: CounterKind, count: EffectValue }` in `state/src/card.rs` / `flow/proposed_event.rs`: non-targeting choice of an existing battlefield permanent matching `on` (cannot select an artifact entering simultaneously with the Lich per CR 614.12); if none exist, enters with no counter placed and state trigger immediately queues when SBA/triggers stabilize.
  - `SourceRelation::ManaValueAtMostManaSpentToCast` in `state/src/predicate.rs` (sibling of `ManaValueAtMostSourcePower`): read in `entry_clause_objects` (`flow/proposed_event.rs`) against the entering spell's `PaymentReceipt` total mana paid (all mana spent including `{X}` and taxes, 0 if not cast — CR 601.2h). Unlocks *Mockingbird* directly via `ReplacementEffect::EntersAsCopy`.
- **Consumer projection:**
  - `CounterKind::Phylactery`: sparse counter fact row (zero new columns), text label `"phylactery"`, registered in `record_vocabulary.rs`.
  - Entry choices (`EnterOrZone`, `AsEntersPutCounter`): reuse existing `Decision::SelectObjects` / `Decision::OptionalCost` (or `Decision::ChooseReplacement` / `OptionalPayment`) so `Observation`, `PolicyInput` (both layouts), `text_observation`, and `Academy` already render candidates and focus IDs cleanly.
  - `SourceRelation::ManaValueAtMostManaSpentToCast`: catalog token + `ability_description` prose; runtime spent mana already lives on `SpellEntry`.
- **Rust fixtures to reproduce:**
  - *Containment Priest*: exiles flickered/reanimated/put-from-hand nontoken creature; allows cast creatures (from hand or graveyard/exile); allows tokens; simultaneous entry with Priest exiles neither; noncreature animated by continuous effect entering uncast IS exiled; creature entering as noncreature (low-devotion God) is NOT exiled.
  - *Lake of the Dead*: entering with a Swamp lets you sacrifice Swamp to enter OR decline and go straight to graveyard (no ETB/landfall triggers); entering with no Swamps goes straight to graveyard; applies even when put onto battlefield by an effect (not just land play); `{T}, Sac Swamp: {B}{B}{B}{B}` counts as tapping land for mana.
  - *Phylactery Lich*: non-targeting choice puts phylactery counter on hexproof/shroud artifact you control; cannot pick artifact entering simultaneously; with no artifacts enters and state trigger sacrifices it; state trigger does NOT re-trigger while already on stack, DOES immediately re-trigger if countered while condition still holds; two Liches + two phylactery artifacts -> losing one artifact sacrifices neither; losing control of the artifact sacrifices Lich.
  - *Mockingbird*: counts `{U} + {X} +` tax (e.g. *Disruptor Flute* +{3} lets X=0 copy MV 4); entering uncast has spent mana 0 (can copy MV 0 creature); keeps Bird subtype + flying exceptions; copies token/clone copiable values; optional decline stays 1/1 Bird Bard.
  - *Living Conundrum*: drawing multiple cards with fewer in library draws remaining cards then skips rest without empty-library loss; replacement order choice when paired with another draw replacement; P/T and keywords update dynamically as library empties/refills.

---

### 3. Trigger Doubling LKI Fix, Damage-Amount/Recipient Attribution & Nontoken Death History

- **Cards unlocked:** *Delney, Streetwise Lookout*, *Harmonic Prodigy*, *Ghyrson Starn, Kelermorph*, *Gadrak, the Crown-Scourge* (plus *Doorkeeper Thrull*, *Hushwing Gryff*, *Gala Greeters* exercised in the same trigger-history slice).
- **Engine precedents:**
  - **Phase:** `crates/engine/src/game/triggers.rs` (`latched_source_matches_doubler_filter` at `L19048`, `every_printed_doubler_scope_is_judged_on_the_latched_path` at `L28753`, `logical_zone_change_owner_latches_pre_delivery_batched_sources_and_suppressors` at `L29070`, `suppress_triggers_does_not_block_transform_on_reentry` at `L50400`, `phased_out_torpor_orb_does_not_suppress_etb_triggers` at `L49529`).
  - **Forge:** `forge-gui/res/cardsfolder/{d/delney_streetwise_lookout.txt, h/harmonic_prodigy.txt, g/ghyrson_starn_kelermorph.txt}`; `forge-gui-desktop/src/test/java/forge/ai/AdditionalTriggersTest.java` (`additionalTriggersAreDeterminedBeforePermanentsAreGivenAway`); `SimultaneousEntryTriggerTest.java`.
  - **XMage:** `Mage.Tests/src/test/java/org/mage/test/cards/single/one/EleshNornMotherOfMachinesTest.java` (ETB suppression vs dies triggers vs simultaneous batch).
- **CR rules & nouns:** CR 603.2d (additional trigger occurrences — each instance makes independent stack/mode/target/resolution choices and stacks additively across multiple doublers), CR 603.10a (look-back-in-time for leaves-the-battlefield/dies triggers, including simultaneous departure of source and doubler), CR 603.2g (suppression of ETB triggers), CR 120.2 & CR 603.2c (damage event amount & per-recipient triggering), CR 111.1 & CR 400.7 (nontoken creature death count across the whole turn).
- **Single owner:**
  - **Bug fix in `flow/triggers.rs:2720` (`for_each_covering_additional_trigger`):** when `lookup_current_permanent(source.object)` is `None` and `source.lki` is `Some(lki)`, do NOT return early — match `lki` against `additional.scope` using `lki.permanent`, `lki.controller`, and `lki_matches_predicate`. For leaves-the-battlefield events (`before_move` snapshot), also consult pre-departure doublers from `before_move` so a board wipe killing both *Delney*/*Harmonic Prodigy* and a qualifying creature still doubles the creature's dies trigger (CR 603.10a). Also verify *Delney* does not affect replacement effects (`AsEnters`, `EntersWithCounters`), does not double abilities of noncreatures or power ≥ 3, and handles linked-ability multiple exiles cleanly.
  - `SourceRelation::Other` (`state/src/predicate.rs`): evaluates `candidate != asker.source_object()`. Unlocks *Harmonic Prodigy*'s exact scope `any_of: [{ subtype: "Shaman" }, { subtype: "Wizard", source_relation: "Other" }]` (so Harmonic Prodigy's own prowess is NOT doubled unless it gains subtype Shaman).
  - `TriggerCondition::DealsDamage` (`state/src/ability.rs`): add `#[serde(default, skip_serializing_if = "Option::is_none")] pub max_amount: Option<u32>` beside existing `min_amount` (`min_amount: Some(1), max_amount: Some(1)` = "exactly 1"). Record the damaged permanent or player on `PendingTrigger` / `TriggeredAbilityOnStack` (e.g. `damage_recipient: Option<Target>` or reusing `context`/`player` cleanly) and expose `ObjectSelector::TriggeringDamageRecipient` (resolves to the damaged permanent OR player in `DealDamage.what`) so *Ghyrson Starn* deals 2 damage to either a damaged permanent or damaged player with one uniform `Effect::DealDamage` without colliding with `Triggering` (which names the damage source).
  - `PlayerTurnHistory.nontoken_creatures_died: u16` (`flow/turn.rs`) + `TurnCount::NontokenCreaturesDied` (`state/src/ability.rs`) + `PlayerHistoryFact::NontokenCreaturesDied` (`flow/history_reads.rs`): incremented alongside `creatures_died` in `zones.rs:1715` when `to_zone == Graveyard && lki.was_creature() && !lki.was_token`. Zero hot-path overhead (one `u16` field in `PlayerTurnHistory`, gated by `HistoryReads` bit).
- **Consumer projection:**
  - `PlayerTurnHistory.nontoken_creatures_died`: exposed in `record_vocabulary.rs`, `Observation`, `PolicyInput` (both layouts, through existing turn-history fact projection when read by a live card on board), and `text_observation`.
  - `SourceRelation::Other`, `DealsDamage.max_amount`, `ObjectSelector::TriggeringDamageRecipient`: catalog tokens, `ability_description`, `record_vocabulary.rs`, `observability.rs`.
  - Separate occurrences from `Delney`/`Harmonic Prodigy` keep distinct `TriggerOccurrence` IDs and independent stack/target choices (never collapsed).
- **Rust fixtures to reproduce:**
  - *Delney*: power ≤ 2 creature can't be blocked by power ≥ 3 (already-blocked creature stays blocked if power changes); ETB/attack/dies/turn-face-up triggers of power ≤ 2 creature trigger twice with independent target/mode choices; simultaneous board wipe doubles dies trigger via LKI; power 3 creature not doubled; power raised to 3 after trigger queued doesn't remove second occurrence; two Delneys = 3 triggers; replacement effects (`EntersWithCounters`) unaffected; linked exile trigger exiling two cards links both.
  - *Harmonic Prodigy*: own Prowess does NOT double; another Wizard's trigger DOES double; any Shaman you control (including Prodigy if made a Shaman) DOES double; dies trigger of departed Shaman/Wizard doubles via LKI.
  - *Ghyrson Starn*: another source dealing 1 damage to a creature OR player triggers 2 damage to that recipient (not to Ghyrson itself; Ghyrson dealing 1 does not recurse); 2 damage does not trigger; simultaneous 1 damage to multiple creatures/players fires one distinct occurrence per recipient; damage modified to 1 (or prevented down to 1) triggers, modified from 1 to 2 does not.
  - *Gadrak*: cannot attack with 3 artifacts, can attack with 4 (losing an artifact after attack declaration doesn't remove it from combat); end step counts nontoken creatures that died before Gadrak entered, excludes token creature deaths, counts opponent's nontoken creature deaths too.
  - *Doorkeeper Thrull* & *Hushwing Gryff*: suppress own & other ETB triggers (including generic "whenever a permanent enters" and continuous-effect animated artifacts/enchantments); simultaneous entry suppresses both; replacement effects (`AsEnters`, `EntersWithCounters`, `EntersTapped`) unaffected; dies & cast triggers unaffected; transform-on-reentry unaffected (Phase CR 712.14a witness `suppress_triggers_does_not_block_transform_on_reentry` -> flip `external_scenarios.jsonl` to `tested`!).
  - *Gala Greeters*: three distinct modes per turn; 4+ simultaneous entering creatures offer modes for only the first 3 (4th never goes on stack); modes reset on next turn; flickering Greeters creates a new incarnation with all 3 modes fresh.

---

### 4. Any-Player Activations, Captured Attack Defender, Player-Target Spell Filter, Own-Permanent Instant Loyalty & Attacked-Planeswalker SBA

- **Cards unlocked:** *Nullhide Ferox*, *Myr Battlesphere*, *Dawn Charm*, *The Wandering Emperor*, *Swift Reconfiguration* (plus *Platinum Angel* verified across all win/loss paths).
- **Engine precedents:**
  - **Phase:** `crates/engine/src/game/casting.rs` (`priority_activate_ability_announcements`, `handle_activate_ability` activator vs controller); `crates/engine/src/game/combat.rs` (attacked planeswalker removal); `crates/engine/src/game/replacement.rs` (`shield_counter_and_regeneration_prompt_for_destroy_order` at `L24777`).
  - **Forge:** `forge-gui/res/cardsfolder/{n/nullhide_ferox.txt, m/myr_battlesphere.txt, s/swift_reconfiguration.txt, t/tishanas_tidebinder.txt}` — `Activator$ Player` on Ferox, `Defined$ TriggeredDefender` on Battlesphere, `RemoveCardTypes$ True | RemoveArtifactTypes$ True` on Swift Reconfiguration.
  - **XMage:** `Mage.Tests/src/test/java/org/mage/test/cards/single/nec/SwiftReconfigurationTest.java` (`test_CreatureLosesCreatureSubtypes`, `test_ArtifactCreatureLosesCreatureSubtypes`).
- **CR rules & nouns:** CR 602.2 / 602.2a (activated ability controller is activating player; "any player may activate this ability"), CR 508.1 & CR 608.2c (attacked player/planeswalker identity retained if attacker leaves before trigger resolves), CR 506.4 & CR 506.4c (attacked planeswalker that stops being a planeswalker is removed from combat while its attackers remain attacking), CR 115.1 (spell targeting a player, including multi-target spells), CR 606.3 (instant-speed loyalty activation still limited to once per turn per permanent).
- **Single owner:**
  - `ActivationRestrictions.any_player_may_activate: bool` (`state/src/card.rs`): checked in `flow/play.rs:4253` (skip `permanent.controller != player` when `ability.restrictions.any_player_may_activate`) and in `flow/action.rs` (scan opponent's battlefield permanents only when board feature / permanent has an `any_player_may_activate` ability — zero scan cost on normal boards!). The activating player pays costs and controls the resulting `ActivatedAbilityOnStack` (CR 602.2a). Only functions on battlefield (cannot activate Ferox's ability in hand).
  - `PendingTrigger.attacked_target: Option<AttackTarget>` & `EffectFrame.attacked_target: Option<AttackTarget>` + `ObjectSelector::AttackedByThis` (or `ObjectSelector::AttackedDefender`): captured from `combat.defender(attacker)` at `triggers.rs:1671` when `GameEvent::AttackersDeclared` fires. Survives *Myr Battlesphere* leaving the battlefield before its attack trigger resolves (CR 608.2c), resolving to either `Player(p)` or `Permanent(pw)` in `DealDamage`.
  - `TargetSpec.targets_player: Option<Actor>` (`state/src/ability.rs`): sibling of existing `targets_permanent`, checked in `flow/resolution.rs:7526` against `spell.answers.chosen` matching `Target::Player(p)` with `actor.includes(controller, p)` (*Dawn Charm* mode 3, including multi-target spells where at least one target is you).
  - `Modification::LoyaltyAtInstantSpeed` (`flow/play.rs:4753`): also honor `Modification::LoyaltyAtInstantSpeed` applied directly to the planeswalker permanent in Layer 6 (`StaticContinuous { scope: This, condition: Some(SourceMatches(entered_this_turn)), modifications: [LoyaltyAtInstantSpeed(default)] }`), so *The Wandering Emperor* grants instant-speed loyalty activation strictly to **that** planeswalker (even with a Spark Double copy from an earlier turn) and loses it if she loses all abilities. Still enforces once-per-turn loyalty activation limit.
  - `flow/sba.rs`: in combat-legality cleanup (`remove_noncreatures_from_combat`), also inspect `combat.attack_targets` for `Some(AttackTarget::Permanent(obj))` where the permanent is no longer a planeswalker or battle (CR 506.4) and clear its `attack_targets` slot (CR 506.4c: attackers remain attacking) — covers *Swift Reconfiguration* flashed onto an attacked planeswalker-creature!
- **Consumer projection:**
  - Any-player activation offers appear in `ActionSpace` with `Action::ActivateAbility` targeting the opponent's permanent ID (`focus = permanent.id`); verify `PolicyInput` (both card layouts), `Observation`, `text_observation`, and `Academy` handle an activation offer whose `permanent.controller != chooser` without assuming ownership!
  - `TargetSpec.targets_player`, `ObjectSelector::AttackedDefender`, `ActivationRestrictions.any_player_may_activate`: catalog tokens, `ability_description`, `record_vocabulary.rs`, `observability.rs`.
- **Rust fixtures to reproduce:**
  - *Nullhide Ferox*: opponent pays `{2}` to strip Ferox's abilities until EOT (cannot be activated while Ferox is in hand; cannot be activated a second time after Ferox lost abilities; Ferox keeps abilities granted *after* resolution; owner still gets Ferox on battlefield if opponent's spell/ability forces discard, NOT on self-discard or cleanup discard; owner cannot cast noncreature spells while Ferox has abilities, CAN once abilities are removed).
  - *Myr Battlesphere*: tap 0..N untapped Myr (including summoning-sick Myr and non-token Myr); gets +X/+0 and deals X to attacked player OR attacked planeswalker; if Battlesphere dies/leaves before trigger resolves, still taps X Myr and still deals X damage to the originally attacked player/planeswalker.
  - *Dawn Charm*: mode 1 prevents all combat damage this turn (not noncombat); mode 2 regenerates target creature (and interacts with shield counter replacement ordering); mode 3 counters single- or multi-target spell that targets you (cannot target spell targeting only a creature or opponent).
  - *The Wandering Emperor*: flash + instant-speed loyalty activation on entry turn (still max 1 loyalty activation per turn); sorcery-only on subsequent turns; Spark Double copy from prior turn stays sorcery-only; mode +1 allows 0 targets; mode -2 exiles tapped creature and gains 2 life.
  - *Swift Reconfiguration*: enchants creature or Vehicle; removes Creature/Planeswalker/Equipment types & subtypes (Equipment unattaches; attacking/blocking creature removed from combat; attacked planeswalker-creature removed from combat while attacker stays attacking; ex-planeswalker can still activate loyalty abilities and damage doesn't remove loyalty); keeps all abilities and grants crew 5 alongside existing crew.
  - *Platinum Angel*: prevents loss from 0/negative life, empty-library draw, 10 poison counters, and `Effect::LoseGame`; prevents opponent `Effect::WinGame`; leaves game draw unaffected; losing Platinum Angel immediately causes pending SBA loss on next check.

---

### Note on Devoid (*Writhing Chrysalis*) and Battle Cry (*Sanguine Evangelist*)

- **Devoid (CR 702.114a):** Check `check_scryfall.py` and `conformance_tests` during Slice 5. Model with `color_override: Some(Colors::empty())` + `Keyword::Devoid` (appended to `define_keywords!` if conformance expects it, or CDA `StaticContinuous` if needed). Because `color_override: Some([])` applies in all zones (hand, stack, graveyard, exile, battlefield) before Layer 5 color-changing effects and is unaffected by Layer 6 `LoseAllAbilities`, verify all 5 in-scope *Writhing Chrysalis* rulings: colorless in all zones, stays colorless after losing all abilities, becomes only the new color if granted a color (e.g. *Painter's Servant* / color-setting effect), cast trigger resolves even if countered, sacrifice trigger watches other Eldrazi. (Commander color-identity ruling is `out-of-scope: Commander`.)
- **Battle Cry (CR 702.91a):** Triggered ability (`Attacks { subject: This }` -> `ApplyContinuous(Each(attacking creature, except: This), ModifyPt(+1/+0), EndOfTurn)`). Verify if `Keyword::BattleCry` is expected by `conformance_tests` (append if so) and verify it buffs only *other* attacking creatures and stacks across multiple instances.

---

## Ordered slices (riskiest primitive first)

Every implementation commit MUST:
1. Cite the relevant CR rules and Wizards rulings covered.
2. Include its unit/card behavior tests (ordinary case, interacting case, and negative control) in the owning set test file (`managym/cards/tests/cards/<set>.rs`), plus rules tests in `managym/tests/rules/` for engine changes.
3. Verify affected Rust test roots (`CARGO_BUILD_JOBS=1 cargo test -p managym-cards ...` and targeted `rules_tests`/`observability`/`record_vocabulary`) in debug mode.
4. Trace any new player-visible state or offer through `Observation`, `PolicyInput` (both card layouts), `text_observation`, and `Academy` (confirming catalog references, viewer privacy, and zero hidden-identity leakage).
5. Report performance evidence in the commit / scratch handoff: for data-only slices, cite the reused path and existing cost bound; for hot-path changes (`targeting.rs`, `triggers.rs`, `proposed_event.rs`, `action.rs`, `sba.rs`, `layers.rs`), measure the smallest relevant bounded fixture against `main` (`2b1b662959`) keeping the Engine Budget and card-perf gates.
6. Fix correctness or scaling defects in scope; for any broader recurring engine defect outside scope, record a concrete follow-up entry (minimal reproducer, affected cards, rule/invariant, cost, acceptance test) in `.lf/scratch/followups.md` without launching another Task.

### Slice 1 — Mechanism 1: Targeting & Countering Prohibitions + Protection from Chosen Player (6 cards)
- **Engine changes:** `SourceQuality::{NotColor, ChosenPlayer, Player}`, `ValueChoiceKind::Player`, `ValueChoice::Player`, `CantBeTargetedBy` (static + continuous modification, effect-controller-relative `by`, separate from `Hexproof`), `UncounterableSpells.by_spells` + source-aware `can_be_countered_by`, `ApplyContinuous` resolution of `GrantStatic(Protection(ChosenColor))`, `record_vocabulary.rs`, `effect_execution.rs`, `ability_description`, `observability.rs`, `policy_input/`.
- **Cards (6):**
  1. `m11.autumns_veil` (*Autumn's Veil*) — root `m` (`m11::`)
  2. `zen.vines_of_vastwood` (*Vines of Vastwood*) — root `s_z` (`zen::`)
  3. `one.thrun_breaker_of_silence` (*Thrun, Breaker of Silence*) — root `n_r` (`one::`)
  4. `c13.true_name_nemesis` (*True-Name Nemesis*) — root `a_c` (`c13::`)
  5. `ulg.mother_of_runes` (*Mother of Runes*) — root `s_z` (`ulg::`)
  6. `m10.great_sable_stag` (*Great Sable Stag*) — root `m` (`m10::`)
- **Focused checks:**
  - `CARGO_BUILD_JOBS=1 cargo test -p managym-cards --test a_c c13:: --test m m10:: --test m m11:: --test n_r one:: --test s_z ulg:: --test s_z zen::`
  - `CARGO_BUILD_JOBS=1 cargo test -p managym-cards --test observability --test catalog`
  - `CARGO_BUILD_JOBS=1 cargo test --test rules_tests cr_613 cr_702` + `cargo test -p managym-engine --lib record_vocabulary`
  - Verify `PolicyInput` (both card layouts) on `ValueChoice::Player` and `CantBeTargetedBy`.

### Slice 2 — Mechanism 2: Entry Replacements, Phylactery Counter & Spent-Mana Copy (5 cards)
- **Engine changes:** `ReplacementEffect::EnterZoneInstead` (*Containment Priest*), `ReplacementEffect::EnterOrZone` (*Lake of the Dead*), `CounterKind::Phylactery` + `ReplacementEffect::AsEntersPutCounter` (*Phylactery Lich*), `SourceRelation::ManaValueAtMostManaSpentToCast` (*Mockingbird*), verified empty-effect `DrawInstead` (*Living Conundrum*); vocabulary/observability/description updates.
- **Cards (5):**
  1. `c14.containment_priest` (*Containment Priest*) — root `a_c` (`c14::`)
  2. `all.lake_of_the_dead` (*Lake of the Dead*) — root `a_c` (`all::`)
  3. `m11.phylactery_lich` (*Phylactery Lich*) — root `m` (`m11::`)
  4. `blb.mockingbird` (*Mockingbird*) — root `a_c` (`blb::`)
  5. `mkm.living_conundrum` (*Living Conundrum*) — root `m` (`mkm::`)
- **Focused checks:**
  - `CARGO_BUILD_JOBS=1 cargo test -p managym-cards --test a_c all:: --test a_c blb:: --test a_c c14:: --test m m11:: --test m mkm::`
  - `CARGO_BUILD_JOBS=1 cargo test --test rules_tests cr_614 cr_603 cr_707`
  - `CARGO_BUILD_JOBS=1 cargo test -p managym-cards --test observability --test catalog`

### Slice 3 — Mechanism 3: Trigger Doubling LKI Fix, Damage Attribution & Death History (7 cards + new set `40k`)
- **Engine changes:** Fix `triggers.rs:2729` LKI & simultaneous-departure doubler lookup (`Delney`, `Harmonic Prodigy`), `SourceRelation::Other` (`Harmonic Prodigy`), `TriggerCondition::DealsDamage.max_amount` + `ObjectSelector::TriggeringDamageRecipient` (`Ghyrson Starn`), `PlayerTurnHistory.nontoken_creatures_died` + `TurnCount::NontokenCreaturesDied` (`Gadrak`); add `managym/cards/data/40k.json`, `managym/cards/tests/cards/40k.rs`, mount `#[path = "cards/40k.rs"] mod _40k;` in `managym/cards/tests/a_c.rs`; update `external_scenarios.jsonl` for `suppress_triggers_does_not_block_transform_on_reentry`.
- **Cards (7):**
  1. `mkm.delney_streetwise_lookout` (*Delney, Streetwise Lookout*) — root `m` (`mkm::`)
  2. `mh2.harmonic_prodigy` (*Harmonic Prodigy*) — root `m` (`mh2::`)
  3. `40k.ghyrson_starn_kelermorph` (*Ghyrson Starn, Kelermorph*) — root `a_c` (`_40k::`)
  4. `m21.gadrak_the_crown_scourge` (*Gadrak, the Crown-Scourge*) — root `m` (`m21::`)
  5. `mkm.doorkeeper_thrull` (*Doorkeeper Thrull*) — root `m` (`mkm::`)
  6. `m15.hushwing_gryff` (*Hushwing Gryff*) — root `m` (`m15::`)
  7. `snc.gala_greeters` (*Gala Greeters*) — root `s_z` (`snc::`)
- **Focused checks:**
  - `CARGO_BUILD_JOBS=1 cargo test -p managym-cards --test a_c _40k:: --test m m15:: --test m m21:: --test m mh2:: --test m mkm:: --test s_z snc::`
  - `CARGO_BUILD_JOBS=1 cargo test --test rules_tests cr_603 external_scenarios`
  - `uv run --no-project python scripts/card_tests.py`

### Slice 4 — Mechanism 4: Any-Player Activation, Captured Attack Defender, Player-Target Spell Filter, Own Instant Loyalty & Combat SBA (6 cards + 2 tokens)
- **Engine changes:** `ActivationRestrictions.any_player_may_activate` + opponent battlefield scan (`Nullhide Ferox`), captured `AttackTarget` + `ObjectSelector::AttackedDefender` (`Myr Battlesphere`), `TargetSpec.targets_player` (`Dawn Charm`), permanent-scoped `Modification::LoyaltyAtInstantSpeed` (`The Wandering Emperor`), `sba.rs` attacked-planeswalker combat removal (`Swift Reconfiguration`, CR 506.4); verify `PolicyInput` (both layouts) & `ActionSpace` on opponent-owned activation offers.
- **Tokens added (2):** `token.myr_1_1`, `token.samurai_2_2_w_vigilance`.
- **Cards (6):**
  1. `grn.nullhide_ferox` (*Nullhide Ferox*) — root `d_g` (`grn::`)
  2. `som.myr_battlesphere` (*Myr Battlesphere*) — root `s_z` (`som::`)
  3. `plc.dawn_charm` (*Dawn Charm*) — root `n_r` (`plc::`)
  4. `neo.the_wandering_emperor` (*The Wandering Emperor*) — root `n_r` (`neo::`)
  5. `nec.swift_reconfiguration` (*Swift Reconfiguration*) — root `n_r` (`nec::`)
  6. `mrd.platinum_angel` (*Platinum Angel*) — root `m` (`mrd::`)
- **Focused checks:**
  - `CARGO_BUILD_JOBS=1 cargo test -p managym-cards --test d_g grn:: --test m mrd:: --test n_r nec:: --test n_r neo:: --test n_r plc:: --test s_z som::`
  - `CARGO_BUILD_JOBS=1 cargo test --test rules_tests cr_602 cr_508 cr_704`
  - Verify `PolicyInput` (both card layouts) on *Nullhide Ferox* opponent activation offer.

### Slice 5 — Composing Layers, Auras, Planeswalkers, Mana Grants & Devoid (13 cards + 1 token)
- **Engine changes:** Data-only composition (plus `Keyword::Devoid` if required by conformance/Scryfall checks; reuse existing `layers.rs`, `mana.rs`, `cost_modification.rs`, `statics.rs` paths with zero new runtime cost).
- **Tokens added (1):** `token.eldrazi_spawn`.
- **Cards (13) & non-trivial XMage/Forge/ruling scenarios:**
  1. `wwk.deaths_shadow` (*Death's Shadow*) — root `s_z` (`wwk::`): 13/13 off battlefield; dynamic update on life change; negative life (under *Platinum Angel*) clamps X to 0 (remains 13/13, NOT >13/13).
  2. `mh3.disruptor_flute` (*Disruptor Flute*) — root `m` (`mh3::`): cast tax +{3} applies to both players' spells with chosen name (doesn't change MV); blocks nonmana activations on battlefield AND off-battlefield (cycling/graveyard), allows mana abilities; split/DFC names affect only the chosen face name.
  3. `m15.ensoul_artifact` (*Ensoul Artifact*) — root `m` (`m15::`): XMage `EnsoulArtifactTest` (`test_Boost`, `test_BoostDisappearedOnBlink`); Equipment becomes unattached; timestamp ordering with other base-P/T setters and +1/+1 counters; summoning sickness uses artifact's continuous control.
  4. `aer.tezzerets_touch` (*Tezzeret's Touch*) — root `a_c` (`aer::`): Vehicle crew doesn't overwrite 5/5; unattaching removes from combat if not otherwise a creature; dying returns card to owner's hand using LKI attachment.
  5. `stx.galazeth_prismari` (*Galazeth Prismari*) — root `s_z` (`stx::`): artifacts gain `{T}: Add one mana of any color` restricted to casting instant or sorcery spells (cannot pay creature spells or activated abilities); Treasure created on ETB can tap without sacrificing for instants/sorceries.
  6. `khm.goldspan_dragon` (*Goldspan Dragon*) — root `h_l` (`khm::`): triggers on attack OR spell target (not ability target; multi-target spell triggers once; trigger resolves before targeting spell even if spell countered); Treasures gain `{T}, Sac: Add 2 of any one color` verified through real mana payment solver + manual payment.
  7. `atq.mishras_factory` (*Mishra's Factory*) — root `a_c` (`atq::`): retains land type & `{T}` abilities; summoning-sick animated Factory cannot tap for mana or pump; self-pump after animation.
  8. `woe.restless_bivouac` (*Restless Bivouac*) — root `s_z` (`woe::`): enters tapped; counters persist after animation ends; attack trigger fires even if animated by another effect; summoning sickness applies if animated on entry turn.
  9. `mh2.scion_of_draco` (*Scion of Draco*) — root `m` (`mh2::`): Domain counts distinct basic land types (not land count, not nonbasic subtypes like Desert); grants multiple keywords to multicolored creatures.
  10. `m20.sorin_imperious_bloodlord` (*Sorin, Imperious Bloodlord*) — root `m` (`m20::`): two distinct `+1` abilities; reflexive trigger on second `+1` chooses target only *after* Vampire sacrifice and fizzles (no life gain) if target becomes illegal; `-3` puts Vampire from hand onto battlefield (interacts with *Containment Priest*!).
  11. `otj.stoic_sphinx` (*Stoic Sphinx*) — root `n_r` (`otj::`): hexproof lost immediately after you cast your first spell this turn (even if countered), restored on next turn.
  12. `lci.tishanas_tidebinder` (*Tishana's Tidebinder*) — root `h_l` (`lci::`): 0 or 1 target activated/triggered ability (never mana abilities); source type checked at resolution; leaving battlefield before resolution counters ability without removing abilities (CR 611.2b); abilities gained later survive by timestamp.
  13. `mh3.writhing_chrysalis` (*Writhing Chrysalis*) — root `m` (`mh3::`): Devoid colorless in all zones, survives Layer 6 ability loss, accepts color grants; cast trigger resolves even if countered; sacrifice trigger watches other Eldrazi (including its own Spawn tokens).
- **Focused checks:**
  - `CARGO_BUILD_JOBS=1 cargo test -p managym-cards --test a_c aer:: --test a_c atq:: --test h_l khm:: --test h_l lci:: --test m m15:: --test m m20:: --test m mh2:: --test m mh3:: --test n_r otj:: --test s_z stx:: --test s_z woe:: --test s_z wwk::`

### Slice 6 — Composing Combat, Tokens, Triggers & Replacements (14 cards + 5 tokens)
- **Engine changes:** Data-only composition (check `Keyword::BattleCry` for conformance; zero hot-path additions).
- **Tokens added (5):** `token.angel_4_4_w_flying`, `token.golem_4_4_rw`, `token.dinosaur_0_0_g_trample`, `token.vampire_1_1_w_lifelink`, `token.dragon_spirit_5_5_r_flying`.
- **Cards (14) & non-trivial XMage/Forge/ruling scenarios:**
  1. `mh1.deep_forest_hermit` (*Deep Forest Hermit*) — root `m` (`mh1::`): Vanishing 3 enters with 3 time counters, upkeep removes 1, sacrifices on last removal; creates 4 Squirrels buffed to 2/2 immediately (anthem active on entry).
  2. `snc.disciplined_duelist` (*Disciplined Duelist*) — root `s_z` (`snc::`): Double strike; enters with shield counter; shield counter works even if abilities removed; multiple shield counters remove only 1 on damage; unpreventable damage still deals damage AND removes shield counter (Phase `L24816`); deathtouch + unpreventable damage destroys; sacrifice bypasses shield; replacement ordering with regeneration (Phase `L24777`).
  3. `isd.geist_of_saint_traft` (*Geist of Saint Traft*) — root `h_l` (`isd::`): XMage `GeistOfSaintTraftTest`; Angel enters tapped & attacking (controller chooses defender player/PW; bypasses Propaganda/attack triggers); exiled at end of combat; token doubler exiles both Angels while a Clone of the Angel is not exiled.
  4. `mh2.general_ferrous_rokiric` (*General Ferrous Rokiric*) — root `m` (`mh2::`): Hexproof from monocolored (targetable by multicolored & colorless spells); creates 4/4 RW Golem on multicolored cast (even if countered).
  5. `mom.ghalta_and_mavren` (*Ghalta and Mavren*) — root `m` (`mom::`): XMage `GhaltaAndMavrenTest` (all 8 cases: attacking alone creates 0/0 Dinosaur that immediately dies to SBA unless anthem, or 0 Vampires; other attackers set X at resolution; choose defender player/PW for Dinosaur; Dinosaur bypasses attack triggers).
  6. `otj.goldvein_hydra` (*Goldvein Hydra*) — root `n_r` (`otj::`): enters with X +1/+1 counters; dies trigger reads LKI power (including temporary buffs/-X/-X) to create tapped Treasures.
  7. `moc.goro_goro_and_satoru` (*Goro-Goro and Satoru*) — root `m` (`moc::`): one Dragon Spirit per damaged player when one or more creatures that entered this turn deal combat damage; `{1}{R}` haste locks affected set at resolution (creatures entering later don't get haste).
  8. `ltr.lotho_corrupt_shirriff` (*Lotho, Corrupt Shirriff*) — root `h_l` (`ltr::`): triggers on either player's 2nd spell each turn independently; counts spells cast earlier in the turn before Lotho entered.
  9. `emn.lupine_prototype` (*Lupine Prototype*) — root `d_g` (`emn::`): can attack/block iff either player has 0 cards in hand at declaration time; drawing a card afterward does not remove it from combat.
  10. `m20.nightpack_ambusher` (*Nightpack Ambusher*) — root `m` (`m20::`): other Wolves/Werewolves get +1/+1 (dual Wolf+Werewolf gets +1/+1 once; Ambusher doesn't buff itself; leaving can make marked damage lethal); end-step check counts countered spells and spells cast before Ambusher entered (including Ambusher itself on your turn).
  11. `lci.pugnacious_hammerskull` (*Pugnacious Hammerskull*) — root `h_l` (`lci::`): `TriggerCondition::While` checks no other Dinosaur at attack declaration only (flashing in a Dinosaur before resolution still puts stun counter).
  12. `avr.restoration_angel` (*Restoration Angel*) — root `a_c` (`avr::`): may exile target non-Angel creature you control and return under *your* control indefinitely (even if temporarily stolen); token ceases to exist; returned creature is a new object (drops counters/Auras/Equipment).
  13. `lci.sanguine_evangelist` (*Sanguine Evangelist*) — root `h_l` (`lci::`): Battle cry buffs only *other* attacking creatures (+1/+0 EOT); separate ETB and dies 1/1 flying Bat tokens.
  14. `mmq.snuff_out` (*Snuff Out*) — root `m` (`mmq::`): alternative cost (pay 4 life) requires controlling a Swamp; destroys nonblack creature and bypasses regeneration shields (shield counters still apply).
- **Focused checks:**
  - `CARGO_BUILD_JOBS=1 cargo test -p managym-cards --test a_c avr:: --test d_g emn:: --test h_l isd:: --test h_l lci:: --test h_l ltr:: --test m m20:: --test m mh1:: --test m mh2:: --test m mmq:: --test m moc:: --test m mom:: --test n_r otj:: --test s_z snc::`

### Slice 7 — Metadata, Authoritative Rulings (149), Seeded Play, PolicyInput, Card-Perf & Handoff Checks
1. **Format & rebuild extension (sequential on `mini-heart`, `CARGO_BUILD_JOBS=1`):**
   - `(cd managym && MANAGYM_CARDS_FORMAT=write CARGO_BUILD_JOBS=1 cargo test -p managym-cards --test catalog)`
   - `CARGO_BUILD_JOBS=1 uv run python scripts/build_managym_extension.py`
2. **Refresh printings & Scryfall snapshots:**
   - `uv run python scripts/cards/refresh_printings.py /Users/jack/.lf/workspaces/manabot-02381722/d518ea-sos-1-secrets/.cache/scryfall/default-cards.jsonl.gz`
   - `uv run python scripts/refresh_card_fixture.py --bulk /Users/jack/.lf/workspaces/manabot-02381722/d518ea-sos-1-secrets/.cache/scryfall/default-cards.jsonl.gz`
   - Verify 0 unexpected Scryfall mismatches; never add `scryfall_exceptions.json` unless Scryfall is demonstrably wrong.
3. **Authoritative Oracle rulings closure (149 rulings + 12 zero-ruling cards):**
   - `uv run --no-project python scripts/rulings_census.py --rulings /Users/jack/.lf/workspaces/manabot-02381722/d518ea-sos-1-secrets/.cache/scryfall/rulings.jsonl.gz --dump-missing`
   - Append every ruling row to `managym/tests/fixtures/oracle_rulings/<set>.jsonl` (including new `40k.jsonl`, `atq.jsonl`, and zero-ruling keys in `<set>.none.txt`). Every in-scope ruling -> `tested` with a concrete Rust witness; multiplayer/2HG/Commander/tournament-procedure rulings (e.g. *Death's Shadow* 2HG, *Geist* Duel Commander ban, *Platinum Angel* 2HG & tournament penalties, *Restoration Angel* multiplayer leave-game, *Writhing Chrysalis* Commander color identity) -> `out-of-scope` with specific `reason`.
   - Leave `.lf/wave/coverage/review.jsonl` untouched when admitting cards (`managym/cards/tests/cards/README.md`).
4. **Card-batch handoff checks (`docs/development.md#card-batch-handoff-checks`):**
   - `(cd managym && CARGO_BUILD_JOBS=1 cargo test --test conformance_tests)`
   - `(cd managym && CARGO_BUILD_JOBS=1 cargo test -p managym-cards --lib printings::)`
   - `(cd managym && CARGO_BUILD_JOBS=1 cargo test -p managym-cards --test catalog)`
   - `(cd managym && CARGO_BUILD_JOBS=1 cargo test -p managym-cards --test observability)`
   - `(cd managym && CARGO_BUILD_JOBS=1 cargo test --test rules_tests oracle_rulings mechanic_rulings cr_citations external_scenarios)`
   - `(cd managym && CARGO_BUILD_JOBS=1 cargo test -p managym-engine --lib state_edit record_vocabulary effect_execution)`
   - `uv run --no-project python scripts/card_tests.py`
   - `uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
   - `uv run --no-project python scripts/rulings_census.py --rulings /Users/jack/.lf/workspaces/manabot-02381722/d518ea-sos-1-secrets/.cache/scryfall/rulings.jsonl.gz`
   - `uv run --no-project python scripts/judge_qa_census.py check`
   - `uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
   - `uv run --extra dev pytest tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py tests/model/test_input_readings.py -q`
   - Verify `PolicyInput` graph in **both** card layouts + seeded play across all 51 cards + `card-perf` / Engine Budget bounded comparison against `main` (`2b1b662959`) + QA pass.
   - Verify `uv run python scripts/cards/coverage.py report --set crucible` shows all 51 identities `Admitted` and `Verified` with 0 `admitted_untested` problems.
   - Confirm unrelated games' replay digests, Academy fixtures, conformance receipts, and `scripts/pinned_pilot.py` remain unchanged.

---

## Stress shapes

Boards in this batch that can grow copies, triggers, or choices (target inputs for `card-perf` and bounded hot-path measurements):

1. **Stacked trigger doublers + simultaneous deaths (`Delney, Streetwise Lookout` + `Harmonic Prodigy`):**
   - *Step:* board wipe / simultaneous dies or ETB batch with $K$ doublers ($K \in \{1..4\}$) and $N$ qualifying creatures ($N \in \{4..16\}$).
   - *Growth axis:* $O(N \cdot (K + 1))$ trigger occurrences, independent target/mode choices on stack placement, and pre-departure LKI lookups in `for_each_covering_additional_trigger`.
2. **Multi-recipient 1-damage fan-out (`Ghyrson Starn, Kelermorph`):**
   - *Step:* simultaneous 1-damage ping across $N$ creatures + 2 players (*End the Festivities* / *Goblin Chainwhirler* / combat with $N$ 1/1s).
   - *Growth axis:* $O(N)$ distinct damage-recipient triggers queued simultaneously, each firing a 2-damage batch without recursing on Ghyrson itself.
3. **Mass simultaneous entry with mode tracking (`Gala Greeters`):**
   - *Step:* $N$ creatures entering simultaneously ($N = 8$ via token spell/flicker).
   - *Growth axis:* mode-exclusion checks across simultaneous stack placements; must short-circuit occurrences 4..$N$ with zero spurious stack objects.
4. **Wide Myr swarm attack choice (`Myr Battlesphere`):**
   - *Step:* attack trigger with $N$ untapped Myr tokens ($N \in \{4..20\}$) + multiple defenders (player + planeswalkers).
   - *Growth axis:* `SelectObjects` subset choice ($0..N$ taps) and captured `AttackTarget` damage binding.
5. **Mana-payment solver with multi-ability artifact/Treasure swarms (`Goldspan Dragon` + `Galazeth Prismari`):**
   - *Step:* casting an instant/sorcery or X-spell with $N$ Treasures ($N \in \{4..16\}$), where each Treasure has **three** distinct mana abilities (printed `{T}, Sac: 1`, Goldspan `{T}, Sac: 2 of one color`, Galazeth `{T}: 1 restricted to instant/sorcery`).
   - *Growth axis:* combinatorial mana-source branching in `flow/mana.rs` (ensure solver handles multi-ability Treasures without blowup and offers complete legal choices).
6. **Large attacker board + dynamic token X (`Ghalta and Mavren` + `Geist of Saint Traft` + `Sanguine Evangelist`):**
   - *Step:* declare attackers with $N$ creatures ($N \in \{6..16\}$) attacking across player + planeswalkers, creating X/X attacking Dinosaur or X Vampires + attacking Angel.
   - *Growth axis:* attack-trigger evaluation, defender-selection offers for tapped-and-attacking tokens, and delayed end-of-combat exile tracking.
7. **Opponent-activatable permanents on wide boards (`Nullhide Ferox`):**
   - *Step:* priority action enumeration with $N$ permanents on opponent's battlefield ($N \in \{8..24\}$) when Ferox is absent vs present.
   - *Growth axis:* opponent-side activation scan in `flow/action.rs` (must be gated by board feature so absent-Ferox boards pay zero extra scan).
8. **Off-battlefield named-source lock + tax (`Disruptor Flute`):**
   - *Step:* priority action enumeration & casting across battlefield, hand, and graveyard with $K$ Flutes naming cards.
   - *Growth axis:* `nonmana_source_prohibited` and `CostModification` checks across zones.
9. **Simultaneous uncast mass entry (`Containment Priest` + `Doorkeeper Thrull` + `Hushwing Gryff`):**
   - *Step:* mass reanimation / blink of $N$ creatures + artifacts ($N \in \{6..16\}$) under `Containment Priest` and/or `Doorkeeper Thrull`.
   - *Growth axis:* CR 614.12 prospective-characteristic checks per entering permanent in `proposed_event.rs` and `entry_triggers_suppressed` checks in `triggers.rs`.

## Pass 1 (no code committed; recon only)
- Branch has no commits beyond base 2b1b66295; no sibling cargo/maturin builds running at start.
- Slice 1 touch points found: `state/src/card.rs` (`SourceQuality` ~3484, `ValueChoiceKind` ~1632, `UncounterableSpells` ~3733, `StaticAbility::AbilitiesCantTarget` ~3800); `src/flow/resolution.rs` `target_is_legal` ~7470 (Hexproof/HexproofFrom/AbilitiesCantTarget disallow check, `source.matches(q)`, `player_protected_from`); `can_be_countered_by` ~1780; matches to extend: `agent/record_vocabulary.rs:201,479`, `agent/ability_description/static_ability.rs:64`, `flow/functioning_abilities.rs:150`, `flow/layers.rs:5015`, `flow/mana/profile.rs:223`.
- Next pass: add SourceQuality variants + CantBeTargetedBy + ValueChoice::Player + by_spells, fix all exhaustive matches, then author the 6 cards with tests; run `cargo check -p managym-engine` first (CARGO_BUILD_JOBS=1).

## Pass 2
- Added `SourceQuality::NotColor(Color)` (card.rs variant, ALL entries, wire names `nonwhite`..`nongreen`, token leaf; resolution.rs `matches_source_quality`; record_vocabulary witness). `cargo check -p managym-engine` passes. No tests run; no cards authored yet.
- Finding: Thrun and Gaea's-Revenge-style text == `HexproofFrom(NotColor(Green))` (spells and abilities), so only Autumn's Veil needs spell-only `CantBeTargetedBy`.
- Remaining Slice 1: `ChosenPlayer`/`Player` qualities + `ValueChoice::Player`, `CantBeTargetedBy`, `UncounterableSpells.by_spells`, then the six cards + tests; run `record_vocabulary` and pinned-pilot drift check since ALL grew.

## Pass 3
- Committed: `ValueChoiceKind::Player` (row 0 = chooser, row 1 = opponent), `ValueChoice::Player`, `SourceQuality::{ChosenPlayer, Player}` (bound by `with_entry_choice`, matched in `is_warded_off_by`), `c13.true_name_nemesis` + 2 tests; `record_vocabulary` passes.
- Not done: pinned-pilot zero-drift check; DEBT vs chosen player's graveyard/exile cards (owner fallback) and blocking witnesses for TNN; Academy label for `Player` quality ("player").
- Next: `CantBeTargetedBy` (Vines: by effect controller's opponents; Autumn's Veil: player-granted, spells only), `UncounterableSpells.by_spells` + countering source in `spell_can_be_countered` (callers: counter_spells passes `by: Option<ObjectId>`), Thrun (`HexproofFrom(NotColor(Green))` + uncounterable + indestructible on your turn), Mother of Runes (`GrantStatic(Protection(ChosenColor))` resolve from frame.chosen_value), Great Sable Stag.

## Pass 4
- Committed: `UncounterableSpells.by_spells: Option<CardPredicate>` (only a countering *spell* matching it is ignored; `spell_can_be_countered(object, by)`), `StaticAbility::SpellsCantTarget(SourceQuality)` (any player's spells, not abilities), `m11.autumns_veil` + 2 tests. Veil, like Veil of Summer, grants to creatures present at resolution (no later entrants; CR 611.2c gap).
- Plan change: `CantBeTargetedBy` replaced by `SpellsCantTarget`. Vines of Vastwood still needs an effect-controller-relative "can't be targeted by opponents of the effect's controller" (spells+abilities) grant; consider `Modification::GrantStatic(HexproofFrom)` is insufficient (it's relative to the permanent's controller) — new `StaticAbility` or modification needed.
- Next: Vines, Thrun (HexproofFrom(NotColor(Green)) + CantBeCountered + indestructible on your turn), Mother of Runes (resolve ChosenColor in GrantStatic Protection), Great Sable Stag, TNN blocking/graveyard witnesses, pinned-pilot check, record_vocabulary + fixture refresh. Scryfall IDs: Thrun 374b5642-8fd2-414b-b634-9a9cba801846 (or 6d9f51dd…/d9e39ca9…, pick first-printing), Vines e8bd8b10-de86-4bb6-b49f-6ccb5297c81c, Mother of Runes 0b1a46ab-95cb-4c24-924f-fc2afd4fcac7, Great Sable Stag 451c8a79-1e8a-437d-836f-31155914c551 (lookup cache: ../d518ea-sos-1-secrets/.cache/scryfall/default-cards.jsonl.gz).

## Pass 5
- Committed: `StaticAbility::CantBeTargetedBy(SourceQuality)` + runtime `SourceQuality::OpponentsOf(PlayerId)` (bound from `Opponents` at ApplyContinuous to the effect's controller); `GrantStatic(Protection(ChosenColor))` resolves from `frame.chosen_value` (ChooseValue Color). Cards: `zen.vines_of_vastwood`, `one.thrun_breaker_of_silence`, `ulg.mother_of_runes`, `m10.great_sable_stag` + one test each (Thrun test covers nongreen bolt blocked + indestructible on own turn only; no green-spell-allowed or Vines-kicked +4/+4 or Mother SBA-aura witness yet). Fixed pass-4 breakage in observability/definitions tests (`by_spells`, new static rows; spell-only grants are exempted from printed-card token checks via `granted_by_spell_only`).
- Verified: s_z/m/n_r focused tests, `catalog`, observability `every_static*`.
- Not yet run: extension rebuild + `scripts/refresh_card_fixture.py`, pinned-pilot zero-drift, `rules_tests`, TNN blocking/graveyard witnesses, Oracle rulings for the 4 cards + Autumn's Veil, Vines kicked witness, Thrun green-spell witness.

## Pass 6
- Added `thrun_can_be_targeted_by_a_green_opponent_spell` (one.rs) — written but NOT yet run: sibling workspace `3307e0` held a native `cargo test` the whole pass, so no build was started here (sequential-build rule).
- Still open: Vines kicked +4/+4, Mother of Runes Aura/Equipment drop, TNN blocking/graveyard witnesses, Oracle rulings (4 cards + Autumn's Veil), extension rebuild, `refresh_card_fixture.py`, pinned-pilot zero-drift, `rules_tests`.

## Pass 7
- Ran `cargo test -p managym-cards --test n_r one::` under `lockf /tmp/manabot-cube-native.lock` (CARGO_BUILD_JOBS=1): 20 pass incl. `thrun_can_be_targeted_by_a_green_opponent_spell`. No new commits (c0b41ae7e is head).
- Next pass: close Slice 1 (Vines kicked +4/+4 witness, Mother of Runes Aura/Equipment drop, TNN blocking/graveyard witnesses, Oracle rulings for 4 cards + Veil), then Slice 2 (entry replacements). Always wrap Rust builds/tests in `/usr/bin/lockf -k /tmp/manabot-cube-native.lock env CARGO_BUILD_JOBS=1 ...`.

## Pass 8
- Committed Vines kicked/unkicked +4/+4 witness (s_z `vines_of_vastwood` 2 pass). Gray Ogre is 2/2.
- Still open Slice 1: Mother of Runes Aura/Equipment drop, TNN blocking/graveyard witnesses, Oracle rulings (4 cards + Veil), extension rebuild + refresh_card_fixture.py, pinned-pilot drift, rules_tests. Then Slice 2 (entry replacements). Progress is slow (6/51 cards): next pass should stop adding witnesses piecemeal and start Slice 2 engine work, deferring rulings/fixtures to one handoff pass.

## Pass 9
- Committed `ReplacementEffect::EnterZoneInstead { on: EntryScope, unless_cast, to }` (appended at enum end; hooks in `battlefield_entry_replacements` + apply arm in proposed_event.rs; functioning_abilities, mana/profile, record_vocabulary) and `c14.containment_priest` with witness (uncast Animate-style entry exiled, cast Ogre enters). catalog + observability green. Printings row for c14.containment_priest NOT yet added (needs `scripts/refresh_card_fixture.py` handoff).
- Cast detection: `entry.spell.cast_origin().is_some()`.
- Remaining Slice 2: Lake of the Dead (`EnterOrZone`, needs choice via sacrifice-or-decline), Phylactery Lich (`CounterKind::Phylactery` + `AsEntersPutCounter`), Mockingbird (`ManaValueAtMostManaSpentToCast`), Living Conundrum (empty-effect `DrawInstead` + 10/10 static). Extra Priest witnesses still wanted: simultaneous entry, token allowed, noncreature animated/God-as-noncreature. Oracle rulings for Priest recorded in .lf/scratch/crucible3_cards.json (not yet in ledger).
- Then Slice 1 handoff (Mother Aura/Equipment drop, TNN witnesses, rulings incl. Veil, extension rebuild, refresh_card_fixture, pinned-pilot, rules_tests) — still deferred, not passed.

## Pass 10
- Committed (all green: catalog 57, observability 111, a_c 410, m 883): 4b930f410 Living Conundrum (+ layer cache: hand revision/read now also covers library size, fixing stale `CardsInLibrary` statics), 88c6f14df Mockingbird (`SourceRelation::ManaValueAtMostManaSpentToCast`; `PredicateSource.mana_spent`; entry clause objects asked via `Asker::Frame(entry.replacement_frame)` so the spell's payment is readable), 37d65d496 Phylactery Lich (`CounterKind::Phylactery`, `ReplacementEffect::AsEntersPutCounter`, `SelectionOrigin::AsEntersCounter`, `PendingEvent.entry_counter_placed`; 3 witnesses), 66a077899 Lake of the Dead (`ReplacementEffect::EnterOrZone`, `PendingEvent.entry_otherwise`, `EventBatch::decline_entry_payment`; pay/decline/no-Swamp witness).
- Slice 2 card code is complete: 5/5 cards. Overall 11 of 51 done.
- Gaps still owed for Slice 2: Lake `{T}, Sac Swamp: BBBB` mana witness; Mockingbird uncast (spent 0) + decline witnesses; Lich same-time artifact witness; Priest extras (simultaneous entry, token allowed, animated noncreature exiled, creature-as-noncreature not exiled); Oracle rulings ledger entries for Priest/Lake/Lich/Mockingbird/Conundrum (text in .lf/scratch/crucible3_cards.json); printings rows (c14.containment_priest, all.lake_of_the_dead, m11.phylactery_lich, blb.mockingbird, mkm.living_conundrum) via refresh scripts (Scryfall cache path in plan no longer exists — find a new source); pinned-pilot zero-drift + extension rebuild (new enum variants appended at end; `CounterKind::ALL` 62→63).
- Next: Slice 3 per plan, or first a short handoff/witness pass for the gaps above (Slice 1 handoff also still deferred).

## Pass 11
- Committed Priest token witness (a_c containment_priest 2 pass). Rest of handoff list unchanged: Priest simultaneous/animated extras, Lake BBBB, Mockingbird uncast/decline, Lich artifact witnesses; rulings ledger + printings rows (find Scryfall source); extension rebuild, refresh_card_fixture, pinned-pilot, rules_tests; Slice 1 handoff. Slice 3 not started.

## Pass 13 (witness batch)
- Done (commit on branch): Lake of the Dead `{T}, Sacrifice a Swamp` mana witness (ability only offered while paying; cast a BBB spell to drive it), Mockingbird uncast + decline witnesses.
- Still open: Phylactery Lich simultaneous-artifact witness (needs a way to enter Lich and an artifact together), Containment Priest simultaneous-entry / animated-noncreature / creature-as-noncreature witnesses.
- Handoff batch not started: rulings ledger + printings for 5 Slice 2 cards, Slice 1 items, build_managym_extension / refresh_card_fixture / pinned-pilot / rules_tests.

## Pass 14
- Done: Lich simultaneous-artifact witness (m11) and Priest simultaneous-entry + Purphoros-as-noncreature witnesses (c14), via Genesis Wave (X must cover MV). Commit on branch.
- Not witnessable: Priest "animated noncreature" — no Opalescence/March of the Machines in catalog (needs a named missing card).
- Still open: rulings ledger + printings for 5 Slice 2 cards (find new Scryfall rulings source; old cache path gone), Slice 1 items, extension rebuild, refresh_card_fixture, pinned-pilot, rules_tests.

### Pass 15 — handoff batch (commit 90c19d576)
- Scryfall source: `d518ea-sos-1-secrets/.cache/scryfall/{default-cards,rulings}.jsonl.gz` (sibling workspace). Extension rebuilt; printings (11 cards), scryfall_cards fixture, 37 Oracle ruling rows + thrun/mother zero-ruling keys added; census clean, rules_tests ledger targets and pinned-pilot green (pytest via `uv run --no-sync --with pytest`).
- New witnesses: Stag vs Counterspell, Veil countered, Priest+Genesis Wave, Mother drops green Aura. Bug task 66ef54: Veil protects only creatures present on resolution (ignored reproducer m11::autumns_veil_protects_a_creature_that_enters_afterwards).
- Priest animated-noncreature ruling is `needs march-of-the-machines`; TNN no-controller ruling is `out-of-scope` (no catalog graveyard source). Veil ability ruling `out-of-scope` informational.
- Next: Slice 3 (51-card plan, 11 admitted). The 3 untouched printings tsv drifts (hou/lea/otj) were reverted on purpose.

### Pass 16 — Slice 3 start
- Done (committed): `TurnCount::NontokenCreaturesDied` + `PlayerTurnHistory.nontoken_creatures_died` (zones.rs, history_reads, runtime_facts, record_vocabulary, ability_description, differential, observability witness, pyi/experience/projection/text_observation/public_api/protocol schema). `cargo check --lib` green; no tests run yet; extension not rebuilt.
- Finding: the doubler LKI path already snapshots counts before the event (`snapshot_lookback_sources`, triggers.rs ~3560); write Delney/Prodigy cards first and witness a board wipe before touching `for_each_covering_additional_trigger`.
- Next: `SourceRelation::Other`, `DealsDamage.max_amount` + `ObjectSelector::TriggeringDamageRecipient`, then 7 cards + `40k.json`/`40k.rs` mount, witnesses, external_scenarios flip, handoff checks (rebuild, printings, rulings, pinned-pilot).

## Pass 18 (Slice 3)
- Done: `SourceRelation::Other` (commit on branch; candidate id via `CharacteristicView.object`; `cargo check --lib` clean). Remaining: steps 2–6 of pass-16 list (DealsDamage.max_amount + TriggeringDamageRecipient, 40k.json, 7 cards + witnesses, LKI doubler fix in `for_each_covering_additional_trigger`, external_scenarios flip, handoff checks).

## Pass 19 (Slice 3)
- Done (commits f68a3818b, Ajani witness, 9442d1057): `DealsDamage.max_amount`, `ObjectSelector::TriggeringDamageRecipient` (permanent recipient bound via `remembered`; player recipient is `Players(TriggeringPlayer)`), 7 cards + `40k.json`/`40k.rs`, witnesses (Delney entry/power-3/board-wipe, Prodigy, Ghyrson player recipient, Gadrak, Thrull, Gryff, Greeters, Thrull+Ajani), external_scenarios row flipped, extension rebuilt, printings + Scryfall snapshots refreshed, catalog + printings checks green, `mh2.none.txt` has Harmonic Prodigy.
- Finding: no change was needed in `for_each_covering_additional_trigger`; the Delney board-wipe witness already passes.
- Remaining (pass 20): close Oracle rulings. `oracle_rulings_ledger_is_valid` fails for the 6 non-zero cards (stubs: `uv run --no-project python scripts/rulings_census.py --set <set> --dump-missing`; 26 rulings: 40k 1, m15 7, m21 2, mkm 15, snc 1). Informational "Triggered abilities use the word when" rows -> out-of-scope; others need directed witnesses: Delney (independent mode choices via Greeters+Delney; power raised/lowered after trigger queued; counters-on-entry replacement unaffected; two Delneys = 3 triggers; linked exile; already-blocked stays blocked; face-up), Thrull/Gryff (simultaneous entry, replacements unaffected, non-creature-specific trigger), Gadrak (attacked stays attacking; counts earlier deaths), Greeters (distinct modes for simultaneous entries via Dragon Fodder), Ghyrson (multiple/simultaneous 1-damage instances; permanent recipient). Also a Ghyrson witness for a damaged permanent.
- Then: `rules_tests` oracle_rulings + cr_citations + external_scenarios re-run, `uv run python scripts/card_tests.py`, pinned-pilot (`tests/model/test_pinned_pilot.py`), refresh_card_fixture check (`scryfall` test in catalog). Slice 4 not started.

## Pass 20 (Slice 3 rulings, partial)
- Committed: observability test binary fixed (it failed to compile after pass 19: `max_amount`, `TriggeringDamageRecipient`); new witnesses `ghyrson_starn_triggers_for_every_one_damage_instance`, `two_delneys_trigger_small_creature_abilities_three_times`; 40k ledger complete; informational "when" rows out-of-scope.
- Still missing rulings: m15 5 (Gryff: replacements unaffected, "as enters", look-at-permanent, non-creature trigger event, simultaneous entry), m21 2 (Gadrak attacked stays attacking; counts deaths before Gadrak entered), mkm 12 (Delney independent modes/targets, linked exile, power lowered/raised after queued, blocked stays blocked, face-up, replacements; Thrull simultaneous/replacement/non-creature event), snc 1 (Greeters simultaneous distinct modes). Need witnesses, then `rules_tests` oracle_rulings/cr_citations/external_scenarios, card_tests.py, pinned pilot.

## Pass 21
Oracle ledger valid: census 0 missing; rules_tests oracle_rulings/cr_citations/external_scenarios pass. New: gadrak_stays_attacking_after_the_artifacts_leave, delney_does_not_double_enter_with_counter_replacements. Approximate witnesses (see questions.md): Delney 11fd09b2ebe4/85d3f9ec0943, Greeters simultaneous entry. Deferred: card_tests.py (needs cargo-nextest, absent here), test_pinned_pilot, handoff checks. Slice 4 not started; bug 66ef54 open.

## Pass 22 (steer: split Slice 4; Autumn's Veil 66ef54)
- Done: 66ef54 fixed. New player-held `StaticAbility::ControlledCreaturesSpellsCantTarget(SourceQuality)` (CR 115.9, 611.2c) read in `target_is_legal` via `player_creatures_shielded_from_spell` (per-player record index, only on creatures). Veil data uses it (Blue + Black grants); tests: entrant-after-resolution (unignored, with opponent negative), `autumns_veil_follows_control_of_the_creature`. No second task.
- Slice 4 narrowed sequence, one mechanism per pass, each with a red test first, then offer/legality trace, both PolicyInput layouts, ActionSpace, text_observation, Academy, negative control, Oracle rulings, printings, handoff checks:
  1. 4a Any-player activation (Nullhide Ferox): failing opponent-activation scenario first; trace offer vs legality, payer vs source controller, controller-only negative control; no scan of every opposing permanent on the common path (index/flag keyed by the activation restriction).
  2. 4b Captured attack defender (`AttackedDefender`, Myr Battlesphere + `token.myr_1_1`).
  3. 4c Player-target spell predicate (`TargetSpec.targets_player`, Dawn Charm).
  4. 4d Own-instant loyalty (`LoyaltyAtInstantSpeed`, The Wandering Emperor + `token.samurai_2_2_w_vigilance`).
  5. 4e Attacked-planeswalker combat removal (CR 506.4, Swift Reconfiguration) and Platinum Angel.
- Before review: replace approximate witnesses (questions.md pass 21: Delney 11fd09b2ebe4 independent modes, 85d3f9ec0943 face-up, Greeters simultaneous entry) with targeted fixtures.

## Pass 23 (4a Nullhide Ferox, partial)
- Built: `ActivationRestrictions.any_player_may_activate` (CR 602.2; `state/src/card.rs`), `LayerBoard.shared_activations` index (built once per board in `flow/statics.rs`; opponent offers in `flow/action.rs` `append_permanent_activations(shared_only)` visit only indexed permanents, so boards without one pay nothing), controller check in `activate_ability_action` relaxed only for flagged abilities, `ability_description` rider. Card `grn.nullhide_ferox` (hexproof, noncreature-cast ban, {2} lose-all-abilities, `DiscardedInstead by Opponent → Battlefield`). Test `nullhide_ferox_offers_its_ability_to_the_opponent_who_pays` (offer for player 1, controller-only Hedron Archive negative, stack controller = payer, source controller unchanged, no second offer once abilities lost) passes; lib policy_input/record_vocabulary/activation tests pass.
- Still open for 4a: witnesses for noncreature ban lifting after ability loss, opponent- vs self-caused discard, not activatable from hand; Oracle rulings rows (ledger test `oracle_rulings_ledger_is_valid` fails until Ferox is audited, needs printing refresh after extension rebuild: `refresh_printings.py` + `refresh_card_fixture.py` did not see Ferox before rebuild); projection of the flag into Observation/text_observation/Academy/PolicyInput (ability_description covers text only); absent-vs-present board cost measure against main.
- Pass 24: built Ferox witnesses (ban lift, opponent-vs-cleanup discard, hand non-activation, later grants kept), 3 ledger rows, grn printings + scryfall fixture (only grn; unrelated hou/lea/otj/thob drift reverted), extension rebuilt; rules_tests ledger and census green. Committed.
- Still open for 4a: projection of `any_player_may_activate` into Observation/text_observation/Academy/PolicyInput (both layouts); absent-vs-present board cost measure vs main. Then 4b–4e.
- Pass 25: 4a projection closed by the existing path: activation restrictions (once_each_turn, etc.) reach Observation/text_observation/Academy only as `ability_description` text, no PolicyInput columns, so `any_player_may_activate` rides the same text (test `shared_activation_reads_as_any_player_may_activate`); no new policy column (stable columns). Still open: absent-vs-present board cost bench vs main (single-job discipline), then 4b–4e.

## Pass 26 (4b scoping only, no code)
- Bench still not run (needs single-job lockf run vs main); no code or tests changed this pass.
- 4b findings: `trigger.attacker` is already set at `src/flow/triggers.rs:1697` for `AttackersDeclared`, but no defender is captured. `PendingTrigger` -> `EffectFrame` copies fields at `src/flow/resolution.rs:2050-2075` (see `triggering_player`; `EffectFrame` is defined in `src/flow/decision.rs:~547`). `Combat::defender(attacker)` (`src/flow/combat.rs:131`) returns `Option<AttackTarget>`. Precedent for a stored `AttackTarget`: `sneak_defender` (`state/src/stack_object.rs:324`).
- Plan: add `attacked: Option<AttackTarget>` on `PendingTrigger`, `occurrence` and `EffectFrame` (CR 508.1, 608.2c). Capture it at triggers.rs:1697 from `combat.defender(attacker)`. Add `ObjectSelector::AttackedDefender` for `DealDamage.what` (resolves to a player or a permanent). Add `token.myr_1_1`, `som.myr_battlesphere` (tap N untapped Myr as an effect, +X/+0 until EOT, X damage), then add the walk/catalog/ability_description/record_vocabulary arms. Witnesses: leaves-before-resolution, planeswalker defender, summoning-sick Myr tapped.
- Next: implement 4b as above (one pass), then 4c–4e.

## Pass 27 (4b built)
- Committed 046900451: `attacked: Option<AttackTarget>` on `TriggerOccurrence` (captured at triggers.rs from `Combat::defender`), `EffectFrame.attacked`, `ObjectSelector::AttackedDefender` (resolved in `resolve_affected`; planeswalker gone -> nothing), `token.myr_1_1`, `som.myr_battlesphere`; 5 witnesses (player, planeswalker, planeswalker gone, Battlesphere gone, decline) in `cards/tests/cards/som.rs`. catalog 57 + record_vocabulary green.
- Still open for 4b: Oracle rulings ledger rows (3 rulings: X chosen at resolution; tap even if Sphere gone/no bonus but damage; any untapped Myr incl. non-tokens/summoning-sick), `refresh_printings.py` + `refresh_card_fixture.py` after extension rebuild, oracle_rulings fixture rows for som. Add a non-token Myr witness for ruling 3.
- Still open overall: board-cost bench vs main (4a); 4c-4e; card_tests.py, test_pinned_pilot, handoff checks; replace approximate Delney/Greeters witnesses.

## Pass 28 (4b closed)
- Committed: non-token Myr witness (`taps_a_non_token_myr_too`, a second Battlesphere), 3 som ledger rows, som printings + Scryfall (som/tsom) refresh, extension rebuilt. Battlesphere tests moved out of a nested module because the ledger only registers `cards::<set>::<fn>` paths. rules_tests oracle_rulings green.
- Next: 4c Dawn Charm (`TargetSpec.targets_player`), 4d Wandering Emperor (`LoyaltyAtInstantSpeed`), 4e Swift Reconfiguration (CR 506.4) + Platinum Angel; then bench vs main, Delney/Greeters witnesses, handoff checks (card_tests.py needs cargo-nextest, absent).

## Pass 29 (4c Dawn Charm)
- `TargetSpec.targets_player` (resolution.rs, ability_description.rs), `plc.dawn_charm`, two witnesses + ruling row; plc tests (7) and oracle_rulings pass. Deferred to final handoff: plc printings and Scryfall snapshot refresh (needs extension rebuild). Arc Trail with a mixed `1RWW` pool raises a mana-payment Modal; fund spells separately in tests.
- Next: 4d Wandering Emperor (`LoyaltyAtInstantSpeed`), 4e Swift Reconfiguration + Platinum Angel, bench, handoff.
- Pass 30 (4d, commit 846161589): The Wandering Emperor + `token.samurai_2_2_w_vigilance`. Design differs from plan: static is `PlayerHas{who: You, condition: SourceMatches(entered_this_turn), LoyaltyAtInstantSpeed(source_relation: This)}` read by `Game::static_loyalty_at_instant_speed`; new `SourceRelation::This` (the asking source itself); definitions lint allows source relations in `LoyaltyAtInstantSpeed` under `statics`. 4 witnesses + ruling row (neo.jsonl) pass; catalog, observability 111, rules_tests oracle_rulings pass. Also fixed observability.rs compile break (AttackedDefender) and plc.json canonical order. Spark Double not in catalog (see questions.md). plc/neo printings + Scryfall refresh deferred to final handoff (need extension rebuild).
- Next: 4e Swift Reconfiguration (CR 506.4 in `flow/sba.rs`) + Platinum Angel with witnesses and ruling rows; then 4a bench vs main, Delney/Greeters witnesses, handoff.

- Pass 31 (4e): Swift Reconfiguration + Platinum Angel authored (nec/mrd json) with witnesses (`nec::swift_reconfiguration_makes_a_vehicle_and_removes_an_attacker_from_combat`, `mrd::platinum_angel_prevents_the_life_loss_until_she_leaves`). CR 506.4 for an attacked ex-planeswalker already holds via `is_valid_permanent_defender` (layered planeswalker check) — no sba.rs change needed; a creature-planeswalker fixture is not in the catalog so that ruling stays approximate. Still open: ruling rows + printings/Scryfall refresh for nec/mrd (bulk file), Platinum extra witnesses (poison, draw-empty, LoseGame, opponent WinGame), 4a bench vs main, Delney/Greeters witnesses, handoff checks.
- Pass 33: Platinum Angel LoseGame/WinGame witness committed. Remaining: Delney/Greeters fixtures (still no targeted small creature + morph + simultaneous-entry fixture; left approximate), 4a board-cost bench vs main (single-job lockf), handoff checks (Python checks, Scryfall printing check, pinned_pilot, engine_budget, test_pinned_pilot; card_tests.py deferred, no cargo-nextest).
- Pass 34: handoff checks run: extension rebuilt, printings/Scryfall refresh no-diff, printings/catalog/oracle_rulings/cr_citations/mechanic_rulings/conformance green (conformance fixed for chosen-player protection + nongreen targeting tags), test_pinned_pilot 2 pass. Deferred to CI: Engine Budget board-cost bench vs main (needs main bench build), card_tests.py (no cargo-nextest).

## Review pass 1 fixes (targets 2, 3, 8)
Done in this pass: Living Conundrum 2/5; `ObjectClause.untapped` (CR 701.26, new — `tapped:false` was a silent no-op) used by Myr Battlesphere with negative witness `som::offers_only_untapped_myr...`; `as_enters_counter` admitted in text_observation/recording/prompt.ts; `nontoken_creatures_died` rendered only when it differs from `creatures_died`, added to types.ts. Scryfall + text_observation pytest pass (245). Remaining: targets 1 (Slices 5–6 + redo 7), 4, 5, 6, 7, 9. Note: SelectCards offers one representative of interchangeable tokens, so witnesses assert absence, not counts.

Pass 21: Autumn's Veil tests (5, `--test m autumn`) pass on a6a4ef141. Still open in Target 4: fold ControlledCreaturesSpellsCantTarget (effects.rs:631, layers.rs:5022, m11.json:44/51, observability.rs:2351/2788/4037, record_vocabulary.rs:202/492) into CantBeTargetedBy; seat identity in observation/text_observation. Then Targets 5,6,7,9,1.

## Pass 22
Target 4 done: `ControlledCreaturesSpellsCantTarget` deleted; `CantBeTargetedBy` gains `spells_only` (player-held grant = Autumn's Veil). Sites updated (effects, resolution, layers, functioning_abilities, mana/profile, record_vocabulary, ability_description, m11.json, observability). Autumn's 5, vines/thrun, observability static tests pass. Seat identity in Observation/PolicyInput/text_observation unchanged (static text via ability_description only). Next: Targets 5, 6, 7, then 9, then Target 1 (Slices 5–7). Deferred: pinned pilot, fixture/ruling refreshes, card_tests.py.

## Pass 23 (decision 24)
Target 5 done (commit: Settle EnterZoneInstead before as-enters counter; witness c14 containment_priest_exiling_an_uncast_phylactery_lich_places_no_counter passes, a_c containment_priest 5 green). Next: Target 6 (Ferox finalized_view player mismatch action.rs:1766/play.rs:4259, dual-layout PolicyInput test, board-cost bench), Target 7 (TriggeringDamageRecipient uniform + 40k.rs witnesses), Target 9, Target 1 slices 5-7.
- Pass 26: Target 6 fix committed (finalized_view prices by controller); PolicyInput dual-layout test, Targets 7, 9, 1 still open.

## Pass 27
Target 7 resolve_affected change + 40k.json Union removal committed (Ghyrson player witnesses pass). Still missing: permanent-recipient Ghyrson witness (needs 1-damage-to-creature source, e.g. Walking Ballista via aer.rs:800 pattern), Target 6 PolicyInput test (Ferox opponent offer, True-Name Nemesis), Target 9 witnesses, Target 1.
- Pass 35: Ferox opponent policy-capture witness committed (weak: asserts capture exists). Still open: True-Name Nemesis ValueChoice::Player policy test, Target 9 witnesses, Target 1 Slices 5-7.
- Pass 36: True-Name Nemesis ValueChoice::Player PolicyInput witness committed (policy_input/tests.rs; self vs opponent edges differ). Open: Target 9 witnesses, Target 1 Slices 5-7 (27 cards). Steer: land after review+checks.

### Slice 5 progress (pass 37)
- Built+tested (cards/ruling-less): atq.mishras_factory, woe.restless_bivouac, wwk.deaths_shadow, m15.ensoul_artifact. Merge 276a529aa had broken `AbilityRating` (CantBeTargetedBy arm) — fixed in state/src/card.rs.
- Remaining Slice 5: disruptor_flute, tezzerets_touch, galazeth_prismari, goldspan_dragon, scion_of_draco, sorin_imperious_bloodlord, stoic_sphinx, tishanas_tidebinder, writhing_chrysalis (+token.eldrazi_spawn, Devoid). Rulings/printings/Scryfall fixtures and Oracle witnesses (Platinum Angel clamp etc.) not yet done for the 4 built.
- Plan focused-check command is invalid cargo syntax: run one `--test <bin> <filter>` per binary.
- Authoring: JSON has fields `abilities` (triggers), costs ordered WUBRG-ish `{1}{W}{R}`; cards need scryfall_id from crucible3_cards.json first_id; format with `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog`.

### Slice 5 progress (pass 38)
- Built+tested (commit follows 5458f27a8): otj.stoic_sphinx, mh2.scion_of_draco, aer.tezzerets_touch (CastThisTurn Not-condition grant; Mul-by-2 over BasicLandTypes; Dies/Attached->Move Triggering to Hand).
- Remaining: disruptor_flute, galazeth_prismari, goldspan_dragon, sorin_imperious_bloodlord, tishanas_tidebinder, writhing_chrysalis (+token.eldrazi_spawn, Devoid). Then rulings/printings/Scryfall fixtures, Oracle witnesses for all Slice 5, Slices 6-7, handoff checks.
- Run tests one binary per command: `cargo test -p managym-cards --test <bin> <filter>`.

### Slice 5 progress (pass 39)
- Built+tested: mh3.writhing_chrysalis + token.eldrazi_spawn. Devoid = card `color_override: []` (no Keyword::Devoid; Scryfall keyword conformance not yet run). Witness covers colorless in hand/battlefield, cast trigger -> 2 Spawn, sacrifice -> counters. Still missing: lose-all-abilities-stays-colorless, color-grant, countered-cast-trigger witnesses.
- Mana-sacrifice abilities (Spawn/Scion) are not offered at priority; drive them by paying a cost (e.g. Hedron Archive with pool "2").
- Remaining: disruptor_flute, galazeth_prismari, goldspan_dragon, sorin_imperious_bloodlord, tishanas_tidebinder. Then rulings/printings/Scryfall, Target 9, Slices 6-7, handoff.
- Test runs queue behind the shared lockf for minutes; use background + wait.

### Slice 5 progress (pass 40)
- Built+tested (commits after 80dde81a3): disruptor_flute, galazeth_prismari, goldspan_dragon, sorin_imperious_bloodlord (+1 first ability only), tishanas_tidebinder (trigger counter + LoseAllAbilities on source). All 13 Slice 5 cards now defined with a behavioral test.
- Open: Sorin 2nd +1 (reflexive sacrifice) and -3 witnesses; Tidebinder applies LoseAllAbilities to CounteredAbilitySources without an artifact/creature/PW type check (CR/ruling "source type at resolution") — needs a witness/fix; Flute cast-tax (+{3}) tested via pool only, not split/DFC names; Goldspan attack/spell-target triggers untested (grant verified via castability, not via actual activation — mana-sac abilities are not offered at priority).
- Next: Slice 5 ruling witnesses (Chrysalis lose-abilities/color-grant/countered-cast, Death's Shadow clamp, etc.), printings/Scryfall/rulings refreshes, Target 9, Slices 6-7, handoff checks.
- Test helper note: `castable_with_pool(s, pool, id)` only counts battlefield mana sources, not setup lands.

### Slice 5 progress (pass 41)
- Added Chrysalis witness (stays colorless after LoseAllAbilities; takes granted red) — passes in `--test m`. Still open: countered Chrysalis cast trigger, Death's Shadow clamp under Platinum Angel, Sorin 2nd +1 / -3, Tidebinder source-type check, then printings/Scryfall/rulings refreshes, Target 9, Slices 6-7, handoff.
- Pass 42: Death's Shadow/Platinum Angel witness committed (s_z binary). Open: countered Chrysalis cast trigger, Sorin 2nd +1/-3, Tidebinder source-type check, refreshes, Target 9, Slices 6-7, handoff.
- Pass 43: Tidebinder source-type fix + enchantment witness, countered Chrysalis cast trigger witness, Sorin 2nd +1 (accept/decline) and -3 witnesses committed. Open: printings/Scryfall/rulings refreshes for 13 Slice 5 cards, Target 9, Slices 6-7, handoff checks.

- Pass 44: extension rebuilt; printings + Scryfall refreshed for the 12 Slice 5 sets and committed ("Refresh printings and Scryfall snapshots for Slice 5 cards"). Ruling stubs for 13 cards saved at `.lf/scratch/slice5_ruling_stubs.jsonl` (generated by `scripts/rulings_census.py --set <s> --dump-missing`; sets otj/stx: stoic_sphinx and galazeth_prismari have zero rulings -> add to `oracle_rulings/{otj,stx}.none.txt`). `oracle_rulings_ledger_is_valid` currently fails listing the 13 unaudited cards. Existing witnesses to cite (lci.rs/mh3.rs/wwk.rs/atq.rs/m20.rs/woe.rs/mh2.rs): Tidebinder enchantment-source (lci), Chrysalis colorless/granted color/countered cast trigger (mh3), Death's Shadow negative life (wwk), Factory animate + summoning sickness (atq), Bivouac summoning sickness (woe), Sorin accept/decline/-3 (m20). Missing witnesses to write: Tezzeret's Touch (5/5 base, Equipment unattached, Vehicle crew, removed from combat, summoning sick), Ensoul (pump modifiers, base overwrite, Equipment), Goldspan (countered spell, one trigger for multi-target), Tidebinder (gained ability kept; leaves before resolution), Sorin (illegal reflexive target), Flute (token name, cost order, alt names), Bivouac (counters stay, non-own animation attack trigger), Death's Shadow (13/13 off battlefield, live X). Two-Headed Giant and Commander rulings -> out-of-scope. Then Target 9, Slices 6-7, handoff checks.

- Pass 45: committed ensoul/tezzeret base-size witnesses (Walking Ballista) and 21 ledger rows + otj/stx none entries; `oracle_rulings` test is green. `rulings_census.py` still lists 16 unaudited Slice 5 rulings (stubs in `.lf/scratch/slice5_ruling_stubs.jsonl`, match by ruling_hash): tezzerets_touch x3 (Equipment unattached, Vehicle crew, removed from combat), goldspan x2 (countered spell, multi-target one trigger), tidebinder x2 (gained ability kept, leaves before resolution), ensoul Equipment, sorin illegal reflexive target, flute x4 (7275d2d8 token name, 889b8c10 cost order, fb48b483 alt names), chrysalis 053cd296 (devoid in hand), bivouac x2 (counters stay, non-own animation attack trigger), deaths_shadow 6b98da96 (13/13 off battlefield). Next: write those witnesses + rows, census green, then Target 9, Slices 6-7, handoff checks.

- Pass 46 (commit "Witness Equipment unattaching…"): 5 witnesses + rows (Touch/Ensoul Equipment unattach, Chrysalis colorless in hand, Shadow 13/13 in hand, Bivouac counters). Census missing 11: Touch vehicle-crew + combat-removal (1afd453aa6bc, 30525cad0aca), Goldspan (223ad7286a04, 69c9e371e636), Tidebinder (4368d606bbab, de712687a537), Sorin illegal reflexive target (b18cb1248cf5), Flute (7275d2d8b6d2, 889b8c10da1e, fb48b483c97a), Bivouac other-effect attack trigger (c9e2208eccd0). Stubs in slice5_ruling_stubs.jsonl. Tip: in-hand checks use `default_content_pack().definition(id).printed`; equip tests need `set_player_mana_pool` again after `equip_hammer` spends the pool.

- Pass 47 (commit "Witness Disruptor Flute…"): Flute x3 + Sorin illegal reflexive target tested + rows. Census missing 7: Touch vehicle-crew/combat-removal (1afd453aa6bc, 30525cad0aca), Goldspan (223ad7286a04, 69c9e371e636), Tidebinder (4368d606bbab, de712687a537), Bivouac other-effect attack trigger (c9e2208eccd0). Run test binary: `cargo test -p managym-cards --test m|a_c|d_g|h_l|s_z|...` under lockf.

- Pass 48: Touch (vehicle crew, combat removal), Goldspan (countered spell, double target via Kolaghan's Command on an artifact-ified Dragon), Tidebinder (later ability kept, leaves first), Bivouac (earthbend animates; attack trigger fires) witnessed + rows. `rulings_census.py`: 0 missing, 0 stale; `oracle_rulings_ledger_is_valid` green. Slice 5 rulings closed. Remaining: Target 9, Slices 6-7, handoff checks (pinned pilot, card_tests.py, conformance).
- Pass 49: decision only, no code. Slice 6 (14 cards, none in managym/cards/data yet) is the largest open piece; the Thrull d25bca2e4b2c summary matches the shared Oracle ruling text (same hash as Karn), so no fix needed there. Next: Target 9 witnesses (Delney/Greeters/Autumn's Veil ability/TNN/Phylactery Lich/Swift Reconfig/Dawn Charm/Containment Priest), then Slice 6 batch, Slice 7, handoff.

- Pass 50: d25bca2e4b2c mkm summary fixed (names Doorkeeper Thrull; still reuses Karn's witness, same mechanism). Remaining Target 9: Delney/Greeters independent modes (11fd09b2ebe4), Delney face-up (85d3f9ec0943), Autumn's Veil ability, TNN DEBT, Phylactery Lich, Swift Reconfiguration, Dawn Charm 1-2, Containment Priest; then Pass 21 note, Slice 6, Slice 7 check, handoff checks.
- Pass 51: decision only, no code. Dawn Charm counter-mode witnesses exist in managym/cards/tests/cards/plc.rs (dawn_charm_mode helper at :111); modes 0-1 (prevent combat damage, regenerate) need a combat harness witness next. Order: Dawn Charm, Containment Priest/Phylactery Lich, TNN DEBT, Swift Reconfiguration, Delney/Greeters, Autumn's Veil; then Pass 21 note, Slice 6, Slice 7, handoff.
- Pass 52: Dawn Charm modes 0-1 (prevent combat damage, regenerate in combat) witnessed in plc.rs, passing (commit 'Witness Dawn Charm prevent-combat-damage and regenerate modes'). Remaining Target 9: Containment Priest/Phylactery Lich, TNN DEBT, Swift Reconfiguration, Delney/Greeters modes + face-up, Autumn's Veil; then Pass 21 note, Slice 6, Slice 7, handoff.
- Pass 53 (audit only, no code): Containment Priest/Phylactery Lich (c14.rs, all.rs) and Swift Reconfiguration vehicle+removed-from-combat (nec.rs:189) already have witnesses; Autumn's Veil ledger row e1328b3722bb is out-of-scope (informational), only an optional ability witness remains. Genuinely open Target 9: Delney/Gala Greeters independent modes (11fd09b2ebe4), Delney face-up trigger (85d3f9ec0943), True-Name Nemesis DEBT; then Slice 6 (14 cards), Slice 7 Oracle-ID set-equality, handoff checks.

## Pass 3 (decision 53)
- Review target 1 done (commit after 3be3d1669): Counter filter reverted; Tidebinder uses TargetClause min0/max1 + Matching(CounteredAbilitySources). Tidebinder tests pass (4), Trickbind tests pass (4). Still owed: Tidebinder decline witness, Trickbind Land/Enchantment witness.
- Remaining targets 2–7 unchanged.

## Pass 4 (decision 54)
- Target 2 done: Restless Bivouac/Eldrazi Spawn text_box match Scryfall (conformance_tests 6 pass), shared ruling d25bca2e4b2c summary unified (ledger test passes), `untapped` heuristic filter now read in impact.rs (cargo check clean of the unused warning).
- Remaining: 3 (Slice 6/7), 4, 5, 6, 7; owed witnesses: Tidebinder decline, Trickbind Land/Enchantment.

## Pass 5 (decision 55)
- Slice 6 started: Snuff Out (mmq) authored + witness (nonblack via `none_of` on target clause; alt cost Life 4 gated on Swamp count). Remaining Slice 6: 13 cards + 5 tokens (none authored); then Slice 7 closure, targets 4–7, owed Tidebinder decline / Trickbind witnesses. Rulings rows for Snuff Out not yet added. Build: `lockf -k /tmp/manabot-cube-native.lock env CARGO_BUILD_JOBS=1 cargo test -p managym-cards --test m <filter>`; scryfall ids via gzip python scan of default-cards.jsonl.gz.
- Also fixed Tidebinder catalog audit (Counter what: bare Target); catalog test 57/57.

## Pass 6 (decision 57)
- Slice 6 batch one committed: Goldvein Hydra, Disciplined Duelist, Sanguine Evangelist, General Ferrous Rokiric, Lotho, Deep Forest Hermit, Lupine Prototype + tokens angel_4_4_w_flying, golem_4_4_rw, vampire_1_1_w_lifelink, dragon_spirit_5_5_r_flying (tneo printing id; no tmoc one found). Witnesses are basic (not full XMage/Forge scenarios); Duelist damage/regeneration, Hydra LKI buffs, Lupine hand-draw edge, Rokiric hexproof targeting still owed.
- Remaining Slice 6 (6 cards): Geist of Saint Traft (angel token tapped+attacking, exile at end of combat), Ghalta and Mavren (+ token.dinosaur_0_0_g_trample), Goro-Goro and Satoru, Nightpack Ambusher, Pugnacious Hammerskull (stun counter on attack unless another Dinosaur), Restoration Angel (blink non-Angel). Then Slice 7, targets 4–7, owed witnesses (Snuff Out regen/black, Tidebinder decline, Trickbind), rulings/printings refreshes.
- Grammar notes: mana costs in WUBRG order ({1}{W}{R}); `Condition::AnyOf` is `{"AnyOf":[...]}`; battle cry = Wingnut-style Attacks trigger; `PlayerSelector::EachOpponent` (no `Opponent`); tests: `move_and_settle(card, Graveyard)` to die, `offers_attack` declines the attacker; run one `--test <root>` per cargo call with filters after `--`.

## Pass 7 (decision 58)
- Committed: Geist of Saint Traft, Pugnacious Hammerskull, Restoration Angel, Nightpack Ambusher + basic witnesses; catalog 57/57 (definitions.rs delayed-trigger list gained Geist). Grammar: `Move` under defaults to You (omit `under`); "whenever you attack" = Attacks subject Matching creature you control, `per: Batch`; flicker immediate = Move Target Exile then Move Moved Battlefield; subtype-or predicate = `any_of`.
- Remaining Slice 6 (2): Ghalta and Mavren (Modes inside triggered program; X = greatest power among other attackers; needs token.dinosaur_0_0_g_trample with base_pt override; token.vampire_1_1_w_lifelink exists) and Goro-Goro and Satoru (DealsDamage per Batch, source entered_this_turn, to Player, combat; haste ApplyContinuous). Then steps 2-5 of the prior list.

## Pass 8 (decision 59)
- Committed: Ghalta and Mavren (+ token.dinosaur_0_0_g_trample, base_pt = Property Max over other attackers), Goro-Goro and Satoru, one witness each (Goro also a negative); Slice 6 card set complete (witnesses still basic). Fixed Pugnacious Hammerskull's scryfall_id (pass 58 id did not resolve; real 632e5635-a9bc-473a-a885-02e1fd258f7b). Scryfall API reachable via curl — use it to verify any ids/Oracle text before authoring.
- Test notes: `force_permanent_on_battlefield` records no entry history (not "entered this turn"); use `put_onto_battlefield` for entered_this_turn; `clear_summoning_sickness` for veterans. Activate permanents with `activate(&mut s, perm, idx)`; `choose_mode(&mut s, n)`; `attack_with_group`. Mana cost order is WUBRG.
- Next: audit scryfall_ids of other pass 56-58 cards (run `check_scryfall.py` / curl), thin witnesses (Duelist, Hydra LKI, Rokiric hexproof), Slice 7, owed witnesses, refreshes.

## Pass 9 (decision 60)
- Audited scryfall_ids of all 48 entries added in passes 56–59 against api.scryfall.com: all resolve to the right card/token (only Hammerskull was wrong, fixed in 59). Dinosaur 0/0 token id is the one referenced by Ghalta's all_parts.
- Committed witnesses: Rokiric hexproof from monocolored (Bolt no / Terminate yes), Hydra buffed LKI (4 Treasures), Duelist shield absorbs Bolt then dies. Pass 58/59 basics (Geist, Hammerskull, Resto, Nightpack, Ghalta, Goro) still thin.
- Next: Slice 7 (51-card Oracle-ID equality check, targets 4–7); owed witnesses (Snuff Out regen/black, Tidebinder decline, Trickbind Land/Enchantment); deferred refreshes/card_tests/Engine Budget/clippy.

## Pass 10 (decision 61)
- Slice 7 equality check (data-level): all 250 `crucible.tsv` names (DFCs by front face) are present in `managym/cards/data/*.json` at HEAD; 0 missing. `coverage.py report --set crucible --missing` still lists 13 (the Slice 6 cards) only because it reads the unrebuilt native catalog — rebuild the extension (`scripts/build_managym_extension.py`) then rerun; expect 0. Script: /tmp/eq51.py (ephemeral).
- Next: owed witnesses (Snuff Out regen/black + ruling rows, Tidebinder decline, Trickbind Land/Enchantment); targets 4–7; then extension rebuild + printings/Scryfall/rulings refreshes, card_tests.py, check_scryfall.py, Engine Budget, clippy.

## Pass 11 (decision 63)
- Committed Snuff Out black-target and regeneration witnesses (root `m`, mmq.rs; Snuff Out has zero Scryfall rulings, census 0 missing). Tidebinder/Trickbind witnesses already exist (lci.rs/tsp.rs: enchantment-countered, leaves-first, Land/cascade); only a Tidebinder *decline* (may-choice) witness and Trickbind Land/Enchantment-target witnesses still unverified.
- Note: `cargo test -p managym-cards` runs from `managym/`; test roots are in `managym/cards/tests/*.rs`.
- Next: Tidebinder decline + Trickbind Land/Enchantment witnesses (root s_z/h_l), targets 4–7, extension rebuild, coverage --missing (expect 0), refreshes, card_tests.py, check_scryfall.py, Engine Budget, clippy; investigate 102-vs-51 base-missing.

## Pass 12 (decision 64)
- Committed Tidebinder decline witness (lci.rs, h_l; 5 tidebinder tests pass). Trickbind Land/Enchantment-target witnesses still owed (needs a non-mana-ability land and an enchantment with an activated ability; existing tests cover creature + suspend triggers).
- Next: Trickbind witnesses, targets 4–7, extension rebuild + `coverage.py report --set crucible --missing` (expect 0), refreshes/card_tests/check_scryfall/Engine Budget/clippy, 102-vs-51 base-missing.

## Pass 13 (decision 65)
- Decided not to write Trickbind Land/Enchantment witnesses (see questions.md); no code changed. Next: extension rebuild (`scripts/build_managym_extension.py`), `coverage.py report --set crucible --missing` (expect 0), then handoff checks (refresh_printings, refresh_card_fixture, rulings_census, card_tests.py, check_scryfall.py, Engine Budget, clippy), 102-vs-51 base-missing.

### Pass 14 (handoff checks)
Rebuilt extension; live `coverage.py report --set crucible --missing` = 0 rows (the 102-vs-51 count is the base snapshot `--catalog-json`; nothing to chase). Printings + Scryfall fixture refreshed; conformance fixed (Geist text_box = Oracle text; 0/0 trample Dinosaur token has no Scryfall printing, so no scryfall_id). Green: conformance_tests, printings, catalog, observability, rulings_census, judge_qa_census. `card_tests.py` needs cargo-nextest (absent; deferred to CI). **Remaining: `oracle_rulings_ledger_is_valid` fails — 20+ catalog cards un-audited (restoration_angel, lupine_prototype, geist, pugnacious_hammerskull, sanguine_evangelist, lotho, nightpack_ambusher, deep_forest_hermit, rokiric, snuff_out, goro_goro_and_satoru, ghalta_and_mavren, goldvein_hydra, disciplined_duelist, ...). Next pass: `rulings_census.py --rulings <rulings.jsonl.gz> --dump-missing`, append rows to managym/tests/fixtures/oracle_rulings/<set>.jsonl (+ .none.txt) with existing witnesses, then re-run ledger test, pytest checks, clippy.**

## Pass 7
Target 3 done (455e124b2): `CantBeTargetedBy.permanents: Option<CardPredicate>` scopes the player-held Veil grant (read via `player_permanent_shielded_from_spell`), description says "creatures you control". `--test m autumn` 5 pass; lib description tests not confirmed (output lost) and Observation/text_observation seat projection unchanged. Next: Target 4 (PolicyInput dual-layout tests Nullhide Ferox grn.rs:565 + TNN; board-cost vs d3fab6436), then Target 6.
Pass 8: Target 4 PolicyInput test done (policy_input::tests::nullhide_ferox_activation_is_an_offer_in_the_opponents_input, both card_frames layouts; weak grn.rs capture test deleted; TNN test already existed). Board-cost measurement vs d3fab6436 still open (deferred to final slice). Next: Target 6.
Pass 9: Target 6 item 1 done (tsp trickbind_counters_a_lands_non_mana_ability_and_locks_the_land, Mishra's Factory pump; --test s_z trickbind 5 pass). Next: Delney rows, Slice 1-5 witnesses, external_scenarios.jsonl:12.
- Pass 10: Target 6 item 2 done (Delney manifest witness, 85d3f9ec0943; 11fd09b2ebe4 stays approximate, see questions.md). Next: item 3 Slice 1-5 witnesses, item 4 external_scenarios.jsonl:12.
Pass 11: Phylactery Lich re-trigger witness (4c0c888a5b85) done via Stifle; m11 phylactery 5 pass. Remaining item 3: Veil ability row e1328b3722bb, TNN DEBT, Swift Reconfiguration Equipment/crew 5, Containment Priest cast-from-exile, Disruptor Flute mana ability, Goldspan Treasure activation; item 4 external_scenarios:12.
- Pass 13 (commit above): True-Name Nemesis blocking/damage/Aura+Equip witnesses in c13.rs pass (6/6). Next: (c) Swift Reconfiguration (nec.rs), (d) Containment Priest 1e7f382b404f, (e) Disruptor Flute mana ability, (f) Goldspan Dragon.
- Pass 14 (commit 'Witness Disruptor Flute leaving the named card's mana ability unlocked'): (e) done; (f) Goldspan rows 223ad7286a04/69c9e371e636 already witnessed, Treasure two-mana payment covered by goldspan_dragon_makes_treasures_pay_two_mana_of_one_color. Item 3 complete; remaining: final-slice handoff checks.

## Pass 5 handoff
- Gate 1 done: observability.rs CantBeTargetedBy fixture fixed (111 pass), extension rebuilt, test_check_scryfall 35 pass.
- Remaining: (2) preserve opponents_only/spells_only/permanents in flow/resolution.rs:3117-3132, bound seat identity for SourceQuality::Player/OpponentsOf, expose permanent-scoped CantBeTargetedBy on PermanentData/public_api/text_observation/Academy/policy_input; (3) admit().unwrap() asserts in policy_input/tests.rs:3224-3281 + board-cost measurement vs d3fab6436; (4) last 4 witnesses (Ghyrson, Delney x2, Goldspan).

## Pass 6
- Committed resolution.rs flag-preservation fix. Remaining: seat identity through Observation/static_ability/combat, PermanentData/public_api/text_observation/Academy/policy_input exposure of permanent-scoped CantBeTargetedBy; (3) admit().unwrap() asserts + board-cost; (4) 4 witnesses.

## Decision pass 1 (steer: apply review decision)
Target 1a done (commit "Keep bound seat identity in protection wire labels"): `SourceQuality::wire_label`/`from_wire_name` carry `player N` / `opponents of player N` (N = public player id); observation `protection_from`/`hexproof_from` use it; combat heuristic honors Player/OpponentsOf; CantBeTargetedBy prose fixed (Vines, capitalized Autumn's Veil). Regression tests: `heuristic_protection_from_a_player_bars_only_that_players_blockers`, `bound_seats_round_trip_through_the_wire_label`. `token_leaf` left seat-free on purpose (closed record vocabulary).
Open next: 1b expose permanent-scoped `CantBeTargetedBy` on PermanentData + policy_input/mod.rs:891-902 + bindings/pyi/experience/text_observation/academy badges+types + `public_api.py record`; Target 2 (`.admit().unwrap()` both layouts, board-cost numbers); Target 3 (Ghyrson control, Delney rows, Goldspan Treasure witness); rebuild .so and rerun gates.

## Decision pass 2 progress
- Target 1a: `e52f8f578`. Target 1b: `49dc11757` — `PermanentData.cant_be_targeted_by` (labels `<quality>[, opponents only][, spells only]`) wired through Observation, Experience (+schema), bindings, `.pyi`, PolicyInput program, text_observation, Academy badges; `public_api.py record` done; `.so` rebuilt; observability 112/112, text_observation + experience protocol 238 pass.
- Remaining: Target 2 (`.admit().unwrap()` over both layouts in the two `policy_input/tests.rs` tests ~3224-3281; bounded board-cost vs base `d3fab6436`), Target 3 (Ghyrson negative control, two Delney rows in `mkm.jsonl`, Goldspan Treasure-sacrifice witness), then final gates (conformance, catalog, rulings/QA censuses, coverage report).
- Decision pass 3: Target 2 `.admit().unwrap()` over both card_frames layouts done for both policy_input tests (both pass, committed). Board-cost comparison vs base `d3fab6436` NOT yet run (needs base build under the shared lock). Remaining: that measurement, Target 3 (Ghyrson negative control, Delney rows in `mkm.jsonl`, Goldspan Treasure-sacrifice witness), `.so` rebuild if Rust changes, final gates.
- Decision pass 4: Ghyrson self-1-damage control added (ghyrson_starn_ignores_its_own_one_damage, passes); Delney 85d3f9ec0943 row marked needs turned-face-up-trigger. Remaining: Delney 11fd09b2ebe4 direct witness, Goldspan Treasure-sacrifice witness, board-cost vs d3fab6436, .so rebuild if Rust changed, final gates (ledger test, catalog, conformance, pinned pilot, schema key order).
