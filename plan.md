# Plan — OTJ 5: Outlaws of Thunder Junction creatures part 1 of 5 (28 cards)

Task `5e1af6` · Base commit `6424518b9a26d62d500c2fd7fce9332d8f2740e0` · 28 assigned Oracle IDs (27 first-printed in `otj`, 1 first-printed in `ori`: **Archangel of Tithes**). Zero cards already in `managym/cards/src/printings/*.tsv`; all 28 are unblocked and scoped into 5 slices below.

## Host & build protocol (carry on every pass)

- **Host:** `mini-heart` (macOS, `sccache`, single native build slot).
- **Mandatory native lock prefix (exact order, release between commands):**
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 <cmd>
  ```
  Never reverse the lock order. For bounded native tests (macOS lacks GNU `timeout`), place `perl -e 'alarm 290; exec @ARGV' --` immediately after `env CARGO_BUILD_JOBS=1` and before the test binary. When compilation needs a separate step, pre-build with `cargo test --no-run` under the same locks first. Group filters targeting the same test binary into one bounded command.
- **Python:** run via `uv run` (or `uv run --no-project` for standalone scripts). Rebuild this checkout's extension via `scripts/build_managym_extension.py` under the locks before refreshing printings, running `coverage.py`, or running `judge_qa_census.py check`.
- **Local Scryfall snapshot:** `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"` (quote path for `refresh_printings.py` / `refresh_card_fixture.py`).
- **Before every push:** run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`. After adding a variant or field to a Rust enum/struct used outside its crate (Slices 3–5), run the CI clippy command (`cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`) under locks before the first push.
- **0.4.x compatibility:** preserve `MATCH_STATE_HASH_VERSION` (61), unaffected digests/receipts/Academy fixtures, both `card_frames` settings of the single graph policy input, exact legal offers, hidden-information privacy, replay, and non-breaking `0.4.x` public API (`tests/public_api.json`). Leave `.lf/wave/coverage/review.jsonl` untouched.

## Review targets

### Pass 3 audit (at `63c00e798`, no new concepts added — concept-review page unchanged)

All Pass 2 targets are **MET**; zero production files changed since `67ef46a72` (only `managym/cards/tests/cards/ori.rs` and `managym/cards/tests/cards/otj.rs` added witnesses):

1. **`BlockTax` must-block exemption witness (CR 509.1c, ruling `ee51f5021031` block side):** **MET** (`7e12d2ef7` — `ori::archangel_of_tithes::archangel_of_tithes_excuses_a_creature_that_must_block` passes: Wind Drake with `Restriction::BlocksEachCombat` and `{1}` mana is offered both `Some(archangel)` and `None`).
2. **Grouped `DeclareBlockers` block-tax enforcement & mid-payment fork parity (CR 509.1c):** **MET** (`ead6833c5` — `ori::archangel_of_tithes::archangel_of_tithes_taxes_a_grouped_block_declaration` passes: over-budget 2-blocker group refused read-only, legal 1-blocker group sets `block_tax_charged` and parks on `PayOrNot`, snapshot restore mid-payment matches live hash).
3. **`saddled_this_turn` CR 400.7 flicker, CR 702.171c countered Saddle + turn reset, & fork/replay parity:** **MET** (`63c00e798` — `otj::calamity_cannot_copy_a_saddler_that_was_flickered`, `otj::a_countered_saddle_still_records_its_saddler_until_the_turn_ends`, and `otj::saddle_history_survives_snapshot_restore` pass alongside `policy_input::tests::input_projects_saddled_mounts_when_the_roster_reads_it`).

Cross-consumer handoff checks verified at `63c00e798`: `.lf/scratch/batch.tsv` matches 28/28 assigned Oracle IDs, `coverage.py report --batch .lf/scratch/batch.tsv` (28/28 Ready, 0 blocked, Problems: None), `rulings_census.py --set otj --set ori` (0 missing/stale; 111 tested + 1 informational `out-of-scope` `3aa85c38f3fa`, 0 `needs`, 0 `ignored`), `judge_qa_census.py check` (0 missing/stale), `public_api.py check`, `cargo fmt --check`, Rust `n_r` Calamity+Archangel+Saddle (27/27), `rules_tests` (`oracle_rulings`, `mechanic_rulings`, `cr_citations` 6/6), `conformance_tests` (6/6), and Python cross-consumer pytest (124 + 20 passed). Note: the Pass 29 log's trailing "Known routes to code" line was stale copy from Pass 17 — `calamity_copies_a_token_saddler_as_that_token` (`2908af`) is un-ignored and passing, and `SpellCopied` is emitted via `emit_trigger_event`.

No open review targets remain; ready to **advance**.

### Pass 2 audit (at `67ef46a72`, no new concepts added — concept-review page unchanged)

- **Pass 1 T1 (Calamity token saddler & selector):** **MET** (`otj.json` uses battlefield `Each` clause; `calamity_copies_a_token_saddler_as_that_token` un-ignored and passes).
- **Pass 1 T2 (Bounding Felidar departed-source life gain):** **MET** (`otj.json` uses `Objects(Each(..., except: "This"))`; `bounding_felidar_gains_life_for_each_creature_after_it_departs` passes).
- **Pass 1 T3 (`BlockTax` solver budget & `block_budget(cap)`):** **MET** (`max_matched` threaded through `block_requirement_bound` / `general_best_choices`, post-filter deleted, `block_budget(cap)` bounded, `CantBlockAlone` + Menace budget unit test passes).
- **Pass 1 T4 (Scryfall text-box conformance):** **MET** (`ori.archangel_of_tithes` text_box + `{1}{W}{W}{W}` mana cost and `token.beau` text_box fixed; `conformance_tests` 6/6 pass).
- **Pass 1 T7 (Printings hygiene, extension rebuild, full handoff suite):** **MET** (`cn2.tsv`/`eoe.tsv` clean, extension rebuilt, `cargo fmt --check`, `conformance_tests` 6/6, `printings::` 4/4, `catalog` 68/68, `observability` 123/123, `n_r otj:: ori::archangel_of_tithes` 390/390, `rules_tests` 4/4, `block_requirements`/`policy_input::`/`state_edit` 273/273, `coverage.py --batch` 28/28 Ready, `rulings_census.py --set otj --set ori` 0 missing/stale, `judge_qa_census.py check` 0 missing/stale, `public_api.py check`, and Python handoff pytest 124 + 20 all pass).
- **Pass 1 T5 & T6 (witnesses):** **MET** (completed in Pass 3 above).

## Deferred findings

- `Claim Jumper` uses a two-branch `ChooseOne` to keep single trailing shuffle behavior without adding a new engine flag; rules-faithful, though modal option text is verbose (revisit only if another card needs a shared "remember whether searched" primitive).
- Multi-blocker deduplication under `BlockTax` (CR 509.1d) is already respected in `declared_blocker_count()`, and no "can block an additional creature" static exists yet; if added later, skip charging budget when an already-declared blocker adds a second attacker.
- Academy exposes `saddled_mounts` on `PermanentState` matching `crewed_vehicles`, `damaged_permanents`, and `chosen_permanents`; none of those relation-ID lists currently render inspect badges in `academy/ui/src/lib/board/badges.ts`.

## Shared mechanisms

Three local engine mechanisms are needed for this cohort (zero cross-engine refactors; no existing flag/enum is overloaded for a second CR rule).

### 1. `TriggerCondition::BecomesPlotted` (Aloe Alchemist; unlocks Longhorn Sharpshooter later)

- **CR rule & noun:** CR 702.170a, 702.170c, 702.170e, 113.6m, 603.6a — *"becomes plotted"* (a card becoming plotted triggers its exile-zone triggered ability whether plotted via its own special action or via an effect such as `Effect::BecomePlotted`).
- **External precedent:**
  - **Phase:** `crates/engine/src/game/triggers.rs` (`GameEvent::BecomesPlotted { object_id, player_id }`, `TriggerMode::BecomesPlotted` with `trigger_zones(vec![Zone::Exile])`, test `becomes_plotted_trigger_fires_from_exile`).
  - **Forge:** `forge-game/src/main/java/forge/game/trigger/TriggerBecomesPlotted.java` (`T:Mode$ BecomesPlotted | ValidCard$ Card.Self | TriggerZones$ Exile`), `forge-gui/res/cardsfolder/a/aloe_alchemist.txt`.
  - **XMage:** `Mage.Sets/src/mage/cards/a/AloeAlchemist.java` (`BecomesPlottedTriggeredAbility`), tested in `Mage.Tests/src/test/java/org/mage/test/cards/abilities/keywords/PlotTest.java::TestSharpshooterTrigger`.
- **Single owner & managym choice:**
  - Add unit variant `TriggerCondition::BecomesPlotted` in `managym/state/src/ability.rs` (matching `YouCycleThis`/`YouCastThis`; all paper cards with this trigger are self-referential "When this card becomes plotted").
  - Classify `TriggerCondition::BecomesPlotted` as `FunctionZones::InZone(ZoneType::Exile)` in `managym/src/flow/functioning_abilities.rs`.
  - Add `GameEvent::CardPlotted { object: ObjectId, owner: PlayerId }` + `EventKind::CardPlotted` in `managym/src/flow/event.rs` and emit it in `Game::become_plotted` (`managym/src/flow/cast_permission.rs`), the single rules site called by both `complete_plot` (special action) and `Effect::BecomePlotted` (Aven Interrupter / Jace Reawakened / Kellan Joins Up). Controller of the trigger is the exiled card's `owner` (CR 603.3a / 702.170e), even when an opponent's Aven Interrupter plots your card.
  - Dispatch in `managym/src/flow/triggers.rs` by inspecting only the plotted card's exile-zone triggers (zero overhead when no card becomes plotted).
- **Consumer projection:** Flows through `ability_description.rs` ("When this card becomes plotted, ..."), `cards::tokens`, `record_vocabulary.rs`, `observability.rs`, `text_observation.py`, and `PolicyInput` program tokens automatically. No new `Observation` column or persisted state; zero hash/replay impact.
- **Rust test scenarios:**
  1. Plotting Aloe Alchemist from hand via its Plot special action triggers from exile, targets a creature for +3/+2 and trample until EOT; special action cannot be responded to before exile, while the trigger uses the stack and can be responded to.
  2. Becoming plotted via another card's effect (`Effect::BecomePlotted`, e.g., opponent's Aven Interrupter exiling Aloe Alchemist on the stack, or Jace Reawakened's +1) triggers Aloe Alchemist's ability under Aloe Alchemist's owner's control.
  3. Exiling Aloe Alchemist without plotting does not trigger.
  4. Casting Aloe Alchemist from exile on a later turn works as a sorcery without paying its mana cost (cannot cast on the turn it became plotted).

### 2. Saddle Turn History (`saddled_this_turn` / `saddled_source_this_turn`; Calamity, Galloping Inferno; unlocks Fortune, Giant Beaver, Rambling Possum, The Gitrog later)

- **CR rule & noun:** CR 702.171c, CR 400.7 — *"a creature that saddled [this Mount] this turn"*. Distinct from Crew (CR 702.122d): a creature that crewed a Vehicle-Mount did not saddle it and vice versa, so we do NOT overload `crewed_this_turn` or `crewed_source_this_turn`.
- **External precedent:**
  - **Phase:** `saddled_by: Vec<ObjectIncarnationRef>` on Mount objects (`crates/engine/src/types/game_state.rs:1497`) + `TriggerSourceContext.saddled_by` latch for departed sources + `FilterProp::SaddledSource` (`crates/engine/src/game/filter.rs:13798`).
  - **Forge:** `SaddledThisTurn` filter checked against per-turn saddle history on `Card`, used by `forge-gui/res/cardsfolder/c/calamity_galloping_inferno.txt`.
  - **XMage:** `Mage/src/main/java/mage/watchers/common/SaddledMountWatcher.java` + `SaddledSourceThisTurnPredicate` (`Mage.Sets/src/mage/cards/c/CalamityGallopingInferno.java`). Note XMage divergence: XMage requires `MOUNT_SADDLED` resolution, whereas CR 702.171c defines saddling at cost payment even if a subsequent saddle activation is countered — managym follows CR 702.171c.
- **Single owner & managym choice:**
  - `TurnState.saddled_this_turn: EcoVec<(ObjectId, ObjectId)>` in `managym/src/flow/turn.rs` (sorted exact `(saddler, mount)` appearance pairs, cleared at turn end; exact mirror of `crewed_this_turn`, compact empty `EcoVec` on non-saddle turns).
  - Record via `self.state.record_saddle(object, ability.source_object)` in `managym/src/flow/decision.rs` when `toward == Toward::Saddle`, emitting `HistoryWrite::object(HistoryMask::SADDLED)` — zero cost unless a card in the game reads `HistoryMask::SADDLED`.
  - Add `HistoryMask::SADDLED` (`history_reads.rs`), `PredicateDomain::SADDLED` + `FastLeaf::Saddled` (`predicate.rs`), and omit-default `saddled_source_this_turn: bool` on `WirePredicate` (`predicate/wire.rs`).
  - Include `saddled_this_turn` in `CanonicalTurn` (`managym/src/state/hash.rs`) with `#[serde(skip_serializing_if = "<[_]>::is_empty", serialize_with = "crate::state::game_object::exact")]` (zero hash drift on turns with no saddle!) and in `interchangeable.rs` gated by `reads.reads(HistoryMask::SADDLED)`.
