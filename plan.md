# LCI 8 — The Lost Caverns of Ixalan creatures part 4 of 4 (33 cards)

Task `cfb0d7`. Base commit reconciled at `6015fac80891575e6833819dbb97e1c3f4081fb9` (`origin/main`).

## Review targets

All Pass 2 review targets are **MET** at `06da06f95` (`card-review` pass 3: concept pass skipped — no new concept added since `17769eb7a`; all cross-consumer checks re-verified live):

- **Target 1 (MET):** `compiler/facts.rs::mana_parts_reads` and `flow/mana/profile.rs::output_departure_reads` share one exhaustive `ManaTypeSource` match across `AddManaPerColor { of: Some(of), .. }` and `AddManaOfType { of }`; `sunbird_effigy::the_effigys_colors_pay_a_real_three_color_spell_cost` mixes battlefield + graveyard materials and pays `{W}{R}{G}` via the auto mana solver; `lci.jsonl` `d3bc30920f6a` points to `five_colors_make_a_five_five_that_taps_for_five`.
- **Target 2 (MET):** `an_opponents_spell_on_their_turn_bars_their_attack` removes Wanderglyph and checks planeswalker, later haste entrant, and attackable battle; `casting_it_on_your_own_turn_does_not_bar_the_opponent_later` casts flash `Hullbreacher` on P0's turn; `the_mycotyrant_counts_fungi_and_saprolings_once_each` adds Changeling `Three Tree Mascot` and `the_mycotyrants_size_is_defined_in_hand_and_graveyard` checks CR 604.3 off-battlefield CDA; `the_grim_captains_returned_creature_may_attack_a_different_defender` attacks Jace separately from The Grim Captain; `dread_osseosaur_cannot_mill_two_from_a_one_card_library` asserts `Modal` offered at 3 cards and never entered at 1 card without `settle()`; `118dfe5a50bf` repointed to `shipwreck_sentry_still_attacks_after_the_entered_artifact_leaves`; `rest_in_peace_exiling_the_surveilled_cards_leaves_the_count_at_zero` checks CR 614.6; `a_base_power_setter_is_the_base_power_the_difference_is_measured_from` checks layer-7b Diminish + counters on Okinec.
- **Target 3 (MET):** `policy_input::tests::input_projects_attacks_on_players_and_planeswalkers_apart_from_battles` verifies Player/Planeswalker vs. Battle `attacked_player_or_planeswalker` and player-level `CantAttackYouOrPlaneswalkers` in both `card_frames in [false, true]`. Live verification at `06da06f95`: `coverage.py report --batch .lf/scratch/batch.tsv` (33/33 ready, 0 problems), `rulings_census.py --set lci` (780 tested / 18 needs / 32 out-of-scope, 0 missing / 0 stale), `judge_qa_census.py check` (0 missing / 0 stale), `public_api.py check` (match), `cargo fmt --check` (clean), `h_l lci::` (627 passed), `catalog` (68), `observability` (123), `conformance_tests` (6), `experience_protocol_tests` (10), `rules_tests` oracle/mechanic/cr_citations (6), `managym-engine --lib` targeted (12), Python `pytest` infra/semantic/model/pinned_pilot (352 passed).

## Pass 3 (built at 06da06f95)

Closed review targets 1-3: shared `ManaTypeSource` dispatch (facts.rs, profile.rs); Sunbird Effigy real-cost witness + ruling d3bc30920f6a repoint; Glyphbridge, Mycotyrant (changeling, CDA off-battlefield), Grim Captain (different defender), Osseosaur (no settle, control), Shipwreck repoint, Starving Revenant + Rest in Peace, Okinec base-power setter; dual card_frames PolicyInput attack-fact/restriction test. Checks: fmt clean, clippy workspace all-targets builds, extension rebuilt, 627 LCI Rust tests, batch coverage 0 problems, rulings ledger 1/1, judge_qa_census 0 missing/stale, 11 mana profile/facts lib tests.

## Host, lock, and build discipline (carry into every pass)

- **Native locks (mandatory order):** wrap every native build, measurement, test, and extension rebuild with:
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 ...
  ```
  Acquire only those two lock paths in that exact order (reversing them deadlocks concurrent checkouts) and release both locks between commands. Use `sccache`.
- **Bounded native execution on macOS (no GNU `timeout`):** place `perl -e 'alarm 290; exec @ARGV' --` after both `lockf` commands and `env CARGO_BUILD_JOBS=1`, immediately before the test binary or seeded QA command. Pre-build with `cargo test --no-run` under the same locks when compilation may be slow. Combine filters targeting the same test binary into one bounded command and record matched checks.
- **Python & Scryfall:** run Python via `uv run` (`uv run --no-sync` when `.venv` is synced). Quote the local verified Default Cards snapshot when supplying it to refresh scripts:
  `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`.
  Rebuild this checkout's extension (`scripts/build_managym_extension.py`) under the locks before refreshing printings, Scryfall fixtures, or running `judge_qa_census.py check`.
- **Pre-push gates:** run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` after the last Rust edit; after adding enum variants or struct fields used across crates, compile all targets via `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets` under the locks before pushing.
- **Compatibility & scope:** preserve 0.4.x compatibility (append enum variants / omit-default fields so unrelated digests, receipts, Academy fixtures, and `review.jsonl` stay untouched), both `card_frames` settings of the single graph policy input, exact legal offers, hidden information, replay, and forks. No additional Tasks or workspaces.

## Baseline audit (reconciled on `6015fac80`)

- `uv run --no-sync python scripts/cards/coverage.py report --set lci`: `143` admitted, `143` tested, `0` problems (`lci` is an authored set outside `targets.tsv`; Limited closure does not apply to this batch).
- All 33 assigned Oracle IDs checked against `managym/cards/src/printings/*.tsv` and the local Scryfall snapshot: **0 already admitted**, **33 to implement**, **0 blocked on cross-engine refactors**.
- Existing tokens reused: `token.map`, `token.gnome_1_1_c_artifact`, `token.vampire_demon_4_3_wb_flying`.
- One new printed token needed: `token.fungus_1_1_b_cant_block` (`tlci` printing `73ff66e3-ea24-4542-887f-c41abb1759e6`, 1/1 black Fungus creature token with `"This creature can't block."` / `StaticAbility::restriction(This, CantBlock)`), shared by `Synapse Necromage` and `The Mycotyrant`.
- `.lf/wave/coverage/review.jsonl`: none of the 33 IDs have entries; leave untouched per catalog hygiene.
- `scripts/judge_qa_census.py check` baseline: `70` in-scope mined (`66` tested, `1` blocked, `3` out-of-scope), `0` missing, `0` stale. Rerun after adding these 33 cards + token to catch any newly in-scope Cranial Insertion questions.

---

## Shared mechanisms

### 1. Per-recipient `PutCounters` and `ObjectProperty::BasePower` (Sovereign Okinec Ahau)

