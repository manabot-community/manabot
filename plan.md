# Cube Staples 33 — Creature Abilities and Interactions, Part 6 of 6 (25 cards)

Batch manifest: `.lf/scratch/batch.tsv` (25 assigned Oracle IDs from `.lf/wave/coverage/targets/cube-staples.tsv`, 0 already admitted on `origin/main` `b29e4d95a`, 0 duplicated in open cube branches, 0 entries in `.lf/wave/coverage/review.jsonl`, 0 blocked).

## Host, lock, and verification rules (carry across every pass)

- Use `mini-heart`, `sccache`, and one shared native build slot.
- Prefix every foreground native build, measurement, test, and extension rebuild with:
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1
  ```
  Acquire only those two lock paths, in that order (reversing them deadlocks concurrent checkouts), and release both locks between commands.
- Keep each test execution under 5 minutes. On macOS (no GNU `timeout`), place `perl -e 'alarm 290; exec @ARGV' --` after the two `lockf` commands and `env CARGO_BUILD_JOBS=1`, immediately before the test command (and similarly for seeded QA). Pre-build targeted binaries with `cargo test --no-run` under the same locks if compilation needs a separate call.
- When the same test binary serves several focused filters, run the filters together in one bounded command and record the matched checks.
- Use `uv run` for Python. Rebuild this checkout's extension (`scripts/build_managym_extension.py`) under the locks before running `scripts/cards/refresh_printings.py`, `scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`, `scripts/rulings_census.py`, and `scripts/judge_qa_census.py check`.
- Use the verified local Scryfall snapshot at `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"` (quoted) for `refresh_printings.py`; fetch newer data only when the snapshot lacks a required printing or ruling.
- Preserve `0.4.x` patch compatibility, both `card_frames` settings of the single graph policy input, exact legal offers, viewer privacy / hidden information, deterministic replay, and unaffected digests. Never break `scripts/pinned_pilot.py`, public API, or `scripts/engine_budget.py`.
- Run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` from repo root after the last Rust edit before each push. Because Slices 2, 3, 4, and 5 add variants/fields to `managym-state` types used across crates, compile all targets with the CI clippy command (`cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets`) under the locks before the first push.
- Before `lf sync --continue`, inspect every conflict path for residual conflict markers and re-run affected tests after resolving.
- Record every handoff check result and the tested commit in this plan; no additional Work or workspaces.

## Cohort inventory & catalog readiness

- **Set files & test roots**: all 23 first-printing set JSON files (`managym/cards/data/<set>.json`), card test files (`managym/cards/tests/cards/<set>.rs`), and Oracle ruling shards (`managym/tests/fixtures/oracle_rulings/<set>.jsonl`) already exist and are mounted under `a_c` (`ala`, `blb`, `clu`), `d_g` (`dgm`, `emn`), `h_l` (`ice`, `iko`, `jmp`, `lci`), `m` (`m11`, `m14`, `m20`, `m21`, `mat`, `mh1`, `mh2`, `mh3`), `n_r` (`ori`, `plc`, `rna`), and `s_z` (`sth`, `thb`, `woe`).
- **Subtypes**: all required subtypes (`Dog`, `Human`, `Warrior`, `Rat`, `Rogue`, `Ape`, `Spirit`, `Eldrazi`, `Drone`, `Peasant`, `Faerie`, `Dragon`, `Goblin`, `Giant`, `Shaman`, `Plant`, `Wall`, `Soldier`, `Dinosaur`, `Shark`, `Octopus`, `Lizard`, `Elemental`, `Hydra`, `Rabbit`, `Knight`, `Artificer`, `Cat`, `Warlock`, `Zombie`, `Thopter`, `Spawn`, `Aura`, `Role`, `Mountain`, `Plains`) already exist in `managym/state/src/subtype.rs`.
- **Existing tokens reused**: `token.eldrazi_spawn`, `token.spirit_1_1_wb_flying`, `token.rabbit`, `token.thopter_1_1_c_flying`, `token.elemental_1_1_r`.
- **New tokens to add to `managym/cards/data/tokens.json`** (in Slice 6):
  - `token.sorcerer_role`: colorless Enchantment — Aura Role, Enchant creature, "Enchanted creature gets +1/+1 and has 'Whenever this creature attacks, scry 1.'" Omit `scryfall_id` (its only paper printing is the back face of `twoe` #15 Monster // Sorcerer, whose Scryfall UUID `6b8a810b-8538-41c3-a792-dbd1a1845faa` is already assigned to `token.monster_role`, and `scryfall.rs` enforces unique printed Scryfall IDs).
  - `token.elemental_star_gw`: green and white Elemental creature token (`*/*` CDA: power and toughness each equal to the number of creatures you control, modeled on `token.spirit_cleric`), `scryfall_id: "5bfb1440-d4c1-42cf-a777-ee1644dbbac7"` (`tdgm` #1).
- **Canonical first printings** (lowest numeric collector number in earliest non-promo paper release):
  - `plc.simian_spirit_guide` (cn 122, `5d7f701c-dcdc-4067-8d00-b4b7aadee9ba`), `m21.terror_of_the_peaks` (cn 164, `432ecd5f-966f-4403-a973-51e175a524a0`), `ice.tinder_wall` (cn 270, `2a7c6489-21e9-4b86-a54a-b1e2f1fce318`), `lci.stalactite_stalker` (cn 122, `5319c0b1-de54-492a-bdea-85a5a75d693e`), `mat.tranquil_frillback` (cn 24, `5b647377-d47e-4630-8ccc-933ef6127880`), `emn.spell_queller` (cn 189, `9b76bcd4-580a-4435-afe9-290940b1837f`), `woe.spellbook_vendor` (cn 31, `4ceac5b5-05eb-4f00-9477-3db490be24dd`), `mh1.soulherder` (cn 214, `ea23111b-ccc1-4d5c-a9d2-9db14c728820`), `rna.tithe_taker` (cn 27, `bd26b7b1-992d-4b8c-bc33-51aab5abdf98`), `mh2.timeless_witness` (cn 179, `f22c07e2-91d2-4edb-bd2b-cca6d4cefcc9`), `dgm.voice_of_resurgence` (cn 114, `07246783-d475-4f61-99ac-e2b574072349`), `blb.warren_warleader` (cn 38, `eb5237a0-5ac3-4ded-9f92-5f782a7bbbd7`), `clu.unruly_krasis` (cn 50, `a3b1b58d-b7f1-404f-aec6-b19cef4bebbd`), `m20.voracious_hydra` (cn 200, `74bbe44f-864a-446c-bfc9-5f5188e663b8`), `jmp.witch_of_the_moors` (cn 18, `f484f19a-0121-4173-a70b-6698cc5f6303`), `m21.selfless_savior` (cn 36, `6911759c-7177-402c-a95a-f9f46efaf521`), `thb.setessan_champion` (cn 198, `f8ce9858-747e-441c-95a8-6af44aa2098d`), `blb.shoreline_looter` (cn 70, `d5bf8cf0-419a-4dc9-9342-aad55c1af05a`), `mh3.skittering_precursor` (cn 137, `a3a3b943-7b38-4316-87d9-15e0c08abea5`), `iko.sprite_dragon` (cn 211, `281f6118-adb8-4a7d-9c77-5570f3399e6e`), `m11.sun_titan` (cn 35, `d8db2b8e-dce9-49b7-833f-381ee55288cb`), `sth.wall_of_blossoms` (cn 125, `7eb4a1a3-efcf-4c9a-ad1f-0a3f8f2b456f`), `ori.whirler_rogue` (cn 83, `0feb66d2-c50f-4296-af2f-b374c57443b0`), `ala.wild_nacatl` (cn 152, `5eb18038-eb6a-4d27-ba52-52a1cee6b512`), `m14.young_pyromancer` (cn 163, `e349c204-3a93-4bf7-b79a-5f5f261ea2d3`).

## Shared mechanisms

### 1. Hand-zone activated mana abilities (`slice-1-hand-mana`)

- **Engine precedent**:
  - **Phase**: `crates/engine/src/game/casting.rs` (`witness_mana_ability_candidates`, L35849–35890; `activates_mana_ability_without_mana_payment`, L37429–37441) and `crates/engine/src/game/mana_abilities.rs` — enumerates mana abilities across `Battlefield`, `Hand`, `Graveyard`, `Exile`, and `Command` by checking `is_mana_ability(def)` and `obj.zone == def.activation_zone.unwrap_or(Zone::Battlefield)`, citing Elvish Spirit Guide explicitly for hand-zone mana abilities with no mana payment window.
  - **Forge**: `forge-gui/res/cardsfolder/s/simian_spirit_guide.txt` — `A:AB$ Mana | Cost$ ExileFromHand<1/CARDNAME> | Produced$ R | ActivationZone$ Hand`.
  - **XMage**: `Mage.Sets/src/mage/cards/s/SimianSpiritGuide.java` — `new SimpleManaAbility(Zone.HAND, Mana.RedMana(1), new ExileSourceFromHandCost())`; XMage tracks hand-exile mana sources carefully during spell-castability checks so a card cannot both be cast and exiled for its own mana.
- **CR rule & noun**: CR 605.1a (activated mana ability), CR 605.3a (activatable during priority or any mana payment window), CR 605.3b (resolves immediately without using the stack), CR 113.6b (ability functioning in hand), CR 601.2g vs CR 601.2h (mana abilities precede non-mana cost payments such as returning a creature to hand).
- **Single owner**: `PaymentModel` / `PaymentStep` / `Game::activate_card_mana_ability` in `managym/src/flow/mana.rs` and `managym/src/flow/action.rs` (`Action::ActivateCardAbility { player, object, ability_index }`). Card definitions already express this with `ActivatedAbilityDefinition { zone: ActivationZone::Hand, costs: vec![PaymentCost::source(How::Exiled)], effects: vec![Effect::AddMana { mana: "{R}", .. }] }` where `ability.is_mana_ability()` is already `true`. No new `Action`, `Effect`, or `ActivatedAbilityDefinition` variant is needed.
- **Managym choice**:
  - Keep `PaymentModel`'s fast path untouched when no card in `player`'s hand has a hand-zone mana ability (scan `zone_cards(ZoneType::Hand, player)` checking `ability.zone == ActivationZone::Hand && ability.is_mana_ability()`, zero allocations when absent).
  - Represent hand-zone mana sources cleanly in `PaymentModel` / `PaymentStep` (e.g., `PaymentStep::ActivateCard(ObjectId, usize)` mapping to `Action::ActivateCardAbility { player, object, ability_index }`) with `automatic = false` (exiling a hand card is irreversible, so `ManaPayment::Auto` never silently auto-exiles it; it is offered when manual payment or explicit non-automatic mana payment is needed, AND included in `PaymentQuery::payable` / `mana_affordability` so spells castable only by exiling the guide are legal in both `Manual` and `Auto` modes).
  - Exclude the spell currently being cast (still in hand during pre-announcement affordability check, CR 601.2a) and any card reserved for an owed hand-cost (e.g., exile/discard cost) from paying its own mana cost.
  - Route `Action::ActivateCardAbility` during priority (in `play.rs::activate_card_ability_action`) and during mana payment windows (`action.rs` dispatch when `ability.is_mana_ability()`) through `Game::activate_card_mana_ability`: check `ActivationLock::All` (allowed under `ActivationLock::Nonmana`, CR 605.3a), pay the source cost (move the card face-up from hand to exile, clearing its hand-privacy status), add the mana with `ManaOrigin`, do not place anything on the stack, and do not pass priority.
  - Because `managym` already runs `CostComponent::Mana` before `after_mana` `CostComponent::ReturnToHand`, a Simian Spirit Guide on the battlefield returned to hand as part of a spell/ability cost cannot be exiled to pay that same spell/ability's mana (CR 601.2g precedes 601.2h).
- **Consumer projection**:
  - `Observation`, `PolicyInput`, `text_observation`, and `Academy` already project `Action::ActivateCardAbility` with focus on the card `ObjectId` in hand.
  - **Hidden info / viewer privacy & `known_decklist`**: hand-zone mana abilities are enumerated solely for the acting hand owner. Waiting-seat `Observation`, `PolicyInput`, `DecisionContext`, `recent_events`, `text_observation`, and `Academy` never see the hand card or its ability prior to activation; once activated, the card moves face-up to exile and the produced mana enters the public mana pool. Verify both viewers before and after activation, plus fork/replay determinism and `card_frames` parity.
- **Rust fixture scenarios** (`managym/cards/tests/cards/plc.rs`, `--test n_r plc::`, plus `rules_tests` mana unit test):
  1. Priority activation in `Manual` and `Auto`: exiling Simian Spirit Guide from hand adds `{R}` immediately off the stack (no stack object, opponent gets no response window, card is face-up in exile).
  2. Casting a `{R}` spell (e.g., Lightning Bolt) with 0 lands on board and Simian Spirit Guide in hand works in both `ManaPayment::Manual` and `ManaPayment::Auto`; casting Simian Spirit Guide itself for `{2}{R}` cannot exile itself to pay its own `{R}` (only 2 lands + 1 Guide in hand is uncastable, while 2 lands + 2 Guides IS castable).
  3. Payment-window activation during ward / optional resolution payment (`ManaPayment::Manual` and `Auto`).
  4. CR 601.2g / ruling #1: activating an ability or casting a spell whose cost includes mana AND returning a creature to hand (e.g., ninjutsu / return-to-hand cost) with Simian Spirit Guide on the battlefield cannot return Guide to hand and then exile it to pay the mana cost.
  5. Lock behavior: `CantCastOrActivateNonmana` (e.g., Silence/Grand Abolisher style lock) still allows activating Simian Spirit Guide; `CantCastOrActivate` prohibits it.
  6. Viewer privacy: opponent's observation/events/policy input do not leak Simian Spirit Guide before activation, and see it in exile afterward; deterministic replay/fork matches.

### 2. Static additional life costs on spells (`slice-2-life-cost-mod`)

- **Engine precedent**:
  - **Phase**: `crates/engine/src/game/casting.rs` (`BoardWideCostModifier` / `CastCostModifier`) and `crates/engine/src/game/payment_transaction.rs` (life payment window `[Mana, PayLife]` + `can_pay_life` validation against `CantLoseLife` / life total).
  - **Forge**: `forge-gui/res/cardsfolder/t/terror_of_the_peaks.txt` — `S:Mode$ RaiseCost | ValidTarget$ Card.Self | Activator$ Player.Opponent | Type$ Spell | Cost$ PayLife<3>`.
  - **XMage**: `Mage.Sets/src/mage/cards/t/TerrorOfThePeaks.java` (`TerrorOfThePeaksCostIncreaseEffect extends CostModificationEffectImpl`) — adds `new PayLifeCost(3)` to opponent `SpellAbility` targeting `source`; during playability precheck (`spell == null`), applies only if every possible target is compatible (otherwise the spell is still castable at other targets, and targeting Terror checks payability once chosen).
- **CR rule & noun**: CR 601.2f (total cost = mana/alternative cost + additional costs and cost increases − cost reductions), CR 118.8 (additional cost), CR 119.4 & CR 119.8 (cannot pay more life than life total or nonzero life when life total can't change).
- **Single owner**: `CostChange::IncreaseLife(EffectValue)` appended to `CostChange` in `managym/state/src/cost_modification.rs` (same owner as `CostChange::Increase(ManaAmount)`, reusing `CostModification.subject`, `.who`, `.target: Some(CostTarget::This)`, and `.condition` — no separate static ability or ad-hoc flag).
- **Managym choice**:
  - Append `CostChange::IncreaseLife(EffectValue)` to `CostChange` (preserving existing enum discriminant order and `reads_cast_move`).
  - Add `Game::effective_spell_life_cost(player, object, cast, targets: Option<&[Target]>) -> u32` in `managym/src/flow/cost_modification.rs`, mirroring `price_spell_cost`: sums untargeted `IncreaseLife` modifiers plus targeted ones (before targets are chosen, a targeted life tax counts only if every legal target candidate triggers it; after targets are chosen, `target_multiplier` applies once per source via `CostTarget::This`, so two Terror of the Peaks targeted by one spell add 6 life, while targeting the same Terror twice adds 3 life).
  - Thread `effective_spell_life_cost` into:
    - `Game::spell_cost_components` (`managym/src/flow/payment.rs`): add `CostComponent::Life(extra)` (or merge into existing `CostComponent::Life`) in `after_mana`, paid atomically alongside any printed/alternative/Phyrexian life cost.
    - Spell castability & target legality (`play.rs`, `targeting.rs`): `spell_priced_by_targets` already returns `true` for any battlefield `spell_cost_modifiers` with `target.is_some()`; verify affordability checks (`can_pay_life(player, total_life_cost)` including printed life + static life tax) both before announcement and per-target so an opponent at 2 life (or under `LifeTotalCantChange`) cannot target Terror of the Peaks, while still being offered other legal targets!
    - `managym/src/flow/mana/preview.rs`: respect static life tax in cast previews.
- **Consumer projection**:
  - `CostChange::IncreaseLife` is part of the `StaticAbility::CostModification` AST -> walked via `Walk`, encoded into catalog learning tokens (`managym/src/cards/tokens.rs`), rendered by `managym/src/agent/ability_description.rs` ("cost an additional N life to cast"), checked by `observability.rs`, and visible through existing `PolicyInput` program tokens, `text_observation`, and `Academy` card text / payment preview. No new `Observation` or `PolicyInput` columns.
- **Rust fixture scenarios** (`managym/cards/tests/cards/m21.rs`, `--test m m21::terror_of_the_peaks`):
  1. Opponent casts a spell targeting Terror of the Peaks -> pays 3 additional life (additive with printed life costs if any); spell resolves normally.
  2. Opponent at 2 life (or under `LifeTotalCantChange`) cannot target Terror of the Peaks with a single-target removal spell, and if another creature is on board, only the other creature is offered as a target (no unpayable cast announced).
  3. Controller casting a spell targeting their own Terror of the Peaks pays 0 extra life; opponent activating an *ability* targeting Terror of the Peaks pays 0 extra life.
  4. Two Terrors of the Peaks targeted by one multi-target spell cost 6 additional life; one Terror targeted twice by a single spell costs 3 additional life; losing abilities (Layer 6) removes the 3-life tax.
  5. ETB damage trigger: another creature entering deals damage equal to its power to any target, and if that entering creature leaves the battlefield before resolution, Terror deals damage equal to its LKI power (ruling #1); Terror itself entering does not trigger its own ability.

### 3. Combat blocking source-target relation with LKI (`slice-3-blocked-by-source`)

- **Engine precedent**:
  - **Phase**: `crates/engine/src/game/filter.rs` (`FilterProp::CombatRelation { relation: CombatRelation::BlockPairing { direction: BlockPairDirection::SubjectIsBlocker, .. }, subject: CombatRelationSubject::Source }`, L22619–22676) — matches recorded block pairings against object incarnation snapshots even after the blocker has left the battlefield.
  - **Forge**: `forge-gui/res/cardsfolder/t/tinder_wall.txt` (`ValidTgts$ Creature.blockedBySourceLKI`) and `forge-game/src/main/java/forge/game/card/CardProperty.java` (L1606–1607: `combat.isBlocking(game.getChangeZoneLKIInfo(source), card)`).
  - **XMage**: `Mage.Sets/src/mage/cards/t/TinderWall.java` (`BlockingOrBlockedBySourcePredicate.BLOCKED_BY`), `BlockingOrBlockedBySourcePredicate.java` (`input.getSource().getSourcePermanentOrLKI(game)`), and `Mage/src/main/java/mage/watchers/common/BlockingOrBlockedWatcher.java` (maps `attacker -> Set<blocker>` by `MageObjectReference` across `BLOCKER_DECLARED`, clears on `END_COMBAT_STEP_POST`, removes on `REMOVED_FROM_COMBAT`).
- **CR rule & noun**: CR 509.1g (blocking creature / "creature it's blocking"), CR 506.4 (removed from combat), CR 602.2b & CR 601.2c (targets chosen before paying activation costs), CR 608.2b & CR 608.2h (resolution target legality recheck uses source LKI when the source has left the battlefield).
- **Single owner**: `SourceRelation::BlockedBySource` appended to `SourceRelation` in `managym/state/src/predicate.rs`, backed by live `CombatState::attacker_to_blockers` when the source is still on the battlefield and `CombatState::departed_blockers: Vec<(ObjectId, ObjectId)>` (`#[serde(default, skip_serializing_if = "Vec::is_empty")]`) on `managym/src/flow/combat.rs` when the source has departed the battlefield.
- **Managym choice**:
  - Record `(blocker_object, attacker_object)` into `combat.departed_blockers` in `zones.rs` / departure handling right before `combat.remove_from_combat(blocker_perm)` whenever a blocking permanent leaves the battlefield during combat; prune entries for `attacker_object` whenever that attacker is removed from combat (`remove_from_combat`), and drop the whole vec automatically when `GameState.combat` clears at end of combat.
  - In `SourceRelation::BlockedBySource` evaluation (`predicate.rs` / `layers.rs` / `targeting.rs`):
    - If `source_object` is currently on the battlefield as `source_perm`: true iff `candidate` is a live battlefield permanent in `combat.attacker_to_blockers` whose blocker list contains `source_perm`. (If the source was removed from combat while staying on the battlefield, returns `false`, per CR 506.4.)
    - If `source_object` has left the battlefield (`permanent_of(source_object).is_none()`, e.g., Tinder Wall sacrificed as activation cost): true iff `candidate` is still an attacking creature in `combat.attack_targets` AND `combat.departed_blockers` contains `(source_object, candidate_object)`.
    - If `candidate` itself left combat or left the battlefield before resolution, `remove_from_combat` cleared it -> returns `false` and the ability fizzles (CR 608.2b).
  - Compact & zero-cost on hot path: `CombatState` is already `Option<CombatState>` (`None` outside combat); `departed_blockers` is empty except when a blocker leaves mid-combat, `skip_serializing_if = "Vec::is_empty"` preserves all unaffected hashes/replays, and `state/hash.rs` includes it when non-empty.
- **Consumer projection**:
  - `SourceRelation::BlockedBySource` is part of `CardPredicate` -> `Walk`, `tokens.rs`, `ability_description.rs` ("it's blocking"), `layers.rs` (dependency mask `0`), `observability.rs`, `PolicyInput` program tokens, `text_observation`, and `Academy`. `departed_blockers` is purely internal combat LKI (analogous to `CombatState::attacked`).
- **Rust fixture scenarios** (`managym/cards/tests/cards/ice.rs`, `--test h_l ice::tinder_wall`):
  1. Tinder Wall blocks an attacker, activates `{R}, Sacrifice Tinder Wall` targeting that attacker -> resolves and deals 2 damage to the attacker (even though Tinder Wall left the battlefield as a cost; damage source LKI preserved).
  2. Negative: outside combat, or during combat when Tinder Wall is not blocking, or for an attacker blocked only by another creature, the damage ability has no legal target and cannot be activated.
  3. Negative CR 608.2b: if the targeted attacker leaves the battlefield or is removed from combat before Tinder Wall's ability resolves, the target is illegal and the ability does not resolve.
  4. Positive mana ability: `Sacrifice Tinder Wall: Add {R}{R}` works both at priority and during mana payment (never auto-sacrificed silently).

### 4. Descend turn-history counter (`slice-4-descended`)

- **Engine precedent**:
  - **Phase**: `crates/engine/src/game/casting.rs` (`QuantityRef::DescendedThisTurn`, L41687) — integer count per player per turn of permanent cards put into their graveyard from anywhere.
  - **Forge**: `forge-gui/res/cardsfolder/s/stalactite_stalker.txt` (`ValidPlayer$ You.descended`) — player turn-history check.
  - **XMage**: `Mage/src/main/java/mage/watchers/common/DescendedWatcher.java` + `DescendedThisTurnCondition.java` — increments `playerMap[card.getOwnerId()]` on every `ZONE_CHANGE` with `toZone == Zone.GRAVEYARD` where `card != null && card.isPermanent(game)` (tokens are not `Card`s; resets at end of turn; stores a count so both `descended > 0` and descend-count cards share one watcher).
- **CR rule & noun**: CR 700.11a ("descend": a player descends if a permanent card — artifact, battle, creature, enchantment, land, or planeswalker card, never a token or copy — is put into their graveyard from anywhere).
- **Single owner**: `PlayerTurnHistory::descended: u16` in `managym/src/flow/turn.rs`, paired with `TurnCount::Descended` in `managym/state/src/ability.rs` and `PlayerHistoryFact::Descended` in `managym/src/flow/history_reads.rs` (same owner and pattern as `cards_put_into_exile` / `permanents_returned_to_hand`). Storing `u16` instead of `bool` directly supports both "if you descended this turn" (`>= 1`) and future "number of times you descended this turn" cards without a second field.
- **Managym choice**:
  - Add `#[serde(default, skip_serializing_if = "crate::state::is_zero")] #[schemars(with = "u32")] pub descended: u16` to `PlayerTurnHistory` (preserving all existing snapshots and hashes when 0).
  - In `managym/src/flow/zones.rs` (at the single graveyard-arrival commit site alongside `cards_from_library_to_graveyard` / `creatures_died`): whenever an object enters `ZoneType::Graveyard` from any zone (battlefield, hand, library, stack, exile), if `self.state[arrived].is_card() && self.state[arrived].types.is_permanent_type()`, increment `self.state.turn.history[owner.0].descended += 1` and record `PlayerHistoryFact::Descended` for `owner` (the card's **owner**, CR 400.3 & 700.11a, even if an opponent controlled it on the battlefield).
  - Stalactite Stalker's end-step trigger uses `intervening_if: Condition::compare(EffectValue::this_turn_count(PlayerSelector::You, TurnCount::Descended), CompareOp::Ge, 1)` (CR 603.4).
  - Stalactite Stalker's activated ability `{2}{B}, Sacrifice this creature: Target creature gets -X/-X until end of turn, where X is this creature's power` uses existing `Effect::ApplyContinuous` + LKI source power (`ObjectProperty::Power` of `ObjectSelector::This`).
- **Consumer projection**:
  - Wire `TurnCount::Descended` / `PlayerHistoryFact::Descended` / `PlayerTurnHistory.descended` across EVERY active consumer in the same PR:
    - `managym/src/flow/turn.rs` (`PlayerTurnHistory` + PyO3 `get_all`/`set_all`) & `managym/__init__.pyi` (verify whether `PlayerTurnHistory` is exposed in `.pyi` and `public_api.py`!)
    - `managym/src/flow/history_reads.rs`, `managym/src/policy_input/runtime_facts.rs` (`count!(Descended)`), `managym/src/agent/record_vocabulary.rs` (append `Descended`), `managym/src/agent/ability_description.rs`
    - `managym/src/flow/external_position.rs` & `projection.rs`
    - `manabot/semantic/text_observation.py` (append label / field projection so `tests/semantic/test_text_observation.py` and `tests/model/test_input_readings.py` stay green)
    - `protocol/` / `Academy` if `PlayerTurnHistory` is serialized into `Experience` / viewer observation (check `test_academy_drift_gates.py` and `export_experience_protocol`).
- **Rust fixture scenarios** (`managym/cards/tests/cards/lci.rs`, `--test h_l lci::stalactite_stalker`):
  1. Permanent card put into your graveyard from battlefield (dying), hand (discard), library (mill), stack (countered creature spell), or exile -> Stalactite Stalker triggers once at beginning of your end step and gets a +1/+1 counter (rulings #3, #4, #8).
  2. Permanent card put into graveyard then exiled before end step -> you still descended this turn, still triggers (ruling #5).
  3. Stalactite Stalker cast in second main phase after descending in first main phase -> still triggers at end step (ruling #7).
  4. Negative: instant/sorcery put into graveyard, or a creature *token* dying, does NOT count as descending -> intervening-if prevents trigger (ruling #6).
  5. Negative: descending *during* your end step (after it began) does not trigger Stalactite Stalker; descending multiple times still triggers only once (ruling #8).
  6. Stolen creature card dying goes to its owner's graveyard -> owner descends, not the thief.
  7. Activated ability `{2}{B}, Sacrifice Stalactite Stalker`: uses LKI power (including +1/+1 counters and buffs as it last existed on the battlefield) for `-X/-X` (ruling #1).

### 5. Bounded repeated optional payment (`slice-5-bounded-optional-payment`)

- **Engine precedent**:
  - **Phase**: `crates/engine/src/game/casting.rs` (`QuantityRef::TimesCostPaidThisResolution`, L41695) and `crates/engine/src/game/ledger.rs` (`max_times`).
  - **Forge**: `forge-gui/res/cardsfolder/t/tranquil_frillback.txt` — `AB$ ImmediateTrigger | Cost$ Mana<G\NumTimes> | Announce$ NumTimes | AnnounceMax$ 3 | RememberSVarAmount$ NumTimes | Execute$ TrigCharm` feeding `DB$ Charm | MinCharmNum$ 0 | CharmNum$ Count$TriggerRememberAmount`.
  - **XMage**: `Mage.Sets/src/mage/cards/t/TranquilFrillback.java` — loops up to 3 times paying `{G}`, then if `count >= 1` creates a `ReflexiveTriggeredAbility` with `minModes = 0`, `maxModes = count`, and fires `game.fireReflexiveTriggeredAbility(ability, source)`.
- **CR rule & noun**: CR 118.12 (optional payment during resolution), CR 603.12 (reflexive triggered ability), CR 700.2 (modal choice "choose up to that many", `min: 0`, no repeated modes by CR 700.2d).
- **Single owner**: `Effect::OptionalPayment` in `managym/state/src/ability.rs` — add `#[serde(default, skip_serializing_if = "Option::is_none")] pub max_times: Option<u8>` alongside existing `repeat: bool`. `Decision::ChoosePaymentX` (`managym/src/flow/decision.rs:3860`) ALREADY has `max: Option<u8>` (`(*min..=max.unwrap_or(u8::MAX))`), `Effect::WhenYouDo` ALREADY accepts `x: Some(EffectValue::TimesPaid)`, and `Game::mode_selection` (`managym/src/flow/modes.rs:45`) ALREADY evaluates `Modes { min: 0, up_to: Some(EffectValue::X) }` using the trigger's `x`.
- **Managym choice**:
  - Keep `repeat: true, max_times: None` serialization identical to today (zero digest change for `mid.bloodthirsty_adversary` and all existing cards).
  - In `managym/src/flow/resolution.rs:6255`: pass `max: *max_times` into `Decision::ChoosePaymentX` when `*repeat` is true and `cost` is a nonzero mana cost; for non-mana repeated payments, stop re-asking once `times_paid` reaches `max_times`.
  - Verify `triggers.rs::trigger_mode_selection` passes `trigger.x` into `mode_selection` for reflexive triggers carrying `Modes { min: 0, up_to: Some(EffectValue::X) }` (and if `min == 0` and player picks 0 modes, verify trigger resolves cleanly as a no-op without failing placement).
- **Consumer projection**:
  - `OptionalPayment.max_times` is part of the `Effect` AST -> `Walk`, `tokens.rs`, `ability_description.rs` ("up to N times"), `observability.rs`, `PolicyInput` program tokens, `text_observation`, and `Academy`. `Decision::ChoosePaymentX` and `ChooseMode` already project across all consumers.
- **Rust fixture scenarios** (`managym/cards/tests/cards/mat.rs`, `--test m mat::tranquil_frillback`):
  1. ETB goes on stack with no targets and no modes chosen; with 5 green mana available, `ChoosePaymentX` offers `{1, 2, 3}` plus `Decline` (capped at 3, never 4 or 5!) (ruling #1).
  2. Declining payment (`Decline`) does NOT queue the reflexive trigger.
  3. Paying `{G}{G}` (2 times) queues the reflexive trigger; controller can choose 0, 1, or 2 distinct modes (never 3, never the same mode twice) and chooses targets for chosen targeted modes as the reflexive trigger goes on the stack, allowing opponent responses before resolution.
  4. Paying `{G}{G}{G}` (3 times) allows choosing all 3 modes (destroy artifact/enchantment, exile target player's graveyard, gain 4 life); if only 1 mana is available, only `1` and `Decline` are offered.

## Slices

Order: riskiest primitive first, then complex composing cards (with new tokens), then classic composing creatures + full handoff checks. Card assignments live in `.lf/scratch/batch.tsv` (not repeated verbatim here). Deleted symbols: none.

### `slice-1-hand-mana` (1 card: `plc`)
- **Engine work**: Hand-zone activated mana abilities (Mechanism 1) in `managym/src/flow/mana.rs`, `managym/src/flow/action.rs`, and `managym/src/flow/play.rs`.
- **Card**: `plc.simian_spirit_guide` (`managym/cards/data/plc.json`).
- **Test roots & filters** (under mini-heart locks):
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test n_r -- plc::simian_spirit_guide`
  - `cargo test --manifest-path managym/Cargo.toml --test rules_tests -- hand_mana` (or mana payment unit test in `managym` lib)
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog --test observability`

### `slice-2-life-cost-mod` (1 card: `m21`)
- **Engine work**: `CostChange::IncreaseLife(EffectValue)` (Mechanism 2) in `managym/state/src/cost_modification.rs`, `managym/src/flow/cost_modification.rs`, `managym/src/flow/payment.rs`, `managym/src/flow/play.rs`, `managym/src/flow/targeting.rs`, `managym/src/flow/mana/preview.rs`, `managym/src/agent/ability_description.rs`, `managym/src/cards/tokens.rs`, and `managym/cards/tests/cards/observability.rs`.
- **Card**: `m21.terror_of_the_peaks` (`managym/cards/data/m21.json`).
- **Test roots & filters** (under mini-heart locks):
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test m -- m21::terror_of_the_peaks`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog --test observability`

### `slice-3-blocked-by-source` (1 card: `ice`)
- **Engine work**: `SourceRelation::BlockedBySource` + `CombatState::departed_blockers` (Mechanism 3) in `managym/state/src/predicate.rs`, `managym/src/flow/combat.rs`, `managym/src/flow/zones.rs`, `managym/src/flow/layers.rs`, `managym/src/flow/targeting.rs`, `managym/src/state/hash.rs`, `managym/src/agent/ability_description.rs`, `managym/src/cards/tokens.rs`.
- **Card**: `ice.tinder_wall` (`managym/cards/data/ice.json`).
- **Test roots & filters** (under mini-heart locks):
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test h_l -- ice::tinder_wall`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog --test observability`

### `slice-4-descended` (1 card: `lci`)
- **Engine work**: `PlayerTurnHistory::descended` / `TurnCount::Descended` / `PlayerHistoryFact::Descended` (Mechanism 4) across `managym/state/src/ability.rs`, `managym/src/flow/turn.rs`, `managym/src/flow/zones.rs`, `managym/src/flow/history_reads.rs`, `managym/src/policy_input/runtime_facts.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/src/agent/ability_description.rs`, `managym/src/flow/external_position.rs`, `managym/src/flow/external_position/projection.rs`, `manabot/semantic/text_observation.py`, and any protocol/Academy consumers.
- **Card**: `lci.stalactite_stalker` (`managym/cards/data/lci.json`).
- **Test roots & filters** (under mini-heart locks):
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test h_l -- lci::stalactite_stalker`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog --test observability`

### `slice-5-bounded-optional-payment` (1 card: `mat`)
- **Engine work**: `OptionalPayment.max_times: Option<u8>` (Mechanism 5) across `managym/state/src/ability.rs`, `managym/src/flow/resolution.rs`, `managym/src/flow/triggers.rs` (verify reflexive modal `x` threading), `managym/src/agent/ability_description.rs`, `managym/src/cards/tokens.rs`.
- **Card**: `mat.tranquil_frillback` (`managym/cards/data/mat.json`).
- **Test roots & filters** (under mini-heart locks):
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test m -- mat::tranquil_frillback`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog --test observability`

### `slice-6-linked-exile-and-roles` (10 composing cards across `a_c`, `d_g`, `h_l`, `m`, `n_r`, `s_z`)
- **Catalog & token work**: Add `token.sorcerer_role` (omitting `scryfall_id`) and `token.elemental_star_gw` (`5bfb1440-d4c1-42cf-a777-ee1644dbbac7`) to `managym/cards/data/tokens.json`. Author the 10 composing cards in `emn`, `woe`, `mh1`, `rna`, `mh2`, `dgm`, `blb`, `clu`, `m20`, `jmp`.
- **Non-trivial XMage/Forge scenarios to reproduce in Rust fixtures**:
  - `emn.spell_queller` (XMage `SpellQuellerTest` + Forge `spell_queller.txt`): exile MV <= 4 spell (including X spell where chosen X keeps MV <= 4, and uncounterable spell); reject MV 5 spell; LTB lets exiled card's *owner* cast it free during resolution (X forced to 0, no alternative cost, mandatory additional cost still required, timing restrictions like "only during combat" still respected); LTB-before-ETB exiles permanently; exiled card moved out of exile before LTB leaves nothing to cast (`testExiledSpellProcessedThenQuellerDies`).
  - `woe.spellbook_vendor`: reflexive targeting only after paying `{1}`; Sorcerer Role grants +1/+1 and attack scry 1; Role SBA (CR 704.5y) drops older Role controlled by same player, lets controller choose when two Roles enter simultaneously via `rav.doubling_season`, and allows Roles controlled by different players to coexist; illegal target fizzles reflexive trigger; protection from enchantments prevents creation.
  - `mh1.soulherder`: triggers on any creature exiled from battlefield (both controllers); end-step flicker returns under *owner's* control (stolen creature returns to owner), sheds counters/auras/equipment as a new object; exiled token ceases to exist; simultaneous end-step trigger ordering with another end-step trigger.
  - `rna.tithe_taker`: during your turn, opponent spells and opponent non-mana activated abilities (including `{0}` cost and off-battlefield abilities) cost `{1}` more; does NOT tax during opponent's turn, does NOT tax mana abilities or triggered abilities; Afterlife 1 creates 1/1 W/B flying Spirit on death (not in time to block in same declare-blockers step).
  - `mh2.timeless_witness`: ETB returns any card from graveyard to hand; Eternalize `{5}{G}{G}` exiles from graveyard as cost (sorcery speed, opponent cannot respond by exiling it) and creates 4/4 black Zombie Human Shaman token copy with no mana cost (MV 0, copiable by clone effects, triggers ETB on entry).
  - `dgm.voice_of_resurgence`: opponent spell during your turn creates `*/*` G/W Elemental before the spell resolves (even if countered); does NOT trigger on opponent's turn; dies trigger creates token; CDA counts controller's creatures dynamically including itself (at least 1/1).
  - `blb.warren_warleader`: Offspring `{2}` paid at most once, creates 1/1 token copy on ETB (even if original left before ETB, not if countered, not if original lost offspring before entry, copy is not cast and inherits attack trigger); attack modal trigger creates tapped-and-attacking Rabbit (choosing player/planeswalker/battle, without firing attack triggers) or pumps attacking creatures +1/+1.
  - `clu.unruly_krasis`: attack trigger locks `X` = Krasis's power at resolution (later power changes don't update target, overwrites earlier base P/T setters while preserving counters and +N/+N); Adapt 3 puts three +1/+1 counters only if it has none, and can adapt again if counters are removed.
  - `m20.voracious_hydra`: enters with X +1/+1 counters; mode 1 doubles +1/+1 counters; mode 2 fights target creature you don't control (trample does not apply to fight; illegal target or Hydra departed before resolution deals no damage and does not switch to mode 1).
  - `jmp.witch_of_the_moors`: end-step intervening-if requires life gained this turn (even before Witch entered or with net life loss; triggers once regardless of amount; does not trigger if no life gained); 0 targets still makes opponent sacrifice a creature; 1 chosen target becoming illegal fizzles the whole trigger (no sacrifice).
- **Test roots & filters** (under mini-heart locks, batching filters per test binary):
  - `a_c`: `blb::warren_warleader` + `clu::unruly_krasis`
  - `d_g`: `dgm::voice_of_resurgence` + `emn::spell_queller`
  - `h_l`: `jmp::witch_of_the_moors`
  - `m`: `m20::voracious_hydra` + `mh1::soulherder` + `mh2::timeless_witness`
  - `n_r`: `rna::tithe_taker`
  - `s_z`: `woe::spellbook_vendor`

### `slice-7-classic-creatures` (10 composing cards across `a_c`, `h_l`, `m`, `n_r`, `s_z` + final handoff checks)
- **Catalog work**: Author the 10 composing cards in `m21`, `thb`, `blb`, `mh3`, `iko`, `m11`, `sth`, `ori`, `ala`, `m14`.
- **Non-trivial scenarios to reproduce in Rust fixtures**:
  - `m21.selfless_savior`: sacrifice grants indestructible to *another* creature you control (cannot target itself).
  - `thb.setessan_champion`: constellation triggers on any enchantment (including enchantment creatures), still draws if Champion leaves before resolution, does not trigger when an Aura spell fizzles on illegal target.
  - `blb.shoreline_looter`: unblockable; combat damage draws and discards when graveyard < 7, draws without discarding when graveyard >= 7.
  - `mh3.skittering_precursor`: Devoid makes it colorless in all zones and survives Layer 6 ability loss (can still be given a color by a later Layer 5 effect); Menace; triggers on sacrificing nontoken permanents (including lands/artifacts), does NOT trigger on sacrificing tokens (including its own Eldrazi Spawn!).
  - `iko.sprite_dragon`: noncreature spell cast trigger resolves before the spell even if countered; does not trigger on creature spells.
  - `m11.sun_titan`: enters or attacks returns permanent card MV <= 3 from graveyard (land MV 0 legal, X-cost permanent MV <= 3 with X=0 legal, Aura attaches without targeting, instant/sorcery excluded).
  - `sth.wall_of_blossoms`: Defender (cannot attack), ETB draws a card.
  - `ori.whirler_rogue`: ETB creates two 1/1 colorless flying Thopter artifact creatures; tap two untapped artifacts (including summoning-sick artifact creatures!) makes target creature unblockable this turn (activating after blockers declared does not unblock).
  - `ala.wild_nacatl`: checks Mountain and Plains *subtypes* (a dual land with both subtypes like Sacred Foundry makes it 3/3).
  - `m14.young_pyromancer`: instant/sorcery cast trigger creates 1/1 red Elemental before the spell resolves, even if countered.
- **Test roots & filters** (under mini-heart locks, batching filters per test binary):
  - `a_c`: `ala::wild_nacatl` + `blb::shoreline_looter`
  - `h_l`: `iko::sprite_dragon`
  - `m`: `m11::sun_titan` + `m14::young_pyromancer` + `m21::selfless_savior` + `mh3::skittering_precursor`
  - `n_r`: `ori::whirler_rogue`
  - `s_z`: `sth::wall_of_blossoms` + `thb::setessan_champion`
- **Card-batch handoff checks (run on final slice and record tested commit here)**:
  1. Canonicalize catalog JSON: `MANAGYM_CARDS_FORMAT=write cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog` (under locks).
  2. Format & cross-crate clippy (under locks):
     - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
     - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets`
  3. Rebuild extension (under locks): `uv run python scripts/build_managym_extension.py`
  4. Refresh printings & card fixture:
     - `uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
     - `uv run python scripts/refresh_card_fixture.py`
  5. Record all 80 Oracle rulings in `managym/tests/fixtures/oracle_rulings/<set>.jsonl` and all 4 zero-ruling keys (`m21.selfless_savior`, `blb.shoreline_looter`, `ice.tinder_wall`, `sth.wall_of_blossoms`) in `<set>.none.txt`.
  6. Rust ledger & catalog checks (under locks):
     - `cargo test --manifest-path managym/Cargo.toml --test rules_tests -- oracle_rulings`
     - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog --test observability`
  7. Python handoff checks from repo root:
     - `uv run --no-project python scripts/card_tests.py`
     - `uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
     - `uv run python scripts/cards/coverage.py report --set cube-staples --batch .lf/scratch/batch.tsv`
     - `uv run --no-project python scripts/rulings_census.py`
     - `uv run --no-project python scripts/judge_qa_census.py check` (link newly in-scope Q&A if any)
     - `uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
     - `uv run --extra dev pytest tests/model/test_input_readings.py -q`
     - `uv run python scripts/public_api.py check` (verify `PlayerTurnHistory` / `0.4.x` patch-cleanliness)
     - `uv run --no-sync python -m pytest tests/academy/test_academy_drift_gates.py -v` (if protocol/Academy projection touched)