- **Consumer projection (exact parallel to `crewed_vehicles` from commit `15db8d5eb`):**
  - `Observation` (`PermanentData.saddled_mounts: Vec<i32>`, omitted when empty in JSON).
  - `Experience` (`managym/src/experience.rs`, `protocol/experience-v1.schema.json`, `managym/experience.py`, `managym/experience_projection.py`, omitted when empty).
  - `PolicyInput` (`AnswerLabel::Saddled` edge from saddler to Mount, gated by `reads.reads(HistoryMask::SADDLED)` — zero overhead on boards without saddle-history readers; verified under both `card_frames` layouts).
  - `text_observation.py` (`saddled_mounts` sentence + `tests/semantic/test_text_observation.py`).
  - `Academy` (`academy/ui/src/lib/types.ts` `saddled_mounts?: number[]`).
  - Python bindings (`managym/src/python/bindings.rs`, `managym/__init__.pyi`, `tests/public_api.json` non-breaking `0.4.x` addition via `scripts/public_api.py record`).
- **Rust test scenarios:**
  1. Calamity saddled by one nonlegendary creature attacks -> chooses it twice, creating two tapped-and-attacking token copies, each sacrificed at the next end step; with two distinct nonlegendary saddlers, can choose two different creatures or the same one twice (ruling `d72a44f7ead6`).
  2. Tokens enter attacking without triggering "whenever a creature attacks" or paying attack taxes (`2fa795290881`), can attack independent defenders (`81e328681f46`), fire ETBs (`8acf63c962d0`), copy copiable values only (not counters/pump/tapped, `509fb3f009c7`), copy copy-effects (`1df3b1e1a07a`) and tokens (`2908afed9e3c`), and set `{X}` to 0 (`fdbf9213c769`).
  3. Legendary saddler cannot be chosen; creature that saddled a different Mount, crewed a Vehicle, flickered after saddling (CR 400.7), or died before trigger resolution cannot be chosen.
  4. Calamity leaving the battlefield before trigger resolution still finds live nonlegendary saddlers of that exact appearance (CR 400.7, 608.2h).
  5. Second Saddle activation countered on stack still records its saddler at cost payment (CR 702.171c); history clears next turn.
  6. `PolicyInput` (both `card_frames` modes), `Observation`, `Experience`, `text_observation`, fork & replay parity with `saddled_mounts`.

### 3. `AttackTax.include_planeswalkers` + `StaticAbility::BlockTax` (Archangel of Tithes)

- **CR rule & noun:**
  - CR 508.1d, 508.1h, 506.2: Attack cost extending to controlled planeswalkers ("creatures can't attack you or planeswalkers you control unless their controller pays `{cost}` for each of those creatures").
  - CR 509.1c, 509.1d, 509.1f: Block cost ("creatures can't block unless their controller pays `{cost}` for each of those creatures"); a player is never required to pay a cost to block (CR 509.1c), and one creature blocking multiple attackers pays its per-creature cost once (CR 509.1d).
- **External precedent:**
  - **Phase:** `crates/engine/src/game/combat.rs:8157-8251` (`compute_attack_tax`, `compute_block_tax`, `compute_combat_tax` with `CombatTaxContext::{Attacking, Blocking}`, deduplicating multi-blockers per CR 509.1a+509.1d); tests `compute_attack_tax_archangel_of_tithes_gated_by_untapped` and `complete_blocker_proposal_{refuses,accepts,rejects}_*taxed_block`.
  - **Forge:** `forge-game/src/main/java/forge/game/combat/CombatUtil.java` (`getAttackCost`, `getBlockCost`), `forge-gui/res/cardsfolder/a/archangel_of_tithes.txt` (`CantAttackUnless` with `Target$ You,Planeswalker.YouCtrl` + `CantBlockUnless` with `IsPresent$ Card.Self+attacking`).
  - **XMage:** `Mage/src/main/java/mage/abilities/effects/common/combat/{CantAttackYouUnlessPayAllEffect,CantBlockUnlessPayManaAllEffect}.java` (`Scope.YOU_AND_CONTROLLED_PLANESWALKERS`), `Mage.Sets/src/mage/cards/a/ArchangelOfTithes.java`.