- **CR rule & noun:** CR 208.4 (base power and toughness), CR 613.4a–d (layer 7 sublayers: 7a CDAs and 7b base P/T setters define base power; 7c modifiers/counters and 7d switching do not), CR 608.2c (simultaneous counter placement across a set of creatures).
- **External precedent:**
  - **Phase:** `crates/engine/src/game/quantity.rs` resolves `ObjectProperty` against a recipient `CharacteristicView`, and `layers.rs` tracks base P/T separately from layer 7c/7d modifiers; no dedicated Sovereign Okinec Ahau test in `crates/engine/src/game/`.
  - **Forge:** `forge-gui/res/cardsfolder/s/sovereign_okinec_ahau.txt` uses `DB$ PutCounter | Defined$ Valid Creature.YouCtrl+powerGTbasePower | CounterType$ P1P1 | CounterNumPerDefined$ X` with `SVar:X:Count$CardPower/Minus.Count$CardBasePower` — evaluating `X` per defined permanent before placing counters.
  - **XMage:** `Mage.Sets/src/mage/cards/s/SovereignOkinecAhau.java` loops over controlled creatures and computes `permanent.getPower().getValue() - permanent.getPower().getModifiedBaseValue()` (note: XMage applies counters sequentially inside the loop, which can miscompute if one creature's power modifies another's; managym's simultaneous `EventBatch` avoids that bug!).
- **Single owner:** `ObjectProperty::BasePower` in `managym/state/src/ability.rs` (sibling of `ObjectProperty::Power`), reading `view.base_power` already maintained by `managym/src/flow/layers.rs` across layer 7a (`CharacteristicPower`) and layer 7b (`BasePower`), and `Effect::PutCounters` in `managym/src/flow/resolution.rs` evaluating `amount` per recipient when `ValueNeeds::AFFECTED.fits(amount.needs())` (mirroring `Effect::DealDamage` at `resolution.rs:6490`).
- **Managym choice:** No new `Effect` variant. `Sovereign Okinec Ahau` composes `Effect::PutCounters { on: Each(creatures you control with power_greater_than_base_power: true), kind: PlusOnePlusOne, amount: Sub(Property(Affected, Power), Property(Affected, BasePower)) }`. All `ProposedEvent::put_counters` entries are built in one `EventBatch` before any commit so interdependent P/T statics don't cascade mid-resolution. Keep existing single-evaluation fast path when `!ValueNeeds::AFFECTED.fits(amount.needs())`.
- **Consumer projection:** `ObjectProperty::BasePower` is appended to `ObjectProperty` (preserves existing ordinals), rendered in `ability_description.rs` (`"base power"`), registered in `observability.rs` and `record_vocabulary.rs` / `value.rs` tests. `Observation`, `PolicyInput`, `text_observation`, and `Academy` already observe resulting counters and layered P/T; `known_decklist` unaffected.
- **Rust fixture scenarios:**
  1. Creature with +1/+1 counters and anthem gets counters equal to `power - base_power` simultaneously; unpumped creature gets 0.
  2. `*/*` CDA creature (e.g., `The Mycotyrant` or `Souls of the Lost`) with no non-base buff gets 0 counters, and with an anthem gets only the anthem difference (WotC ruling `3781091ea156`).
  3. `0/0` creature with static/counter boost (e.g., `Threefold Thunderhulk` entering with three +1/+1 counters) has base power 0 and gets +3 counters (WotC ruling `e2fa83100451`).
  4. Layer 7b base P/T setter + temporary pump uses the 7b value as base power, not printed power (WotC ruling `eba99e41041a`).
  5. Counter replacement (e.g. Doubling Season) applies to the simultaneous batch.

### 2. Surveil kept-on-top count (`EffectValue::SurveilledOnTop`) (Starving Revenant)

- **CR rule & noun:** CR 701.25a ("To surveil N, look at the top N cards of your library, then put any number of them into your graveyard and the rest on top of your library in any order"), CR 614.6 (a graveyard replacement like Rest in Peace exiling a surveilled card does not count as putting it on top of the library).
- **External precedent:**
  - **Phase:** `crates/engine/src/game/effects/surveil.rs` executes surveil N and returns/records the surveil partition; no Starving Revenant card test in `crates/engine/src/game/`.
  - **Forge:** `forge-gui/res/cardsfolder/s/starving_revenant.txt` uses `DB$ Surveil | Amount$ 2 | RememberKept$ True` -> `SVar:X:Remembered$Amount`, then `DB$ Draw | NumCards$ X` and `DB$ LoseLife | LifeAmount$ X*3`.
  - **XMage:** `Mage.Sets/src/mage/cards/s/StarvingRevenant.java` calls `controller.doSurveil(2, source, game).getNumberPutOnTop()` and loops `for (int i = 0; i < amountOnTop; ++i) { draw(1); loseLife(3); }`. XMage tests in `Mage.Tests/src/test/java/org/mage/test/cards/single/lci/StarvingRevenantTest.java` test putting 0, 1, and 2 cards on top.
- **Single owner:** `FrameResults::surveilled_top: i32` (next to `cards_drawn`/`life_lost` in `managym/src/flow/decision.rs`, zeroed when `Effect::Surveil` starts and written in `Decision::Surveil` resolution from `looked.len()` right after `looked.retain(|o| !graveyard.contains(o))` — BEFORE any graveyard replacement runs, so Rest in Peace exiling a graveyard pick never inflates the kept-on-top count!), read by `EffectValue::SurveilledOnTop` in `managym/state/src/ability.rs`.
- **Managym choice:** `EffectValue::SurveilledOnTop` (appended to `EffectValue`, `ValueNeeds::FRAME`, `ContextMask::NONE`, serialized cleanly in `FrameResults` when nonzero). Starving Revenant composes `Surveil(2)` then `Repeat { count: SurveilledOnTop, then: Sequence([DrawCards(1), LoseLife(3)]) }` (exact CR 608.2c per-card repeat; draws happen after graveyard placement so surveilling permanent cards to reach Descend 8 triggers its second ability on those draws!).
- **Consumer projection:** `EffectValue::SurveilledOnTop` added to `ability_description.rs`, `observability.rs`, `value.rs` tests, and `record_vocabulary.rs` (`FrameResults` field omitted when zero so existing snapshots/digests stay unchanged). Hidden information preserved: opponent never sees kept card identities during surveil (`Decision::Surveil` already hides kept identities from opponent, and `stage_public_surveil` already publishes public kept/graveyard counts).
- **Rust fixture scenarios:**
  1. XMage `StarvingRevenantTest` scenarios: surveil 2 putting both in GY (draw 0, lose 0), 1 on top (draw 1, lose 3), both on top with ordering choice (draw 2, lose 6, in chosen order).
  2. Reaching Descend 8 during the surveil 2 (7 permanent cards in GY -> surveil 1 permanent to GY, 1 on top) triggers Descend 8 on the subsequent draw (WotC ruling `ba64fc5e02b2`).
  3. 1-card library surveil 2 keeping the 1 card draws 1 and loses 3 (not 2 / 6); 0-card library draws 0 and loses 0.
  4. Graveyard replacement (Rest in Peace) exiling a surveilled card does NOT count it as put on top of library.
  5. Descend 8 intervening-if checked at trigger and resolution (`e76519b95ca8`).

### 3. `Effect::AddManaPerColor` over `ManaTypeSource` (Sunbird Standard // Sunbird Effigy)

- **CR rule & noun:** CR 607.2a & CR 702.167b (linked abilities: cards exiled as part of the craft cost are "exiled cards used to craft" the transformed permanent), CR 105.1–105.2 (the five colors WUBRG; colorless adds no color), CR 605.1a / 605.3b (mana ability).
- **External precedent:**
  - **Phase:** `crates/engine/src/game/exile_links.rs` (`ChoiceAmongExiledColors`) and `quantity.rs` (`CardTypeSetSource::ExiledBySource`, `QuantityRef::DistinctColorsAmong`) share one linked-exile color query; no multi-color-simultaneous exiled-card mana ability precedent in `mana_abilities.rs`.
  - **Forge:** `forge-gui/res/cardsfolder/s/sunbird_standard_sunbird_effigy.txt` uses `SVar:X:ExiledWith$Colors` for the CDA and `A:AB$ Mana | Cost$ T | Produced$ Special EachColorAmong_ExiledWith` for the mana ability.
  - **XMage:** `Mage.Sets/src/mage/cards/s/SunbirdStandard.java` computes `SunbirdEffigyValue.getColor(game, source)` unioning `ObjectColor` over cards in the craft exile zone; `Mage.Tests/src/test/java/org/mage/test/cards/abilities/keywords/CraftTest.java` (`testEffigy`, `testEffigyMultiple`) tests crafting with 1 multicolor permanent (RGW -> 3/3, adds `{R}{G}{W}`) and multiple cards across battlefield + graveyard (RW + GW -> 3/3, adds `{R}{G}{W}`).
- **Single owner:** `Effect::AddManaPerColor` in `managym/state/src/ability.rs`, unified with `ManaTypeSource` (sibling of `Effect::AddManaOfType { of: ManaTypeSource }`). To keep 0.4.x digests and tokens of the two existing `AddManaPerColor` cards (`big.json`, `eve.json`) byte-identical, keep `predicate: Box<CardPredicate>` as the default form and add an omitted-by-default `#[serde(default, skip_serializing_if = "std::ops::Not::not")] exiled_with_source: bool` (or custom-serialized `of: ManaTypeSource` that serializes `ColorsAmong(predicate)` identically to today's `{predicate}`). Let's use `exiled_with_source: bool` (omitted when false) or `ManaTypeSource` with backward-compatible serialization so `mana.rs::materialize_mana` reuses `self.mana_types(&ManaTypeSource::ColorsOfExiledWithSource, frame)` directly!
- **Managym choice:**
  - `mana.rs`: `Effect::AddManaPerColor` computes colors via `ManaTypeSource::ColorsOfExiledWithSource` when linked, returning fixed `Effect::add_mana(output)` (0 to 5 mana, one of each color WUBRG).
  - `mana/profile.rs`: `output_departure_reads` treats linked-exile `AddManaPerColor` as reading no other battlefield permanents (just like `ManaTypeSource::LastNoted`!), keeping mana solver fast paths exact and allocation-free.
  - CDA: Sunbird Effigy's `*/*` CDA already composes with `StaticContinuous { characteristic_defining: true, modifications: [SetBasePt { power: Property(ExiledWithSource, Colors, Distinct), toughness: same }] }` (`layers.rs:2765` already supports `ObjectSelector::ExiledWithSource` in layer evaluation!).
- **Consumer projection:** `ability_description.rs`, `observability.rs`, `mana/profile.rs` tests. `Observation`, `PolicyInput`, `text_observation`, and `Academy` already project linked exiled cards, dynamic mana outputs, and layered CDA P/T.
- **Rust fixture scenarios:**
  1. XMage `CraftTest::testEffigy` & `testEffigyMultiple`: craft with 1 multicolored card (RGW) or multiple cards across battlefield + graveyard (RW + GW -> 3/3, tapping adds `{R}{G}{W}` and pays a real `{R}{G}{W}` spell cost through the mana solver!).
  2. Exiling all 5 colors caps P/T at 5/5 and mana at `{W}{U}{B}{R}{G}` (WotC ruling `d3bc30920f6a`).
  3. Exiling only colorless cards / tokens (tokens cease to exist in exile, WotC ruling `99fb3f6e8d0c`) yields 0/0 (dies to SBAs!) and produces no mana.
  4. Control change / copy of Sunbird Effigy: controller change keeps linked exiled cards (`afdca6868772`), whereas a clone of Sunbird Effigy has no linked cards (0/0, dies to SBAs); non-DFC copy activating Craft stays in exile (`828672f78036`).

### 4. Multi-slot Craft (`PaymentCost::Craft` with `slots`) (Throne of the Grim Captain, Visage of Dread)

- **CR rule & noun:** CR 702.167a ("Craft with [materials] [cost]"), CR 602.2b (cost announcement and payment), CR 607.2a (linked abilities on craft materials). Each named material in `"Craft with a Dinosaur, a Merfolk, a Pirate, and a Vampire"` or `"Craft with two creatures"` must be a separate object, exiled simultaneously with the source artifact.
- **External precedent:**
  - **Phase:** `crates/engine/src/game/casting_costs.rs` has no multi-slot craft precedent yet.
  - **Forge:** `forge-gui/res/cardsfolder/t/throne_of_the_grim_captain_the_grim_captain.txt` chains four `ExileCtrlOrGrave<1/Type.Other>` costs sequentially — which can dead-end if a dual-type/Changeling creature is chosen for the wrong slot first!
  - **XMage:** `Mage.Sets/src/mage/cards/t/ThroneOfTheGrimCaptain.java` uses `ThroneOfTheGrimCaptainTarget` with `SubTypeAssignment(PIRATE, VAMPIRE, DINOSAUR, MERFOLK)` checking bipartite slot assignment as each of the 4 targets is chosen.
- **Single owner:** `PaymentCost::Craft` in `managym/state/src/ability.rs` and `CostComponent::Craft` in `managym/src/flow/payment.rs`. Add `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub slots: Vec<CardPredicate>` on `PaymentCost::Craft` (omitted when empty so `The Enigma Jewel` and `Sunbird Standard` keep exact tokens/digests!).
- **Managym choice:** Reuse `super::matching::augment` (the same bipartite matcher backing `SelectObjects.slots` in `decision.rs:6907`) for `CostComponent::Craft` when `!slots.is_empty()`:
  - **Payability (`can_pay_component`):** run maximum bipartite matching from candidate objects (other permanents you control + cards in your graveyard, excluding already-reserved exiles) to `slots`. Payable iff matching size == `slots.len()`.
  - **Offer generation (`announced_cost_objects`):** given already-chosen craft exiles (`chosen_objects`) and remaining candidate pool, offer candidate `c` iff adding `c` to `chosen_objects` still admits a full matching of size `slots.len()` using `chosen_objects ∪ {c}` plus remaining unreserved candidates (exact lookahead — zero dead ends, complete legal offers under `skip_trivial`!).
  - **Completion:** auto-completes once `chosen_objects.len() == slots.len()` (exact count — never offers a 5th card or Done early, unlike variable `min`-only Craft!). All chosen materials carry `Toward::Craft` so `Effect::LinkExiled { what: PaidToward(Craft), to: Moved }` links them cleanly.
  - Also unlocks `Visage of Dread` (`slots: [Creature, Creature]` for exact 2 creatures from battlefield/graveyard without duplicate-choice bugs).
- **Consumer projection:** `PaymentCost::Craft` `slots` omitted when empty; `ability_description.rs` describes slot criteria; `payment.rs` labels and `PaymentProgress` serialization keep existing `Craft` action kinds (`ActionSpaceKind::PayCost` / `SelectCard`); `observability.rs`, `record_vocabulary.rs`.
- **Rust fixture scenarios:**
  1. Single Changeling (all 4 types) + 2 other types is NOT payable; 4 distinct objects including a Changeling or dual-type creature (e.g. Dinosaur Pirate + Dinosaur + Merfolk + Vampire) IS payable, and picking the Dinosaur Pirate first does NOT dead-end (bipartite lookahead prevents uncompletable picks!) (WotC ruling `15a82240fcde`).
  2. Mixing permanents on battlefield and cards in graveyard (WotC ruling `c39fcd8dc230`); tokens can pay craft cost but cease to exist in exile so The Grim Captain's attack trigger cannot return them (`99fb3f6e8d0c`).
  3. The Grim Captain attack trigger: opponent sacrifices nonland permanent, then controller may put an exiled creature card used to craft it onto the battlefield tapped and attacking (choosing player, planeswalker, or battle independently of what The Grim Captain attacks, `38ae7c38dbeb`; entrant does NOT fire "whenever attacks" triggers, `3d33e8ac8681`; noncreature exiled permanent like a Kindred/Artifact Dinosaur isn't offered).
  4. Visage of Dread: craft with 2 creatures across battlefield/GY; cannot craft with only 1 creature.

### 5. Player-level `CantAttackYouOrPlaneswalkers` + `AttackedPlayerOrPlaneswalker` turn history (Unstable Glyphbridge // Sandswirl Wanderglyph)

- **CR rule & noun:** CR 508.1c (combat attack restrictions; a player-level "can't attack you or planeswalkers you control this turn" continuous effect applies to all creatures that player controls during the turn, including ones entering later, CR 611.2c, and does not restrict attacking battles, CR 506.3); CR 508.1a / 508.4 (a player "attacked you or a planeswalker you control this turn" iff they declared an attacker at you or your planeswalker; creatures put onto the battlefield attacking do not count, and attacking a battle you protect does not count).
- **External precedent:**
  - **Phase:** `crates/engine/src/game/restrictions.rs` (`RestrictionPlayerScope`) and `combat.rs` (`AttackTargetFilter::PlayerOrPlaneswalker`, tested at `combat.rs:30366-31097` distinguishing players/planeswalkers from battles).
  - **Forge:** `forge-gui/res/cardsfolder/u/unstable_glyphbridge_sandswirl_wanderglyph.txt` applies a player-scoped cant-attack restriction on spell cast during opponent's turn and gates cant-cast static on `Player.Opponent+attackedYouOrPW`.
  - **XMage:** `Mage.Sets/src/mage/cards/u/UnstableGlyphbridge.java` uses `CantAttackSourcePlayerOrPlaneswalkerThisTurnEffect` on the trigger and `SandswirlWanderglyphCantCastEffect` backed by `PlayersAttackedThisTurnWatcher` (tracking player/planeswalker defenders separately from battles) on the static.
- **Single owner:**
  1. Reuse existing `Modification::Restriction(Restriction::CantAttackYouOrPlaneswalkers)` (no new `Modification` or `Restriction` variant!) applied to `Affected::Player(TriggeringPlayer)` with `EffectDuration::UntilEndOfTurn`. In `managym/src/flow/combat_actions.rs`, extend `may_have_attack_you_restriction` and `attack_permitted` to also check active player-level `ContinuousEffect`s whose `affected == Affected::Player(attacker_controller)` and `controller == defender` (when `target` is a Player or Planeswalker, never a Battle).
  2. Add `pub attacked_player_or_planeswalker: bool` (with `#[serde(default, skip_serializing_if = "std::ops::Not::not")]`) to `PlayerTurnHistory` in `managym/src/flow/turn.rs` (fits inside existing struct padding — 0-byte growth!), paired with `PlayerHistoryFact::AttackedPlayerOrPlaneswalker` in `history_reads.rs` and `TurnCount::AttackedPlayerOrPlaneswalker` in `managym/state/src/ability.rs`. Set in `tick.rs` during declare attackers whenever any declared `AttackTarget` is `AttackTarget::Player(_)` or a Planeswalker permanent (never for Battles, never for CR 508.4 put-into-play-attacking creatures).
- **Managym choice:** Clean unification on `Restriction::CantAttackYouOrPlaneswalkers` + `PlayerTurnHistory` (matching commit `ddb05199d`'s `crimes_committed` pattern). Recording is gated by `pool_history_reads` on open decklists and always recorded on closed decklists (no hidden-roster leakage!).
- **Consumer projection (all active consumers in the same PR):**
  - `Observation` (`PlayerTurnHistory` is already on `PlayerData`, `ContinuousEffectData` already has `Restriction::CantAttackYouOrPlaneswalkers.name()` in `observation.rs:1015`).
  - `Experience` protocol (`managym/experience.py`, `managym/experience_projection.py`, `managym/__init__.pyi`, `protocol/experience-v1.schema.json`, `tests/public_api.json` — optional boolean, 0.4.x additive).
  - `PolicyInput` (`managym/src/policy_input/runtime_facts.rs`, `tests.rs` — both `card_frames` settings).
  - `text_observation` (`manabot/semantic/text_observation.py`, `tests/semantic/test_text_observation.py`).
  - `Academy` (`academy/ui/src/lib/types.ts`).
  - `record_vocabulary.rs`, `ability_description.rs`, `conformance/differential.rs`, `observability.rs`.
- **Rust fixture scenarios:**
  1. Front face (`Unstable Glyphbridge`): ETB triggers only if cast (from any zone, not cheated onto battlefield, WotC ruling `ce355ee1c71c`); controller MUST choose a power <= 2 creature for each player who has one (`c4942004e884`); destroys all other creatures simultaneously; player with no power <= 2 creature loses all their creatures.
  2. Back face (`Sandswirl Wanderglyph`) trigger: opponent casts a spell during their turn -> opponent can't attack you or your planeswalkers this turn, INCLUDING with a haste creature cast/entering afterward, AND even if Sandswirl Wanderglyph leaves the battlefield (`8512bf7a3701`); opponent CAN still attack a battle you protect (`c9a8b8662bd2`); casting during YOUR turn does NOT trigger it.
  3. Back face static: opponent attacks you or your planeswalker -> can't cast spells for rest of turn (even if Sandswirl Wanderglyph entered AFTER combat!); if Sandswirl Wanderglyph leaves battlefield, opponent CAN cast spells again (`2ee44e5c0bd1`); attacking only a battle you protect does NOT stop opponent from casting spells (`c9a8b8662bd2`); creature entering tapped and attacking (CR 508.4) does NOT trigger the lockout.
  4. Policy input (both `card_frames` modes) and `text_observation` distinguish `attacked_player_or_planeswalker` and active player-level `CantAttackYouOrPlaneswalkers`.

---

## Implementation slices

Card test root for all LCI cards: `--test h_l` with filter `lci::` (`managym/cards/tests/cards/lci.rs`, mounted in `managym/cards/tests/h_l.rs`).
Deleted symbols: none.

### `slice-1` — DONE (commit see git log: "Add 15 LCI creatures"); rulings witnesses for explore/descend still owed in final handoff

### `slice-1` (original spec) — Composing creatures part 1 (15 cards)

Cards in `managym/cards/data/lci.json` (sorted by `key`):
- `lci.screaming_phantom` (`d32f570a-3738-4a9d-845f-6c7892b69991`) — Screaming Phantom
- `lci.scytheclaw_raptor` (`8c653a0d-e35a-4596-bed6-b5156192955b`) — Scytheclaw Raptor (2-trigger `Casts` pattern matching `dft.adrenaline_jockey`)
- `lci.seeker_of_sunlight` (`cba9d6a2-1772-42dc-9bfb-c933a092be19`) — Seeker of Sunlight
- `lci.seismic_monstrosaur` (`3b66d2c2-be7a-4296-9888-f0cfb2975e89`) — Seismic Monstrosaur
- `lci.shipwreck_sentry` (`f05575f8-4961-4780-83fc-3584d9146a14`) — Shipwreck Sentry
- `lci.sinuous_benthisaur` (`d3cad867-142c-4e9d-bcd8-0e7ed1fd2f77`) — Sinuous Benthisaur
- `lci.skullcap_snail` (`6420e8a0-3ef4-4f95-bb6a-12409eef4d48`) — Skullcap Snail (matches `mkm.unscrupulous_agent`)
- `lci.soaring_sandwing` (`5d840e49-3ca5-4e4f-9152-a365ad2b1773`) — Soaring Sandwing
- `lci.soulcoil_viper` (`24c3c505-ddaa-4adb-983e-7c78d9933cc7`) — Soulcoil Viper
- `lci.staunch_crewmate` (`8ab49974-3f06-4b6b-a416-d6f872b3887f`) — Staunch Crewmate
- `lci.stinging_cave_crawler` (`a9a35c77-637f-4d56-afa2-6c8a4ded4838`) — Stinging Cave Crawler
- `lci.sunshot_militia` (`19afaf35-b420-49e0-bddf-3180bf1dc30f`) — Sunshot Militia
- `lci.tendril_of_the_mycotyrant` (`d2824464-963b-48db-a482-cc08a0a97332`) — Tendril of the Mycotyrant
- `lci.the_ancient_one` (`6615f881-960c-4216-a32a-63856bc3afd0`) — The Ancient One
- `lci.thousand_moons_crackshot` (`b1ce2971-fffa-40b3-9bfd-29afdb929e74`) — Thousand Moons Crackshot

Non-trivial external/rules test scenarios to cover in `managym/cards/tests/cards/lci.rs`:
- **Shipwreck Sentry** (XMage `ShipwreckSentryTest`): can't attack when no artifact entered this turn; can attack after casting an artifact even if that artifact later leaves or stops being an artifact (`118dfe5a50bf`).
- **Sinuous Benthisaur**: X = Caves controlled + Cave cards in GY; X=0 looks at nothing, X=1 puts 1 into hand unrevealed (`c903b22a29be`), X>=2 puts 2 into hand and rest on bottom in random order.
- **Soulcoil Viper**: targets creature card BEFORE paying sacrifice cost so it cannot target itself (`ee5e1f274f3a`); finality counter exiles on death even after losing abilities (`46a1e9606d20`), does not stop bounce to hand (`fd7d5f476150`), redundant multiple finality counters (`051e994c0e90`).
- **Sunshot Militia**: can tap summoning-sick creatures including itself (`042b196374f3`); sorcery-only.
- **Tendril of the Mycotyrant**: noncreature land target only; permanent animation persists across turns (`89a3e688fb69`), still a land, has haste + 7 +1/+1 counters on 0/0 base.
- **The Ancient One**: Descend 8 gates attack/block declaration; removing GY cards mid-combat does NOT remove it from combat (`b2f8a8c5ff64`); `{2}{U}{B}` reflexive trigger chooses target player AFTER discard with priority window (`93ccee608dfc`) and mills equal to discarded card's mana value.
- **Thousand Moons Crackshot**: reflexive trigger targets creature ONLY after paying `{2}{W}` (`946b4cc69a35`).
- **Scytheclaw Raptor**: triggers on you casting on opponent's turn AND opponent casting on your turn; does NOT trigger on active player's own turn.
- **Seeker of Sunlight**: sorcery-only explore, empty library gets +1/+1 counter (`419d17869816`), nonland left on top revealed again on second explore (`620a15c5d77b`), leaves-battlefield still explores (`dbef3a8ccec3`).

Focused Cargo test command (under both locks + `perl -e 'alarm 290; exec @ARGV' --`):
```sh
(cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog)
(cd managym && cargo test -p managym-cards --test h_l lci::screaming_phantom lci::scytheclaw_raptor lci::seeker_of_sunlight lci::seismic_monstrosaur lci::shipwreck_sentry lci::sinuous_benthisaur lci::skullcap_snail lci::soaring_sandwing lci::soulcoil_viper lci::staunch_crewmate lci::stinging_cave_crawler lci::sunshot_militia lci::tendril_of_the_mycotyrant lci::the_ancient_one lci::thousand_moons_crackshot)
```

### `slice-2` — DONE (675ef7181; 18 tests in `creatures_part_four_b`; catalog 68/68). Ruling witnesses (Mycotyrant CDA-in-all-zones, Vito simultaneous sacrifice, Infantry untap rulings) still owed.

### `slice-2` (original spec) — Composing creatures part 2 + Fungus token (12 cards + 1 token)

New token in `managym/cards/data/tokens.json`:
- `token.fungus_1_1_b_cant_block` (Scryfall ID `73ff66e3-ea24-4542-887f-c41abb1759e6`, 1/1 black Fungus creature token with `StaticAbility::restriction(This, CantBlock)`).

Cards in `managym/cards/data/lci.json`:
- `lci.synapse_necromage` (`f5eace41-0f53-4084-8bec-1e079c04287b`) — Synapse Necromage
- `lci.the_mycotyrant` (`b69bbb8d-7f8c-45d6-983a-759b5fce6ebd`) — The Mycotyrant
- `lci.thousand_moons_infantry` (`f064a39e-ebb3-47b5-bd06-f39b02b95eaf`) — Thousand Moons Infantry
- `lci.threefold_thunderhulk` (`b8020a8b-557b-465d-865d-b59fecd7abc1`) — Threefold Thunderhulk
- `lci.uchbenbak_the_great_mistake` (`36bfcc4a-7f66-4649-ab6b-18d360299d46`) — Uchbenbak, the Great Mistake
- `lci.vanguard_of_the_rose` (`de4678f8-a441-4e4a-a339-9b62ebfb0100`) — Vanguard of the Rose
- `lci.vitos_inquisitor` (`03ee49c9-95a3-44f1-b010-f7c4b2f86a7c`) — Vito's Inquisitor
- `lci.vito_fanatic_of_aclazotz` (`9768d43b-8b3f-4d03-ac1b-e603af832875`) — Vito, Fanatic of Aclazotz
- `lci.volatile_wanderglyph` (`ebc3ca0f-35eb-4606-90ab-eb64556f81fe`) — Volatile Wanderglyph
- `lci.waterwind_scout` (`db65f874-6bf3-4fdb-a977-10b01b7ee2e9`) — Waterwind Scout
- `lci.waylaying_pirates` (`5453e4fa-49ea-43fc-8de5-6873d29ef627`) — Waylaying Pirates
- `lci.zoyowa_lava_tongue` (`e90f298f-c54b-4fe8-82db-5b9153a57712`) — Zoyowa Lava-Tongue

Non-trivial external/rules test scenarios:
- **The Mycotyrant**: CDA works in all zones and counts itself (`5b188992e56c`), Fungus Saproling counts only once (`6a27d3d898c8`), end step creates X Fungus tokens (tokens can't block!) where X = times descended this turn (permanent cards put into GY from anywhere, tokens excluded `adbe6644ff08`, even if later removed from GY `1f453a6cd95f`, even if descended before Mycotyrant entered `4671f636daca`).
- **Thousand Moons Infantry**: untaps during opponent's untap step alongside opponent's permanents (mandatory, `28687dd4c334`), still untaps on own untap step (`2c1aa2e87aaa`), "doesn't untap during your untap step" doesn't stop untap during opponent's untap step (`b34f781f431e`).
- **Threefold Thunderhulk**: enters with 3 +1/+1 counters (3/3 -> 3 Gnomes); leaving battlefield before ETB resolves uses LKI power (`67884009f1c9`); attack trigger uses boosted power.
- **Vito, Fanatic of Aclazotz**: 1st resolution gains 2, 2nd opponent loses 2, 3rd creates 4/3 WB Vampire Demon token, 4th does nothing (`8efa5837e7fb`); sacrificing Vito simultaneously with other permanents still triggers for each other permanent (`e5f9281672c1`).
- **Waylaying Pirates**: intervening-if controls artifact; can target already-tapped artifact/creature to still put a stun counter (`d7d864ec8fc9`).
- **Zoyowa Lava-Tongue**: intervening-if descended this turn at beginning of end step (`341c94e019cd`); opponent chooses discard or sacrifice or takes 3 damage from Zoyowa; empty hand cannot choose discard, empty board cannot choose sacrifice (`730413a343f5`).

Focused Cargo test command (under locks + `alarm 290`):
```sh
(cd managym && cargo test -p managym-cards --test h_l lci::synapse_necromage lci::the_mycotyrant lci::thousand_moons_infantry lci::threefold_thunderhulk lci::uchbenbak lci::vanguard_of_the_rose lci::vitos_inquisitor lci::vito_fanatic lci::volatile_wanderglyph lci::waterwind_scout lci::waylaying_pirates lci::zoyowa_lava_tongue)
```

### `slice-3` — Per-recipient `PutCounters` + `ObjectProperty::BasePower` (1 card) — DONE (this commit; h_l sovereign_okinec 3/3, catalog 68/68, value_tests ok; definitions lint treats `PutCounters` amount over `Each` as Affected-bound)

Engine edits:
- `managym/state/src/ability.rs`: append `ObjectProperty::BasePower`.
- `managym/src/flow/resolution.rs`: read `view.base_power` for `ObjectProperty::BasePower`; in `Effect::PutCounters`, evaluate `amount` per recipient with `affected_object` when `ValueNeeds::AFFECTED.fits(amount.needs())` (building one simultaneous `EventBatch`).
- `managym/src/flow/layers.rs`, `managym/src/flow/statics.rs`, `managym/src/flow/value.rs`, `managym/src/agent/ability_description.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/cards/tests/cards/observability.rs`: wire `BasePower` exhaustively.

Card:
- `lci.sovereign_okinec_ahau` (`087b2490-e415-44e2-a674-3b5619a0fad5`) — Sovereign Okinec Ahau.

Focused Cargo test command (under locks + `alarm 290`):
```sh
(cd managym && cargo test -p managym-cards --test h_l lci::sovereign_okinec_ahau --test observability)
```

### `slice-4` — Surveil kept-on-top tracking (`EffectValue::SurveilledOnTop`) (1 card)

Engine edits:
- `managym/state/src/ability.rs`: append `EffectValue::SurveilledOnTop` (`ValueNeeds::FRAME`, `ContextMask::NONE`).
- `managym/src/flow/decision.rs`: add `#[serde(default, skip_serializing_if = "crate::state::is_zero")] pub surveilled_top: i32` on `FrameResults`; clear on `Effect::Surveil`; populate from `looked.len()` after removing `graveyard` picks in `Decision::Surveil` completion (before graveyard replacements run).
- `managym/src/flow/resolution.rs`, `managym/src/agent/ability_description.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/cards/tests/cards/observability.rs`: wire `SurveilledOnTop`.

Card:
- `lci.starving_revenant` (`2ca969eb-3d79-4d1f-8d9d-7b8204ad166a`) — Starving Revenant.

Focused Cargo test command (under locks + `alarm 290`):
```sh
(cd managym && cargo test -p managym-cards --test h_l lci::starving_revenant --test observability)
```

### `slice-5` — `AddManaPerColor` over `ExiledWithSource` (1 card)

Engine edits:
- `managym/state/src/ability.rs`: add omitted-by-default `#[serde(default, skip_serializing_if = "std::ops::Not::not")] pub exiled_with_source: bool` (or backward-compatible `ManaTypeSource` serializer) on `Effect::AddManaPerColor`.
- `managym/src/flow/mana.rs`: materialize `AddManaPerColor` from `ManaTypeSource::ColorsOfExiledWithSource` when linked, producing `{W}{U}{B}{R}{G}` subset (0..=5 mana).
- `managym/src/flow/mana/profile.rs`: treat linked-exile `AddManaPerColor` as not reading other battlefield permanents (zero spurious departure invalidation).
- `managym/src/agent/ability_description.rs`, `managym/cards/tests/cards/observability.rs`.

Card:
- `lci.sunbird_standard` (`c69742bf-f0f5-4216-a602-c21f9c5a6501`) — Sunbird Standard // Sunbird Effigy.

Focused Cargo test command (under locks + `alarm 290`):
```sh
(cd managym && cargo test -p managym-cards --test h_l lci::sunbird_standard --test observability)
(cd managym && cargo test -p managym-engine --lib mana::profile)
```

### `slice-6` — Multi-slot Craft (`PaymentCost::Craft` with `slots`) (2 cards)

Engine edits:
- `managym/state/src/ability.rs`: add `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub slots: Vec<CardPredicate>` on `PaymentCost::Craft` (omitted when empty so existing Craft definitions keep identical tokens/digests).
- `managym/src/flow/payment.rs`: extend `CostComponent::Craft` with `slots: Vec<CardPredicate>` and `chosen_objects: Vec<ObjectId>` (or read `reserved_exiles` toward `Craft`), using `super::matching::augment` for:
  - exact payability (`matching_size == slots.len()`),
  - lookahead offer filtering (only offer candidates that leave remaining slots completable),
  - exact completion (`chosen == slots.len()`, never offering Done early or extra picks).
- `managym/src/agent/ability_description.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/cards/tests/cards/observability.rs`.

Cards:
- `lci.throne_of_the_grim_captain` (`a7c96442-706b-4fd8-9b38-052872dafe58`) — Throne of the Grim Captain // The Grim Captain.
- `lci.visage_of_dread` (`7cad43df-31c9-47b5-bc05-4a0f6544b396`) — Visage of Dread // Dread Osseosaur.

Focused Cargo test command (under locks + `alarm 290`):
```sh
(cd managym && cargo test -p managym-cards --test h_l lci::throne_of_the_grim_captain lci::visage_of_dread --test observability)
```

### `slice-7` — Player-level `CantAttackYouOrPlaneswalkers` + `AttackedPlayerOrPlaneswalker` turn history + handoff checks (1 card)

Engine & consumer edits (following `ddb05199d` for `PlayerTurnHistory` projection):
- `managym/src/flow/combat_actions.rs`: extend `may_have_attack_you_restriction` and `attack_permitted` to check active player-level `ContinuousEffect`s with `Modification::Restriction(Restriction::CantAttackYouOrPlaneswalkers)` targeting `Affected::Player(attacker_controller)` whose `controller == defender` (players and planeswalkers only, never battles).
- `managym/src/flow/resolution.rs`: ensure `Effect::ApplyContinuous` allows `Modification::Restriction(Restriction::CantAttackYouOrPlaneswalkers)` on `Affected::Player(_)`.
- `managym/state/src/ability.rs`: append `TurnCount::AttackedPlayerOrPlaneswalker`.
- `managym/src/flow/turn.rs`: add `#[serde(default, skip_serializing_if = "std::ops::Not::not")] pub attacked_player_or_planeswalker: bool` next to `pub attacked: bool` (0-byte struct growth).
- `managym/src/flow/tick.rs`: set `attacked_player_or_planeswalker = true` during declare attackers only when at least one declared `AttackTarget` is a `Player` or `Planeswalker` (never a `Battle`).
- `managym/src/flow/history_reads.rs`, `managym/src/policy_input/runtime_facts.rs`, `managym/src/policy_input/tests.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/src/agent/ability_description.rs`, `managym/src/conformance/differential.rs`.
- Python / Protocol / Academy projection: `managym/__init__.pyi`, `managym/experience.py`, `managym/experience_projection.py`, `protocol/experience-v1.schema.json`, `tests/public_api.json`, `manabot/semantic/text_observation.py`, `tests/semantic/test_text_observation.py`, `academy/ui/src/lib/types.ts`.

Card:
- `lci.unstable_glyphbridge` (`fcd54631-ea47-49a7-ad5f-9a9a51a815ba`) — Unstable Glyphbridge // Sandswirl Wanderglyph.

Final handoff checks on `slice-7` (all native commands under the two `lockf` commands in order + `env CARGO_BUILD_JOBS=1` + `perl -e 'alarm 290; exec @ARGV' --`):
1. Format catalog JSON & Rust:
   - `(cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog)`
   - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
   - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets`
2. Rebuild native extension atomically:
   - `uv run --no-sync python scripts/build_managym_extension.py`
3. Refresh printings & Scryfall fixture from local bulk snapshot:
   - `uv run --no-sync python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
   - `uv run --no-sync python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
4. Author Oracle rulings (`managym/tests/fixtures/oracle_rulings/lci.jsonl` and `lci.none.txt`) via `uv run --no-project python scripts/rulings_census.py --set lci --dump-missing` and verify 0 missing / 0 stale.
5. Run required Rust handoff checks (combined per binary where possible):
   - `(cd managym && cargo test -p managym-cards --test h_l lci::)`
   - `(cd managym && cargo test -p managym-cards --lib printings::)`
   - `(cd managym && cargo test -p managym-cards --test catalog --test observability)`
   - `(cd managym && cargo test -p managym --test conformance_tests)`
   - `(cd managym && cargo test -p managym --test rules_tests oracle_rulings mechanic_rulings cr_citations)`
   - `(cd managym && cargo test -p managym-engine --lib state_edit record_vocabulary effect_execution)`
6. Run required Python handoff checks:
   - `uv run --no-sync python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py tests/infra/test_public_api.py -q`
   - `uv run --no-sync python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
   - `uv run --no-project python scripts/rulings_census.py --set lci`
   - `uv run --no-sync python scripts/judge_qa_census.py check`
   - `uv run --no-sync python -m pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
   - `uv run --no-sync python -m pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`
7. Record every command, matched check count, and tested commit in `.lf/scratch/plan.md`.

---

## Authoritative Oracle rulings plan

Snapshot inspected: `2026-12-30T22:00:32.781+00:00` (cached at `.cache/scryfall/rulings.jsonl.gz`).
- **10 cards with 0 WotC rulings** (append to `managym/tests/fixtures/oracle_rulings/lci.none.txt`):
  `lci.screaming_phantom`, `lci.scytheclaw_raptor`, `lci.seismic_monstrosaur`, `lci.skullcap_snail`, `lci.soaring_sandwing`, `lci.staunch_crewmate`, `lci.synapse_necromage`, `lci.vanguard_of_the_rose`, `lci.vitos_inquisitor`, `lci.volatile_wanderglyph`.
- **23 cards with 92 total WotC rulings** (append to `managym/tests/fixtures/oracle_rulings/lci.jsonl`, reusing verified shared witnesses ONLY when the witness actually verifies that ruling's behavior):
  - **Explore shared rulings (6×2 = 12 rows on Seeker of Sunlight + Waterwind Scout, plus `48981d87699f` Map token on Waterwind Scout):** `12240c755123` (no priority mid-explore), `274d6b3a133e` (noncreature exploring), `419d17869816` (empty library +1/+1 counter), `620a15c5d77b` (repeat explore same top nonland), `90df66ed7a7f` (land to hand vs nonland counter + top/GY choice), `dbef3a8ccec3` (departed creature still explores). Reuse verified existing LCI explore witnesses where exact; add directed witnesses for Seeker of Sunlight & Waterwind Scout.
  - **Finality shared rulings (4×2 = 8 rows on Soulcoil Viper + Uchbenbak, plus `ee5e1f274f3a` on Soulcoil Viper):** `051e994c0e90` (multiple finality counters redundant), `46a1e9606d20` (exiles even after losing abilities), `95c7f6a2dbb2` (works on noncreature permanent), `fd7d5f476150` (doesn't stop bounce to hand), `ee5e1f274f3a` (Soulcoil Viper can't target itself).
  - **Descend / Descended shared rulings (24 rows across Starving Revenant, Stinging Cave Crawler, The Ancient One, The Mycotyrant, Uchbenbak, Zoyowa Lava-Tongue):** `a8b9e0362995` (descend N counts permanent cards in GY), `e76519b95ca8` (intervening-if checked at trigger and resolution), `1f453a6cd95f` (cards needn't stay in GY), `341c94e019cd` (end-step intervening-if triggers once, not if descended during end step), `4671f636daca` (needn't be on battlefield when you descended), `82fb7b096b03` (descended = permanent card put into GY from anywhere), `adbe6644ff08` (tokens don't count), `bcb083b3d453` (times descended = count of permanent cards put into GY).
  - **Craft shared rulings (4×4 = 16 rows across Sunbird Standard, Throne of the Grim Captain, Unstable Glyphbridge, Visage of Dread):** `828672f78036` (non-DFC copy stays in exile), `99fb3f6e8d0c` (exiled tokens don't stay in exile / aren't linked cards), `afdca6868772` (linked cards persist across control/copy changes), `c39fcd8dc230` (mix permanents and GY cards).
  - **Card-specific rulings (31 rows, each gets a directed Rust witness in `managym/cards/tests/cards/lci.rs`, except 1 out-of-scope multiplayer ruling):**
    - `Shipwreck Sentry` (1): `118dfe5a50bf`.
    - `Sinuous Benthisaur` (1): `c903b22a29be`.
    - `Sovereign Okinec Ahau` (3): `3781091ea156`, `e2fa83100451`, `eba99e41041a`.
    - `Starving Revenant` (3): `67c5c094aee1`, `ba64fc5e02b2`, `adf16346ac10`.
    - `Sunbird Standard // Sunbird Effigy` (1): `d3bc30920f6a`.
    - `Sunshot Militia` (1): `042b196374f3`.
    - `Tendril of the Mycotyrant` (1): `89a3e688fb69`.
    - `The Ancient One` (2): `93ccee608dfc`, `b2f8a8c5ff64`.
    - `The Mycotyrant` (2): `5b188992e56c`, `6a27d3d898c8`.
    - `Thousand Moons Crackshot` (1): `946b4cc69a35`.
    - `Thousand Moons Infantry` (3): `28687dd4c334`, `2c1aa2e87aaa`, `b34f781f431e`.
    - `Threefold Thunderhulk` (1): `67884009f1c9`.
    - `Throne of the Grim Captain // The Grim Captain` (3): `15a82240fcde`, `38ae7c38dbeb`, `3d33e8ac8681`.
    - `Unstable Glyphbridge // Sandswirl Wanderglyph` (6): `2ee44e5c0bd1`, `8512bf7a3701`, `c4942004e884`, `c9a8b8662bd2`, `ce355ee1c71c` (`tested`); `0e08f2538c9d` (`out-of-scope`: Two-Headed Giant multiplayer rule).
    - `Visage of Dread // Dread Osseosaur` (1): `c508e38864d7`.
    - `Vito, Fanatic of Aclazotz` (2): `8efa5837e7fb`, `e5f9281672c1`.
    - `Waylaying Pirates` (1): `d7d864ec8fc9`.
    - `Zoyowa Lava-Tongue` (1): `730413a343f5`.

---

## Stress shapes (for `card-perf`)

Boards from this batch that can grow copies, choices, or solver/layer work:

1. **Token explosion & CDA scaling — `Threefold Thunderhulk` + `The Mycotyrant`**
   - **Step:** ETB / attack trigger resolution + end-step trigger + layer 7a CDA recomputation.
   - **Growth axis:** Number of Gnome / Fungus tokens created per trigger (`N` = power of Thunderhulk, growing via `{2}` artifact-sacrifice activations on its own Gnomes; `M` = times descended this turn for Mycotyrant), inflating permanent count, `LayerBoard` rebuilds, and combat/sacrifice offer counts.
2. **Simultaneous per-recipient counter evaluation — `Sovereign Okinec Ahau`**
   - **Step:** Declare attackers -> attack trigger resolution (`Effect::PutCounters` with `ValueNeeds::AFFECTED`).
   - **Growth axis:** Number of pumped creatures controlled (`N` = 10–30 creatures under anthems/counters), exercising per-recipient `GameValueEnv` + `ObjectProperty::Power` / `ObjectProperty::BasePower` evaluation and counter-doubling growth across combat turns.
3. **Variable-count Craft & linked-exile mana solver — `Sunbird Standard // Sunbird Effigy`**
   - **Step:** Main-phase activation offer + payment choices (`Craft with one or more`) and mana-ability profiling/solving (`AddManaPerColor` over `ExiledWithSource`).
   - **Growth axis:** Number of permanents on battlefield + cards in graveyard (`N` = 15–40 craftable candidates) and number of linked exiled cards (`K` = 5–20 exiled cards across all 5 colors), ensuring `mana/profile.rs` keeps departure reads empty so unrelated battlefield changes don't invalidate mana plans.
4. **Multi-slot bipartite Craft matching — `Throne of the Grim Captain`**
   - **Step:** Priority legal-action enumeration (`can_pay_component`) + incremental payment choice filtering (`announced_cost_objects`).
   - **Growth axis:** Number of Dinosaur/Merfolk/Pirate/Vampire/Changeling candidates across battlefield and graveyard (`N` = 10–30 objects, many matching multiple slots), stressing bipartite lookahead in `payment.rs` on every priority pass while `{4}` is payable.
5. **Player-level attack restriction + multi-defender combat — `Unstable Glyphbridge // Sandswirl Wanderglyph`**
   - **Step:** Front ETB `EachPlayerChooses` (`by_you: true`) with many power-<=2 creatures; back face declare-attackers (`attack_permitted`) with many attackers + planeswalkers + battles under active player-level `CantAttackYouOrPlaneswalkers`.
   - **Growth axis:** Number of creatures/defenders on board (`N` = 10–25 attackers × multiple planeswalkers/battles), verifying `may_have_attack_you_restriction` fast-path stays O(1) when no player-level restriction is active.

## Pass log addendum
- slice-4 done (this pass's commit): `EffectValue::SurveilledOnTop` + `FrameResults::surveilled_top` (copied from the Surveilled event child scope in `return_to_caller`, as `this_way` is); Starving Revenant + 3 tests (h_l starving_revenant, catalog, observability, value tests pass). Rest in Peace witness (plan item 4) still owed with the rulings batch. Next: slice 5 (`AddManaPerColor` over `ExiledWithSource`), then 6–7.
- slice-5 done: `Effect::AddManaPerExiledColor` (unit variant, not a flag on AddManaPerColor: that one needs a predicate) + Sunbird Standard // Effigy + 3 tests (h_l sunbird_effigy, catalog, observability, mana::profile pass). Scryfall ID is e0b6d40a-fded-4625-b03c-765c88d75766 (plan's c69742bf is the Oracle ID). Tapping the Effigy is a mana ability: tests need `allow_priority_floats` after crafting, not before. Next: slice 6 (multi-slot Craft), 7.
- slice-6 done: PaymentCost::Craft.slots (omit-empty) + craft_slot_offers lookahead in flow/payment.rs; Throne // Grim Captain + Visage // Osseosaur in lci.json; 5 tests (h_l slot_craft). Owed: Grim Captain attack-trigger test (sacrifice + tapped-attacking return of linked exile, tokens vanish), ruling witnesses 15a82240fcde 99fb3f6e8d0c c39fcd8dc230 38ae7c38dbeb 3d33e8ac8681. Next: slice 7 (Unstable Glyphbridge + handoff).
- slice-7a done: attack_permitted now also honors player-scoped CantAttackYouOrPlaneswalkers records (player_effects(attacker controller), record.controller==defender; survives source leaving, reaches later entrants; battles unaffected). cargo check ok; untested. Next 7b: PlayerTurnHistory.attacked_player_or_planeswalker + PlayerHistoryFact/TurnCount + tick.rs set; 7c: Glyphbridge // Wanderglyph card + tests (front ETB, back trigger/static); 7d: Python/protocol/Academy projections; then handoff checks and owed witnesses.
- slice-7b/7c/7d(partial) done: attacked_player_or_planeswalker history (turn.rs/tick.rs/history_reads/ability.rs TurnCount) projected to runtime_facts, record_vocabulary, ability_description, differential, observability test, experience.py/projection/.pyi/schema/public_api.json/text_observation/types.ts; Glyphbridge // Wanderglyph in lci.json (catalog formatted); engine fix: walk_selection skips pools with no pick fitting max_total_power; 5 tests `h_l lci::glyphbridge` pass. Owed: (a) lockout test has no positive control (assert Hullbreacher castable before attack); (b) policy_input tests.rs both card_frames modes + text_observation test for new fact; (c) Python checks (public_api, text_observation, schema regen) not yet run; (d) handoff: printings refresh, rulings census (lci.jsonl/lci.none.txt), coverage report, clippy, fmt, extension rebuild, replay checks; (e) older owed witnesses: Grim Captain attack trigger, Craft/Sunbird rulings, Rest in Peace, slice-1 Scytheclaw/Benthisaur X>=2.
- pass-9: positive control added+committed (5/5 h_l glyphbridge). Remaining owed: policy_input/text_observation tests, Python checks, handoff, older witnesses.
- pass-11 (handoff, partial): fixed Glyphbridge scryfall_id (was Oracle ID); native ext rebuilt; printings+Scryfall fixtures refreshed; coverage report batch = 0 problems; cargo fmt clean; h_l lci:: 601, catalog 68, observability 123, printings 4, conformance 6, engine lib 1856, surveil_two_to_order all pass. Registered SURVEILLED_ON_TOP as catalogued execution field; Fungus token text "This creature can't block." COMMITTED.
  REMAINING: (1) rulings: after printings refresh the census sees 257 cards: 92 missing rulings + 10 zero-ruling cards (see "Authoritative Oracle rulings plan"); `uv run --no-project python scripts/rulings_census.py --set lci --dump-missing` (stubs; `existing_tests` suggestions) -> append to managym/tests/fixtures/oracle_rulings/lci.jsonl + lci.none.txt; rules_tests `oracle_rulings_ledger_is_valid` currently FAILS until done. New witnesses needed in managym/cards/tests/cards/lci.rs (explore Seeker/Waterwind, finality Soulcoil/Uchbenbak, descend, craft, card-specific list). (2) clippy workspace; (3) python checks (test_check_scryfall, card_coverage_audit, public_api, judge_qa_census, model tests, schema regen); (4) older witnesses (Grim Captain attack trigger, Rest in Peace, Scytheclaw/Benthisaur X>=2).
- pass-12 (rulings): COMMITTED 86eb64080. lci.jsonl +89 rows (shared witnesses reused; 1 out-of-scope 2HG), lci.none.txt +10; new witnesses (h_l): soulcoil_viper_cannot_target_itself, okinec 0-base bonus, tendril lasts across turns, ancient_one stays attacking, infantry own untap, thunderhulk LKI, Grim Captain attack-in (also owed older witness), wanderglyph leaves, osseosaur mill, zoyowa empty-handed. Passing: rules_tests oracle_rulings/cr_citations/mechanic_rulings (6). Census: 3 missing -> thousand_moons_infantry b34f781f431e (a "doesn't untap during your untap step" effect on Infantry), unstable_glyphbridge c9a8b8662bd2 (attack a battle + cast after, unaffected), vito e5f9281672c1 (Vito sacrificed with others at once). clippy --workspace started (pre-existing warnings only so far). STILL OWED: those 3 witnesses+rows; python checks (judge_qa_census check, schema regen, infra/model pytest); older witnesses Rest in Peace, Scytheclaw/Benthisaur X>=2.
- pass-13 (rulings close): COMMITTED 0ec937cb5. 3 last witnesses (Infantry DoesntUntap vs opp untap, Glyphbridge battle attack then cast [deck +Invasion of Gobakhan], Vito+Ogre via Zodiark) + rows. `rulings_census.py --set lci` = 0 missing/0 stale (780 tested, 18 needs, 32 out-of-scope); `judge_qa_census.py check` clean; h_l glyphbridge 7/7, part_four_ruling_tail 2/2; `cargo test -p managym --test rules_tests oracle_rulings` ok. REMAINING: schema regen check, infra/model pytest set (`uv run python -m pytest` targeted), older witnesses: Rest in Peace, Scytheclaw Raptor / Sinuous Benthisaur X>=2, then final handoff checks.
- pass-14: Benthisaur graveyard-Cave X=2 witness added (h_l sinuous_benthisaur 3/3); Rest in Peace witness already exists (market_gnome...craft_payment). REMAINING: schema regen + infra/model pytest, coverage report --batch, clippy, record counts.
- pass-14b: fixed 3 back-face color_override (Grim Captain B, Osseosaur B, Wanderglyph W) caught by tests/infra/test_check_scryfall; ext rebuilt. pytest public_api+infra+pinned_pilot 710 pass; catalog 68; coverage report --batch 0 problems; fmt clean. Remaining: clippy workspace only (pre-existing warnings), then done.

## Deferred findings

- **`ObjectProperty::BasePower` on LKI (`managym/src/flow/resolution.rs:1882`):** falls back to `lki.power` (matching `managym/src/flow/layers.rs:5580`) because `LastKnownInfo` does not yet carry `base_power`. Safe for Sovereign Okinec Ahau (battlefield-only `Each` clause); add `lki.base_power` if a future card reads base power of a departed object.
- **0.5.0 cleanup (`Effect::AddManaPerColor`):** once `0.5.0` opens, fold `predicate: Box<CardPredicate>` into `of: ManaTypeSource` and migrate `big.tarnation_vista` + `eve.bloom_tender` in place.
- **`definitions.rs` lint for slotted Craft `min`:** optional follow-up lint asserting `min == slots.len()` (or omitting redundant `min`) on slotted `PaymentCost::Craft`; runtime count authority is already `slots.len()`.
- **Speculative note (`managym/src/flow/decision.rs:2788`):** `walk_selection` skips a pool when `pool.iter().all(|o| selection_power(o) > limit)`, which is exact for all nonnegative power caps (every printed Magic card); only a hypothetical negative dynamic limit with two negative-power creatures would differ.
- pass-16: Shipwreck Sentry artifact-leaves witness added (h_l shipwreck_sentry 3/3). Target 3 still owed: Glyphbridge, Mycotyrant (changeling/CDA/token can't block), Throne planeswalker defender, Revenant RiP, Scytheclaw positives, Visage front ETB + no Modal, Okinec Ward{2}/BasePower. Target 4 untouched.
- Pass 17 (6cbaa40bd): Scytheclaw positive tests (opp casts on your turn; you cast on theirs, via Lightning Bolt after pass_priority) + Okinec Ward {2} assert. Still owed in target 3: Okinec Power-BasePower test, Visage front-face ETB + no Modal assertion, Glyphbridge extras, Mycotyrant, Throne second defender, Revenant 0-draw check; then target 4.
- Pass 18 (see git log): Visage front ETB (weak: counts only, can't tell Forest vs Wurm), Osseosaur no-Modal assert, Glyphbridge own-turn cast. Still owed: Glyphbridge planeswalker/haste/battle, Mycotyrant, Throne PW/battle, Revenant RiP, Okinec Power-BasePower, target 4.
- Pass 19 (no code): Okinec zero-base-bonus test already exists (lci.rs a_zero_base_power_creature_with_a_bonus...), Mycotyrant counts-once test exists; still owed: Mycotyrant token can't block, Throne PW/battle defender, Revenant RiP 0-draw, Glyphbridge PW/haste/battle, target 4 (PolicyInput dual card_frames test, clippy, extension rebuild, handoff checks, Sunbird solver-cost witness). Hand to review/handoff.
- Pass 20 (see git log): Mycotyrant Fungus token can't-block test (with blocker control). Remaining witnesses (Throne PW/battle, Revenant RiP, Glyphbridge extras) are marginal; next: target-4 handoff (policy_input dual card_frames test, clippy, ext rebuild, Sunbird solver-cost witness).
- Pass 21 (target 4 DONE at 17769eb7a): existing every_player_history_bit_emits_a_distinct_input_fact covers attacked_player_or_planeswalker (player programs are card_frames-independent); clippy --workspace --all-targets 0 errors; extension rebuilt; coverage report batch 0 problems; rulings_census --set lci 780 tested/0 missing/0 stale; public_api check ok. Sunbird solver-cost witness skipped (five-color pool test covers it); XMage testEffigyMultiple/d3bc30920f6a left open. Hand to review.

## Compress at ad81c3e97

Craft retains eligible offers in place and shares payment text. Both Captain tests use the Throne setup. Ruling 3d33e8ac8681 now cites the no-trigger assertion. No catalog, Python surface or protocol changes. Prior pass 3 evidence retained for unaffected checks. Native commands used both locks in order, sccache, one job, prebuild and two test threads.

- `cargo test -p managym-cards --test h_l -- lci::slot_craft craft_exiles_exactly_one_artifact` passed 10.
- `cargo test -p managym-cards --lib printings::` passed 4.
- `cargo test -p managym --test rules_tests -- oracle_rulings mechanic_rulings cr_citations` passed 6.
- `cargo test -p managym-engine --lib state_edit` passed 29.
- `uv run --no-sync python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv` passed 33/33, zero problems.
- `uv run --no-project --offline python scripts/rulings_census.py --set lci` recorded 780 tested, 18 needs, 32 out of scope, zero missing or stale.
- Changed Rust files passed rustfmt and the diff passed git diff --check.

## Card performance at ad81c3e97

Compared the workspace merge base `4b86afb42` (local Git archive, same as Loopflow base) with `ad81c3e97` on mini-heart, arm64 macOS, 16 GiB. Both native locks in plan order, sccache, one Cargo job per host guide, RAYON_NUM_THREADS=2, same release manifest and package selection, no benchmark feature for steps/search. Used /usr/bin/time -l on the binaries outside Cargo. Single local pair, wall times descriptive only. Linux timing belongs to CI Engine Budget.

| workload | base seconds | branch seconds | base retired | branch retired | change |
| --- | ---: | ---: | ---: | ---: | ---: |
| bench_steps | 2.948369 | 2.945410 | 26,343,376,936 | 26,348,098,310 | +0.018% |
| bench_search | 36.921 | 36.639 | 286,971,327,052 | 287,360,746,044 | +0.136% |

512 games, 119452 steps, no caps, both digests 143573614047661880. Search seeds 1/2/3 matched on decisions, action counts, simulations, caps and full BLAKE3 score digests (integer digests 315857608085864485, 4742163620004439216, 17561986124750677614). No clear broad regression attributable to an absent mechanic. The player effect scan remains behind may_have_attack_you_restriction. Attack history adds a target test in the existing loop and a separate history write on qualifying attacks. Preserve the distinction between attacking a battle and attacking a player or planeswalker.

Recipes committed in `121854322`. No engine edits. Ran with both locks and the same environment, then repeated the release binary with --allocations.

```sh
cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- thunderhulk-attack mycotyrant-end okinec-attack sunbird-craft throne-craft glyphbridge-sweep wanderglyph-attack wanderglyph-control --sizes 4,8,16,32,64 --layers actions,step,characteristics
```

Timing and allocation digest matched `468b0ad983d0aafe2fd68a2540b0a75a76a7c1d1bb97aa1cfff6d417b1b7b441`. Median µs per operation. The initial fixture could miss Okinec in declaration order or skip our first main with a landless opening at N=64. The final recipes seek the named attacker, pad large decks with basics, and tap our Craft sources to exclude mill and mana activations.

| checkpoint | 4 | 8 | 16 | 32 | 64 |
| --- | ---: | ---: | ---: | ---: | ---: |
| thunderhulk-attack attack step:attack | 16.38 | 14.29 | 13.75 | 13.83 | 13.88 |
| thunderhulk-attack resolution-trigger step:resolve | 22.46 | 25.21 | 33.54 | 50.5 | 84.58 |
| thunderhulk-attack after actions | 1.92 | 2.17 | 2.67 | 4.0 | 6.25 |
| thunderhulk-attack after characteristics | 0.83 | 1.0 | 1.33 | 1.96 | 3.12 |
| mycotyrant-end resolution-trigger step:resolve | 19.08 | 22.5 | 30.79 | 49.21 | 87.92 |
| mycotyrant-end after actions | 0.67 | 0.62 | 0.67 | 0.67 | 0.67 |
| mycotyrant-end after characteristics | 1.17 | 1.46 | 2.21 | 3.5 | 6.21 |
| okinec-attack attack step:attack | 14.21 | 14.46 | 15.88 | 18.96 | 25.62 |
| okinec-attack resolution-trigger step:resolve | 15.67 | 18.5 | 24.75 | 37.17 | 63.21 |
| okinec-attack after actions | 0.67 | 0.62 | 0.67 | 0.62 | 0.67 |
| okinec-attack after characteristics | 0.92 | 1.08 | 1.75 | 2.75 | 5.08 |
| sunbird-craft priority actions | 3.0 | 2.96 | 3.04 | 3.42 | 4.04 |
| sunbird-craft priority step:activate | 15.5 | 16.25 | 19.79 | 25.04 | 37.21 |
| sunbird-craft material-1 step:choice | 9.67 | 10.96 | 14.12 | 19.71 | 29.54 |
| sunbird-craft material-2 step:choice | 9.67 | 10.79 | 14.0 | 19.54 | 29.54 |
| sunbird-craft midpoint step:choice | 9.21 | 10.88 | 13.71 | 18.38 | 27.08 |
| sunbird-craft resolution step:resolve | 23.17 | 22.79 | 23.54 | 26.83 | 32.46 |
| sunbird-craft linked actions | 2.38 | 2.33 | 2.46 | 2.33 | 2.25 |
| sunbird-craft linked step:cast | 28.79 | 27.58 | 28.62 | 30.21 | 34.42 |
| sunbird-craft linked characteristics | 1.92 | 2.08 | 2.5 | 3.38 | 4.88 |
| throne-craft priority actions | 2.67 | 3.29 | 4.54 | 6.71 | 10.58 |
| throne-craft priority step:activate | 17.5 | 19.71 | 25.0 | 33.62 | 51.46 |
| throne-craft material-1 step:choice | 11.17 | 14.04 | 20.08 | 29.17 | 47.62 |
| throne-craft material-2 step:choice | 10.88 | 14.92 | 21.83 | 34.62 | 58.12 |
| throne-craft resolution step:resolve | 15.46 | 15.75 | 18.12 | 22.12 | 30.29 |
| glyphbridge-sweep resolution-trigger step:resolve | 16.67 | 18.46 | 24.12 | 36.21 | 61.0 |
| glyphbridge-sweep first step:choice | 15.17 | 17.37 | 23.17 | 34.71 | 59.0 |
| glyphbridge-sweep second step:choice | 22.54 | 30.46 | 49.75 | 87.42 | 173.21 |
| wanderglyph-attack attack step:attack | 10.67 | 11.96 | 15.79 | 22.67 | 36.83 |
| wanderglyph-attack last-attack step:attack | 14.38 | 16.21 | 21.83 | 32.25 | 54.46 |
| wanderglyph-control attack step:attack | 9.83 | 11.17 | 14.42 | 21.83 | 35.88 |
| wanderglyph-control last-attack step:attack | 12.54 | 14.62 | 19.17 | 28.46 | 47.21 |

**Route optimize for avoidable branch cost.** No clear superlinear single decision across these sizes. These are individual decisions. Selecting N materials or declaring N attackers requires multiple decisions. Effigy linked actions held at 22 allocations and 1920 bytes. Wanderglyph allows two battles versus four defenders in the control.

Scope engine-measure to `flow/payment.rs::can_pay_component` and `craft_slot_offers`. Throne priority actions allocate 23/32/49/82/147 times vs Sunbird 11/12/13/14/15. The difference is exactly 2N+4. Priority only asks whether a payment exists, yet after checking feasibility it materializes all eligible offers. Each candidate calls `flow/decision.rs::filled_selection_slots` with two fresh vectors (assigned and seen), accounting for 128 allocations at N=64 from the candidate loop alone. On actual choices, Throne second pick allocates 69/105/178/308/555 times. Measure stopping at full feasibility on empty receipts, then computing the slots left open by already chosen materials once per pick as in available_selections. Keep the full completion check, matching semantics for Changelings, exact ordered offers and both zones. No CR type compression needed. Secondary check if useful: resolution.rs collects a temporary Vec of proposed counter events before event_batch consumes them, even for a shared amount. Measure direct iteration while preserving simultaneous pre-event values. No separate global hotspot isolated. Formatting and git diff --check passed.

## Engine measurement at 121854322

Reuse the card-perf pair above. Only bench_states recipes changed since ad81c3e97. Rechecked raw retired counts and all non-timing search fields including score_digest_blake3 across base, candidate and sampled candidate. Steps digest also matched. Reran the eight-state Cargo command above and reproduced the full digest. No single-decision scaling cliff or attributable general regression. Keep the 16 GiB host at one build job.

Separate macOS sample captures in .lf/scratch/perf/*.sample (1 ms interval, up to six seconds, no sampled timings used for comparison). Uninstrumented release steps spent 195 of 2318 samples directly in Observation::permanent_data. Search had 174 of 4466 in priority_actions and 116 in evaluate_board. Neither showed filled_selection_slots. These general costs do not establish a branch regression. No evidence for changing counter batching.

- DONE 15980925c Craft matching. First attempt raised N=4 second-pick allocations 69→75, fixed with spillable inline storage. Priority allocations 23/32/49/82/147→12 each, second pick 69/105/178/308/555→55/75/116/182/301. Two Throne repeats second pick µs at N=4 11.29/11.42→11.25/11.17, N=32 34.38/34.58→24.71/24.58, N=64 58.46/58.21→38.04/37.83. Same host and locks, eight-state timing and allocations digest unchanged, steps/search non-timing fields identical, retired 26,365,092,915 (+0.065%) / 287,584,648,784 (+0.078%) vs head pair. Raw .lf/scratch/perf/final*. Debug h_l slot_craft + sunbird_effigy 14 passed, s_z michelangelo_improviser 3 passed, fmt and diff checks passed.

## Engine performance review at 15980925c

Decision: **advance** (pass 1). No code edits made.

### Verified speedup and digests (mini-heart, arm64 macOS, 16 GiB)
- **Uninstrumented release `bench_steps` / `bench_search`** (merge base `4b86afb42` -> pre-opt `ad81c3e97` -> post-opt `15980925c`):
  - `bench_steps` digest `143573614047661880` (512 games, 119,452 steps, 0 capped) identical across all three; retired instructions `26,343,376,936` -> `26,348,098,310` (+0.018%) -> `26,365,092,915` (+0.082% vs base), live re-check of `15980925c` binary: `2.943s` (40,591.4 steps/s), `26,377,919,273` retired, same digest (within ~0.05–0.1% macOS run-to-run variance).
  - `bench_search` seeds 1/2/3 matched identically on decisions (40 each), `action_counts`, simulations (6400/6912/6464), `cap_hits=0`, integer digests (`315857608085864485`, `4742163620004439216`, `17561986124750677614`), and `score_digest_blake3`; retired `286,971,327,052` -> `287,360,746,044` (+0.136%) -> `287,584,648,784` (+0.214% vs base). Neither `bench_steps.sample` nor `bench_search.sample` hits any branch-added code path.
- **Paired `bench_states` before (`.lf/scratch/perf/before`, `121854322`) vs after (`15980925c`)**:
  - Full 8-state timing and `--allocations` digest unchanged: `468b0ad983d0aafe2fd68a2540b0a75a76a7c1d1bb97aa1cfff6d417b1b7b441`.
  - Live paired `throne-craft` re-check matched digests (`dac8363ca053a7073f9e386081b2a1be31e68b18af0a76870ab0e55a5d98c8bb` across 4..64; `10d2399034e36442d5669643dfbf9c7ac1bf6223eb9c1f1a6de22e1cbee9b6e0` at N=64) and cut retired instructions (`684.3M -> 674.8M` across 4..64; `696.5M -> 691.1M` at N=64 including fixed startup).
  - Measured `throne-craft` N=64 wins (repeated pairs `old/old2` vs `final1/final2` and `alloc` vs `finalalloc`): `priority actions` 10.6->2.8 µs (-74%) and 147->12 allocs (-92%, O(N)->O(1)); `priority step:activate` 51.8->41.9 µs (-19%) and 634->369 allocs (-42%); `material-1 step:choice` 47.8->39.1 µs (-18%) and 582->324 allocs (-44%); `material-2 step:choice` 58.3->37.9 µs (-35%) and 555->301 allocs (-46%, leaner than unslotted `sunbird-craft` 309 allocs).
- **Large-board scaling across all 8 recipes (N=4..64):** no superlinear growth anywhere; every `64/32` ratio is <= 1.97x (`glyphbridge-sweep second step:choice` 1.97x destroying 126 creatures with `boards=1`; `okinec-attack` 1.69x; `mycotyrant-end` 1.79x; `thunderhulk-attack` 1.67x; `wanderglyph-attack` 1.63–1.69x matching `wanderglyph-control` 1.65–1.66x; `sunbird-craft linked actions` O(1) at 2.5 µs / 22 allocs).
- **Semantics:** `open_selection_slots` after full-matching check is mathematically equivalent to per-candidate `filled_selection_slots(slots, chosen + card) == chosen.len() + 1` (transversal-matroid alternating-path augmentation); `chosen: 0` lazy check matches `!craft_slot_offers(...).is_empty()`; `SmallVec<[_; 4]>` spills cleanly for >4 slots; `slot_craft::offers_keep_every_slot_fillable` exhaustively verifies exact offer sets and order across the full 4-slot assignment tree (battlefield + graveyard + Changeling + multi-type).

### Ruled out (no worthwhile headroom left on this branch)
- `card_property_with_pt` (`managym/src/flow/resolution.rs:1966`) allocates `Vec<Color>` via `self.state[object].colors()` instead of `color_bits()`, causing 26..146 allocs (1.9->5.0 µs) on `sunbird-craft linked characteristics` (pre-existing code; linear, ~0.1–0.2 µs for realistic 1–5 exiled cards).
- `PutCounters` temporary `events: Vec<_>` in `managym/src/flow/resolution.rs:4258` (1 alloc per resolution out of 334 at N=64; negligible).
- Unslotted `sunbird-craft priority actions` lazy-count (4.1 µs / 15 allocs at N=64; negligible).
- Pre-existing global hotspots in `bench_steps.sample` / `bench_search.sample` (`Observation::permanent_data`, `priority_actions`, `evaluate_board`) are outside this `card-perf` branch (not filed as new Work per Task directive "No additional Work").
- **Deferred to CI:** Linux `Engine Budget` comparison.