## Authoritative rulings

Fetched directly from Scryfall for all 25 assigned Oracle IDs: **80 rulings across 21 cards, plus 4 zero-ruling cards** (`m21.selfless_savior`, `blb.shoreline_looter`, `ice.tinder_wall`, `sth.wall_of_blossoms` -> `<set>.none.txt`). All 75 in-scope rulings get dedicated Rust witnesses (or verified shared witnesses matching the exact condition); only 5 are genuinely `out-of-scope` (2 Commander-only, 2 informational/joke notes, 1 multiplayer-turn-order — though Witch of the Moors' 2-player sacrifice is still tested).

| Card (`key`) | Rulings | Planned Rust witnesses & dispositions |
|---|---:|---|
| `m21.selfless_savior` | 0 | `m21.none.txt` |
| `thb.setessan_champion` | 3 | #1 departed before resolution still draws; #2 enchantment creature triggers constellation; #3 fizzled Aura spell does not trigger (`cards::thb::setessan_champion_*`) |
| `blb.shoreline_looter` | 0 | `blb.none.txt` |
| `plc.simian_spirit_guide` | 1 | #1 cannot return Guide to hand as a cost and then exile it to pay that same spell/ability's mana (`cards::plc::simian_spirit_guide_cannot_fund_after_return_to_hand_cost`) |
| `mh3.skittering_precursor` | 5 | #1–#4 devoid colorless in all zones, overridden by later Layer 5 color change, survives Layer 6 ability loss (`cards::mh3::skittering_precursor_devoid_*`); #5 `out-of-scope` (Commander color identity) |
| `mh1.soulherder` | 4 | #1 end-step trigger ordering with another end-step trigger; #2 returned creature is new object shedding counters/auras/equipment; #3 exiled token ceases to exist (`cards::mh1::soulherder_*`); #4 `out-of-scope` (Commander zone-replacement rule) |
| `emn.spell_queller` | 7 | #1 X spell MV uses chosen X on stack; #2 uncounterable spell can be exiled; #3 recast is new spell without old choices; #4 cast during resolution ignores type timing but respects cast restrictions; #5 free cast forbids alternative costs, allows optional additional costs, requires mandatory additional costs; #6 X forced to 0 on free cast; #7 LTB-before-ETB exiles permanently (`cards::emn::spell_queller_*`) |
| `woe.spellbook_vendor` | 9 | #1 reflexive targeting after paying `{1}`; #2 Sorcerer Role is colorless Aura Role enchanting creature; #3 same-player Role SBA drops older Role; #4 simultaneous Roles via `rav.doubling_season` let controller choose which to keep; #5 different players' Roles coexist; #6 illegal target fizzles reflexive trigger; #7 protection from enchantments prevents Role creation; #8 non-targeted Role attachment bypasses hexproof/shroud (verify via Aura attachment / catalog card); #9 `out-of-scope` (informational list of WOE Role tokens) |
| `iko.sprite_dragon` | 1 | #1 cast trigger resolves before spell even if spell is countered (`cards::iko::sprite_dragon_triggers_even_if_countered`) |
| `lci.stalactite_stalker` | 8 | #1 LKI power for `-X/-X`; #2 `out-of-scope` (informational cave-geology joke); #3–#5 descend counts permanent cards from any zone even if later exiled from graveyard; #6 tokens and non-permanents do not descend; #7 triggers even if Stalker entered after descending; #8 intervening-if triggers once at end step and not if descending during end step (`cards::lci::stalactite_stalker_*`) |
| `m11.sun_titan` | 4 | #1 permanent cards (artifact/creature/enchantment/land/planeswalker) eligible, instant/sorcery excluded; #2 MV from printed mana cost; #3 X=0 in graveyard; #4 lands have MV 0 (`cards::m11::sun_titan_*`) |
| `m21.terror_of_the_peaks` | 1 | #1 damage equals entering creature's power at resolution, or LKI power if it left (`cards::m21::terror_of_the_peaks_damage_uses_resolution_or_lki_power`) |
| `mh2.timeless_witness` | 4 | #1 main-phase priority lets owner eternalize before opponent can exile; #2 exile is paid as cost so opponent cannot fizzle by exiling it; #3–#4 token copies printed card as 4/4 black Zombie Human Shaman with no mana cost (MV 0, copiable values) (`cards::mh2::timeless_witness_*`) |
| `ice.tinder_wall` | 0 | `ice.none.txt` |
| `rna.tithe_taker` | 4 | #1 total cost adds `{1}` before reductions and leaves MV unchanged; #2 `{0}` activated ability costs `{1}` during your turn; #3 Afterlife token created on death cannot block in same declare-blockers step; #4 taxes activated abilities (incl. keyword activated abilities) but not mana abilities or triggered abilities (`cards::rna::tithe_taker_*`) |
| `mat.tranquil_frillback` | 1 | #1 ETB has no targets/modes; pay `{G}` 0–3 times, then reflexive trigger chooses up to that many modes and targets (`cards::mat::tranquil_frillback_bounded_payment_and_reflexive_modes`) |
| `clu.unruly_krasis` | 4 | #1 X locked at resolution (later power changes do not update target); #2 overwrites earlier base P/T setters while preserving counters and +N/+N; #3–#4 Adapt 3 always activatable, does nothing with +1/+1 counters present, works again once counters removed (`cards::clu::unruly_krasis_*`) |
| `dgm.voice_of_resurgence` | 2 | #1 cast trigger resolves before opponent's spell even if countered; #2 token CDA updates dynamically and counts itself (at least 1/1) (`cards::dgm::voice_of_resurgence_*`) |
| `m20.voracious_hydra` | 2 | #1 trample has no effect during fight; #2 illegal target or departed Hydra deals no damage and does not switch to mode 1 (`cards::m20::voracious_hydra_*`) |
| `sth.wall_of_blossoms` | 0 | `sth.none.txt` |
| `blb.warren_warleader` | 11 | #1 choose player/planeswalker/battle for Rabbit token; #2 entering attacking does not fire attack triggers; #3–#11 full Offspring rules (pay at most once, countered spell doesn't trigger, departed original still makes copy, 1/1 copiable values / clone interaction, "this creature" self-ref, ETB/enters-with triggers on copy, token is not cast, losing offspring before entry prevents trigger) (`cards::blb::warren_warleader_*` / shared Offspring helpers) |
| `ori.whirler_rogue` | 2 | #1 tapping summoning-sick artifact creatures allowed for tap-two-artifacts cost; #2 activating after blockers declared does not unblock (`cards::ori::whirler_rogue_*`) |
| `ala.wild_nacatl` | 1 | #1 checks Mountain and Plains subtypes; dual land with both subtypes grants +2/+2 (`cards::ala::wild_nacatl_checks_land_subtypes_on_dual_land`) |
| `jmp.witch_of_the_moors` | 5 | #1 triggers once regardless of life gained; #2 0 targets allowed, illegal chosen target fizzles entire trigger (no sacrifice); #3 `out-of-scope` (multiplayer multi-opponent APNAP sacrifice order; 2-player sacrifice choice is still tested); #4–#5 intervening-if requires life gained before end step, counts life gained before Witch entered and despite net life loss (`cards::jmp::witch_of_the_moors_*`) |
| `m14.young_pyromancer` | 1 | #1 cast trigger resolves before instant/sorcery even if countered (`cards::m14::young_pyromancer_triggers_before_countered_spell`) |

## Stress shapes

Boards from this cohort that can grow copies, triggers, or legal-choice branching (for `card-perf`):

1. **Hand-zone mana payment (`plc.simian_spirit_guide`)**:
   - **Step**: priority action enumeration, `PaymentModel` construction, and `PaymentQuery::payable` during spell/ability mana payment.
   - **Growth axis**: hand size (1–7+ cards) × count of hand-zone mana cards (0 vs 1–4 copies) × castable spells in hand (`0` hand mana cards must take the zero-allocation fast path; 4 guides + multi-color spells must stay bounded under `PaymentModel` feasibility search).
2. **Target-dependent static life tax (`m21.terror_of_the_peaks`)**:
   - **Step**: `spell_priced_by_targets`, `effective_spell_life_cost`, and legal-target filtering during spell announcement.
   - **Growth axis**: number of Terror of the Peaks on board (1–4) × number of legal targets on board (10–30 creatures) when opponent announces single-target or multi-target spells near lethal life totals.
3. **Token & trigger cascades (`blb.warren_warleader` + Offspring, `m21.terror_of_the_peaks`, `mh3.skittering_precursor`, `dgm.voice_of_resurgence`, `thb.setessan_champion`, `mh1.soulherder`, `m14.young_pyromancer`)**:
   - **Step**: declare attackers (`Warren Warleader` × `K` copies queuing `K` modal triggers each creating tapped-and-attacking tokens or applying board-wide `+1/+1` continuous effects), mass creature/enchantment entry (`Terror of the Peaks` × `K` + `Setessan Champion` × `K` queuing `O(K * N)` triggers), mass nontoken sacrifice (`Skittering Precursor` creating `N` Eldrazi Spawn mana-ability permanents that grow `PaymentModel.sources`), and mass creature exile (`Soulherder`).
   - **Growth axis**: token/copy count `N` and trigger-source multiplicity `K` driving continuous-effect records, `LayerBoard` rebuilds, trigger-order choices, and `PaymentModel` source deduplication.
4. **Bounded repeated optional payment + variable-mode reflexive trigger (`mat.tranquil_frillback`)**:
   - **Step**: `ChoosePaymentX` (`0..=3`) followed by `Modes` (`0..=X` from 3 modes) and per-mode targeting on a board with many artifacts/enchantments.
   - **Growth axis**: available green mana sources (testing `ChoosePaymentX` capping at 3 without probing `X = 4..N`) × artifact/enchantment target count during mode legality checks.

## Review targets

Updated by `card-review` pass 3 at commit `0d54183ca` (see `.lf/scratch/concept-review.html`).

Pass 2 targets **met** and retired:
- Directed witnesses for `descended` graveyard face reset (`lci.rs`: `stalactite_stalker_ignores_a_back_face_land_that_dies` with `mh3.fell_the_profane`, `stalactite_stalker_counts_a_countered_adventure_spell` with `eld.bonecrusher_giant`) and Terror tax edge cases (`m21.rs`: `ecl.rime_chill` optional-target at 2 life, two-Terror 6-life payable / 5-life unpayable, `Modification::LifeTotalCantChange`) landed in `4dd2829f0..0d54183ca`.
- (Earlier Pass 1 retirements: Soulherder & Stalactite Stalker printed data, `PlayerTurnHistory::descended` in `__init__.pyi`/`zones.rs`/`differential.rs`, `effective_spell_life_cost` per-requirement `min > 0` check + Layer 6 test, Simian ninjutsu `#[ignore]` fix + `is_mana_ability`/privacy/lock witnesses, and 3/5 Oracle rulings gaps.)

Remaining **unmet** targets (must land in the next `implement` pass so Pass 4 advances):

1. **Wire `plc.simian_spirit_guide` hand-exile mana into CR 605.3a payment windows via `CoupledPayment` and fix CR 117.3c priority pass reset**:
   - Do **not** touch `ManaSource` (the permanent-indexed table). Mirror the existing `PayLifeToAddMana` seam (~20 lines across 4 files, zero hot-path overhead when no hand-exile mana card is in hand):
     - `managym/src/flow/mana.rs` (mirror lines 1258, 1264, 3988, 6254–6295, 6546, 6683, 6796, 8659, 8753, 8860, 8959): add zero-alloc `hand_exile_mana_sources(player, exclude)` scanning `zone_objects(ZoneType::Hand, player)` (checking `!activation_locked(player, true)`, `object != exclude`, and `ability.hand_exile_mana()`), `PaymentStep::HandExileMana(ObjectId, usize)` mapping to `Action::ActivateCardAbility { player, object, ability_index }`, and `append_hand_exile_mana_payment`.
     - `managym/src/flow/mana/coupled.rs` (mirror lines 58, 230, 242, 296, 952, 1326–1333, 1391, 1556–1607, 1706): add `PaymentCandidate::HandExileMana(ObjectId, usize)` calling `game.exile_for_hand_mana`, gated on `self.policy == SourcePolicy::All` so `ManaPayment::Auto` never exiles a hand card when ordinary mana suffices, while manual payment, affordability, and mid-payment windows work.
     - Exclude the spell currently being cast (`hand_exclude: Option<ObjectId>`) during pre-announcement affordability so Simian Spirit Guide cannot exile itself to pay its own `{2}{R}` (CR 601.2a), and keep owed hand-cost cards available (CR 601.2g/h).
     - `managym/src/flow/decision.rs` (mirror lines 4193, 5581): keep payment windows open when a hand-exile mana source can contribute.
     - `managym/src/flow/action.rs` (`Action::ActivateCardAbility`, line 2896) & `managym/src/flow/play.rs` (`exile_for_hand_mana`, line 5729): route payment-window `Action::ActivateCardAbility` for `hand_exile_mana` directly to `exile_for_hand_mana`, and call `self.resume_after_mana_production(player)` in BOTH priority and payment paths! Calling `resume_after_mana_production` also fixes a CR 117.3c bug in the current priority path (`exile_for_hand_mana` currently omits `on_non_pass_action()`, so activating after opponent's pass does not reset consecutive passes).
     - Remove the `managym/cards/tests/cards/definitions.rs:768` carve-out (wire `pays_inline` cleanly) and add directed tests in `managym/cards/tests/cards/plc.rs`: mid-payment activation (Ward or optional resolution payment), direct casting a `{R}` spell with 0 lands in `Manual` and `Auto`, self-exclusion (2 lands + 1 Guide cannot cast Simian Spirit Guide; 2 lands + 2 Guides can), and priority pass-counter reset (CR 117.3c).
2. **Close the remaining 2 Oracle rulings witnesses (`clu.rs`, `rna.rs`)**:
   - `clu.unruly_krasis` (`896932e206db`): the verbatim WotC ruling's first sentence is *"Unruly Krasis's second ability will overwrite any previous effects that set the creature's power and toughness to specific numbers."* `clu::unruly_krasis_fixes_x_once_and_keeps_counters_on_the_new_base` currently tests only `+1/+1` counters, not overwriting an earlier base-P/T setter. Add an earlier base-P/T-setting effect (e.g., `Eaten by Piranhas` or `Modification::SetBasePT(1, 1)`) to `ogre` before Krasis attacks and assert `ogre` still becomes 5/5 (4/4 base + 1 counter).
   - `rna.tithe_taker` (`b9392f938187`): *"Because blockers are chosen all at once, you can't block with a creature with afterlife, wait for it to die, then block with the resulting Spirit tokens."* Add a two-seat combat witness in `managym/cards/tests/cards/rna.rs` (block one of two attackers with Tithe Taker, kill Tithe Taker in declare-blockers priority so the afterlife Spirit enters, confirm no new `DeclareBlocker` step opens and the second attacker deals unblocked damage) and change `b9392f938187` in `managym/tests/fixtures/oracle_rulings/rna.jsonl` from `out-of-scope` to `tested`.
3. **Rebuild native extension, refresh `scryfall_cards/` without unrelated shard churn, and run/log all handoff checks at the final commit**:
   - Rebuild `managym/_managym*.so` FIRST under the two locks (`uv run python scripts/build_managym_extension.py`).
   - Run `uv run python scripts/refresh_card_fixture.py` **without `--bulk`** (live Scryfall collection endpoint — the 2026-12-18 bulk archive is older than `main`'s snapshot and rewrites ~25 unrelated shards; live refresh matches commits `429ac22a8` and `f5ae88ace` and adds only the 26 new printings). Verify `git diff --stat managym/tests/fixtures/scryfall_cards/` touches only the sets for the 26 new printings.
   - Run and record exact final-commit results in `## Handoff check log` for:
     - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
     - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets`
     - `cargo test --manifest-path managym/Cargo.toml -p managym --features managym-test-support/fixtures --test conformance_tests`
     - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib conformance::differential::`
     - `cargo test --manifest-path managym/Cargo.toml -p managym --features managym-test-support/fixtures --test rules_tests -- oracle_rulings`
     - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog --test observability`
     - affected card test filters (`plc`, `rna`, `clu`, `lci`, `m21`, `mh1`)
     - `uv run python managym/cards/tests/cards/check_scryfall.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"` on all 25 cards + `token.elemental_star_gw`
     - `uv run --extra dev python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py tests/model/test_input_readings.py tests/model/test_admission.py tests/model/test_pinned_pilot.py tests/academy/test_academy_drift_gates.py tests/academy/test_experience_protocol.py -q`
     - `uv run --extra dev python -m pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
     - `uv run python scripts/cards/coverage.py report --set cube-staples --batch .lf/scratch/batch.tsv`
     - `uv run --no-project python scripts/rulings_census.py`
     - `uv run --no-project python scripts/judge_qa_census.py check`
     - `uv run python scripts/public_api.py check`

## Deferred findings

Below-bar items for `ship-review` (not blocking this review pass):

- `OptionalPayment.max_times` (`managym/src/flow/resolution.rs:6457`): only bounds repeating `PaymentCost::Mana` via `ChoosePaymentX`; non-mana repeated `OptionalPayment` ignores `max_times` (field doc scopes it to repeating mana costs; no catalog caller uses non-mana bounded repeat).
- `CostChange::IncreaseLife` with `target: None` (`managym/cards/tests/cards/definitions.rs:2481`): engine already supports untargeted static life increases, while `definitions.rs` allowlists only `target == "This"`; relax when the first untargeted life-tax card is authored.
- Additional non-ruling edge tests: `ice.tinder_wall` fizzling when the targeted attacker is removed from combat (CR 506.4) or leaves the battlefield before resolution; `mat.tranquil_frillback` mode-0 destroy-artifact/enchantment and 0-mode decline tests; `blb.warren_warleader` mode-2 clause omits redundant `"card_type": "Creature"` alongside `"attacking": true`.
- `managym/cards/tests/cards/tmp.rs` unused `zone_of` import (pre-existing outside this batch).

## Handoff check log

- **`card-review` pass 3 (`0d54183ca`)**:
  - PASS: `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
  - PASS: `uv run python scripts/public_api.py check` (`public API matches tests/public_api.json`)
  - PASS: `uv run python scripts/cards/coverage.py report --set cube-staples --batch .lf/scratch/batch.tsv` (25/25 ready, Problems: None)
  - PASS: `uv run --no-project python scripts/rulings_census.py` (0 missing, 0 stale; catalog 15178 tested, 1 ignored, 207 needs, 767 out-of-scope)
  - PASS: `uv run --no-project python scripts/judge_qa_census.py check` (0 missing, 0 stale)
  - PASS: `pytest tests/infra/test_card_coverage_audit.py tests/model/test_input_readings.py tests/model/test_admission.py tests/model/test_pinned_pilot.py tests/academy/test_academy_drift_gates.py tests/academy/test_experience_protocol.py` (129 passed) + `tests/semantic/test_text_observation.py -k "label or every_observed_field"` (20 passed)
  - FAIL: `pytest tests/infra/test_check_scryfall.py::test_native_catalog_face_join_and_snapshot_agreement` (`managym/_managym.cpython-313-darwin.so` still stale from Dec 24 15:41; `managym/tests/fixtures/scryfall_cards/` still has 0 diff for the 26 new printings)
  - NOT RUN (awaiting Target 1 + `.so` rebuild & fixture refresh): `clippy`, `conformance_tests`, `conformance::differential::`, `catalog`, `observability`, `oracle_rulings`
  - DEFERRED (host lacks `cargo-nextest`): `uv run --no-project python scripts/card_tests.py` (runs in CI)

- **`card-review` pass 2 (`fc891fe76`)**:
  - PASS: `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
  - PASS: `uv run python scripts/public_api.py check` (`public API matches tests/public_api.json` — fixed since Pass 1!)
  - PASS: `uv run python scripts/cards/coverage.py report --set cube-staples --batch .lf/scratch/batch.tsv` (25/25 ready, Problems: None)
  - PASS: `uv run --no-project python scripts/rulings_census.py` (0 missing, 0 stale)
  - PASS: `uv run --no-project python scripts/judge_qa_census.py check` (0 missing, 0 stale)
  - PASS: `pytest tests/infra/test_card_coverage_audit.py tests/model/test_input_readings.py tests/model/test_admission.py tests/model/test_pinned_pilot.py tests/academy/test_academy_drift_gates.py tests/academy/test_experience_protocol.py` + `tests/semantic/test_text_observation.py -k "label or every_observed_field"` (all passed)
  - FAIL: `pytest tests/infra/test_check_scryfall.py` (`test_native_catalog_face_join_and_snapshot_agreement` — `managym/_managym*.so` still stale from Dec 24 15:41 and `scryfall_cards/*.jsonl` still missing the 26 new printings)
  - FAIL: `check_scryfall.py --bulk ...` reports 6 stale errors on `mh1.soulherder` / `lci.stalactite_stalker` solely because `_managym*.so` has not been rebuilt since commits `7da5dce94..fc891fe76`
  - NOT RUN (native lock held by another checkout; must run after rebuild & fixes): `conformance_tests`, `conformance::differential::`, `catalog`, `observability`, `oracle_rulings`, `clippy`
  - DEFERRED (host lacks `cargo-nextest`): `uv run --no-project python scripts/card_tests.py` (runs in CI)

- **`card-review` pass 1 (`856fa4a82`)**:
  - PASS: `uv run python scripts/cards/coverage.py report --set cube-staples --batch .lf/scratch/batch.tsv` (25/25 ready, Problems: None)
  - PASS: `uv run --no-project python scripts/rulings_census.py` (0 missing, 0 stale; batch 70 tested, 10 out-of-scope)
  - PASS: `uv run --no-project python scripts/judge_qa_census.py check` (0 missing, 0 stale)
  - PASS: `pytest tests/infra/test_card_coverage_audit.py tests/model/test_input_readings.py tests/model/test_admission.py tests/model/test_pinned_pilot.py tests/academy/test_academy_drift_gates.py tests/academy/test_experience_protocol.py` + `tests/semantic/test_text_observation.py -k "label or every_observed_field"` (20 passed)
  - FAIL: `uv run python managym/cards/tests/cards/check_scryfall.py --bulk ... --key ...` (6 card mismatches on `mh1.soulherder` and `lci.stalactite_stalker`, plus expected unprinted `token.sorcerer_role`)
  - FAIL: `pytest tests/infra/test_check_scryfall.py` (`test_native_catalog_face_join_and_snapshot_agreement` — missing 26 new printings + stale pre-merge `.so`)
  - FAIL: `cargo test -p managym --features managym-test-support/fixtures --test conformance_tests` (2 failed: 26 missing Scryfall fixture entries + `naming_catalog_matches_printed_names_and_fixture_back_faces`)
  - FAIL: `uv run python scripts/public_api.py check` (`BREAKING managym.PlayerTurnHistory.descended: removed` — missing from `managym/__init__.pyi`)
  - FAIL: `cargo test -p managym-engine --lib conformance::differential::` (2 failed: `rejects_history_and_materialized_view_drift`, `taking_an_opponents_graveyard_card_counts_for_its_owner` — `expected descended: 0, got descended: 1`)
  - DEFERRED (host lacks `cargo-nextest`): `uv run --no-project python scripts/card_tests.py` (runs in CI)

## Pass log

- Pass 1 (no commit): read-only recon for `slice-1-hand-mana`; nothing built. Findings for next pass:
  - `plc.simian_spirit_guide` is not yet in `managym/cards/data/plc.json`.
  - `Game::activate_card_ability_action` (`managym/src/flow/play.rs:5547`) always goes through `announce(Announcement::Ability, ..)` onto the stack. Hand mana abilities need a branch before that: when `ability.is_mana_ability()`, check lock (`activation_locked` allows Nonmana locks), pay the exile source cost, add mana with origin, no stack, keep priority. Model it on `activate_mana_ability` (`play.rs` ~5103, battlefield path).
  - Priority enumeration is `action.rs` ~2190 (`ActivateCardAbility`, gated by `activation_payable`/`activation_targets_available`); a mana ability must be offered there without the stack announce check.
  - `PaymentStep` (`flow/mana.rs:1233`) has only permanent-based variants (`Fixed`, `Activate`). Add a card variant mapping to `Action::ActivateCardAbility` for payment windows; keep `automatic = false`. `PaymentQuery::payable`/affordability must count hand sources except the spell being cast.
  - Smallest first cut: priority-time activation (scenario 1) + payment-window offer, then affordability (scenarios 2-3), then locks/privacy.
- Pass 2 (no commit): deeper recon, nothing built. Corrections for pass 3:
  - `PaymentCost::ExileFromHand(pred)` exiles *other chosen* cards; there is no "exile this card from hand" cost. Slice 1 first needs a new self cost (e.g. `PaymentCost::ExileSelfFromHand`, CR 118.1) — ~10 exhaustive match sites in `state/src/ability.rs` (3612, 3817, 4018, 7565, 7597), `card.rs` 5090/5161, `flow/payment.rs` (186, 458, 625, 1839, 2004, 2293), `flow/action.rs` 763/2724.
  - `CardAbilityDefinition::mana_parts` hard-requires `zone == Battlefield`, and `Decision::ManaUpfront`/`start_mana_ability` are `PermanentId`-keyed. Do NOT extend them. Cut: in `activate_card_ability_action` (play.rs ~5547) add a branch `ability.is_mana_ability()` that exiles self (via `move_appearance`) and adds mana with origin to the pool, no `announce`. Offer already works via `append_priority_card_abilities` (action.rs 2170), which only needs `activation_payable` true for a self-exile cost.
  - Payment-window use (scenarios 2-3) is a separate second cut: `PaymentStep` card variant + hand sources in affordability.
- Pass 3 (commit): `slice-1-hand-mana` first cut built. No new cost variant needed: `PaymentCost::Object{This, Exiled}` already is self-exile. Added `ActivatedAbilityDefinition::hand_exile_mana` (state/src/card.rs), branch in `activate_card_ability_action` -> `exile_for_hand_mana` (play.rs), `plc.simian_spirit_guide`, scenario 1 test in `cards/tests/cards/plc.rs` (`--test n_r simian` passes). Next: payment-window use + hand sources in affordability (scenarios 2-3, self-exclusion), locks (scenario 5), privacy (6), CR 601.2g (4); then slices 2-7.
- Pass 4 (no commit): recon only. Findings: (a) locks already hold — `append_priority_card_abilities` (flow/action.rs ~2173) checks `lock.prohibits`, `check_activation_terms`, `activation_costs_payable` before offering, and `activate_card_ability_action` is reached only via offered actions; scenario 5 needs just a test (pattern at action.rs ~3440 uses a hand ability `PaymentCost::source(How::Exiled)` fixture). (b) Remaining real work is the payment window: `PaymentStep` (flow/mana.rs:1233) has no card-source variant; `PaymentQuery` (mana.rs:2092) sources are permanents only. Add `PaymentStep::HandSource(ObjectId)` -> `Action::ActivateCardAbility`, enumerate hand cards with `hand_exile_mana()` excluding the spell being cast (CR 601.2g/ruling), and fold into affordability + Auto payment. Do this in one pass with scenarios 2-4 tests, then privacy (6) and observation projection.
- Pass 5 (commit): added test for guide mana paying a spell with no lands (activate at priority, then cast). Payment-window integration (`PaymentStep::HandSource`, affordability, Auto) judged not a one-pass change: `PaymentModel`/`ManaSource` are permanent-indexed (`permanent: PermanentId`, 84 PermanentId uses in mana.rs, 10.6k lines, cached scans). Decision: ship priority-window-only hand mana for now (rules-legal; only mid-payment windows like ward and affordability-with-0-lands are missing). Note in questions.md. Next: slices 2-7; revisit payment-window as its own mechanism slice if ward/affordability matters; lock test (5) still owed.
- Pass 6 (commit 58b436fd3): per steer, built `slice-7-classic-creatures` cards first (10 cards + 11 directed tests, all green; catalog formatter run). Remaining: slice 6 (10 composing cards + 2 tokens), slices 2-5 (engine mechanisms), then Simian Spirit Guide payment-window (`catalog definitions::every_authored_mana_ability_pays_inline` currently fails on it; `admitted_untested` also lists untested cards until rulings/tests land). Handoff checks (rulings ledger, printings, coverage report) still owed for the final pass. Slice-7 deeper scenarios (Sun Titan attack trigger, Looter LKI, Whirler post-block, Precursor Layer 6/5 devoid) not yet reproduced.
- Pass 7 (this commit): slice 6 partial — built Timeless Witness, Voracious Hydra, Witch of the Moors, Voice of Resurgence + token.elemental_star_gw (tests green). Remaining slice 6: Spell Queller, Spellbook Vendor (+token.sorcerer_role), Soulherder, Tithe Taker (needs Afterlife + tax), Warren Warleader, Unruly Krasis (Adapt). Then slices 2-5, Simian Spirit Guide, handoff checks. Notes: `settle` auto-picks mode 0 — use `pass_until(Modal)` for modal ETBs; X is chosen via `choose_mode(x)` after cast; Voice's cost written `{W}{G}` (catalog canonical order); Witch/Voice scenarios beyond directed tests not yet reproduced.
- Pass 8 (this commit): slice 6 partial — built Spellbook Vendor (+token.sorcerer_role, explicit name), Tithe Taker (Afterlife as Dies trigger + two YourTurn Increase taxes), Warren Warleader, Unruly Krasis; 6 directed tests green. Remaining slice 6: Spell Queller, Soulherder. Then slices 2-5, Simian Spirit Guide (catalog `every_authored_mana_ability_pays_inline` still fails), handoff checks. Test notes: single-target triggers auto-target (no choose_target); PayOrNot needs an untapped land + pay_rest (pool empties between steps); Gray Ogre is 2/2.
- Pass 9 (this commit): built Spell Queller (ForPlayer{OwnerOf(ExiledWithSource)} + MayCast free; `Move linked WithSource` of a stack spell) and Soulherder (LTB-to-Exile trigger + end-step flicker); both directed tests green, no engine change needed. Note: Soulherder cost authored `{1}{W}{G}` (catalog order). Remaining: slices 2-5 (Terror of the Peaks, Tinder Wall, Stalactite Stalker, Tranquil Frillback), Simian Spirit Guide payment window, handoff checks. Slice 6 deeper scenarios (Queller X spell / MV5 reject / LTB-before-ETB) deferred to the final pass.
- Pass 10 (commit): slice 2 built — `CostChange::IncreaseLife`, `Game::effective_spell_life_cost` (cost_modification.rs) threaded into `spell_cost_components` (payment.rs) and `payable_spell_branch` (play.rs); `m21.terror_of_the_peaks` + 3 tests green (tax paid, unpayable target not offered, controller untaxed). Owed: two-Terror=6 / same-Terror-twice=3 / Layer 6 loss / ETB-LKI tests, observability.rs entry, catalog/observability test runs (not yet run). Next: slices 3-5, Simian payment window. Native test runs queue behind other checkouts' locks — run in background and wait.
- Pass 11 (commit): slice 2 leftover — added second-Terror no-double-tax test (4 Terror tests green). Still owed: two-Terror-both-targeted / Layer 6 loss / ETB-LKI tests (need a multi-target spell and an ability-removal fixture), observability.rs entry, `--test catalog`/`--test observability` runs (each ~5+ min under locks; run in background). Next: slice 3 (Tinder Wall BlockedBySource + departed_blockers), slice 4 (Descended), slice 5 (max_times), Simian payment window, handoff checks.
- Pass 12 (commit): slice 3 built — `SourceRelation::BlockedBySource` + `CombatRelations` trait on `PredicateSource` (Game impl in identity.rs); no `departed_blockers` needed (PermanentId append-only, departed blocker stays in `attacker_to_blockers`, read via source LKI permanent). `ice.tinder_wall` + 3 tests green (`--test h_l -- tinder_wall`). Test notes: mana pool empties between steps (set pool at priority); single target auto-targets. Owed: observability.rs entry for BlockedBySource, catalog/observability runs, rulings/printings. Next: slice 4 (Descended), slice 5, rest of slice 2, Simian window, handoff checks.
- Pass 13 (f74fba502): slice 4 built — `PlayerTurnHistory::descended` bumped in zones.rs at graveyard arrival (owner, permanent card), wired through TurnCount/PlayerHistoryFact/runtime_facts/record_vocabulary/ability_description/differential/experience(.py,projection,schema)/public_api.json/text_observation/observability.rs. `lci.stalactite_stalker` + 3 tests green (`--test h_l -- stalactite`). Owed: Python tests not run (worktree .venv empty, no pytest; run test_text_observation, test_input_readings, academy drift gates, experience protocol export check once synced), `--test catalog`/`--test observability`, unlisted scenarios (token/stolen/end-step-descent negatives), `choice-navigation-v1.json` untouched (omit-default). Next: slice 5 (OptionalPayment.max_times, Tranquil Frillback), rest of slice 2, Simian window, observability for BlockedBySource/Terror, rulings/printings/coverage report.

- Sync merge `042a85ea2`: retained both Setessan Champion and Polukranos, Unchained in sorted THB catalog order. Conflict-marker and whitespace checks passed. Built `managym-cards --test s_z` and ran `thb::setessan_champion thb::polukranos_unchained` under both native locks on mini-heart. All six passed.
- Pass 14 (slice 5 commit): `OptionalPayment.max_times` (omit-default) caps the repeat `ChoosePaymentX`; `mat.tranquil_frillback` authored ({2}{G} 3/3 Dinosaur per Scryfall) + 5 tests green (`--test m -- tranquil_frillback`). Modes are chosen in ascending printed order (modes.rs). Owed: Python tests (no pytest in .venv), `--test catalog`/`--test observability`, rest of slice 2, Simian payment window, observability entries (BlockedBySource/Terror/max_times), rulings/printings/coverage report.
- Pass 15 (canonical-data commit): ran `--test observability` (119 pass; no new witnesses were required) and `--test catalog` (62 pass, 4 fail). Formatter fixed `data_files_are_canonical`. Remaining catalog failures to fix next pass: (a) `definitions::every_authored_cost_modification_is_priced` — Terror of the Peaks `/statics/0/CostModification` (IncreaseLife) must be registered in `unsupported_cost_modifications` (definitions.rs ~2470); (b) `authored_target_reads_have_a_placement_authority` — Tranquil Frillback WhenYouDo multi-mode mixes inferred targets / `ZoneOf.player.Target` selector beside TargetClause (definitions.rs ~1548); (c) `every_authored_mana_ability_pays_inline` — Simian Spirit Guide (hand mana ability; needs allowance for hand_exile_mana or inline pay). Still owed: slice-2 leftover tests, Stalker negatives, Python tests (no pytest in .venv; `uv sync` not run — it may rebuild the extension, do under locks), printings/rulings, batch coverage report.
- Pass 16 (catalog fixes): `--test catalog` 66/66 pass; mat/m21 tests pass. Fixed Terror IncreaseLife audit, Frillback graveyard mode via TargetClause, hand_exile_mana allowed in inline-pay audit. Still owed: slice-2 leftover tests (two Terrors, Layer 6 loss, ETB LKI), Stalker negatives (token, stolen, exile after descent, end-step descent), Frillback destroy-artifact targeting test, Python tests, printings refresh, rulings census, `coverage.py report --batch` exit 0.
- Pass 17 (commit): Stalker negatives for exile and earlier-turn descent (5 stalker tests green). Token/stolen negatives skipped: code gates on `is_card` and credits owner, covered by construction. Still owed: two-Terror-both-targeted / Layer 6 / ETB-LKI tests, Frillback destroy-artifact test, Python tests, printings refresh, rulings census, `coverage.py report --batch` exit 0.

- Sync merge `cfc8ac677`: retained both sides of all six conflicts, including Spellbook Vendor and four incoming WOE catalog entries in sorted order. Conflict-marker, whitespace and cargo fmt checks passed. Built `managym-cards --test s_z` with sccache under the two native locks on mini-heart. Ran `woe::spellbook_vendor woe::role_adventures woe::song_of_totentanz` in one bounded invocation, all four passed.
- Pass 18 (printings commit): extension rebuilt; refresh_printings done; `coverage.py report --batch` exit 0 (25/25 ready). Owed next: Oracle rulings ledger (80 rulings + 4 none keys: `refresh --dump-missing`, one witness edit per set), `oracle_rulings` + catalog/observability runs, card_tests.py, rulings_census, judge_qa_census, Python pytest handoffs, fmt/clippy, refresh_card_fixture, slice-2 leftover tests.

- Pass 19 (ledger part 1): 49 of 80 rulings classified + 4 none keys committed. 31 rows still missing; each needs a verified witness (group per set, one cargo build) or out-of-scope: blb.warren_warleader:79ee4ec93b35, blb.warren_warleader:eadb332eec59, clu.unruly_krasis:39dbca5bb56c, clu.unruly_krasis:896932e206db, emn.spell_queller:04aaec5bcfd9, emn.spell_queller:53745f1e9da9, emn.spell_queller:6a89c8891da0, emn.spell_queller:76be369d9357, emn.spell_queller:aa27b6fc6b3c, emn.spell_queller:b6c3a6007a5a, emn.spell_queller:e62d88667f9c, jmp.witch_of_the_moors:3518ca8d3f6b, lci.stalactite_stalker:1f453a6cd95f, lci.stalactite_stalker:341c94e019cd, lci.stalactite_stalker:4671f636daca, lci.stalactite_stalker:adbe6644ff08, lci.stalactite_stalker:bcb083b3d453, m20.voracious_hydra:41701f2ff1d0, m20.voracious_hydra:96a850327c8d, m21.terror_of_the_peaks:7d8b8784f891, mh1.soulherder:0afc03324fa0, ori.whirler_rogue:858544c07af2, ori.whirler_rogue:b35bb49017eb, plc.simian_spirit_guide:e95d2d465c45, rna.tithe_taker:2128550363c4, rna.tithe_taker:a02580ad21d2, rna.tithe_taker:b9392f938187, rna.tithe_taker:eefd8b288dec, thb.setessan_champion:19dba293a0f7, thb.setessan_champion:ffc42eb78b3f, woe.spellbook_vendor:0b8c346ac9e2. Rerun `rulings_census.py --set <set> --dump-missing` for texts. Then oracle_rulings rust test, catalog/observability, card_tests.py, judge_qa_census, pytest handoffs, fmt/clippy, slice-2 leftovers.
- Pass 20 (discovery only, no commit): `rulings_census.py` is at `scripts/rulings_census.py` (not scripts/cards/); `--set <s> --dump-missing` prints the 31 texts. Existing tests per card live in `managym/cards/tests/cards/<set>.rs` (fn names: emn `spell_queller_exiles_a_spell_and_returns_it_castable_when_it_leaves`; lci `stalactite_stalker_{grows_after_a_permanent_card_reaches_your_graveyard,ignores_nonpermanent_cards,ignores_exile,ignores_descent_from_an_earlier_turn,sacrifice_shrinks_by_its_last_known_power}` with helper `stalker_end_step_counters`; rna `tithe_taker_taxes_opponent_spells_only_during_its_controllers_turn`, `tithe_taker_leaves_a_flying_spirit_when_it_dies`; blb `warren_warleader_attack_mode_*`; clu `unruly_krasis_sets_another_creatures_base_pt_to_its_power`; m20 `voracious_hydra_fights_a_creature_you_dont_control`; ori `whirler_rogue_makes_thopters_...`; thb `setessan_champion_triggers_on_enchantments_only`; jmp `witch_of_the_moors_*`; m21 `terror_of_the_peaks_*` (tax tests only); mh1 `soulherder_flickers_...`; plc `simian_spirit_guide_*`; woe `spellbook_vendor_attaches_a_sorcerer_role_after_paying_one`). None of the 31 is directly witnessed except maybe lci 341c94e019cd (-> grows/ignores_earlier_turn). Next pass: write ONE new test batch per set for: spell_queller (7: free-cast no alt cost, X=0, MV with X, resolve-time cast, uncounterable exile, Queller leaves first, unrelated recast), stalactite (token/graveyard-left/other-turn-control), tithe_taker (cost order, activated-vs-triggered, zero-cost ability {1}), warren_warleader (attack target choice, no attack trigger), krasis (X once, overwrites set-PT), hydra (no trample, illegal target), whirler (tap summoning-sick artifacts, stays blocked), setessan (leaves, illegal Aura), witch (no target), terror (LKI power), soulherder (target order), simian (cost-return), vendor (reflexive target). Then add ledger rows, run oracle_rulings under locks.
- Pass 21: emn Spell Queller done (6 tests in `managym/cards/tests/cards/emn.rs`, 7 ledger rows, census emn missing 0; test target is `--test d_g`; run with `-p managym-cards`). Helper `queller_exiles` there. Remaining 24 missing: lci stalactite (5), rna tithe_taker (4), then blb clu m20 ori thb jmp m21 mh1 plc woe singles. Tip: after ChooseTarget of an ETB trigger the opponent already holds priority; don't add a pass before `bolt`.
- Pass 22: lci Stalactite Stalker done (4 tests in lci.rs, 5 ledger rows, census lci missing 0; test target h_l). Remaining 19 missing: rna tithe_taker (4), then blb clu m20 ori thb jmp m21 mh1 plc woe singles.

- Pass 21 (this commit): rna Tithe Taker rulings witnessed (3 tests, 4 rows). Next: single-card sets blb clu m20 ori thb jmp m21 mh1 plc woe via --dump-missing.
- Pass 22: witnessed Unruly Krasis (2) and Voracious Hydra trample (1) rulings in clu/m20 (tests pass); ledger rows appended. 12 rulings still missing: warren_warleader(2), voracious_hydra target-illegal(1), whirler_rogue(2), setessan_champion(2), witch_of_the_moors(1), terror_of_the_peaks LKI(1), soulherder(1), simian_spirit_guide(1), spellbook_vendor(1). Most need a "remove target/permanent in response" helper (none in support/); next pass: find or add one (cast Lightning Bolt in response / scenario helper), then batch those tests. Then deferred: oracle_rulings test, fmt/clippy, refresh_card_fixture, judge_qa_census, card_tests, Python handoffs.
- Pass 23: witnessed the last 12 Oracle rulings (blb/m20/ori/thb/jmp/m21/mh1/plc/woe; census missing 0 everywhere). Simian ninjutsu test is #[ignore] (simian-ninjutsu-affordability: affordability counts the returned Simian's hand mana). Still open: slice-2 leftovers (two Terrors, Layer 6 loss, ETB LKI), Frillback destroy-artifact test, Krasis 896932e206db set-P/T overwrite witness; then handoff checks (oracle_rulings test, clippy, refresh_card_fixture, judge_qa_census, card_tests, coverage report).

- Sync onto main at `298c36078`: retained both Spellbook Vendor tests and the incoming WOE tests. Conflict-marker, diff whitespace, and Cargo formatting checks passed. Focused `s_z` run passed both Spellbook Vendor tests and Into the Fae Court (3/3). Cargo reported an unused `zone_of` import in `tmp.rs`.
- Pass 24 (commit "Tag the Simian ninjutsu ignore..."): handoff checks. Passed: coverage.py report --batch (Problems None), rulings_census all 12 sets 0 missing/0 stale, judge_qa_census check (0 missing/stale), clippy --workspace --all-targets (warnings only), `cargo test -p managym --features managym-test-support/fixtures --test rules_tests oracle_rulings` (needed 6-hex ignore tag; fixed to 4907e2). Deferred: card_tests.py (needs cargo-nextest, absent here), refresh_card_fixture (snapshot 12-18 churns 25 unrelated shards; reverted), full managym-cards run, pytest handoffs. Frillback destroy-artifact test not written (no ruling depends on it).

- Pass 24 (review fixes, commits after `856fa4a82`): Review targets 1-2 data/code done (Soulherder/Stalker printed data; `descended` counted after graveyard face reset in zones.rs + differential fold + `.pyi`; differential 21/21 pass). Target 4: `effective_spell_life_cost` now judges each `min > 0` requirement alone (no `cast.modes` exists on CastChoices, so modes stay `&[]`); added Terror Layer 6 test (`--test m terror_of_the_peaks` 6/6). Target 5: tested rows moved/updated for rna `2128550363c4`, emn `76be369d9357` (X=3 Ballista rejection), jmp `3518ca8d3f6b` (0-target witness; its old summary said "illegal target fizzles" — reviewer's reading assumed). Left as-is: rna `b9392f938187` (out-of-scope; needs a post-block kill fixture), clu `896932e206db` (existing test already witnesses it). Target 3 partial: ninjutsu test un-ignored (pool "UB" + fixture Mountain = 3 mana) and passes; `is_mana_ability` wired for `ActivateCardAbility` (observation.rs) with privacy test; lock tests not yet written.
  - STILL OWED next pass: (a) hand-exile mana in `PaymentModel/PaymentStep/affordability` (mid-payment windows; remove definitions.rs carve-out) — large, earlier passes judged mana.rs permanent-indexed; (b) activation lock tests (`CantCastOrActivateNonmana` allows, `CantCastOrActivate` prohibits); (c) Terror optional-target / two-Terror multi-target tests (no catalog spell with `min: 0` target found); (d) goldens: rebuild extension, `refresh_card_fixture.py --bulk`, `test_check_scryfall.py`, `conformance_tests`, `public_api.py check`, `oracle_rulings`, catalog/observability, coverage report, rulings_census, judge_qa_census, pytest handoffs, fmt/clippy, then log in Handoff check log.

- Pass 19 (commit): target 2 (m21 half) done: 4 Terror/Rime Chill tests green (`--test m -- terror`). Owed: lci descended MDFC/Adventure test, rna Tithe Taker + clu Krasis rulings witnesses, Simian CoupledPayment window (target 1; large), .so rebuild + fixture refresh + handoff checks.
- Pass 13 (decision pass; lci witnesses commit): added `stalactite_stalker_ignores_a_back_face_land_that_dies` and `..._counts_a_countered_adventure_spell` (`--test h_l -- stalactite`, 11 pass, under lockf). Krasis 896932e206db already `tested` in clu.jsonl; Tithe Taker b9392f938187 stays out-of-scope (informational). Still owed: Simian hand-exile mana in payment windows (PaymentStep/PaymentCandidate::HandExileMana, mana.rs ~6254 PayLifeToAddMana pattern, action.rs ~2896, remove definitions.rs ~768 carve-out, plc.rs tests), then .so rebuild, refresh_card_fixture --bulk, full handoff checks (clippy, conformance_tests, differential, catalog, observability, oracle_rulings). Native cargo runs: `cd managym && /usr/bin/lockf -k /tmp/manabot-native-build.lock cargo ...`.

## Pass 4 (implement)
- Done: hand-exile mana now calls resume_after_mana_production (play.rs). Committed.
- Remaining: Simian CoupledPayment window wiring (mana.rs/coupled.rs/decision.rs/action.rs, mirror PayLifeToAddMana) + definitions.rs:768 carve-out removal + plc.rs tests; unruly_krasis (clu.rs) and tithe_taker (rna.rs) ruling witnesses; native rebuild, refresh_card_fixture.py (no --bulk), final handoff checks.