- **Single owner & managym choice:**
  - **Attack tax planeswalker scope:** Add omit-default `#[author(default)] #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub include_planeswalkers: bool` to `StaticAbility::AttackTax` (`managym/state/src/card.rs`). Update `Game::attack_tax` (`combat_actions.rs`) to also tax `AttackTarget::Permanent(obj)` when `obj` is a planeswalker controlled by the static's controller and `include_planeswalkers` is true (leaving battles untaxed per CR 506.2). Generalize `attack_needs_completion` (`combat_actions.rs`) to check any taxed `AttackTarget`, not just `AttackTarget::Player`. Zero wire/digest drift for existing `AttackTax` cards.
  - **Block tax:** Add `StaticAbility::BlockTax { cost: ManaCost, #[serde(skip_serializing_if = "Option::is_none")] condition: Option<Condition> }` alongside `StaticAbility::AttackTax` in `managym/state/src/card.rs`, `BoardFeature::BlockTax` in `board_features.rs` (zero-cost fast path on boards without block taxes), and omit-default `CombatState.block_tax_charged: bool` in `combat.rs` + `CanonicalCombat` (`state/hash.rs` — omitted when false so zero hash drift!).
  - **Blocker legality, requirements, and solver (`combat_actions.rs`, `block_requirements.rs`, `tick.rs`, `decision_group/combat.rs`):**
    - `block_tax(&self) -> Option<ManaCost>` sums functioning `StaticAbility::BlockTax` whose `condition` holds.
    - `declared_block_tax(&self) -> Option<ManaCost>` counts distinct currently declared blockers (deduplicated for multi-block per CR 509.1d) times `block_tax()`.
    - When `block_tax().is_some()`:
      1. **CR 509.1c exemption:** zero out block requirements (`first`, `each`, `required`) because no requirement can compel paying a cost to block. Restrictions (`Menace` / `min_blockers`, `CantBeBlockedByMoreThanOne`, `CantBlockAlone`) remain enforced.
      2. **Bounded affordability budget:** compute `max_extra_blockers` (largest `k <= 1 + active_remaining.len()` such that `declared_block_tax + k * per_blocker_tax` is payable with defending player's mana — noting blockers do NOT tap to block so a blocking mana dork can pay its own tax!). Enforce `max_extra_blockers` in `block_requirements.rs` so Menace / `CantBlockAlone` never offer an uncompletable dead-end prefix (e.g., 1 mana vs Menace attacker -> cannot start blocking it; 2 mana -> can block with 2 blockers).
    - In `tick.rs` (`StepKind::DeclareBlockers`), once `blockers_to_declare.is_empty() && !combat.block_tax_charged`, call `charge_block_tax(defending)` (exact mirror of `charge_attack_tax(active)`): marks `block_tax_charged = true` and suspends a committed mandatory `PaymentProgress` before emitting `BlocksAssigned` / `BlockersDeclared`.
    - In `decision_group/combat.rs`: mirror `attack_tax_charged` for `DeclarationKind::Blockers` (`combat.block_tax_charged`) and validate grouped blocker plans against `max_extra_blockers` so unaffordable grouped block submissions are cleanly refused.
- **Consumer projection:** `StaticAbility::BlockTax` projects via `ability_description/static_ability.rs`, `cards::tokens`, `record_vocabulary.rs`, `observability.rs`, `functioning_abilities.rs`, `layers.rs`, and `mana/profile.rs`. Pending block-tax payment uses the existing `PaymentProgress` / `SpendMana` decision surface across `Observation`, `PolicyInput`, `text_observation`, and `Academy`.
- **Rust test scenarios:**
  1. Untapped Archangel of Tithes taxes attacks on player AND planeswalkers you control (`{1}` each); attacking a battle is untaxed (CR 506.2); tapped Archangel imposes no attack tax.
  2. Ruling `ee51f5021031` (attack): creature that "must attack if able" may decline to attack when untapped Archangel taxes all legal defenders.
  3. Attacking Archangel of Tithes taxes ALL blocking creatures (`{1}` each, including creatures blocking other attackers); non-attacking Archangel imposes no block tax; two attacking Archangels stack to `{2}` per blocker.
  4. Ruling `ee51f5021031` (block): creature that "must block if able" / Lured attacker may be declined when Archangel is attacking.
  5. Affordability: 0 mana -> blocking not offered; `{1}` mana with 2 blockers -> at most 1 may block; mana dork that blocks can tap for mana to pay its own `{1}` block tax.
  6. Menace / `CantBlockAlone` + Block Tax: attacking Menace creature + attacking Archangel with `{1}` mana -> Menace attacker cannot be blocked (no dead-end prefix); with `{2}` mana -> 2 blockers can legally block it and pay `{2}`.
  7. Grouped `DeclareBlockers` decision hands off cleanly to mandatory block-tax payment and refuses unaffordable grouped plans; fork & replay parity.

## Slices

Card test roots: **`--test n_r`** mounts both `managym/cards/tests/cards/otj.rs` (`otj::`) and `managym/cards/tests/cards/ori.rs` (`ori::`). Shared catalog/rules roots: `--test catalog`, `--test observability`, `--test rules_tests`. Deleted symbols: none.

### `slice-1-composing-core` — 15 composing OTJ creatures + 2 tokens

> **DONE pass 1** (commit: see git log "Add 15 Outlaws of Thunder Junction creatures"): cards, tokens and one witness test each are in. Per-ruling witnesses (46 rulings) and ledger rows deferred to slice-5 handoff; printings refresh/coverage also deferred.

- **Cards (`managym/cards/data/otj.json`):** `otj.ambush_gigapede`, `otj.ankle_biter`, `otj.armored_armadillo`, `otj.baron_bertram_graywater`, `otj.beastbond_outcaster`, `otj.blacksnag_buzzard`, `otj.blood_hustler`, `otj.boneyard_desecrator`, `otj.bridled_bighorn`, `otj.bristlepack_sentry`, `otj.cactarantula`, `otj.cactusfolk_sureshot`, `otj.canyon_crab`, `otj.cunning_coyote`, `otj.daring_thunder_thief`.
- **Tokens (`managym/cards/data/tokens.json`):** `token.sheep_1_1_w` (`dccb30d0-b491-43be-8aa0-2ee7da86343e`), `token.vampire_rogue_1_1_b_lifelink` (`55a35e07-9d80-4f2b-a000-5638b72a9808`).
- **Non-trivial scenarios & rulings (46 WotC rulings + 3 zero-ruling cards):**
  - `Armored Armadillo` (`4b9122e8a9e2`): X locked to toughness at resolution, unaffected by later toughness changes; Ward `{1}` interaction.
  - `Baron Bertram Graywater` (`0d314ddf8c79`): batch "one or more tokens you control enter" + `OnceEachTurn` (two simultaneous tokens fire once; token copy of Baron triggers itself and nontoken Baron before legend rule); sacrifice another creature or artifact activation.
  - `Beastbond Outcaster` (`c74f8ed3243e` + 5 Plot rulings): intervening-if power ≥ 4 checked on trigger and resolution; Plot `{1}{G}`.
  - `Blacksnag Buzzard` (5 Plot rulings): `EntersWithCounters` if `TurnHistory(EachPlayer, CreaturesDied) >= 1`; Plot `{1}{B}`.
  - `Blood Hustler` (`0732767912c8` + 5 crime rulings): `CommitsCrime` once-per-turn; fizzled `{3}{B}` ability when target opponent becomes illegal (hexproof/shroud) grants no life; single spell targeting multiple opponent objects commits one crime.
  - `Boneyard Desecrator` (`dfb7c2626d5b` + 3 outlaw rulings): LKI check on `Paid(Sacrificed)` for outlaw subtypes (Assassin/Mercenary/Pirate/Rogue/Warlock) even if creature loses types in graveyard.
  - `Bristlepack Sentry` (`23c659043ed6`, `f7e2cb6d0e73`): `CreatureRule::AttacksDespiteDefender` with power ≥ 4 condition; pumping itself to 4+ lets it attack; losing power 4+ after declaration does not remove it from combat.
  - `Cactarantula` (`0fad0744af7d`, `3aa85c38f3fa`, `6ec76cd66db4`, `73f45a4fb74a`): `{1}` Desert discount (max `{1}` with multiple Deserts; checked before mana abilities); multi-target opponent spell triggers once; trigger resolves before/even if spell countered.
  - `Cactusfolk Sureshot` (`e23cb12919c2`): Ward `{2}`; beginning-of-combat grant locks set of other power ≥ 4 creatures at resolution.
  - `Canyon Crab` (`78f6496b4355`): `+2/-2` activation (can self-kill at toughness 0 via SBAs); intervening-if `SpellsCastFromHand == 0` checked at trigger and resolution (casting plotted/exiled spell still triggers; casting instant from hand in response stops resolution).
  - `Bridled Bighorn` (6 Saddle rulings), `Cunning Coyote` (5 Plot rulings), `Ambush Gigapede` / `Ankle Biter` / `Daring Thunder-Thief` (zero-ruling cards).
- **Focused Cargo filters:**
  - `cargo check -p managym-cards`
  - `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog`
  - `cargo test -p managym-cards --test n_r otj::` (filtered to slice-1 test names)

### `slice-2-composing-complex` — 10 complex composing OTJ creatures + `token.beau`

> **DONE pass 2** (see git log "Add 10 Outlaws of Thunder Junction creatures"): 10 cards + `token.beau` (name fixture entry added) + one witness each. Notes: mana costs use WUBRG order; `MovedMatching` is battlefield-only, use `Compare Objects(Matching of Moved)` for exile; Claim Jumper uses ChooseOne+May with one trailing ShuffleLibrary; Breeches/Claim Jumper tests use `accept_everything`. Per-ruling witnesses deferred to slice-5 handoff.

- **Cards (`managym/cards/data/otj.json`):** `otj.akul_the_unrepentant`, `otj.annie_flash_the_veteran`, `otj.archmages_newt`, `otj.bonny_pall_clearcutter`, `otj.bounding_felidar`, `otj.breeches_the_blastmaker`, `otj.bruse_tarl_roving_rancher`, `otj.claim_jumper`, `otj.colossal_rattlewurm`, `otj.congregation_gryff`.
- **Tokens (`managym/cards/data/tokens.json`):** `token.beau` (`f1751016-9461-4250-ac07-afe4f5b41095`, Legendary blue Ox `*/*` with `characteristic_defining` `SetBasePt` = lands you control).
- **Non-trivial scenarios & rulings (46 WotC rulings + 1 zero-ruling card):**
  - `Akul the Unrepentant`: `SacrificeCost { count: 3, another: true, predicate: Creature }`, sorcery + once-each-turn, optional put creature card from hand onto battlefield; verify cannot sacrifice itself or <3 others.
  - `Annie Flash, the Veteran` (`47afd3690674`, `4a287ff41879`, `a6aa7af86257`, `b74b38a5db17`, `e159e10bef96`): enters-if-cast triggers from any zone (not cheat-into-play); X=0 for graveyard MV; returning an Aura chooses legal host bypassing hexproof but respecting protection and stays in graveyard if no legal host; `BecomesTapped` exiles top 2 playable `ThisTurn` with normal land/spell timing.
  - `Archmage's Newt` (15 rulings incl. `5b236d0cf32b`, `ce484b57cbbd`, `e06d1ae5edda`, `f1c2ede49ae2`): combat damage to player grants flashback `OwnManaCost` vs `{0}` when `SourceSaddled` (checked via LKI if Newt dies in combat!); card with no mana cost cannot be cast with `OwnManaCost` but CAN be cast with `{0}` when saddled; X-spell cast with `OwnManaCost` picks X while flashback `{0}` forces X=0; multiple flashback costs choose either; spell always exiled on leaving stack.
  - `Bonny Pall, Clearcutter` (`ac69a7dd9c58`, `c47fb5a1e8c8`): Beau's `*/*` updates dynamically as land count changes; `Whenever you attack` (`Attacks { subject: Matching(your creature), per: Batch }`) draws then optional `SelectCards` from `Union([Zone(Hand), Zone(Graveyard)])` land onto battlefield without consuming land play for turn; verify viewer privacy across mixed hand+graveyard selection.
  - `Bounding Felidar` (`299a1434d5a2` + 6 Saddle rulings): attacks while saddled puts +1/+1 counter on each other creature you control and gains 1 life per other creature you control EVEN when a counter-prevention effect prevents counters on one or more creatures.
  - `Breeches, the Blastmaker` (8 rulings incl. `4d5ef7380fad`, `14bfa148ad11`, `208bab6182bf`, `af09ab949dd8`, `b43aabaf8341`, `b82e19f5458c`, `c412758eda59`, `e8311f6d702d`): 2nd spell each turn (counts spells cast before Breeches entered); optional artifact sacrifice (declining skips flip & both reflexive triggers); `FlipCoins(1)` -> `If(WonFlip, then: [WhenYouDo(CopySpell(Triggering, MayChooseNew))], otherwise: [WhenYouDo(DealDamage(Target(any), Property(Triggering, ManaValue)))])`; no target needed when Breeches initially triggers; win copies X/modes/additional-costs without casting; lose targets any target on reflexive trigger and reads departed spell MV via LKI.
  - `Bruse Tarl, Roving Rancher` (`52bd47f2be2d`, `7e1daf1d8b17`, `d13fb35fcdb0`): Oxen have double strike (removing Bruse after first-strike damage stops regular combat damage!); enters/attacks exiles top card -> if land creates `token.ox_2_2_w` (does NOT allow playing the land), else grants cast permission `ThroughYourNextTurn` following normal timing & costs.
  - `Claim Jumper` (`bad138352f46`, `f3d4cb445011`): intervening-if opponent controls more lands than you; `ChooseOne` two-branch composition over optional search #1 -> conditional optional search #2 -> single `ShuffleLibrary` only if at least one search occurred (including fail-to-find!), with NO shuffle between searches.
  - `Colossal Rattlewurm` (`c59552214024`): `StaticAbility::FlashIf(control a Desert)` checked at cast start before mana abilities (sacrificing the only Desert for mana during cast still succeeds!); graveyard `{1}{G}, ExileSelf` searches Desert tapped + shuffles.
  - `Congregation Gryff` (`f5b76af77fcc` + 6 Saddle rulings): attacks while saddled gets `+X/+X` where X = Mounts you control read at resolution.
- **Focused Cargo filters:**
  - `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog`
  - `cargo test -p managym-cards --test n_r otj::` (filtered to slice-2 test names)

### `slice-3-becomes-plotted` — DONE (committed; 2 witnesses; per-ruling witnesses deferred to slice 5)

- **Engine edits:** `managym/state/src/ability.rs`, `managym/src/flow/{event,cast_permission,triggers,functioning_abilities}.rs`, `managym/src/agent/{ability_description,record_vocabulary}.rs`, `managym/cards/tests/cards/observability.rs` (plus any exhaustive `TriggerCondition` matches in `compiler/`, `conformance/`, `interchangeable.rs`).
- **Cards (`managym/cards/data/otj.json`):** `otj.aloe_alchemist` (5 Plot rulings + dedicated `BecomesPlotted` trigger witnesses).
- **Focused Cargo filters:**
  - `cargo test -p managym-cards --test observability --test catalog`
  - `cargo test -p managym-cards --test n_r otj::aloe_alchemist`
  - `cargo test -p managym-engine --lib trigger`

### `slice-4-saddle-history` — Saddle turn history + Calamity, Galloping Inferno

- **Pass 4a DONE (7aec57988):** engine core (`TurnState.saddled_this_turn`, `record_saddle`, `saddled_by`, `saddled_mounts`, `HistoryMask::SADDLED`=25, `PredicateDomain::SADDLED`, `FastLeaf::Saddled`/`saddled_source_this_turn`, layers, interchangeable, hash omit-default, ability_description) + `otj.calamity_galloping_inferno` + 2 witness tests (`otj::calamity`, pass). Catalog `migrated_delayed_triggers` list updated.
- **Pass 4b TODO (projections, mirror `crewed_vehicles`):** `agent/observation{,/permanent}.rs` + `observation_json.rs` (`saddled_mounts: Vec<i32>`, omit-empty), `experience.rs`/`experience.py`/`experience_projection.py`/`protocol/experience-v1.schema.json`, `python/bindings.rs` + `__init__.pyi` + `tests/public_api.json` (`scripts/public_api.py record`), `policy_input/{mod.rs:1294,coverage.rs:625,words.rs:36,tests.rs}` (`AnswerLabel::Saddled`, gated on `HistoryMask::SADDLED`; both `card_frames` layouts), `manabot/semantic/text_observation.py` + tests, `academy/ui/src/lib/types.ts`(+`badges.ts`). Also `agent/heuristic/impact.rs:1191` match arm, `conformance/coverage*` if the compiler complains. Then run the focused filters below; `cargo test -p managym-cards --test catalog --test observability` not yet rerun after 4a. Calamity ruling witnesses (legendary/flicker/countered-saddle/LKI after Calamity leaves) still to add in slice 5 ledger.

- **Engine & consumer edits:**
  - `managym/state/src/{predicate.rs,predicate/wire.rs}` (`saddled_source_this_turn`, `FastLeaf::Saddled`, `PredicateDomain::SADDLED`)
  - `managym/src/flow/{turn,game,decision,history_reads,layers,interchangeable}.rs`, `managym/src/compiler/{deps,facts}.rs`, `managym/src/state/hash.rs`
  - `managym/src/agent/{ability_description,observation,observation/permanent,observation_json,record_vocabulary}.rs`
  - `managym/src/policy_input/{mod,coverage,words,tests}.rs` (both `card_frames` layouts)
  - `managym/src/experience.rs`, `managym/experience.py`, `managym/experience_projection.py`, `protocol/experience-v1.schema.json`
  - `managym/src/python/bindings.rs`, `managym/__init__.pyi`, `tests/public_api.json` (`scripts/public_api.py record`)
  - `manabot/semantic/text_observation.py`, `tests/semantic/test_text_observation.py`
  - `academy/ui/src/lib/types.ts` (and `badges.ts` if symmetric with `crewed_vehicles`)
- **Cards (`managym/cards/data/otj.json`):** `otj.calamity_galloping_inferno` (14 WotC rulings + all saddle-history/CR 400.7/CR 702.171c scenarios).
- **Focused Cargo & Python filters:**
  - `cargo test -p managym-cards --test n_r otj::calamity`
  - `cargo test -p managym-engine --lib policy_input::`
  - `cargo test -p managym-cards --test observability --test catalog`
  - `uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field or saddled" -q`
  - `uv run python scripts/public_api.py check`

### `slice-5-combat-taxes` — `AttackTax.include_planeswalkers` + `StaticAbility::BlockTax` + Archangel of Tithes + Handoff

- **Engine edits:**
  - `managym/state/src/card.rs` (`AttackTax.include_planeswalkers`, `StaticAbility::BlockTax { cost, condition }`)
  - `managym/src/flow/{combat,combat_actions,block_requirements,tick,game,statics/board_features,functioning_abilities,layers,mana/profile,interchangeable,decision_group/combat}.rs`
  - `managym/src/state/hash.rs` (`CanonicalCombat.block_tax_charged` omit-default)
  - `managym/src/agent/{ability_description/static_ability,record_vocabulary}.rs`, `managym/cards/tests/cards/observability.rs`
- **Cards (`managym/cards/data/ori.json`):** `ori.archangel_of_tithes` (first paper printing `ori #4`, id `1af50bf1-c51e-4592-86bf-4197ec85a45d`; reprinted in `otj #2`; 1 WotC ruling `ee51f5021031` + all attack/planeswalker/block/Menace/affordability/grouped-decision tests in `managym/cards/tests/cards/ori.rs`).
- **Rulings ledger (`managym/tests/fixtures/oracle_rulings/{otj,ori}.jsonl` & `otj.none.txt`):**
  - 112 WotC rulings total across 24 cards (72 shared hashes + 40 new hashes; all `tested` with genuine witnesses) + 4 zero-ruling cards in `otj.none.txt` (`otj.akul_the_unrepentant`, `otj.ambush_gigapede`, `otj.ankle_biter`, `otj.daring_thunder_thief`).
- **Focused Cargo filters:**
  - `cargo test -p managym-cards --test n_r ori::archangel_of_tithes`
  - `cargo test -p managym-engine --lib block_requirements`
- **Final handoff checks (run on final slice under mandatory locks for native steps):**
  1. `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
  2. `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`
  3. Rebuild extension: `uv run python scripts/build_managym_extension.py`
  4. Refresh printings & Scryfall snapshot:
     - `uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
     - `uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  5. Rust handoff suite (bounded with `perl -e 'alarm 290; exec @ARGV' --` after locks):
     - `(cd managym && cargo test -p managym --test conformance_tests)`
     - `(cd managym && cargo test -p managym-cards --lib printings::)`
     - `(cd managym && cargo test -p managym-cards --test catalog)`
     - `(cd managym && cargo test -p managym-cards --test observability)`
     - `(cd managym && cargo test -p managym-cards --test n_r otj:: ori::archangel_of_tithes)`
     - `(cd managym && cargo test -p managym --test rules_tests oracle_rulings)`
     - `(cd managym && cargo test -p managym --test rules_tests mechanic_rulings -- --nocapture)`
     - `(cd managym && cargo test -p managym --test rules_tests cr_citations)`
     - `(cd managym && cargo test -p managym-engine --lib state_edit)`
  6. Python handoff suite:
     - `uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
     - `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
     - `uv run --no-project python scripts/rulings_census.py --set otj --set ori`
     - `uv run --no-project python scripts/judge_qa_census.py check`
     - `uv run python scripts/public_api.py check`
     - `uv run --extra dev pytest tests/test_public_api_contract.py tests/academy/test_academy_drift_gates.py -q`
     - `uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
     - `uv run --extra dev pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`
  7. Bounded seeded QA & perf checks (see `## Stress shapes` below).

## Stress shapes

Boards from this cohort for `card-perf` to exercise and compare against `6424518b9`:

| Card(s) | Step | Growth axis | What could regress |
| --- | --- | --- | --- |
| `Calamity, Galloping Inferno` | Declare Attackers (`attacks while saddled`) & End step | `N` nonlegendary creatures tapped to saddle Calamity (`saddled_this_turn` pairs, `ChooseObject` domain × 2, delayed sacrifice triggers, `PolicyInput` `AnswerLabel::Saddled` edges) | `saddled_this_turn` scan per permanent in observation/policy projection; copy-token ETB bursts |
| `Archangel of Tithes` | Declare Attackers & Declare Blockers | `B` blockers × `M` Menace attackers under `BlockTax` budget `k` (`max_extra_blockers`), `P` controlled planeswalkers under `AttackTax`, `T` stacked tax sources | `block_requirements.rs` solver branching under `max_extra_blockers`; `attack_completion` fork fan-out with planeswalkers |
| `Akul the Unrepentant` | Main-phase priority & ability activation | `N` other creatures on battlefield (`Sacrifice 3 other creatures`) + `H` creature cards in hand | Payment solver enumeration across 3-of-`N` sacrifice subsets (interchangeable collapse) |
| `Bounding Felidar` + `Cactusfolk Sureshot` | Beginning of Combat & Declare Attackers | `N` creatures with power ≥ 4 controlled by active player | Batch `PutCounters` + per-creature layer-6 keyword records |
| `Breeches, the Blastmaker` | Second spell cast trigger & reflexive resolution | `A` artifacts on battlefield × `T` retargetable targets on copied modal/multi-target spell | Optional sacrifice + `CopySpell` retargeting offer enumeration |
| `Claim Jumper` | ETB resolution | `L` Plains in library across two sequential searches without intervening shuffle | Hidden-zone sampling / possible-world resampling across consecutive search selections |
| `Bonny Pall, Clearcutter` | Attack trigger & layer recomputation | `H` lands in hand + `G` lands in graveyard (mixed private+public `Union` selection) + Beau `*/*` CDA across land-count changes | Layer cache invalidation on land entries; mixed-zone selection privacy/sampling |

- **Pass 4b DONE:** saddled_mounts projected through observation, observation_json, experience (+py, projection, schema regenerated), bindings/pyi/public_api, policy_input (`AnswerLabel::Saddled`, `HistoryMask::SADDLED`, test `input_projects_saddled_mounts_when_the_roster_reads_it`), text_observation, Academy types.ts, impact.rs, observability table. Passing: policy_input::, catalog, observability, n_r otj:: (289), experience_protocol_tests, public_api check, text_observation/experience pytest. Next: slice 5 (Archangel of Tithes combat taxes + ledger + handoff).
- **Pass 5a DONE (commit above):** AttackTax.include_planeswalkers, StaticAbility::BlockTax (+ BoardFeature, CombatState.block_tax_charged, solver budget filter in block_requirements.rs, charge_block_tax in tick.rs, decision_group outcome), Archangel of Tithes + 5 witnesses (ori::archangel_of_tithes). Passing: n_r ori::archangel, catalog, observability, block_requirements lib, existing attack_tax tests. Remaining for pass 5b: Menace+block-tax and grouped-decision witnesses (not yet written), Oracle rulings ledger (24 OTJ cards, Calamity witnesses), refresh printings, final handoff checks incl. coverage.py --batch. BlockTax PolicyInput/text/Academy projection uses existing PaymentProgress surface (untested).
- **Pass 5b-i DONE (cb24e89c8):** extension rebuilt, printings + scryfall fixtures refreshed. `rulings_census --set otj --set ori --dump-missing` stubs saved in `.lf/scratch/stubs.jsonl` (112; 58 prefilled `tested` with existing tests, 54 rows / 46 unique hashes still lack status). Calamity scryfall_id confirmed by refresh (no diff failures).
- **Pass 5b-ii TODO (ledger):** write witnesses (new tests in `managym/cards/tests/cards/{otj,ori}.rs`) for the unfilled hashes — list via `python3` filter on stubs.jsonl `'status' not in d`. Groups: plot same-turn (74ad35; check `outcaster_trailblazer_plots_then_casts_free_on_a_later_turn` may already witness), Annie Flash (47afd3, a6aa7a aura, b74b38 exile-play timing), Archmage's Newt flashback (8 generic flashback rulings), Calamity (2908af,2fa795,509fb3,81e328,8acf63,d72a44,fdbf92 + flicker/countered saddle/leaves-before-resolve), Breeches (208bab,4d5ef7,af09ab,b43aab,c41275), Cactarantula x4, Bruse Tarl x3, Bristlepack x2, Claim Jumper x2, Boneyard x2, Bonny x2, singles (armadillo, baron, outcaster c74f8e, hustler, felidar, sureshot, crab, rattlewurm, gryff, archangel ee51f5 -> `ori::archangel_of_tithes` tests). Then write rows into `oracle_rulings/{otj,ori}.jsonl` (+ `otj.none.txt` 4 zero-ruling cards), also pass-5b Menace+block-tax and grouped DeclareBlockers witnesses, then handoff checks 1-7.
- **Pass 5b-ii step 1 (partial):** witnesses added in `otj.rs` (passing): `cactarantula_discount_does_not_stack_with_several_deserts` (73f45a), `cactusfolk_sureshot_ignores_creatures_that_arrive_after_it_resolves` (e23cb1), `claim_jumper_does_nothing_without_an_opponent_ahead_on_lands` (f3d4cb). Build: `cargo test -p managym-cards --test n_r --no-run` first, then filters after `--` (multiple filters go after `--`). Note: Abraded Bluffs taps for mana in `castable_with_pool`. Still unwitnessed: all other hashes in stubs.jsonl w/o `status`; no ledger rows written yet.
- **Pass 5b-ii step 2 DONE:** witnesses added (passing): `bristlepack_sentry_attacks_when_it_pumps_itself_to_power_four` (f7e2cb), `canyon_crab_does_not_loot_after_a_spell_cast_from_hand` (78f649). Map `bonny_pall_makes_beau_sized_by_lands` → ac69a7 and `boneyard_desecrator_makes_a_treasure_only_for_an_outlaw` → dfb7c2 when writing ledger rows. ~38 hashes still unwitnessed (see stubs.jsonl entries without `status`, minus those). Then ledger rows, Menace+block-tax witnesses, otj.none.txt, handoff checks.
- **Pass 11 (bookkeeping only):** stubs.jsonl now marks ac69a7, dfb7c2, ee51f5 (archangel_of_tithes_excuses_a_creature_that_must_attack) and 74ad35 (outcaster_trailblazer_plots_then_casts_free_on_a_later_turn) as tested — verify the plot test truly covers same-turn rejection before writing the row. ~34 hashes still unwitnessed. Next pass: write witnesses in otj.rs (Annie Flash x3, Newt flashback x8, Calamity x7, Breeches x5, Bruse Tarl x3, Cactarantula x3, singles), one `--no-run` build, then rows + census + handoff.
- **Pass 12:** committed witnesses for armadillo (4b9122) and Bruse Tarl (7e1daf); stubs.jsonl now marks 7 more hashes tested. Remaining unwitnessed rows listed via `'status' not in d` on stubs.jsonl (~29 rows). Ledger rows, Menace+block-tax tests, handoff checks all still TODO.
- **Pass 13:** committed Newt (5 tests), Calamity (6 tests; `calamity_copies_a_token_saddler_as_that_token` is `#[ignore = "2908af: ..."]` — Ox-token saddler yields no copy, real divergence to route to `code`), Annie Flash x3, Bruse Tarl x2; stubs.jsonl updated (17 hashes). Unwitnessed left: Newt ce484b (multi-flashback, Sorceress's Schemes), Calamity 81e328 (attack target choice), Breeches 208bab/4d5ef7/af09ab/b43aab/c41275 (coin: use `game_mut().reseed(seed)` + `GameEvent::CoinFlipped`, see phpr.rs), Cactarantula 0fad07/3aa85c/6ec76c, Claim Jumper bad138, Boneyard e9c890, Bonny c47fb5, Bristlepack 23c659, Baron 0d314d, Gryff f5b76a, Felidar 299a14, Rattlewurm c59552, Hustler 073276, Beastbond c74f8e. Annie Flash's trigger is ETB-if-cast (Annie is on the battlefield, a legal Aura host). Then Menace+block-tax tests, ledger rows, otj.none.txt, handoff.

- **Pass 14 DONE:** Breeches witnesses (otj::breeches_copies_the_second_spell_on_a_won_flip_and_burns_on_a_lost_one -> 4d5ef7/208bab; breeches_copy_may_choose_a_new_target -> b43aab; breeches_declining_the_sacrifice_skips_the_flip_and_counts_earlier_spells -> c41275/af09ab) and cactarantula_draws_before_the_opposing_spell_resolves (6ec76c). Note: GameEvent::SpellCopied is NOT emitted for Breeches copies (life totals prove the copy) — possible code finding. Remaining unfilled hashes: Newt ce484b, Calamity 81e328, Cactarantula 0fad07 (double-target; no witness card -> likely out-of-scope/needs) and 3aa85c (informational -> out-of-scope), singles: Claim Jumper bad138 (repeat loop), Boneyard e9c890 (outlaw spell vs permanent), Bonny c47fb5 (no land drop used), Bristlepack 23c659, Baron 0d314d, Gryff f5b76a, Felidar 299a14, Rattlewurm c59552, Hustler 073276, Beastbond c74f8e. Then ori.rs Menace+block-tax/grouped witnesses, jsonl rows, none.txt, census, handoff.

- **Pass 15 (bookkeeping):** stubs.jsonl now marks Breeches x5 + Cactarantula 6ec76c tested, 3aa85c out-of-scope (informational). Unfilled (14): ce484b Newt, 81e328 Calamity, 0fad07 Cactarantula (no witness card -> `needs`), bad138 Claim Jumper, e9c890 Boneyard, c47fb5 Bonny, 23c659 Bristlepack, 0d314d Baron, f5b76a Gryff, 299a14 Felidar, c59552 Rattlewurm, 073276 Hustler, c74f8e Beastbond. Rename/strengthen `cactarantula_draws_before_the_opposing_spell_resolves` (only asserts the draw). Route to code: SpellCopied not emitted for Breeches copies; 2908af Calamity token-saddler copy. Still TODO: those witnesses (otj.rs, pattern: see `beastbond_outcaster_*`, `bounding_felidar_*` for fixtures), ori.rs Menace+block-tax witnesses, jsonl rows + otj.none.txt, census, handoff.

- **Pass 16:** added beastbond_outcaster_draws_nothing_if_the_power_four_creature_leaves_first (c74f8e) and congregation_gryff_counts_mounts_when_the_trigger_resolves (f5b76a); both pass; stubs.jsonl updated. Still unwitnessed (11): Newt ce484b, Calamity 81e328, Cactarantula 0fad07, Claim Jumper bad138, Boneyard e9c890, Bonny c47fb5, Bristlepack 23c659, Baron 0d314d, Felidar 299a14, Rattlewurm c59552, Hustler 073276. Fixture notes: move a creature away mid-trigger with `move_card(card_of(..), Graveyard)` between `resolve_top` and `settle`. Hustler needs an illegal-opponent fixture (hexproof/shroud grant); Rattlewurm needs sacrificing a Desert for mana mid-cast; Felidar needs a counter-prevention source. Still TODO: cactarantula 6ec76c rename, ori.rs Menace+block-tax witnesses, jsonl rows + otj.none.txt, census, handoff.

- **Pass 17:** ledger rows written (otj +111, ori +1, otj.none.txt +4), census clean (0 missing); `oracle_rulings` rules test passes; coverage.py --batch passes with no problems; cactarantula test renamed (`..._when_an_opposing_spell_targets_it`); Archangel Menace+block-tax witness added. 11 hashes (Newt ce484b, Calamity 81e328, Cactarantula 0fad07, Claim Jumper bad138, Boneyard e9c890, Bonny c47fb5, Bristlepack 23c659, Baron 0d314d, Felidar 299a14, Rattlewurm c59552, Hustler 073276) recorded as `needs: [witness-test-fixture]` (not engine gaps; missing fixtures). Deferred: grouped DeclareBlockers witness, clippy, Python/Rust handoff suites beyond oracle_rulings. Route to `code`: SpellCopied not emitted for Breeches copies; 2908af Calamity Ox-token saddler (ignored test).

## Pass log (tail)
- Pass 28 (63c00e798): Calamity witnesses done — flicker (CR 400.7), Stifled Saddle still records + clears next turn (CR 702.171c), snapshot-restore parity (digest + `saddled_mounts`; PolicyInput saddled edges already in `src/policy_input/tests.rs`). 16 calamity tests pass in `n_r`. `saddle_with` split into `pay_saddle` + settle. **Next: pass 29 = full handoff checks (steps 1–7 of slice-5 list above); no witness work left.**
- Pass 29: handoff checks 1-6 all green on 63c00e798 (fmt, clippy clean on touched files, extension rebuilt, printings/scryfall refresh no diff once unrelated cn2/eoe churn reverted, Rust suite incl. n_r otj:: 395, state_edit 29, Python suite, coverage.py --batch no problems, census 0 missing). Plan's test_effect_vocabulary.py path no longer exists; other 3 model tests pass. Step 7 stress shapes left to card-perf. Known routes to code: SpellCopied not emitted for Breeches copies; 2908af Calamity Ox-token saddler (ignored test).

## Compress handoff at b747daa1d

Shared the committed payment path for attack and block taxes. Untaxed declarations skip blocker counting. Taxed prefixes count distinct blockers once and test only additional choices. No catalog, printing, fixture, or protocol changes since 63c00e798.

- Focused rustfmt and git diff --check passed. Under both native locks, Archangel of Tithes 11, block requirements and state_edit 39, conformance 6, printings 4, catalog 68, observability 123, rules_tests (oracle_rulings, mechanic_rulings, cr_citations) 6 passed. Corrected local shell filter forwarding before running the grouped and unfiltered targets.
- Rebuilt the checkout extension under the same locks. Scryfall and coverage audit 88, text labels and observed fields 20, input readings 5 passed. Batch report passed with all 28 assigned IDs and no problems.
- Whole-catalog Oracle census (2026-12-29T22:00:34.236+00:00) passed with zero missing rulings, missing zero-ruling cards or stale rows. Across 6,944 cards, 18,344 tested, 1 ignored, 322 needs and 1,034 out of scope. Judge Q&A passed with zero missing or stale ledger rows. Batch dispositions unchanged from the Pass 3 audit.

## Card perf — mini-heart, 2026-12-29

Compared b747daa1d with the synced merge base 045b36905 (also the Workspace base, after e34cb05d3 superseded the original 6424518b9). Built the base from a local Git archive of managym and content. Both used identical package defaults, sccache and both native locks in plan order with the assigned one-job limit. Ran uninstrumented cargo build --release --manifest-path managym/Cargo.toml --example bench_steps --example bench_search and /usr/bin/time -l on each binary separately. Local wall times are descriptive on a contended Mac. Paired Linux timing belongs to Engine Budget.

All non-timing result fields match including per-decision action counts and full BLAKE3 score digests. Steps ran 512 games, 119452 steps, digest 143573614047661880. Search seeds 1/2/3 ran 40 decisions each, 6400/6912/6464 simulations and digests 315857608085864485 / 4742163620004439216 / 17561986124750677614. No caps. The second search pair reversed run order.

Stress command under the same locks, with each row the median of three and setup excluded

```sh
cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- --sizes 4,8,16 --layers actions,step,observe,characteristics,hypothesize otj-block-tax otj-block-free otj-tithes otj-calamity otj-akul otj-felidar otj-breeches otj-jumper otj-bonny
```

The initial Felidar fixture missed resolution. The final run selects the named attacker and waits for the beginning-of-combat trigger. Identical lands collapsed Bonny's choice to four offers, so the final recipe uses distinct lands in both zones. Attack tax keeps six walkers and two sources fixed. Both block boards vary menace attackers and blockers together. The prefix spends all but one paid slot on the tax board. Policy viewer timing requires the optional Python feature and was outside this benchmark build.

| Default workload | Base retired | Branch retired | Change | Base → branch seconds |
| --- | ---: | ---: | ---: | ---: |
| steps | 26,328,591,490 | 26,278,031,922 | -0.192% | 2.907539 → 2.925383 |
| search | 286,094,004,996 | 286,486,893,163 | +0.137% | 36.445 → 38.952 |
| search2 | 286,118,164,180 | 286,333,867,479 | +0.075% | 36.352 → 38.294 |

Stress digest `deca58fa6d6ff74d598d588d33b283e58008028a9ebae4c8480fa8224d157070`. 381 rows.

| Recipe | Checkpoint | Operation (µs except offers) | 4 | 8 | 16 |
| --- | --- | --- | ---: | ---: | ---: |
| otj-calamity | priority | step:activate | 11.67 | 11.12 | 15.83 |
| otj-calamity | saddle | step:choice | 9.04 | 9.96 | 13.83 |
| otj-calamity | resolution | step:resolve | 27.25 | 25.88 | 33.37 |
| otj-calamity | first | step:choice | 33.00 | 32.46 | 40.54 |
| otj-calamity | first | offers | 4 | 8 | 16 |
| otj-calamity | first | observe | 15.29 | 17.00 | 18.67 |
| otj-calamity | second | step:choice | 24.96 | 24.67 | 29.67 |
| otj-calamity | second | offers | 4 | 8 | 16 |
| otj-calamity | end | step:choice | 16.50 | 16.17 | 19.33 |
| otj-calamity | resolution-trigger | step:resolve | 19.38 | 19.42 | 23.96 |
| otj-tithes | attack | step:attack | 19.08 | 19.29 | 21.71 |
| otj-tithes | attack | offers | 8 | 8 | 8 |
| otj-block-tax | block | actions | 3.38 | 7.75 | 22.75 |
| otj-block-tax | block | step:block | 12.08 | 20.25 | 41.04 |
| otj-block-tax | block | offers | 7 | 11 | 19 |
| otj-block-tax | prefix | actions | 2.75 | 5.46 | 14.67 |
| otj-block-tax | prefix | step:block | 21.21 | 26.50 | 41.38 |
| otj-block-tax | prefix | offers | 2 | 4 | 4 |
| otj-block-free | block | actions | 2.88 | 6.96 | 21.83 |
| otj-block-free | block | step:block | 11.42 | 18.21 | 38.54 |
| otj-block-free | block | offers | 7 | 11 | 19 |
| otj-block-free | prefix | actions | 2.62 | 5.04 | 14.58 |
| otj-block-free | prefix | step:block | 10.46 | 16.08 | 31.67 |
| otj-block-free | prefix | offers | 7 | 11 | 19 |
| otj-akul | priority | actions | 4.42 | 5.58 | 8.21 |
| otj-akul | priority | step:activate | 12.96 | 14.42 | 18.67 |
| otj-akul | sacrifice | step:choice | 11.21 | 12.83 | 17.67 |
| otj-akul | sacrifice | offers | 4 | 8 | 16 |
| otj-akul | hand | step:choice | 18.46 | 20.21 | 25.29 |
| otj-akul | hand | offers | 5 | 9 | 17 |
| otj-akul | hand | hypothesize | 648.46 | 970.75 | 1646.12 |
| otj-felidar | priority | step:activate | 10.67 | 11.62 | 14.21 |
| otj-felidar | saddle | step:choice | 8.83 | 10.25 | 13.67 |
| otj-felidar | resolution-trigger | step:resolve | 16.67 | 19.04 | 26.58 |
| otj-felidar | resolution | step:resolve | 21.79 | 25.88 | 35.54 |
| otj-breeches | artifact | step:choice | 23.12 | 25.00 | 29.79 |
| otj-breeches | artifact | offers | 4 | 8 | 16 |
| otj-breeches | retarget | step:choice | 17.75 | 20.46 | 26.75 |
| otj-breeches | retarget | offers | 8 | 12 | 20 |
| otj-jumper | first | step:choice | 29.88 | 29.96 | 29.12 |
| otj-jumper | first | offers | 5 | 9 | 17 |
| otj-jumper | first | hypothesize | 1262.46 | 1342.38 | 1501.29 |
| otj-jumper | second | step:choice | 18.08 | 18.62 | 18.79 |
| otj-jumper | second | offers | 4 | 8 | 16 |
| otj-jumper | second | hypothesize | 1298.67 | 1373.83 | 1476.92 |
| otj-bonny | resolution | step:resolve | 23.58 | 25.42 | 32.50 |
| otj-bonny | land | step:choice | 23.08 | 23.12 | 31.67 |
| otj-bonny | land | offers | 10 | 18 | 34 |
| otj-bonny | land | hypothesize | 708.88 | 934.79 | 1427.17 |

### Route — optimize

Recipes committed in 482063770. No engine edits. Search retired an extra 392,888,167 and 215,703,299 instructions across two matched pairs. Steps improved. The direction repeats but the cause of the small search delta is unproven. Scope engine-measure to branch-only overhead in ordinary search, checking absent-tax declaration calls, empty saddle history in forks and observations, and event dispatch with no plotted card. BoardFeature::BlockTax and empty-history guards already exist. Check those paths by attribution before changing them.

Taxed blocker offers grew 3.38 → 7.75 → 22.75 µs for 7/11/19 options. The corresponding control grew 2.88 → 6.96 → 21.83. With one slot left the taxed prefix still grew 2.75 → 5.46 → 14.67 µs for only 2/4/4 offers. Measure whether block_budget can avoid probing every affordable additional blocker and whether the residual budget can reject unaffordable new menace groups before building the full matching problem. Inspect the repeated Vec::contains in declared_blocker_count on long prefixes. Keep full payable choices, a blocker paying for itself, count each blocker only once, and preserve partially filled groups and decline semantics. No cost was isolated to a CR type. Keep separate attack and block obligations and distinct crew and saddle histories. No compact encoding trade proposed.

The first-offer allocation probe (--allocations --layers actions,step:block,step:resolve before adding the prefix checkpoint) found identical taxed and untaxed action allocations, 41/77/153 calls and 2349/5945/17169 bytes. The shared wide-board matching growth is filed separately as Engine-performance 228b2c, unstarted locally. Linear sync retry failed because the team is claimed by loopflowstudio/manabot instead of manabot-community/manabot. No repository marker changed. Remaining planned boards showed no comparable superlinear signal. Full local rows are in .lf/scratch/full.jsonl and alloc.jsonl.

## Engine measurement at 482063770

Reused the paired release measurements above against 045b36905. The only change since the measured candidate is the bench_states recipe commit. Reparsed the base and candidate logs with .lf/scratch/measure.py and reproduced perf-results.md exactly. On 16 GiB mini-heart the Task and host both specify one Cargo job. Used both locks in the order above. Ran the same uninstrumented candidate binaries again under macOS sample (1 ms interval, up to 10 s, .lf/scratch/{steps,search}.sample). Both profile runs reproduced all non-time fields of the baseline. Their elapsed times are excluded from the comparison.

Top-of-stack samples on the main thread

| Binary | Samples | Largest leaves |
| --- | ---: | --- |
| bench_steps | 2,358 | Observation::permanent_data 183, memmove 128, mi_free 47 |
| bench_search | 7,434 | priority_actions 282, memmove 219, advance_event_batch 182, evaluate_board 163, perform_state_based_batch 112 |

Search spent 25 inclusive samples in block_options_with_declines, one in block_tax. Steps had four in block_options_with_declines. No separate saddle-history or plotted-card hotspot resolved. Sampling cannot separate inlined checks from their callers. The observation projection already skips traversal and allocation on empty saddle history. Neither the shared event path nor memory movement isolates the +0.075% to +0.137% search difference. No ordinary-search slice. Keep the current feature gates, histories and event representation.

### One slice — skip future blocker matching when only one paid slot remains

Ran the locked bench_states command above with `--sizes 8,16,32 --layers actions,step:block otj-block-tax otj-block-free`, then again with `--allocations`. All 30 work records match across wide-timing.jsonl and wide-allocations.jsonl, digest `bd3e1fb28e914bc67c10e1d44b735575f5cf1fc7e90d7d75f97294a3271ffeb3`. An exploratory size 64 reached CastSpell/PassPriority during prefix setup at examples/bench_states/msh.rs:189. Discarded the incomplete run. No size 64 inference.

| Prefix actions | Offers | Median µs | Allocations | Bytes |
| --- | --- | --- | --- | --- |
| Taxed 8 | 4 | 5.21 | 61 | 3,928 |
| Taxed 16 | 4 | 14.50 | 129 | 11,016 |
| Taxed 32 | 4 | 46.58 | 277 | 34,984 |
| Free 8 | 11 | 4.96 | 62 | 4,560 |
| Free 16 | 19 | 14.25 | 130 | 12,416 |
| Free 32 | 35 | 45.21 | 278 | 37,920 |

**Hypothesis.** With one payable blocker left and all started groups complete, every legal choice can finish by declining all later blockers. CR 509.1c excuses blocking requirements under tax. Yet flow/block_requirements.rs::block_options_with_declines builds eligibility vectors for every attacker against every remaining blocker and runs general_best_choices. At 32 the taxed prefix pays almost the full control cost for four choices. The initial offers have identical allocation profiles on both boards (55,745 bytes at 32). Shared matching stays with engine-performance 228b2c. Neither the payment loop nor declared_blocker_count was isolated as a bottleneck.

**Deletion.** Extend the existing direct-offer path for budget == Some(1), no company constraint and no unfinished group. Skip active_remaining, both edge matrices and per-option bounds there. Use current counts and existing eligibility in attacker order, excluding groups whose minimum cannot be met with this blocker. Keep decline last and honor interchangeable suppression. Fall back to the existing solver for partial groups or company restrictions. Leave payment, distinct-blocker counting, skip_trivial and observations intact.

**Focused check.** Compare exact ordered options against the general solver on small boards in debug, retaining existing assertions. Cover an unopened menace pair, a completed group, a forced final partner, can't-block-alone, a limited attacker, suppressed duplicates and a mana creature paying its own tax. Run managym-engine lib block_requirements and managym-cards n_r archangel_of_tithes under the plan locks. Repeat both wide runs, requiring the same work digest, lower prefix bytes and time at 16 and 32, and unchanged free and first-offer behavior. Recheck release steps/search digests and instructions. Drop the fast path if the measured savings do not hold.

- Engine implementation a5c31cc4e complete. Debug block_requirements 10/10 and archangel_of_tithes 12/12, focused rustfmt and diff checks passed. Both wide runs matched all 30 records and bd3e1fb28e914bc67c10e1d44b735575f5cf1fc7e90d7d75f97294a3271ffeb3. At 8/16/32 taxed prefix actions fell to 1.33/1.75/2.96 µs and 656/1040/1808 bytes. First offers and untaxed allocations unchanged. Release steps/search matched all non-time fields, 26,267,868,911 / 286,401,301,859 retired instructions (−0.039% / −0.030% vs pre-slice). Logs last-* in scratch. No further profiled slice.

## Engine performance review at a5c31cc4e

- **What held:**
  - **Semantic & debug-invariant parity:** Checked `managym/src/flow/block_requirements.rs` (`last_paid` / `direct`) line by line against the general solver: `budget == Some(1)` zeros `first`/`each` and clears `required`, `company.is_none()` excludes `CantBlockAlone`, every started group already satisfies `min_blockers`, `blocker_can_block_attacker` enforces `CantBeBlockedByMoreThanOne` and evasion restrictions, and `declined_interchangeable_blocker` matches `blocker_suppressed` because `None` is always legal. Debug builds cross-check `direct()` against `general()` on `<= 8` attackers / `<= 16` remaining blockers. Independently verified `cargo fmt --all -- --check`, `managym-engine --lib block_requirements` (10/10), and `managym-cards --test n_r archangel_of_tithes` (12/12).
  - **Real wide-board speedup with identical work digest (`bd3e1fb28e914bc67c10e1d44b735575f5cf1fc7e90d7d75f97294a3271ffeb3`):** On `otj-block-tax` `prefix` `actions` (8 / 16 / 32), median time dropped `5.21 → 1.33 µs` (−74.4%), `14.50 → 1.75 µs` (−87.9%), `46.58 → 2.96 µs` (−93.7%), and allocations dropped `61→5` (`3,928→656 B`, −83.3%), `129→6` (`11,016→1,040 B`, −90.6%), `277→7` (`34,984→1,808 B`, −94.8%), eliminating the superlinear growth on that taxed prefix.
  - **Default release workloads (`mini-heart`, matching digests & action counts):** `bench_steps` (`143573614047661880`) retired `26,267,868,911` instructions (−0.231% vs base `045b36905`, −0.039% vs pre-slice; independent review re-run reproduced exact digest under host contention). `bench_search` (seeds 1/2/3 BLAKE3 digests `25009031...` / `b02425f5...` / `6e661a44...`) retired `286,401,301,859` instructions (+0.107% vs base, −0.030% vs pre-slice; seed 1/3 medians `0.3145s`/`0.2047s` vs base `0.3146s`/`0.2097s`, with higher total wall time attributable to host contention on `mini-heart`). Paired Linux wall-time verification is deferred to CI `Engine Budget`.
- **What was ruled out / deferred:**
  - **Shared wide-board Menace matching (`otj-block-tax` `block` vs `otj-block-free` `block`):** Identical allocations (`41/77/153/317` allocs, `2,349/5,945/17,169/55,745 B` at 4/8/16/32) and nearly identical times (`77.88` vs `76.50 µs` at 32). Pre-existing global hotspot already filed as `engine-performance` `228b2c`.
  - **`block_budget` probing & `declared_blocker_count`:** Zero extra allocations at size 32 and ~1.4 µs delta vs untaxed control; not worth extra complexity.
  - **`otj-block-tax` `prefix` `step:block`:** Scales linearly O(N) (`28.71 → 41.67 → 76.67 µs`, `53.3 → 101.7 → 195.4 KB` at 8/16/32) because taking the last paid block completes the declaration, auto-pays the tax, and emits block events.
  - **Ordinary search & other OTJ recipes:** CPU samples (`search.sample` 7,434 / `steps.sample` 2,358) show no branch-introduced hotspot (1 sample in `block_tax`, 0 in saddle/plotted paths); remaining OTJ recipes scale linearly (`otj-bonny` 8→16 `priority`/`settled` `actions` bump is a fixture card artifact adding an extra action and mana plan at size 16, not superlinear engine scaling).
- **Decision:** `advance` — optimization verified, no worthwhile branch-scoped headroom remains.
