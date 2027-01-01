# MTGO Pioneer 2 — Card Batch Plan (`11ac9c`)

## Scope & Reconciliation

- **Base commit:** `8541a6fe8a30a941a0d481f5f1eb94bd02fa0264` (`main`). Reconcile after each sync.
- **Assigned cards:** 20 Pioneer instants/sorceries (including 1 MDFC instant//land), tracked in `.lf/scratch/batch.tsv`.
- **Pre-existing catalog coverage:** 0 of 20 cards are currently in `managym/cards/data/*.json`, `managym/cards/src/printings/*.tsv`, or `.lf/wave/coverage/review.jsonl`. All 15 first-printing set files (`aer`, `afr`, `eld`, `emn`, `hou`, `m20`, `m21`, `mom`, `neo`, `ori`, `rna`, `snc`, `stx`, `ths`, `znr`), their test files, printing shards, and Oracle rulings shards already exist and are mounted in Cargo test targets.
- **Cross-engine refactors:** None. All 20 cards either compose from existing primitives (16 cards) or need a small, local rules primitive/fix (4 cards).
- **Local environment & build lock:** Run on this MacBook using `uv run`, `sccache`, the local Scryfall snapshot (`/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz`), and `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3` around every foreground native build, measurement, test, and extension rebuild. Release the lock between commands. Keep each test execution under five minutes (`perl -e 'alarm 285; exec @ARGV' -- ...`). Preserve `0.4.x` compatibility, both `card_frames` layouts, exact legal offers, hidden information, replay digests, and Engine Budget / Stress States budgets.
- **No Limited set closure in scope:** These 20 cards span 15 non-closing Pioneer sets; step 6 (Limited closure) does not apply. Leave `.lf/wave/coverage/review.jsonl` untouched.

### Assigned Inventory (20 cards, 47 Wizards Oracle rulings)

| Key | Name | Oracle ID | First Printing (`scryfall_id`) | Test Root | Slice | WotC Rulings |
| --- | --- | --- | --- | --- | --- | ---: |
| `ths.anger_of_the_gods` | Anger of the Gods | `3a7fe095-8278-4b1d-bec4-19b35bdcdd1b` | `ths` #112 (`90795891-5e67-47c0-8d52-a5e5c5a9ef81`) | `s_z` | `slice-1-composing` | 1 |
| `hou.chandras_defeat` | Chandra's Defeat | `a57ad23b-cff3-45e5-98b3-1b20224aaa19` | `hou` #86 (`f38c6613-b1f7-4b38-b956-7860d041e593`) | `h_l` | `slice-1-composing` | 0 |
| `mom.change_the_equation` | Change the Equation | `aba7e9e2-8df8-454e-a332-9abae1d95b6f` | `mom` #50 (`e98db9ed-b43f-4bc1-b7a9-ce03a534d992`) | `m` | `slice-1-composing` | 1 |
| `eld.claim_the_firstborn` | Claim the Firstborn | `9bb82829-05e8-4cdd-91e4-b837a620bfc8` | `eld` #118 (`feaf1e6c-c7d9-4ac7-9aeb-c4b5d61548ec`) | `d_g` | `slice-1-composing` | 3 |
| `stx.environmental_sciences` | Environmental Sciences | `2f889671-a1d6-4034-881b-58c93897d707` | `stx` #1 (`46b394fc-a99c-44e7-9226-da0699167541`) | `s_z` | `slice-1-composing` | 2 |
| `ori.fiery_impulse` | Fiery Impulse | `27c84ad1-1491-459b-bf8a-0146062084dc` | `ori` #145 (`5b81a589-44bf-4441-9079-1ae66d067519`) | `n_r` | `slice-1-composing` | 1 |
| `m20.fry` | Fry | `3a747893-a514-4689-8486-ecccf654fecb` | `m20` #140 (`070d7766-a662-443c-93c5-811dbdac2480`) | `m` | `slice-1-composing` | 2 |
| `stx.go_blank` | Go Blank | `60186579-285b-4034-a782-431f79df5b07` | `stx` #72 (`846e8657-7435-44c6-a997-b8b156d0cd2c`) | `s_z` | `slice-1-composing` | 1 |
| `neo.invoke_despair` | Invoke Despair | `f9ee4c80-20fb-4322-be02-1c78d37d7a99` | `neo` #101 (`35af9d5c-4449-4549-b549-c3ba4a67dee0`) | `n_r` | `slice-1-composing` | 3 |
| `znr.jwari_disruption` | Jwari Disruption // Jwari Ruins | `941a4b14-ea2a-4bd0-8cc2-d609f80df32c` | `znr` #64 (`301750a7-d1fd-435e-bfa8-9d2fb22ad627`) | `s_z` | `slice-1-composing` | 9 |
| `snc.knockout_blow` | Knockout Blow | `7068637c-b025-41a5-be31-df1850f33b68` | `snc` #20 (`9b00bbec-61d0-464c-bf82-4ecf5ddb3451`) | `s_z` | `slice-1-composing` | 0 |
| `mom.lithomantic_barrage` | Lithomantic Barrage | `5e414dc2-d0ff-43e5-9aa2-cd9d96de6d89` | `mom` #152 (`c45a5f4a-2174-4885-aa5a-c4c24cc732f0`) | `m` | `slice-1-composing` | 2 |
| `afr.ray_of_enfeeblement` | Ray of Enfeeblement | `647e5639-6339-48af-af96-e48729e1cad3` | `afr` #116 (`ff5d948b-fd89-4b90-9b63-ad7da13b5f0e`) | `a_c` | `slice-1-composing` | 0 |
| `eld.redcap_melee` | Redcap Melee | `1b78aa71-b554-45dc-a737-52cd74c3e7f1` | `eld` #135 (`6bd1dd34-d480-4dfd-9f82-73c4e24a11fc`) | `d_g` | `slice-1-composing` | 0 |
| `mom.seed_of_hope` | Seed of Hope | `863d6607-912b-4186-9874-87d5473ec481` | `mom` #204 (`084a8b94-0c5d-41e0-88e4-fe91ab92c09d`) | `m` | `slice-1-composing` | 0 |
| `rna.skewer_the_critics` | Skewer the Critics | `c43b616e-ef87-4c12-810b-a1a3260168fa` | `rna` #115 (`97295660-6bea-46ae-9a3b-0fc6abba407f`) | `n_r` | `slice-1-composing` | 6 |
| `eld.drown_in_the_loch` | Drown in the Loch | `0f264e5b-264e-4e97-9a8d-8ae1d6a286ce` | `eld` #188 (`8bf5df5b-164d-4ec2-a5e6-bbaea152e271`) | `d_g` | `slice-2-target-condition` | 2 |
| `emn.collective_effort` | Collective Effort | `a97e760a-99c8-47ea-a875-451aca913ee7` | `emn` #17 (`d85a6369-c07f-47d5-8448-72d8ec7e7898`) | `d_g` | `slice-3-escalate-tap-merge` | 9 |
| `m21.necromentia` | Necromentia | `92acbbeb-f82b-413b-b243-f7a012f5400c` | `m21` #116 (`32c5252e-ff15-4f86-ad63-d8286427e70f`) | `m` | `slice-4-necromentia-naming` | 0 |
| `aer.indomitable_creativity` | Indomitable Creativity | `e2161ae2-e5d2-4a56-85d4-d2214c5b3e2e` | `aer` #85 (`edd00e45-2ae1-4cd0-92a1-155c95f8dc72`) | `a_c` | `slice-5-polymorph-reveal` | 5 |

---

## Shared mechanisms

### 1. Generalize `TargetRequirement.condition` to non-player targets (`eld.drown_in_the_loch`)

- **CR rule & noun:** CR 601.2c, CR 608.2b, CR 202.3e — target legality requirement evaluated per candidate target against that candidate's characteristics and controller ("with mana value less than or equal to the number of cards in its controller's graveyard").
- **External precedent:**
  - **Phase** (`9afbeabdbb`): `crates/engine/tests/integration/drown_in_the_loch.rs` (7 integration tests covering controller-relative graveyard count, flashback leaving GY before target check under CR 601.2a, stolen permanent's controller vs owner, GY exile recheck at resolution under CR 608.2b, stack X vs battlefield X=0, nested threshold referents) and `PlayerScope::RecipientController` inside `FilterProp`.
  - **Forge** (`068513f95d`): `forge-gui/res/cardsfolder/d/drown_in_the_loch.txt` uses `TargetsWithControllerProperty$ cmcLECardsInGraveyard` evaluated in `TargetRestrictions.java`.
  - **XMage** (`2fa03deedc`): `Mage.Sets/src/mage/cards/d/DrownInTheLoch.java` attaches a card-specific `DrownInTheLochPredicate` reading `input.getManaValue() <= game.getPlayer(game.getControllerId(input.getId())).getGraveyard().size()`.
- **Single owner:** `TargetRequirement.condition: Option<Box<Condition>>` (`managym/state/src/ability.rs:7913`), already evaluated per candidate in `Game::target_clause_filter` (`managym/src/flow/resolution.rs:9890`) by binding `target` into a reusable single-slot `Frame`. Currently line 9891 artificially rejects non-player targets (`if !matches!(target, Target::Player(_)) { return false; }`) solely because `exo.oath_of_druids` was its first caller.
- **Managym choice:** Remove the `Target::Player(_)` guard in `Game::target_clause_filter` (since `target_is_legal` has already validated `requirement.spec`) and ensure `ability_description.rs` renders `TargetRequirement.condition` when present. Author `eld.drown_in_the_loch` using `Condition::Compare { left: ObjectProperty::ManaValue of Target, op: Le, right: Player { who: TargetController, quantity: CardsInGraveyard } }`. Verify that casting from graveyard (e.g. Flashback) moves the spell to stack before checking `TargetRequirement.condition` (CR 601.2a). Adds zero enum variants, zero struct bytes, zero new tokens, and zero `0.4.x` wire changes; zero overhead on clauses with `condition: None` (fast path in `targeting.rs:526` already skips `condition.is_some()`).
- **Consumer projection:** Flows through existing `TargetRequirement.condition`, `Condition::Compare`, `ObjectProperty::ManaValue`, `PlayerSelector::TargetController`, `PlayerQuantity::CardsInGraveyard` into `Observation`, `PolicyInput` (both `card_frames=False` and `card_frames=True`), `text_observation`, and `Academy`.
- **Rust fixture scenarios:** (1) Counter mode checks target spell's controller's graveyard (not caster's); (2) Destroy mode checks stolen creature's controller's graveyard (not owner's); (3) Counter mode uses announced X on stack (ruling #1); (4) Destroy mode values X=0 on battlefield (ruling #2); (5) Exiling opponent's graveyard in response makes target illegal on resolution so Drown fizzles (CR 608.2b); (6) Casting Drown from graveyard (Flashback) does not count Drown itself in its controller's graveyard (CR 601.2a).

### 2. Merge repeated `CostComponent::Tap` for Escalate (`emn.collective_effort`)

- **CR rule & noun:** CR 702.120a (Escalate), CR 601.2f, CR 601.2h — total cost aggregation when an escalate non-mana tap cost ("Tap an untapped creature you control") is added once per mode chosen beyond the first.
- **External precedent:**
  - **Phase** (`9afbeabdbb`): `crates/engine/src/game/casting_costs.rs` (`find_tap_creatures_cost`, `validate_tap_creatures_selection`, `handle_tap_creatures_for_spell_cost`) aggregates tap-creature counts and enforces distinct creature IDs.
  - **Forge** (`068513f95d`): `forge-gui/res/cardsfolder/c/collective_effort.txt` (`K:Escalate:tapXType<1/Creature>`) multiplies the tap count by extra modes in cost payment.
  - **XMage** (`2fa03deedc`): `Mage/src/main/java/mage/abilities/keyword/EscalateAbility.java` + `Mage.Sets/src/mage/cards/c/CollectiveEffort.java` (`EscalateAbility(new TapTargetCost(FILTER_CONTROLLED_UNTAPPED_CREATURE))`); `Mage.Tests/src/test/java/org/mage/test/cards/abilities/keywords/EscalateTest.java` tests 1/2/3-mode CMC invariance against Gaddock Teeg and Spell Queller.
- **Single owner:** `CostComponent::merge_taps` in `managym/src/flow/payment.rs` (parallel to `CostComponent::merge_hand_exiles`), called in `Game::spell_cost_branches_targeting` (`managym/src/flow/play.rs:1639`).
- **Managym choice:** Currently `play.rs:1595` emits `extra_modes` separate `CostComponent::Tap(count=1)` entries, and both `play.rs:2852` (`payable_spell_branch`) and `mana.rs:7414` (`announced_cost_payable`) read only the first `CostComponent::Tap` via `.find_map`, allowing a player with 1 untapped creature (or 1 mana dork + 1 creature) to announce 3 modes and fail/deadlock at payment. Merging matching `CostComponent::Tap(cost, toward)` entries (equal `predicate`, `another`, `toward`) sums `cost.count` (`1 + 1 = 2`), so the existing bipartite `CountedTaps` solver in `managym/src/flow/mana/problem.rs` simultaneously prices mana abilities and multi-creature taps with exact legal offers and fast rollback. Verify `CostComponent::Tap` permits tapping summoning-sick creatures (CR 302.6, ruling #4). Adds zero AST variants, zero tokens, zero `0.4.x` wire changes.
- **Consumer projection:** Existing `Modes.escalate` and `CostComponent::Tap` project unchanged to `Observation`, `PolicyInput` (both layouts), `text_observation`, and `Academy`; merged count displays as tapping N untapped creatures.
- **Rust fixture scenarios:** (1) 1 mode needs 0 taps, 2 modes needs 1 tap, 3 modes needs 2 distinct untapped creatures (refused with only 1 creature, and refused if the only 2 creatures include a mana dork needed for `{1}{W}{W}`); (2) Summoning-sick creature can be tapped to pay escalate (ruling #4); (3) Mana value stays 3 regardless of modes chosen (ruling #1, XMage `EscalateTest`); (4) All modes chosen at announcement (ruling #2) and no mode repeatable (ruling #8); (5) Cost reduction reduces total cost (ruling #3), and free cast still requires paying escalate taps for >1 mode (ruling #5); (6) Modes 1 & 2 can target the same power-4+ enchantment creature (ruling #6); (7) Mode 1/2 destroying an exile-until permanent returns the exiled creature before Mode 3 puts +1/+1 counters on it (ruling #7); (8) Partial vs all-illegal targets at resolution (ruling #9).

### 3. `NameFilter::NonBasicLand` + unified hand-exiled count on `Decision::SearchNamed` (`m21.necromentia`)

- **CR rule & noun:** CR 201.4 & CR 205.4c (choosing a card name other than a basic land card name), CR 701.23 (searching graveyard, hand, and library for named cards and counting cards exiled from hand).
- **External precedent:**
  - **Phase** (`9afbeabdbb`): no direct Necromentia fixture; naming filters live in `NameVocabulary` / card-name scope filtering, and `scoped_library_search.rs` owns multi-zone search.
  - **Forge** (`068513f95d`): `forge-gui/res/cardsfolder/n/necromentia.txt` uses `SP$ NameCard | ValidCards$ Card.nonBasic`, chains graveyard/hand/library `ChangeZone` with `RememberChanged$ True` only on the hand step, shuffles, then `DB$ Token | TokenAmount$ Remembered$Amount | TokenOwner$ Targeted`.
  - **XMage** (`2fa03deedc`): `Mage.Sets/src/mage/cards/n/Necromentia.java` uses `ChooseACardNameEffect.TypeOfName.NOT_BASIC_LAND_NAME` and a custom `NecromentiaEffect` that counts `cardsExiledFromHand` to put 2/2 black Zombie tokens under target opponent's control.
- **Single owner:**
  - `NameFilter::NonBasicLand` appended to `NameFilter` (`managym/state/src/card.rs`), backed by precomputed `nonbasic_lands: Vec<usize>` in `NameVocabulary` (`managym/src/cards/names.rs`, excluding every printed face with both `Supertype::Basic` and `CardType::Land` — Plains, Island, Swamp, Mountain, Forest, Wastes, Snow-Covered basics — while admitting nonbasic lands and all nonland cards).
  - `EffectValue::CardsExiledFromHand` appended to `EffectValue` (`managym/state/src/ability.rs`) reading `FrameResults.cards_exiled_from_hand: i32`, populated by `Game::finish_named_search` (`managym/src/flow/decision.rs:3012`) from an `exiled_from_hand: u16` counter on `Decision::SearchNamed` (`#[serde(default, skip_serializing_if = "crate::state::is_zero")]`). Keeps `SearchAndExileNamed.draw_for_hand_exiled` intact for `0.4.x` compatibility (`mkm.deadly_cover_up`) while letting Necromentia — and future Surgical/Unmoored Ego/Lost Legacy/The Stone Brain/Test of Talents — compose `NameAndExileFromTargetPlayer` directly with `CreateToken` or `DrawCards` using `count: CardsExiledFromHand` rather than adding per-card booleans.
- **Managym choice:** Preserves compact `NameScope` pagination (`NAME_BRANCHING = 64`), zero-cost `NameVocabulary` sharing across forks, and `0.4.x` compatibility (appended discriminants + omit-default serde fields). Updates `record_vocabulary.rs`, `effect_execution.rs`, `ability_description.rs`, `action.rs`, `compiler/deps.rs` (`Needs::FRAME`), `observability.rs`, and `policy_input/`.
- **Consumer projection:**
  - `NameFilter::NonBasicLand`: `NameScope` group/leaf offers in `Observation`, `PolicyInput` (both layouts), `text_observation` (`"Non-basic-land names"` / `"a card name other than a basic land card name"`), `Academy`, and `known_decklist` (searching opponent's hand records revealed definitions via `remember_hand(owner)` and shuffling forgets opponent's library order).
  - `EffectValue::CardsExiledFromHand`: `catalog_tokens` / `runtime_tokens`, `PolicyInput` (both layouts), `text_observation` (`"the number of cards exiled from their hand this way"`), `Academy`.
- **Rust fixture scenarios:** (1) Naming scope excludes all basic lands (Plains/Island/Swamp/Mountain/Forest/Wastes/Snow-Covered basics) while including nonbasic lands (e.g., Jwari Ruins / shocklands) and nonlands; (2) Exiling 2 copies from hand + 1 from graveyard + 1 from library creates exactly 2 Zombie tokens for target opponent (not 4, and not for caster); (3) Exiling 0 from hand creates 0 tokens (no `CreateTokens` event) and opponent still shuffles; (4) "Any number" lets searcher leave copies unexiled; (5) Viewer privacy & `known_decklist`: caster sees opponent's hand during search and remembers hand definitions afterward, opponent's library order resets on shuffle, waiting-seat observation/PolicyInput never leaks hidden cards; (6) Both `card_frames` layouts + fork/replay determinism.

### 4. Multi-controller Polymorph reveal on `Effect::RevealUntil` (`aer.indomitable_creativity`)

- **CR rule & noun:** CR 701.20a (reveal cards from top of library until matching card), CR 608.2h (last known information for each destroyed permanent's controller), CR 101.4 (APNAP order), CR 614.1c / 616.1 (simultaneous battlefield entry and replacement ordering).
- **External precedent:**
  - **Phase** (`9afbeabdbb`): `crates/engine/src/game/effects/reveal_until.rs` owns `reveal_until` with multi-hit counting, `ParentTargetController`, and replacement-safe zone moves; `reveal_until_multi_hit_enters_under_override_keeps_owner` verifies simultaneous multi-hit entry.
  - **Forge** (`068513f95d`): `forge-gui/res/cardsfolder/i/indomitable_creativity.txt` uses `SP$ Destroy | RememberDestroyed$ True` -> `RepeatEach` over destroyed permanents' LKI controllers -> `DigUntil` (`FoundDestination$ Exile | RememberFound$ True`) -> `ChangeZoneAll` (`Origin$ Exile | Destination$ Battlefield`, simultaneous!) -> `Shuffle`.
  - **XMage** (`2fa03deedc`): `Mage.Sets/src/mage/cards/i/IndomitableCreativity.java` loops over destroyed permanents to exile matches per controller, then moves per player in a `Map` loop (which mistakenly enters players sequentially rather than simultaneously — we follow CR + ruling #5 and Forge's simultaneous entry!). `CommanderAsIndomitableCreativityCastTest.java` tests `X=1` targeting a creature.
- **Single owner:** Extend `Effect::RevealUntil` (`managym/state/src/ability.rs:6361`) with one optional omitted-by-default field `for_each_controller_of: Option<Box<ObjectSelector>>` + append `PlayerSelector::RevealedThisWay` (`managym/state/src/ability.rs:3169`, backed by `FrameScope.revealed_players: [bool; 2]`).
- **Managym choice:** `aer.indomitable_creativity` composes:
  1. `TargetClause` (`spec: Artifact | Creature`, `min: 1, max: 1, max_x: true` — so `X = 0` takes 0 targets via `min_for(0) == 0`).
  2. `Effect::Destroy { what: Targets, cant_regenerate: false }` (commits one simultaneous batch; `EventBinding::Destroyed` populates `frame.results().moved_from` with only actually destroyed permanents — excluding indestructible, regenerated, shield-countered, and illegal targets, while including tokens and Rest-in-Peace-exiled permanents).
  3. `Effect::RevealUntil { for_each_controller_of: Some(Departed), predicate: Artifact | Creature, effects: [Move(Selected -> Exile), Move(Moved -> Battlefield, under: Owner), ForPlayer(RevealedThisWay, [ShuffleLibrary])] }`.
  - In `resolution.rs`: when `for_each_controller_of` is `Some(selector)`, tally how many objects each player controlled (reading LKI controller from `departed_permanent_lki` for `Departed`, even for stolen permanents and tokens!). In APNAP order, for each player `p` with `tally[p] > 0`, mark `revealed_players[p] = true` and call `self.reveal_until(p, predicate, tally[p] * count, ...)`, accumulating `found` and `passed`. Players with `tally[p] == 0` reveal nothing and stay `false` in `revealed_players` (ruling #1).
  - Inside `effects`: `Move(Selected -> Exile)` exiles all hits; `Move(Moved -> Battlefield, under: Owner)` puts ALL exiled cards across both players onto the battlefield in ONE simultaneous `EventBatch` under each owner's (= revealing player's, CR 400.3) control (ruling #5: Clones cannot copy co-entrants, ETB triggers see all co-entrants, APNAP entry replacement order); `ForPlayer(RevealedThisWay, [ShuffleLibrary])` shuffles ONLY players with `tally[p] > 0` AFTER entry (rulings #1 and #4).
  - Verify `EventBinding::Destroyed` populates `moved_from` and LKI for **tokens** as well as cards and Rest-in-Peace-exiled permanents!
  - Preserves `0.4.x` compatibility (omitted-by-default field on `RevealUntil`, appended `PlayerSelector::RevealedThisWay`, zero change to existing `RevealUntil` cards or tokens).
- **Consumer projection:** `RevealUntil.for_each_controller_of` and `PlayerSelector::RevealedThisWay` wired through `ability_description.rs`, `record_vocabulary.rs`, `effect_execution.rs`, `compiler/deps.rs`, `observability.rs`, `PolicyInput` (both layouts), `text_observation`, `Academy`, and `KnowledgeState` (revealed library cards become public; non-shuffling player's known library positions stay intact; shuffling player's library order resets).
- **Rust fixture scenarios:** (1) `X=0` destroys nothing, reveals nothing, shuffles nobody; (2) Destroy 1 own Treasure token + 1 opponent artifact -> both players reveal until artifact/creature, exile, and put onto battlefield **simultaneously** (verify Soul Warden triggers for opponent's co-entrant AND Clone cannot copy co-entrant; ruling #5), then both shuffle; (3) Only player A had a permanent destroyed -> player B reveals nothing and keeps known top-of-library order (no shuffle; ruling #1); (4) Indestructible / regenerated / illegal target does not count, while Rest in Peace replacing graveyard with exile DOES count (ruling #2); (5) Artifact creature stops reveal immediately without choosing a type (ruling #3); (6) Library with no artifact/creature reveals whole library, puts nothing onto battlefield, and still shuffles (ruling #4); (7) Stolen creature destroyed -> its **controller** (not owner) reveals and shuffles (CR 608.2h).

---

## Slices

### `slice-1-composing` — 16 composing Pioneer cards

**Cards (16):**
- `ths.anger_of_the_gods` — `DealDamage(3, Each Creature)` + `ApplyContinuous(Matching(DamagedThisWay, Creature), Replacement(GraveyardInstead { what: Matching { predicate: Creature + This, include_tokens: true }, to: Exile }), EndOfTurn)`.
  - *External scenarios (Phase `anger_of_the_gods_die_exile.rs`):* non-lethal 3 damage on a 4/4 that later dies in combat/removal is exiled (ruling #1); prevented damage is NOT exiled when it dies; creature that stops being a creature (e.g. animated land / Vehicle) before dying is NOT exiled; token dealt lethal damage is exiled.
- `hou.chandras_defeat` — `TargetClause(Red Creature | Red Planeswalker)` -> `DealDamage(5, Target)` -> `If(Target matches Planeswalker + Chandra)` -> `May([Discard, If(CardsThisWayMatch, [DrawCards(1)])])`.
  - *Scenarios:* red creature (no rummage), non-Chandra red planeswalker (no rummage), Chandra planeswalker (optional discard-then-draw, including when Chandra hits 0 loyalty before SBAs and when damage is prevented), empty hand (no draw).
- `mom.change_the_equation` — `Modes(1)`: counter spell with MV <= 2; counter red or green spell with MV <= 6.
  - *Scenarios:* X spell on stack uses announced X (ruling #1), mode 2 rejects non-R/G MV 4 spell, multicolor R/U spell legal for mode 2.
- `eld.claim_the_firstborn` — `GainControl(Target Creature MV <= 3, EndOfTurn)` + `Untap(Target)` + `ApplyContinuous(Target, AddKeywords([haste]), EndOfTurn)`.
  - *Scenarios:* target untapped or own creature (ruling #1), X creature on battlefield has MV 0 (ruling #2), attached Aura/Equipment stays controlled by its original controller (ruling #3), control returns at cleanup.
- `stx.environmental_sciences` — `Sorcery — Lesson`: search library for basic land (`Reveal`, `Move(Selected, Hand)`, `ShuffleLibrary`; `if_declined: [ShuffleLibrary]`), `GainLife(2)`.
  - *Scenarios:* maindeck cast searches & gains 2 life (decline still shuffles + gains 2 life; ruling #2), Learn retrieves from sideboard as Lesson (ruling #1, #2).
- `ori.fiery_impulse` — `TargetClause(Creature)` -> `If(graveyard instant/sorcery count >= 2, DealDamage(3), DealDamage(2))`.
  - *Scenarios:* 0 or 1 instant/sorcery in GY deals 2 (Fiery Impulse itself on stack doesn't count, ruling #1); 2+ in GY deals 3; GY changing before resolution updates check at resolution.
- `m20.fry` — `CantBeCountered`, `DealDamage(5, Target White|Blue Creature|Planeswalker)`.
  - *Scenarios:* Counterspell can target Fry and still performs additional effects like draw/scry while Fry resolves (ruling #1); fizzles when target becomes illegal (ruling #2); rejects non-W/U targets.
- `stx.go_blank` — `TargetClause(AnyPlayer)` -> `Discard(Target, 2)` -> `Move(ZoneOf(Target, Graveyard), Exile)`.
  - *Scenarios:* newly discarded cards are also exiled; 1 card in hand discards 1 then exiles GY; 0 cards in hand still exiles GY (ruling #1).
- `neo.invoke_despair` — `TargetClause(Opponent)` -> 3 sequential blocks for `Creature`, `Enchantment`, `Planeswalker`: `ForPlayer(Target, [Sacrifice(You, Chosen(You, Type))])` -> `If(Not(Moved), [LoseLife(Target, 2), DrawCards(1)])`.
  - *External scenarios (Forge/XMage):* opponent must sacrifice if able and chooses which (ruling #1); same opponent for all 3 steps (ruling #2); all 3 steps execute regardless of earlier failures (ruling #3); enchantment-creature sacrificed as creature leaves no enchantment so step 2 causes life loss + draw; token sacrifice counts as sacrificed; "can't sacrifice" prevents sacrifice -> loses 2 life and draws.
- `znr.jwari_disruption` — Front: `CounterUnlessPays(Target Stack Spell, {1})`; Back (`modal_back: true`): Land, `EntersTapped`, `{T}: Add {U}`.
  - *Scenarios (rulings #1–#8, ruling #9 Commander out-of-scope):* counter unless pays `{1}` (both paid and declined); play back face as tapped blue land; play-vs-cast grant legality (ruling #3, #4); MV 2 in hand/GY/library vs MV 0 on battlefield as Jwari Ruins (ruling #5); transform instruction ignored (ruling #6); put onto battlefield fails because front face is Instant (ruling #7); naming either face independently (ruling #8); face legality check ignores back face (ruling #2).
- `snc.knockout_blow` — `CostModification::reduce(This, 2).if_targets(Matching { Creature + Red })`; `DealDamage(4, Target in_combat Creature)` + `GainLife(2)`.
  - *Scenarios:* costs `{W}` targeting attacking/blocking red creature (including multicolor R/W), costs `{2}{W}` targeting non-red attacker/blocker; cannot target non-combat creature; illegal target at resolution fizzles life gain too.
- `mom.lithomantic_barrage` — `CantBeCountered`; `TargetClause(Creature | Planeswalker)` -> `If(Target matches White|Blue, DealDamage(5), DealDamage(1))`.
  - *Scenarios:* 5 damage to W/U creature/planeswalker, 1 to non-W/U; cannot be countered by Ward (may decline ward without countering, or optionally pay; ruling #1); Counterspell can target it and resolve side effects (ruling #2).
- `afr.ray_of_enfeeblement` — `TargetClause(Creature)` -> `If(Target matches White, ModifyPt(-4/-4, EndOfTurn), ModifyPt(-4/-1, EndOfTurn))`.
  - *Scenarios:* white (and multicolor W/B) creature gets -4/-4; nonwhite creature gets -4/-1; color checked on resolution.
- `eld.redcap_melee` — `TargetClause(Creature | Planeswalker)` -> `DealDamage(4, Target)` -> `If(Objects(Matching(DamagedThisWay, non-Red)) >= 1, [Sacrifice(You, Chosen(You, Land))])`.
  - *External scenarios (Forge/XMage):* red or R/G creature -> no land sacrificed; nonred creature or planeswalker -> sacrifice a land; prevented damage (e.g. protection/prevention) on nonred permanent -> `DamagedThisWay` empty -> no land sacrificed; 0 lands controlled -> damage still resolves; illegal target fizzles -> no land sacrificed.
- `mom.seed_of_hope` — `MillCards(2)` -> `SelectCards(CardsThisWay, Permanent, max: 1, [Move(Selected, Hand)])` -> `GainLife(2)`.
  - *Scenarios:* mill permanent + nonpermanent -> may return permanent to hand or decline; mill 2 instants -> no card returned, still gains 2 life; Rest in Peace exile replacement interaction.
- `rna.skewer_the_critics` — `AlternativeCost::Pay({R}, TurnHistory(EachOpponent, LifeLost) >= 1)`; `DealDamage(3, AnyTarget)`.
  - *External scenarios (XMage `SpectacleTest` + rulings #1–#5, ruling #6 multiplayer out-of-scope):* unavailable before opponent loses life; available after damage (ruling #1) or direct life loss; stays available if opponent loses life then gains more life (ruling #2); sorcery timing unchanged (ruling #3); cost increases/reductions apply to spectacle `{R}` while MV stays 3 (ruling #4); cost unchanged regardless of how much life opponent lost (ruling #5); normal `{2}{R}` cast remains offered.

- **Card test roots & focused Cargo filters:**
  - `a_c` (`afr::`), `d_g` (`eld::`), `h_l` (`hou::`), `m` (`m20::`, `mom::`), `n_r` (`neo::`, `ori::`, `rna::`), `s_z` (`snc::`, `stx::`, `ths::`, `znr::`), plus `catalog`.
  - Command (under lock):
    ```bash
    /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 \
      perl -e 'alarm 285; exec @ARGV' -- \
      cargo test --manifest-path managym/Cargo.toml -p managym-cards \
        --test a_c --test d_g --test h_l --test m --test n_r --test s_z --test catalog -- --test-threads 2
    ```
- **Deleted symbols:** None.

---

### `slice-2-target-condition` — Generalize `TargetRequirement.condition` + `eld.drown_in_the_loch`

- **Engine edits:**
  - `managym/src/flow/resolution.rs`: remove the `if !matches!(target, Target::Player(_))` guard in `Game::target_clause_filter`; verify flashback/graveyard cast availability checks `TargetRequirement.condition` with spell off the graveyard (CR 601.2a).
  - `managym/src/agent/ability_description.rs`: describe `TargetRequirement.condition` on `TargetClause`.
- **Card authored:** `eld.drown_in_the_loch` (`managym/cards/data/eld.json`), tests in `managym/cards/tests/cards/eld.rs` (root `d_g`).
- **Focused Cargo filters (under lock):**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test d_g eld::drown_in_the_loch -- --test-threads 2`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib target_authority`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog --test observability`
- **Deleted symbols:** None.

---

### `slice-3-escalate-tap-merge` — Merge repeated `CostComponent::Tap` + `emn.collective_effort`

- **Engine edits:**
  - `managym/src/flow/payment.rs`: add `CostComponent::merge_taps` (parallel to `merge_hand_exiles`).
  - `managym/src/flow/play.rs`: call `components.dedup_by(CostComponent::merge_taps)` in `spell_cost_branches_targeting` so 3-mode Escalate merges into a single `Tap(count = 2)` checked jointly with mana sources by `CountedTaps`.
- **Card authored:** `emn.collective_effort` (`managym/cards/data/emn.json`), tests in `managym/cards/tests/cards/emn.rs` (root `d_g`).
- **Focused Cargo filters (under lock):**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test d_g emn::collective_effort -- --test-threads 2`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib mana::tests`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog`
- **Deleted symbols:** None.

---

### `slice-4-necromentia-naming` — `NameFilter::NonBasicLand` + `EffectValue::CardsExiledFromHand` + `m21.necromentia`

- **Engine edits:**
  - `managym/state/src/card.rs`: append `NameFilter::NonBasicLand`.
  - `managym/state/src/ability.rs`: append `EffectValue::CardsExiledFromHand` (`Needs::FRAME`, `ContextMask::NONE`).
  - `managym/src/cards/names.rs` + `ContentPack` builder: populate `nonbasic_lands: Vec<usize>` (excluding `Supertype::Basic && CardType::Land`).
  - `managym/src/flow/decision.rs` + `resolution.rs`: track `exiled_from_hand: u16` (`#[serde(default, skip_serializing_if = "crate::state::is_zero")]`) on `Decision::SearchNamed`, write `frame.results_mut().cards_exiled_from_hand = count as i32` in `finish_named_search`, and evaluate `EffectValue::CardsExiledFromHand` in `resolution.rs`. Keep `mkm.deadly_cover_up`'s `draw_for_hand_exiled` intact for `0.4.x` compatibility.
  - Consumers: `action.rs`, `ability_description.rs`, `record_vocabulary.rs`, `effect_execution.rs`, `policy_input/` (both `card_frames` layouts), `observability.rs`, `compiler/deps.rs`.
- **Card authored:** `m21.necromentia` (`managym/cards/data/m21.json`), tests in `managym/cards/tests/cards/m21.rs` (root `m`).
- **Focused Cargo filters (under lock):**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test m m21::necromentia -- --test-threads 2`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib naming_tests`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-engine -p managym-cards --lib --test observability -E 'test(record_vocabulary) | test(effect_execution) | test(observability::every_effect_variant_reaches_the_learning_tokens)'` (via nextest)
- **Deleted symbols:** None.

---

### `slice-5-polymorph-reveal` — Multi-controller `Effect::RevealUntil` + `aer.indomitable_creativity` + Final Handoff

- **Engine edits:**
  - `managym/state/src/ability.rs`: add optional `#[serde(default, skip_serializing_if = "Option::is_none")] for_each_controller_of: Option<Box<ObjectSelector>>` to `Effect::RevealUntil`, and append `PlayerSelector::RevealedThisWay`.
  - `managym/src/flow/decision.rs` + `resolution.rs`: add `revealed_players: [bool; 2]` on `FrameScope`, handle `for_each_controller_of` in `Effect::RevealUntil` (reading LKI controllers for `Departed` in APNAP order, skipping players with 0 destroyed permanents), verify `EventBinding::Destroyed` records departed tokens + LKI, and resolve `PlayerSelector::RevealedThisWay`.
  - Consumers: `ability_description.rs`, `record_vocabulary.rs`, `effect_execution.rs`, `compiler/deps.rs`, `policy_input/` (both `card_frames` layouts), `observability.rs`.
- **Card authored:** `aer.indomitable_creativity` (`managym/cards/data/aer.json`), tests in `managym/cards/tests/cards/aer.rs` (root `a_c`).
- **Oracle rulings ledger entries (all 20 cards):**
  - Update `managym/tests/fixtures/oracle_rulings/<set>.jsonl` and `<set>.none.txt` for all 15 sets (47 WotC rulings across 12 cards; 8 zero-ruling cards: `hou.chandras_defeat`, `snc.knockout_blow`, `m21.necromentia`, `afr.ray_of_enfeeblement`, `eld.redcap_melee`, `mom.seed_of_hope`, plus verify exact dump from `rulings_census.py --dump-missing`).
  - Expected `out-of-scope` rulings (only 2 of 47):
    - `znr.jwari_disruption` ruling #9 (Commander color identity — `unmodeled casual variant`).
    - `rna.skewer_the_critics` ruling #6 (multiplayer opponent leaves game — `multiplayer`).
  - All other 45 WotC rulings receive registered Rust `tested` witnesses!
- **Final slice card-batch handoff checks (all native commands wrapped in `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3`, releasing lock between commands):**
  1. `MANAGYM_CARDS_FORMAT=write cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog`
  2. `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` and `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets`
  3. Rebuild extension: `uv run python scripts/build_managym_extension.py`
  4. Refresh printings & Scryfall fixture using local snapshot:
     ```bash
     uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
     uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
     ```
  5. Rust handoff gates (from `managym/` under lock):
     - `cargo test -p managym --test conformance_tests`
     - `cargo test -p managym-cards --lib printings::`
     - `cargo test -p managym-cards --test catalog`
     - `cargo test -p managym-cards --test observability`
     - `cargo test -p managym --test rules_tests oracle_rulings`
     - `cargo test -p managym --test rules_tests mechanic_rulings -- --nocapture`
     - `cargo test -p managym --test rules_tests cr_citations`
     - `cargo test -p managym-engine --lib state_edit`
     - `cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-engine -p managym-cards --lib --test observability -E 'test(record_vocabulary) | test(effect_execution) | test(observability::every_effect_variant_reaches_the_learning_tokens)'`
     - Changed-card ability coverage fuzzing (`semantic_conformance coverage --cards ... --seed 24301 --max-commands 128`).
  6. Python handoff gates (from repo root):
     - `uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
     - `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
     - `uv run --no-project python scripts/rulings_census.py` (whole-catalog or affected sets `--set ...`)
     - `uv run --no-project python scripts/judge_qa_census.py check`
     - `uv run --no-project python scripts/external_census.py`
     - `uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
     - `uv run --extra dev pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`
     - `uv run --extra dev pytest tests/env/test_observation.py -q` (both `card_frames=False` and `card_frames=True` layouts)
- **Deleted symbols:** None.

---

## Stress shapes

Boards from this batch that can grow choices, solver work, or resolution work for `card-perf`:

| Cards | Step | Growth axis | Notes |
| --- | --- | --- | --- |
| `emn.collective_effort` + mana creatures (e.g. Llanowar Elves / Birds of Paradise) + wide creature/enchantment board | Priority cast-offer enumeration, mode selection, and `CountedTaps` mana+tap payment (`play.rs` / `mana/problem.rs`) | Number of untapped creatures (`N`), overlapping mana dorks (`M`), and legal targets across 3 modes (2^3 - 1 = 7 mode subsets × tap/mana combinations) | Merged `CostComponent::Tap` (`count = 2`) feeds one bipartite `CountedTaps` query instead of splitting; watch `payable_spell_branch` on boards with 10+ untapped mana creatures. |
| `aer.indomitable_creativity` + Treasure/token-heavy board + deep libraries | X-announcement, X-target clause enumeration (`C(N, X)` choices), simultaneous `Destroy` batch, multi-controller `RevealUntil` scan, simultaneous multi-entrant ETB + Clone/replacement choices | Number of artifacts/creatures on battlefield (`N`) and `X` value (`0..=N`), plus library depth scanned for `tally[p]` matches | Target announcement is sequential per slot (no flat `C(N, X)` explosion), but `target_limit` / `can_cast` / `RevealUntil` scan scales linearly with `N` and library size; simultaneous entry of `X` creatures triggers `O(X^2)` ETB-watcher cross-checks when ETB triggers exist. |
| `m21.necromentia` + large catalog + opponent hand/graveyard/library | `Decision::NameCard` (`NameFilter::NonBasicLand`, paginated by `NAME_BRANCHING = 64`) and `Decision::SearchNamed` across 3 zones | Total catalog vocabulary size (`V` non-basic-land names) and number of matching copies in opponent's hand/GY/library (`K` choices) | `NameVocabulary::nonbasic_lands` is precomputed once per `ContentPack` (O(1) scope construction, zero per-decision allocation, shared across forks via `Arc`). |
| `eld.drown_in_the_loch` + wide creature board & stack spells | Target legality filtering in `Game::target_clause_filter` (`TargetRequirement.condition`) during priority availability check and target offering | Number of candidate spells on stack / creatures on battlefield (`N`) | Reuses one pre-allocated candidate `Frame` across all candidates (`O(N)` checks, zero per-candidate heap allocation); verify zero regression on non-conditional targeting fast path. |
| `ths.anger_of_the_gods` + wide creature board (20+ creatures) | Simultaneous `DealDamage(3, Each Creature)` + `ApplyContinuous(Matching(DamagedThisWay, Creature), Replacement(...))` + simultaneous SBA deaths & death-exile replacements | Number of creatures on battlefield (`N`) | Adds `N` end-of-turn replacement records (`EffectRecord`s) before SBAs exile lethal casualties; verify record cleanup and replacement scan cost stay within Stress States ceilings. |

## Pass log

- **Pass 1 (slice-1, 7 of 16 authored):** authored and catalog-validated (`MANAGYM_CARDS_FORMAT=write ... --test catalog`: 68 passed) `ths.anger_of_the_gods`, `hou.chandras_defeat`, `ori.fiery_impulse`, `m20.fry`, `mom.lithomantic_barrage`, `afr.ray_of_enfeeblement`, `stx.go_blank` via `.lf/scratch/author.py` (shapes: `TargetClause` + `If{TargetMatches, otherwise}`; `ApplyContinuous` over `Matching/DamagedThisWay`). One behavior test each appended to the set test file. **Behavior tests not yet run**: the shared `/tmp/manabot-local-native.lock` was held by other workspaces for 1h+ and host load hit ~300. Next: `cargo test -p managym-cards --test h_l --test m --test n_r --test a_c --test s_z -- anger_of_the_gods chandras_defeat fiery_impulse fry_deals lithomantic_barrage ray_of_enfeeblement go_blank --test-threads 2`; fix failures (unverified: Go Blank `ZoneOf player:"Target"` in `ForPlayer`; Anger `Matching/DamagedThisWay` affected; per-test local `use` may duplicate file imports). Remaining slice-1 cards: change_the_equation, claim_the_firstborn, environmental_sciences, invoke_despair, jwari_disruption, knockout_blow, redcap_melee, seed_of_hope, skewer_the_critics.
- **Pass 2 (no code change):** `cargo test ... --no-run` under the lock compiled engine/cards/test-support but was killed at the 30 min background limit while building the 5 test binaries (host load 50–180 from other workspaces). Behavior tests still unrun; no new cards. Next: rerun `lockf -k -t 240 ... CARGO_BUILD_JOBS=3 cargo test ... --no-run` with `run_in_background` (artifacts are cached), then the filtered run, then author the remaining 9 cards.
- **Pass 3 (no code change):** reran the `--no-run` build under `lockf -k -t 600` in the background. It sat for ~45 min with no compile output; cargo was blocked behind other workspaces' cargo/lockf contention (load 37–113). I killed my own PIDs (lockf 50467, cargo 50470). The 7 behavior tests are still unrun; no new cards. Three passes with no progress, so this is blocked on host capacity. Resume when the host is quiet: same `--no-run` command, then the filtered run, then the 9 remaining slice-1 cards.
