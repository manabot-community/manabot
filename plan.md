# BLB 1 — Bloomburrow enchantments, artifacts, lands and planeswalkers (30 cards)

- **Task:** 716728 (`BLB 1 — Bloomburrow enchantments, artifacts, lands and planeswalkers (30 cards)`)
- **Synced base:** `8299d4e7e` (fresh `main` at planning; 175 BLB cards already admitted, 0 of the 30 assigned IDs admitted yet)
- **Batch inventory:** `.lf/scratch/batch.tsv` (30 assigned Oracle IDs, 0 already admitted, 0 blocked, 0 cross-engine refactors)
- **Host & build locks (required on `mini-heart`):**
  - Wrap every native Cargo/Maturin build in exact lock order:
    `/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1`
  - Use `uv run`, `sccache`, and local Scryfall snapshot `/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz`.
  - Release locks before running test binaries; use `--test-threads 2` and `perl -e 'alarm 285; exec @ARGV' --` for bounded execution.
- **Target sets / card test roots:**
  - `blb` (27 cards): `managym/cards/data/blb.json`, `managym/cards/tests/cards/blb.rs` (`--test a_c`, filter `blb::`)
  - `eld` (1 card: Charmed Sleep): `managym/cards/data/eld.json`, `managym/cards/tests/cards/eld.rs` (`--test d_g`, filter `eld::`)
  - `iko` (1 card: Colossification): `managym/cards/data/iko.json`, `managym/cards/tests/cards/iko.rs` (`--test h_l`, filter `iko::`)
  - `m11` (1 card: Sword of Vengeance): `managym/cards/data/m11.json`, `managym/cards/tests/cards/m11.rs` (`--test m`, filter `m11::`)
  - Tokens (2 new BLB printed tokens): `managym/cards/data/tokens.json` (`token.sword` `bb1e78e6-a9e7-48a4-9231-61fb331c5837`, `token.wall_0_4_w_defender` `229a41de-91dd-4696-bfc1-10d702787c3e`; note existing `token.wall_0_4_defender` is colorless, while Builder's Talent creates a white 0/4 Wall)
- **Limited closure:** BLB is not yet complete after this batch (remaining BLB creatures/sorceries belong to sibling Tasks and there is no `blb` collation yet), so Limited closure does not run in this Task.

## Shared mechanisms

### 1. Named supply counter (`CounterKind::Supply`)
- **Precedents:**
  - **Phase:** generic typed counter enum in `crates/engine/src/types/counter.rs` (no special-case supply behavior).
  - **Forge:** `CounterType.SUPPLY` in `forge-gui/res/cardsfolder/s/stocking_the_pantry.txt` (`T:Mode$ CounterAddedOnce | CounterType$ P1P1 | ValidSource$ You | ValidCard$ Creature.YouCtrl`, `Cost$ 2 SubCounter<1/SUPPLY>`).
  - **XMage:** `CounterType.SUPPLY` in `Mage.Sets/src/mage/cards/s/StockingThePantry.java` (`StockingThePantryTriggeredAbility` on `CountersAddedEvent`, `RemoveCountersSourceCost`).
- **CR rule & noun:** CR 122.1 (counter; no intrinsic rules meaning of its own, named by Stocking the Pantry).
- **Single owner:** `CounterKind` in `managym/state/src/permanent.rs` (sparse counter map on permanents; append `Supply` at the end of `CounterKind` to preserve all existing ordinals and learning-token IDs).
- **Managym choice:** Append `CounterKind::Supply` (`"supply"`) with `ALL`, `name()`, `from_name()`, and `CatalogBin` / serialization support. Stocking the Pantry composes `TriggerCondition::PutsCountersOn { who: You, kind: Some(PlusOnePlusOne), subject: Matching(controlled_by: You, card_type: Creature), per: Object }` with `PaymentCost::RemoveCounters { from: This, kind: Some(Supply), count: 1 }`.
- **Consumer projection:** Flows automatically through existing sparse counter fact rows in `Observation`, `PolicyInput`, `text_observation`, and `Academy` without adding columns or changing frozen observation layouts. Verify `record_vocabulary` / `observability` / `test_input_readings.py`.
- **Rust fixture scenarios:**
  - Putting two +1/+1 counters on one creature you control in one event adds 1 supply counter; putting one +1/+1 counter on each of two creatures you control simultaneously adds 2 supply counters (once per creature, CR 603.2c).
  - Opponent putting a +1/+1 counter on your creature does NOT trigger ("Whenever you put...").
  - You putting a non-+1/+1 counter (e.g. stun/oil) or putting a +1/+1 counter on an opponent's creature does NOT trigger.
  - Entry counters on a creature entering under your control DO trigger (CR 122.6).
  - Removing a supply counter + paying `{2}` draws a card; unactivatable at 0 supply counters.

### 2. Entry-time characteristics for `PermanentsEnteredThisTurn` (`TurnState.entered_characteristics`)
- **Precedents:**
  - **Phase:** `crates/engine/src/game/ledger.rs` records immutable per-event ledger entries with resolved facts at event time rather than mutating history on later layer changes.
  - **Forge:** `ThisTurnEntered_Battlefield` (`forge-gui/res/cardsfolder/l/lilypad_village.txt`) evaluates `CardLKI` captured when the permanent entered the battlefield (`ZoneChange` event LKI).
  - **XMage:** `Mage/src/main/java/mage/watchers/common/PermanentsEnteredBattlefieldWatcher.java` stores `perm.copy()` at `ENTERS_THE_BATTLEFIELD` with comment `"copy needed because attributes like color could be changed later"`, queried by `Mage.Sets/src/mage/cards/l/LilypadVillage.java`.
- **CR rule & noun:** CR 603.6a / CR 400.7 / Lilypad Village WotC ruling (`9eea6b7fb250`): whether a permanent matching a predicate entered the battlefield under a player's control this turn depends on the permanent's characteristics **at the moment it entered**, regardless of whether it later left the battlefield, changed controllers, or lost those types/subtypes. Contrast with CR 608.2h / Oakhollow Village WotC ruling (`9e1c744f242e`): targeting or affecting permanents that "entered this turn" checks their **current** battlefield characteristics at resolution via `CardPredicate.entered_this_turn`.
- **Single owner:** `TurnState` in `managym/src/flow/turn.rs` (already owns `entered_this_turn: EcoVec<(ObjectId, PlayerId)>` and `HistoryMask::ENTERED_PERMANENTS`), read exclusively through `Game::matching_entries` in `managym/src/flow/value.rs`.
- **Managym choice:** Add cold `entered_characteristics: Option<Arc<Vec<(ObjectId, LastKnownCharacteristics)>>>` (8 bytes inline, CoW on fork, `#[serde(skip_serializing_if = "Option::is_none")]`, cleared at turn start, included in `CanonicalTurn` with `skip_serializing_if = "<[_]>::is_empty"`) on `TurnState`. Populate it in `zones.rs` right when `record_entered` runs (after `entry_modifications` and entry copy/counters are installed) **only when `self.history_reads(HistoryMask::ENTERED_PERMANENTS)` is true**, so ordinary matches and all existing conformance/w17 receipts have zero overhead and zero digest drift. In `Game::matching_entries`, if `turn.entered_characteristics` has an entry snapshot for `object`, evaluate `self.lki_matches_predicate(entry_lki, predicate, asker)` instead of `recorded_object_matches_predicate`. Keep `CardPredicate.entered_this_turn` reading live `characteristics()` for Oakhollow Village. Verify `size_of::<GameState>() <= 4096` and `size_of::<TrackedState>() <= 4136`.
- **Consumer projection:** Entered permanents are public battlefield history (no hidden info). `HistoryMask::ENTERED_PERMANENTS` already maps to `TextTerm::EnteredThisTurn` in `policy_input/coverage.rs`; `Observation`, `PolicyInput`, `text_observation`, and `Academy` project the resulting legal activation offer of Lilypad Village and preserve exact state across forks/replays via `CanonicalTurn`.
- **Rust fixture scenarios:**
  - Lilypad Village (`9eea6b7fb250`): Frog enters under your control, then (a) dies, (b) is stolen by Kitnap, or (c) is turned into a colorless Food artifact by Sugar Coat — Lilypad Village's `{U}, {T}: Surveil 2` remains activatable in all three cases.
  - Negative case: Bear enters under your control and later gains Frog subtype (e.g. changeling / type-grant) — Lilypad Village does NOT unlock (no Bird/Frog/Otter/Rat entered), whereas Oakhollow Village (`9e1c744f242e`) DOES put a +1/+1 counter on that Bear-now-Frog at resolution.
  - Fork & replay parity: state digest and legal actions match after fork/replay when a Frog entered and was Sugar Coated.

### 3. Creature-tap mana payment on activated abilities (`creatures_pay_mana`)
- **Precedents:**
  - **Phase:** `crates/engine/src/game/mana_payment.rs` models convoke stand-in units (`ManaUnit::convoke_payment`) restricted to spells (`ConvokeMode::Convoke`); no precedent for non-convoke activation creature-tap mana payment.
  - **Forge:** `TapCreaturesForMana$ True` in `forge-gui/res/cardsfolder/h/heirloom_epic.txt` on the `AB$ Draw | Cost$ 4 T` activated ability.
  - **XMage:** No `HeirloomEpic.java` precedent yet; `ConvokeAbility` (`Mage/src/main/java/mage/abilities/keyword/ConvokeAbility.java`) handles CR 702.51 spell convoke as an `AlternateManaPaymentAbility` after the mana-ability window closes (`CR 601.2g-h`).
- **CR rule & noun:** CR 602.2b + CR 601.2f–h + CR 118.9 / Heirloom Epic rulings (`08dd82f155a2`, `71faf2717c63`, `87378af5e1cd`): an activated ability's alternative mana-payment rule ("For each mana in this ability's activation cost, you may tap an untapped creature you control rather than pay that mana"). Distinct from **Convoke** (CR 702.51: spell-only static keyword, colored pips require matching creature color, cannot pay `{C}`, records `Toward::Convoke`) and **Waterbend** (CR 701.67: taps artifacts or creatures for generic mana only, emits `KeywordAction::Waterbend`).
- **Single owner:**
  - Definition: `ActivatedAbilityDefinition.creatures_pay_mana: bool` (`#[serde(skip_serializing_if = "std::ops::Not::not")]` in `managym/state/src/card.rs`, preserving all existing card digests).
  - Receipt purpose: `Toward::CreatureMana` appended to `Toward` in `managym/state/src/payment.rs` (`is_counted_tap() == false`, distinct from `Toward::Convoke` and `Toward::Waterbend`).
  - Runtime payment help: `Help.creatures_pay_mana: bool` (`#[serde(skip_serializing_if = "std::ops::Not::not")]` in `managym/src/flow/payment.rs`), wired through the single direct-tap authority `Game::help_taps` / `Game::tap_payments` / `Game::mark_help_taps` in `managym/src/flow/mana/help.rs`, `tap_obligations` / `Taps` in `managym/src/flow/mana.rs` & `matcher.rs`, and coupled-board feasibility in `managym/src/flow/mana/coupled.rs`.
- **Managym choice:** Keep `ActivatedAbilityDefinition.waterbend: bool` untouched for digest stability and add omitted-by-default `creatures_pay_mana: bool`. In `Game::cost_components`, when `ability.creatures_pay_mana`, set `help.creatures_pay_mana = true` (after cost increases/reductions at CR 601.2f). In `help.rs` and `matcher.rs`, any untapped creature you control (including summoning-sick creatures — tapping is not `{T}`!) may pay `{1}` or any single owed mana pip (colored, colorless `{C}`, hybrid, Phyrexian mana) in the activation cost, at most once per mana in the finalized activation cost, after the mana-ability window closes (CR 601.2g–h: tapping a mana dork for mana taps it before paying costs, and sacrificing a creature to a mana ability removes it before paying costs, so neither can also be tapped as a creature payment). Route `activation_operation_payable` and `can_pay_announced_activation` through the helped payment model when `ability.creatures_pay_mana` is true (fast path unaffected for all other abilities).
- **Consumer projection:**
  - `PolicyInput`: `public_cost_component` / `tap_payment` project `Help { creatures_pay_mana: true }` and `Toward::CreatureMana` via existing `CostComponent::Mana` / `TapPayment` program token paths; register in `record_vocabulary.rs` and verify `observability` + `test_effect_vocabulary.py` + `test_input_readings.py`.
  - `Observation` / `DecisionView` / `DecisionContext` / `text_observation` / `Academy`: `decision_context.rs` already opens help-payment context when `!payment_help.is_empty()`; update `ability_description.rs`, `effect_execution.rs`, and `flow/action.rs` to describe `"For each mana in this ability's activation cost, you may tap an untapped creature you control rather than pay that mana"` and label tap actions cleanly (never reusing `"convoke"` or `"waterbend"`).
- **Rust fixture scenarios:**
  - Pay `{4}` with 4 untapped creatures (including summoning-sick creatures, `08dd82f155a2`), or mixed mana + creatures (e.g. 2 mana + 2 creatures), or 4 mana + 0 creatures.
  - Cannot tap noncreature artifacts (unlike waterbend/improvise) and cannot tap already-tapped creatures or Heirloom Epic itself (unless animated into a creature — wait: `{T}` taps Heirloom Epic as part of cost, so it is reserved and cannot also tap for mana!).
  - Cost modifier interaction (`71faf2717c63`): cost reduction (e.g. `{2}` less -> at most 2 creatures tapped) and cost increase (e.g. `{1}` more -> up to 5 creatures tapped); cannot tap more creatures than mana in the finalized cost.
  - Mana-ability coupling (`87378af5e1cd`): activating a mana dork's `{T}` mana ability (or sacrificing a creature to a mana ability like Ashnod's Altar / Skirk Prospector) consumes that creature during CR 601.2g, so it cannot also be tapped to pay Heirloom Epic's cost; solver accurately rejects unpayable boards where the same creature would be double-counted.
  - Sorcery-speed restriction enforced; does NOT trigger convoke or waterbend listeners (`Toward::CreatureMana`).
  - Complete offer/action order, `PolicyInput` (both card-frame layouts), `text_observation`, fork & replay parity.

## Slices

### `slice-1` — 14 composing artifacts, auras, equipment, lands, enchantments
- **Cards (14):**
  - `blb` (`managym/cards/data/blb.json`, `managym/cards/tests/cards/blb.rs`, `--test a_c`, filter `blb::`):
    1. `blb.bumbleflowers_sharepot` — Bumbleflower's Sharepot (ETB `token.food`; `{5}, {T}, Sacrifice: Destroy target nonland permanent`, sorcery)
    2. `blb.carrot_cake` — Carrot Cake (`AnyOf([ETB(This), Sacrificed(You, This)])` -> `token.rabbit` + `Scry(1)`; Food sac ability; ruling `94adf04fb0db`: triggers on own ability or forage/other sac)
    3. `blb.feather_of_flight` — Feather of Flight (`Flash`, `Enchant creature`, ETB draw 1, `+1/+0` & `flying`)
    4. `blb.fountainport_bell` — Fountainport Bell (ETB `May` search basic land, reveal, `ShuffleAndPlace` on top; `{1}, Sac: Draw 1`)
    5. `blb.heaped_harvest` — Heaped Harvest (`AnyOf([ETB(This), Sacrificed(You, This)])` -> `May` search basic land to battlefield tapped + shuffle; Food sac; ruling `88f2a9569a17`: triggers on any sac)
    6. `blb.hidden_grotto` — Hidden Grotto (ETB `Surveil(1)`; `{T}: Add {C}`; `{1}, {T}: Add any color`)
    7. `blb.hoarders_overflow` — Hoarder's Overflow (`AnyOf([ETB(This), Expend(4)])` -> put `stash` counter; `{1}{R}, Sac: Discard hand, draw = LKI stash counters`)
    8. `blb.short_bow` — Short Bow (`+1/+1`, `reach`, `vigilance`; `Equip {1}`)
    9. `blb.sinister_monolith` — Sinister Monolith (`BeginningOf(Combat, You)`: each opponent loses 1, you gain 1; ruling `295aa79a78ff`: triggers with no creatures; `{T}, Pay 2 life, Sac: Draw 2`, sorcery)
    10. `blb.tangle_tumbler` — Tangle Tumbler (Vehicle 6/6, `vigilance`; `{3}, {T}: +1/+1 counter on target creature`; `Tap(2, token: true)`: becomes artifact creature until EOT; ruling `aa2fe6af1295`: summoning-sick creature tokens and noncreature tokens like Food can pay)
    11. `blb.war_squeak` — War Squeak (`Enchant creature`; ETB target opponent creature `CantBlock` this turn; `+1/+1` & `haste`)
  - `eld` (`managym/cards/data/eld.json`, `managym/cards/tests/cards/eld.rs`, `--test d_g`, filter `eld::`):
    12. `eld.charmed_sleep` — Charmed Sleep (`Enchant creature`, ETB tap attached, attached doesn't untap during controller's untap step)
  - `iko` (`managym/cards/data/iko.json`, `managym/cards/tests/cards/iko.rs`, `--test h_l`, filter `iko::`):
    13. `iko.colossification` — Colossification (`Enchant creature`, ETB tap attached, `+20/+20`; ruling `0a98f1005f2f`: can enchant already-tapped creature and still grants +20/+20)
  - `m11` (`managym/cards/data/m11.json`, `managym/cards/tests/cards/m11.rs`, `--test m`, filter `m11::`):
    14. `m11.sword_of_vengeance` — Sword of Vengeance (`+2/+0`, `first strike`, `vigilance`, `trample`, `haste`; `Equip {3}`)
- **Non-trivial Forge/XMage & ruling scenarios to test:**
  - Carrot Cake / Heaped Harvest: sacrificing via Food ability AND via an external sacrifice/forage effect both trigger ETB/sac trigger; LKI & declined `May` search still shuffles only if searched.
  - Fountainport Bell: declining `May` does not shuffle; searching and failing to find still shuffles; finding a basic land reveals it and places it on top after shuffling (`ShuffleAndPlace`, CR 701.24b).
  - Hoarder's Overflow: expend 4 counts actual mana spent (discounts/increases), sees mana spent earlier in the turn before entry (so casting a 5-mana spell doesn't trigger after entry), fires at most once per turn, and sacrifice reads LKI stash counters (even when 0 -> discards hand and draws 0).
  - Tangle Tumbler: tapping noncreature tokens (Food/Treasure) and summoning-sick creature tokens both animate it; retains Vehicle subtype and vigilance; nontoken creatures cannot pay.
- **Focused Cargo checks (under locks for build):**
  - `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog`
  - `cargo test -p managym-cards --test a_c --test d_g --test h_l --test m` (filtered to new tests)
- **Deleted symbols:** None.

### `slice-2` — 13 composing Classes, Gift, Food-transform Aura, Graveyard Play, Typal Mana & Reflexive Cast
- **Tokens (2 new printed BLB tokens in `managym/cards/data/tokens.json`):**
  - `token.sword` (`scryfall_id: "bb1e78e6-a9e7-48a4-9231-61fb331c5837"`, colorless Artifact — Equipment, `"Equipped creature gets +1/+1"`, `Equip {2}`)
  - `token.wall_0_4_w_defender` (`scryfall_id: "229a41de-91dd-4696-bfc1-10d702787c3e"`, white 0/4 Creature — Wall with `defender`)
- **Cards (13, all `blb` — `managym/cards/data/blb.json`, `managym/cards/tests/cards/blb.rs`, `--test a_c`, filter `blb::`):**
  1. `blb.blacksmiths_talent` — Blacksmith's Talent (Class: ETB `token.sword`; L2 `{2}{R}` BoC attach target Equipment you control to up to one target creature you control; L3 `{3}{R}` during your turn equipped creatures you control have double strike and haste; rulings `404bef1870aa` & `c2411b16fbdc`: illegal target does nothing / both illegal fizzles / already attached does nothing / 0 creature target does nothing / opponent-controlled Equipment still counts as equipped)
  2. `blb.builders_talent` — Builder's Talent (Class: ETB `token.wall_0_4_w_defender`; L2 `{W}` batched noncreature, nonland permanents you control enter -> +1/+1 counter on target creature you control; L3 `{4}{W}` `BecomesClassLevel(3)` return target noncreature, nonland permanent card from your graveyard to battlefield)
  3. `blb.festival_of_embers` — Festival of Embers (`PlayPermission` from own GY during your turn for instant/sorcery with `additional_costs: [Life(1)]`; `GraveyardInstead` own cards & tokens -> exile; `{1}{R}`: sac; rulings `271f345401b3`, `5ff46c486e48`, `61a5c09cf750`, `f2df0fa1bc79`: own sac exiles itself, destroyed by spell exiles Festival first then spell hits GY, prevents own death triggers, discard still fires discard/madness triggers & finds card in exile)
  4. `blb.gossips_talent` — Gossip's Talent (Class: L1 creature ETB -> surveil 1; L2 `{1}{U}` whenever you attack -> target attacking creature power <= 3 can't be blocked this turn; L3 `{3}{U}` combat damage to player -> may exile & return under owner's control; rulings `4c6d287740fa`, `602a8ccdca75`, `ca7160fe6114`: pump to 4+ before resolution fizzles, pump to 4+ after resolution stays unblockable, per-creature triggers ordered independently, double-strike creature flickered in first-strike damage step leaves combat and deals no regular combat damage, token exiled ceases to exist)
  5. `blb.kitnap` — Kitnap (`Gift a card`; `Enchant creature`; ETB tap enchanted creature + `If(Not(GiftPromised))` 3 stun counters; you control enchanted creature)
  6. `blb.lupinflower_village` — Lupinflower Village (`{T}: Add {C}`; `{T}: Add {W}` creature-spell only; `{1}{W}, {T}, Sac`: look at top 6, reveal Bat/Bird/Mouse/Rabbit to hand, rest bottom random)
  7. `blb.mudflat_village` — Mudflat Village (`{T}: Add {C}`; `{T}: Add {B}` creature-spell only; `{1}{B}, {T}, Sac`: return target Bat/Lizard/Rat/Squirrel card from GY to hand)
  8. `blb.oakhollow_village` — Oakhollow Village (`{T}: Add {C}`; `{T}: Add {G}` creature-spell only; `{G}, {T}`: +1/+1 counter on each Frog/Rabbit/Raccoon/Squirrel you control that entered this turn; ruling `9e1c744f242e`: Bear that entered this turn and later gained Frog gets counter)
  9. `blb.patchwork_banner` — Patchwork Banner (`AsEntersChoose(CreatureType)`; chosen-type creatures you control get +1/+1; `{T}: Add any color`; ruling `732288e6f4fb`: only valid creature types offered)
  10. `blb.starforged_sword` — Starforged Sword (`Gift a tapped Fish`; ETB `intervening_if: GiftPromised` attach to target creature you control; `+3/+3` & loses flying; `Equip {3}`; rulings `2dca30af631b`, `d3fce4aa2cce`, `f53da576e364`: later flying grant wins by timestamp, earlier conditional "flying while attacking" still lost by attachment timestamp, can attach to non-flier)
  11. `blb.sugar_coat` — Sugar Coat (`Flash`, `Enchant creature or Food`; `SetTypes { types: [Artifact], subtypes: [Food] }`, `SetColors: []`, `LoseAllAbilities`, `GrantActivated(FoodSac)`; rulings `6401feeac672`, `8f554093952d`: unattaches Equipment, sends non-Food-enchanting Auras to GY, Sugar Coat stays attached, keeps name/mana cost/MV/nontoken status, strips non-Food artifact subtypes too)
  12. `blb.three_tree_city` — Three Tree City (Legendary Land; `AsEntersChoose(CreatureType)`; `{T}: Add {C}`; `{2}, {T}: AddOneColorManaValue` = count of chosen-type creatures you control; ruling `861b06038ad3`: only single valid creature types offered; count 0 adds 0 mana; solver/mana payment handles `{2}, {T}` activation cleanly)
  13. `blb.wishing_well` — Wishing Well (`{T}` sorcery: put coin counter on this; `If(CountersPut)` -> `WhenYouDo` target instant/sorcery in own GY with `exact_mana_value: Counters(This, Coin)` -> `MayCast` free with `LeaveStack::ExileInsteadOfGraveyard`; ruling `abf0acf623dd`: cast during resolution ignoring timing, cannot wait, bounced spell goes to hand instead of exile, Solemnity/departure preventing coin counter prevents reflexive trigger)
- **Focused Cargo checks:**
  - `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog`
  - `cargo test -p managym-cards --test a_c blb::`
- **Deleted symbols:** None.

### `slice-3` — Local primitive `CounterKind::Supply` + Stocking the Pantry
- **Engine change:** Append `CounterKind::Supply` (`"supply"`) in `managym/state/src/permanent.rs` (+ any exhaustive match arms in `managym/state/` and `managym/src/`).
- **Card (1):** `blb.stocking_the_pantry` (`managym/cards/data/blb.json`, `managym/cards/tests/cards/blb.rs`).
- **Focused Cargo checks:**
  - `cargo test -p managym-cards --test catalog --test observability`
  - `cargo test -p managym-cards --test a_c blb::stocking_the_pantry`
- **Deleted symbols:** None.

### `slice-4` — Local primitive `TurnState.entered_characteristics` + Lilypad Village
- **Engine change:**
  - `managym/src/flow/turn.rs`: add cold `entered_characteristics: Option<Arc<Vec<(ObjectId, LastKnownCharacteristics)>>>` (8 bytes inline, CoW on fork, cleared on turn cleanup, skipped in serde when `None`).
  - `managym/src/state/hash.rs`: include `entered_characteristics` in `CanonicalTurn` (`skip_serializing_if = "<[_]>::is_empty"`).
  - `managym/src/flow/zones.rs` / `game.rs`: capture entry-time `LastKnownCharacteristics` into `entered_characteristics` when `self.history_reads(HistoryMask::ENTERED_PERMANENTS)`.
  - `managym/src/flow/value.rs`: in `Game::matching_entries`, consult `entered_characteristics` via `lki_matches_predicate` when present.
  - Rules tests in `managym/tests/rules/` covering entry-time vs current-time characteristics, fork/replay identity, and `size_of` ceilings.
- **Card (1):** `blb.lilypad_village` (`managym/cards/data/blb.json`, `managym/cards/tests/cards/blb.rs`, ruling `9eea6b7fb250`).
- **Focused Cargo checks:**
  - `cargo test -p managym --test rules_tests` (focused filter)
  - `cargo test -p managym-cards --test a_c blb::lilypad_village`
  - `cargo test -p managym --test conformance_tests` (verify zero drift on existing receipts)
- **Deleted symbols:** None.

### `slice-5` — Local primitive `creatures_pay_mana` + Heirloom Epic + Final Handoff Checks
- **Engine change:**
  - `managym/state/src/card.rs`: add `#[serde(skip_serializing_if = "std::ops::Not::not")] pub creatures_pay_mana: bool` on `ActivatedAbilityDefinition`.
  - `managym/state/src/payment.rs`: append `Toward::CreatureMana` (`is_counted_tap() == false`).
  - `managym/src/flow/payment.rs`: add `#[serde(skip_serializing_if = "std::ops::Not::not")] pub creatures_pay_mana: bool` on `Help`; wire `cost_components` and `for_remaining_cost` / `keyworded`.
  - `managym/src/flow/mana.rs`, `help.rs`, `matcher.rs`, `coupled.rs`: support creature taps paying any single owed mana pip (generic, colored, `{C}`, hybrid, Phyrexian mana) in the finalized activation cost after the mana-ability window closes (CR 601.2g–h), without double-counting mana-ability creatures or conflating with Convoke/Waterbend.
  - Consumer projections: `managym/src/agent/ability_description.rs`, `effect_execution.rs`, `record_vocabulary.rs`, `flow/action.rs`, `policy_input/choices.rs` + tests in `managym/src/flow/mana/tests/manual_payment/` and `managym/src/policy_input/tests.rs`.
- **Card (1):** `blb.heirloom_epic` (`managym/cards/data/blb.json`, `managym/cards/tests/cards/blb.rs`, rulings `08dd82f155a2`, `71faf2717c63`, `87378af5e1cd`).
- **Deleted symbols:** None.
- **Final Handoff Checks (after all 5 slices):**
  1. Rebuild extension under locks: `/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 uv run python scripts/build_managym_extension.py`
  2. Refresh printings & Scryfall fixture using local snapshot:
     - `uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
     - `uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  3. Update Oracle rulings ledgers (`blb.jsonl`, `iko.jsonl`; 80 total rulings across the 30 cards: 53 shared-hash + 27 new witnesses) and verify `scripts/rulings_census.py` + `scripts/judge_qa_census.py check`.
  4. Rust handoff checks (pre-build under locks, run outside locks with `--test-threads 2`):
     - `cargo fmt --all -- --check`
     - `cargo clippy --workspace --all-targets`
     - `cargo test -p managym --test conformance_tests`
     - `cargo test -p managym-cards --lib printings::`
     - `cargo test -p managym-cards --test catalog`
     - `cargo test -p managym-cards --test observability`
     - `cargo test -p managym --test rules_tests oracle_rulings`
     - `cargo test -p managym --test rules_tests mechanic_rulings -- --nocapture`
     - `cargo test -p managym --test rules_tests cr_citations`
     - `cargo test -p managym-engine --lib state_edit`
     - `cargo test -p managym-cards --test a_c --test d_g --test h_l --test m`
     - `cargo run --locked --manifest-path managym/Cargo.toml --bin semantic_conformance -- coverage --cards "$cards" --seed 24301 --max-commands 128 ...`
  5. Python handoff checks:
     - `uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
     - `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
     - `uv run --no-project python scripts/rulings_census.py --set blb` (plus `--set iko` / whole-catalog)
     - `uv run --no-project python scripts/judge_qa_census.py check`
     - `uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
     - `uv run --extra dev pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`

## Oracle rulings plan (80 WotC rulings total: 53 shared, 27 new)

- **Shared-hash rulings (53):** reuse existing verified witnesses (where they directly test the exact shared rule) for Class levels (`tmt::class_levels_use_the_stack_and_track_each_permanent` + `db19495e8177` out-of-scope), Food subtype/multi-cost/flavor (`ltr::food_is_an_artifact_subtype_and_never_a_creature_type`, `eld::bake_into_a_pie_food_cannot_be_spent_for_two_costs`, `710aaf83f2a7` out-of-scope), Expend (`blb::expend_counts_final_payment_instead_of_mana_value`, `blb::bakersbane_duo_triggers_once_per_listener_at_committed_spell_payment`), Gift (`blb::instants::*`, `blb::into_the_flood_maw_*`, `blb::scrapshooter_*`, `4ece1b60cbfd` out-of-scope), Gossip's Talent flicker token/new-object (`hob::gone_fishing_*`, `blb::instants::parting_gust_*`), and Wishing Well free-cast X=0 / additional costs (`ecl::a_free_cast_*`).
- **New card-specific witnesses (27, all in-scope — 0 new `out-of-scope`):**
  - `blb.blacksmiths_talent`: `404bef1870aa` (L2 illegal target / both illegal / already attached), `c2411b16fbdc` (L3 opponent's Equipment still counts as equipped).
  - `blb.carrot_cake`: `94adf04fb0db` (triggers on own Food sac and external/forage sac).
  - `iko.colossification`: `0a98f1005f2f` (attaching to already-tapped creature still gives +20/+20).
  - `blb.festival_of_embers`: `271f345401b3` (own sac exiles itself), `5ff46c486e48` (destroyed by spell exiles Festival then spell goes to GY), `61a5c09cf750` (blocks own dies triggers for cards & tokens), `f2df0fa1bc79` (discarded card still fires discard/madness triggers and is found in exile).
  - `blb.gossips_talent`: `4c6d287740fa` (L2 pump before resolution fizzles vs pump after resolution stays unblockable), `602a8ccdca75` (L3 triggers per creature, ordered & resolved independently with per-trigger May), `ca7160fe6114` (L3 flickering double-striker removes it from combat before regular combat damage).
  - `blb.heaped_harvest`: `88f2a9569a17` (triggers on sacrifice from any source, not just Food ability).
  - `blb.heirloom_epic`: `08dd82f155a2` (summoning-sick creatures can tap to pay), `71faf2717c63` (cannot tap more than finalized cost; cost increases/reductions adjust cap), `87378af5e1cd` (creature tapped/sacrificed for a mana ability during CR 601.2g cannot also tap to pay cost).
  - `blb.lilypad_village`: `9eea6b7fb250` (Bird/Frog/Otter/Rat leaving battlefield, changing controller, or losing creature types still unlocks activation).
  - `blb.oakhollow_village`: `9e1c744f242e` (Bear entering this turn that later gains Frog receives +1/+1 counter at resolution).
  - `blb.patchwork_banner`: `732288e6f4fb` (entry choice offers only valid creature types, never card types like artifact).
  - `blb.sinister_monolith`: `295aa79a78ff` (beginning-of-combat trigger fires with zero creatures on board).
  - `blb.starforged_sword`: `2dca30af631b` (flying granted after attach wins by timestamp), `d3fce4aa2cce` (conditional "flying while attacking" on creature still lost due to later attachment timestamp), `f53da576e364` (can attach to creature without flying).
  - `blb.sugar_coat`: `6401feeac672` (stops being creature -> Equipment unattaches, non-Food Auras go to GY, Sugar Coat stays), `8f554093952d` (retains name, mana cost, MV, and nontoken status).
  - `blb.tangle_tumbler`: `aa2fe6af1295` (summoning-sick creature tokens and noncreature tokens can pay animation tap cost).
  - `blb.three_tree_city`: `861b06038ad3` (entry choice offers only single creature types, no multi-types, card types, or non-creature subtypes).
  - `blb.wishing_well`: `abf0acf623dd` (cast occurs immediately during reflexive trigger resolution, ignoring sorcery timing, and cannot be delayed).

## Stress shapes

Boards from this batch that can grow offers, solver work, or layer/history scans (for `card-perf`):
1. **Heirloom Epic (`blb.heirloom_epic`) — activation payment solver & manual payment offers:**
   - **Step:** Priority legality check (`activation_operation_payable`) and payment choice step (`help_taps` / `coupled.rs`).
   - **Growth axis:** `N` untapped creatures (including mana dorks and creatures with sacrifice mana abilities) alongside lands and activation cost modifiers; tests whether `creatures_pay_mana` causes combinatorial blowup in `help_taps` / `PaymentSearch` / `coupled.rs`.
2. **Three Tree City (`blb.three_tree_city`) — variable-output `{2}, {T}` mana ability in mana solver:**
   - **Step:** Priority cast/activation feasibility (`PaymentModel` / `coupled.rs`) when Three Tree City is untapped alongside `N` creatures of the chosen type and other lands.
   - **Growth axis:** `N` matching creatures scaling `AddOneColorManaValue` output across 5 colors (and `0` creatures where `{2}, {T}` is net-negative).
3. **Lilypad Village (`blb.lilypad_village`) — `TurnState.entered_characteristics` under mass token/permanent entry:**
   - **Step:** `move_object_with_entry` / `record_entered` and `Game::matching_entries` / `CanonicalTurn` hashing & forks.
   - **Growth axis:** `N` permanents entering in one turn (e.g. token makers, Scute Swarm / Rabbit tokens) while a card reading `HistoryMask::ENTERED_PERMANENTS` is in the match; verify CoW `Arc<Vec<_>>` keeps fork cost O(1) and `matching_entries` linear scan stays fast.
4. **Festival of Embers (`blb.festival_of_embers`) — graveyard spell offers during your turn:**
   - **Step:** Priority legal-action enumeration (`priority_cast_choices`).
   - **Growth axis:** `N` distinct instant/sorcery cards in your graveyard with `additional_costs: [Life(1)]` and `GraveyardInstead` replacement active.
5. **Tangle Tumbler (`blb.tangle_tumbler`) — `Tap(2, token: true)` candidate enumeration:**
   - **Step:** Priority legality check and counted-tap payment choice.
   - **Growth axis:** `N` distinct/interchangeable tokens on battlefield (verifying `counted_tap` fast path and interchangeability collapse).
6. **Gossip's Talent Level 3 (`blb.gossips_talent`) & Stocking the Pantry (`blb.stocking_the_pantry`) — mass simultaneous triggers:**
   - **Step:** Combat damage step (N creatures dealing combat damage -> N ordered `May` flicker triggers) and mass +1/+1 counter placement (e.g. Oakhollow Village / Cathars' Crusade -> N `PutsCountersOn` triggers).
   - **Growth axis:** `N` creatures triggering simultaneously -> trigger-ordering offers and state-hash/fork cost.

## Pass 1 handoff (slice-1 data)
- Committed JSON for all 14 slice-1 cards (generator `/tmp/gen/slice1.py` may be gone; data is in `blb/eld/iko/m11.json`). `build.rs` validation passes (`cargo check -p managym-cards` under locks, fast loop; prints only panic/error lines).
- NOT yet done: `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog` (files currently unformatted by the writer, so diffs are large), Rust tests for the 14 cards (blb.rs/eld.rs/iko.rs/m11.rs), printings refresh.
- Unverified guesses to check in tests: `Sacrificed` trigger `subject:This, per:Object` (Carrot Cake/Heaped Harvest); War Squeak `ApplyContinuous` `{"Restriction":"CantBlock"}`; Hidden Grotto any-color `ChooseOne` of 5 AddMana; Hoarder's Overflow LKI stash count via `Property{Counters:stash}`; Tangle Tumbler `Tap:[{predicate:{token:true},count:2},"Printed"]`.
- Test helpers: `tests/support/{play,game,inspect}.rs` (`cast`, `activate`, `choose_target`, `spend_colorless`, `settle`, `five_color_setup`).

## Pass 2 result (slice-1 done)
- Slice-1 committed: all 14 cards have tests (blb.rs `artifacts_and_auras_part_1`, eld/iko/m11); catalog passes, data formatted. Pass-1 data had omitted every `abilities` (Triggered) entry; now restored for Sharepot, Carrot Cake, Bell, Heaped Harvest, Grotto, Hoarder's Overflow, Monolith, Feather, War Squeak, Charmed Sleep, Colossification. CHECK slice-2 data for the same omission before testing.
- Not yet covered: ruling witnesses for slice-1 (Hoarder's expend/LKI zero, Carrot Cake external sac, Tumbler ruling), printings refresh, rulings ledger. Local helper `settle_taking` in blb.rs mod handles May/LookAndSelect/Scry; tokens cannot be in decklists, create them by casting token makers.
- Next: slice-2 (13 cards + 2 tokens).
- Pass 3 A done (6 cards: 3 Villages, Banner, Three Tree City, Kitnap; commit above). Remaining slice-2: Blacksmith's/Builder's/Gossip's Talent, Festival of Embers, Starforged Sword, Sugar Coat, Wishing Well + tokens token.sword/token.wall_0_4_w_defender. settle_taking now in tests/support/play.rs. Author JSON via /tmp/gen python (may vanish); scryfall lookup from snapshot.
- Pass 4 done: slice-2 complete (all 13 cards + token.sword, token.wall_0_4_w_defender) with tests; 15 `artifacts_and_auras_part_2` tests and catalog (67) pass. Pending witnesses for slice 2 rulings: Blacksmith L2 attach/illegal targets, Builder L3, Gossip L2/L3 flicker rulings, Sugar Coat Aura-to-GY, Festival destroyed-by-spell / death-triggers, Wishing Well Solemnity. Wishing Well test auto-targets self with the free Bolt (settle_taking consumed the target); fine for now. Next: slice-3.
- Pass 5 done: slice-3 (CounterKind::Supply + Stocking the Pantry, commit below) tests pass; catalog+observability pass. Witnesses deferred: opponent/non-+1 counters, 0-supply unactivatable. Next: slice-4 (entered_characteristics + Lilypad Village).
- Pass 6 done: slice-4 (TurnState.entered_characteristics, matching_entries consults entry LKI, Lilypad Village + test) committed. catalog/observability pass; conformance_tests: only the 2 printings-refresh failures. Deferred: Kitnap-steal and Oakhollow-vs-Bear witnesses. Next: slice-5 (creatures_pay_mana + Heirloom Epic) then final handoff (printings refresh, rulings ledger, coverage.py batch report).

## Slice-5 status (pass 8): Heirloom Epic blocked_on creatures_pay_mana-solver
No edits started. `creatures_pay_mana` is a payment-solver change, not a local primitive. Convoke is color-matched and spell-only (`play.rs spell_help`, `Taps::Convoke` in `mana.rs`/`matcher.rs`, `PaymentStep::Convoke` in `coupled.rs`, `help.rs tap_payments`/`mark_help_taps`, `payment.rs` action-index coding ~1149, `Help` ~769). Waterbend is generic-only and taps artifacts too. The new rule needs any untapped creature to pay any owed pip for an activation whose cost also includes `{T}` (so the waterbend fast paths at `mana.rs` ~8120/8160 and `play.rs` ~5870 do not apply), plus `Toward::CreatureMana` through action-index coding, `record_vocabulary`, `policy_input`, `ability_description`. Route to `code` with the slice-5 spec above and rulings `08dd82f155a2`, `71faf2717c63`, `87378af5e1cd`. The other 29 cards are independent; next pass is the final handoff for them.

## Pass 9 (final handoff, part 1)
- Done: extension rebuilt; printings+Scryfall fixtures refreshed (commit "Refresh printings..."); ledger rows added for 58 rulings + zero-ruling `.none.txt` (commit "Close Oracle rulings ledger..."). Census blb/eld/iko/m11: 19 missing, 0 stale, 0 zero-ruling missing.
- 19 rulings still need NEW witness tests (list in `.lf/scratch/ruling_left.txt`; get stubs via `rulings_census.py --set blb --set eld --set iko --set m11 --dump-missing`): Blacksmith's L2/L3 (404bef1870aa c2411b16fbdc), Carrot Cake external sac 94adf04fb0db, Festival 5ff46c486e48 61a5c09cf750 f2df0fa1bc79, Gossip L2/L3 4c6d287740fa 602a8ccdca75 ca7160fe6114, Heaped Harvest 88f2a9569a17, Oakhollow vs Bear 9e1c744f242e, Patchwork Banner 732288e6f4fb, Starforged 2dca30af631b d3fce4aa2cce f53da576e364, Sugar Coat 6401feeac672 (Aura to GY) 8f554093952d, Tangle Tumbler aa2fe6af1295, Three Tree City 861b06038ad3. Add them to `artifacts_and_auras_part_{1,2}` in blb.rs, then append rows.
- Also deferred: Kitnap steal-from-other witness, Supply 0-counter, Hidden Grotto; `cargo check -p managym --features python`; Rust handoff checks (conformance_tests, printings::, catalog, observability, oracle_rulings, mechanic_rulings, cr_citations, state_edit); `coverage.py report --batch` (expect Heirloom blocked); fmt/clippy.

## Pass 10 (final handoff, part 2)
- Done: 19 witnesses in blb.rs (`artifacts_and_auras_part_{1,2}`) + 19 ledger rows; census 0 missing/0 stale. Passed: a_c blb:: (47), conformance_tests, printings::, catalog, observability, oracle_rulings, mechanic_rulings, cr_citations, state_edit, fmt, `cargo check -p managym --features python`. `rules_tests` needs `--features managym/fixtures,managym-test-support/fixtures` with `-p managym -p managym-test-support`.
- Coverage report: 29/30 ready; Heirloom Epic blocked on `creatures_pay_mana-solver` (rulings 08dd82f155a2, 71faf2717c63, 87378af5e1cd) — route to `code`.
- Not added (existing witnesses cover): Kitnap steal-from-other, Supply 0-counter (Stocking the Pantry test), Hidden Grotto.

## Noun inventory

| Noun | Owner | CR rule | Verdict |
|---|---|---|---|
| `CounterKind::Supply` | `managym/state/src/permanent.rs` | CR 122.1 | Keep — distinct named counter (ordinal 82), sparse fact-row projection, zero layout drift. |
| `TurnState.entered_characteristics` | `managym/src/flow/turn.rs` | CR 603.6a, 400.7 | Keep (narrowed) — `Option<Arc<Vec<PermanentLki>>>` with `PermanentLki.object` as single identity owner, `CR 603.6a, 400.7` citations, wired into `CanonicalTurn` and `interchangeable.rs`. |
| `creatures_pay_mana` / `Toward::CreatureMana` | Deferred (not on branch) | CR 602.2b, 601.2f–h | Defer — missing solver mechanic; Heirloom Epic stays blocked on `creatures_pay_mana-solver`. |

## Review targets

Review pass 2 (HEAD `24d57c0b3`) verified all 7 Pass 1 targets — **all met**, returning **advance** (concept pass skipped: no new concept added since Pass 1, and all cross-consumer checks pass):

1. **[MET] Fix `iko.colossification` Scryfall printing (`b7b8e0b30`):**
   - Switched `managym/cards/data/iko.json` to regular `iko` #148 (`7b6e6f2a-5015-44c6-aa8d-85188494d1a6`), refreshed `iko.tsv` and `iko.jsonl`, deleted spurious `piko.jsonl`, moved witness `colossification_grows_even_an_already_tapped_creature` into `managym/cards/tests/cards/iko.rs`, and updated `oracle_rulings/iko.jsonl`. `tests/infra/test_check_scryfall.py` and `h_l iko::colossification` (2 passed) pass.
2. **[MET] Fix `blb.builders_talent` Level 3 target predicate & add L2/L3 tests (`b7b8e0b30`):**
   - Added `"none_of": [{"card_type": "Creature"}, {"card_type": "Land"}]` to Level 3's `spec`. Added `builders_talent_level_three_returns_only_noncreature_nonland_permanents` (verifying `Short Bow`/`Mox Opal` offered and `Walking Ballista`/`Courser of Kruphix`/`Treasure Vault`/`Hill Giant` rejected) and `builders_talent_level_two_ignores_creatures_and_lands`.
3. **[MET] Fix `blb.heaped_harvest` fail-to-find shuffle & add search tests (`b7b8e0b30`):**
   - Added `"if_declined": ["ShuffleLibrary"]` on `SelectCards` inside `May` and verified both declined `May` (library unchanged) and failed search (library shuffled) in `heaped_harvest_shuffles_after_a_failed_search_but_not_a_declined_one`.
4. **[MET] Fix `blb.hidden_grotto` mana ability shape & replace hollow test (`b7b8e0b30`):**
   - Moved `{T}: Add {C}` into `"mana_abilities": [{"mana": "{C}"}]` matching `dmu.crystal_grotto`. Replaced the hollow test with `hidden_grotto_surveils_taps_for_colorless_and_filters_any_color` covering Surveil 1 bin/keep, `{T}: Add {C}`, and `{1}, {T}: Add any color`.
5. **[MET] Clean up `TurnState.entered_characteristics` and cover edge cases (`57be5bf2f`):**
   - Narrowed `TurnState.entered_characteristics` to `Option<Arc<Vec<PermanentLki>>>` and `CanonicalTurn.entered_characteristics` to `&'a [PermanentLki]`, fixed citations to `CR 603.6a, 400.7` (`cr_citations`: 3 passed), wired `interchangeable.rs::same_permanent_state_cheap`, and added `lilypad_village_ignores_a_bear_that_became_a_frog_after_entering`, `lilypad_village_counts_an_otter_token_after_sugar_coat`, and `lilypad_village_entry_history_survives_snapshot_restore`.
6. **[MET] Cover untested printed abilities & negative/ruling edge cases in `blb.rs` (`78d3d4f9b`):**
   - Added 10 targeted tests covering `sinister_monolith` (draw + sorcery restriction), `tangle_tumbler` (`{3},{T}` counter), `hoarders_overflow` (`Expend(4)` + 0-stash sacrifice), `blacksmiths_talent` (L2 attach, 0-creature, illegal-target fizzle `404bef1870aa`, L3 opponent's turn), `stocking_the_pantry` (opposing creature / non-+1/+1 / 0-supply negatives), `wishing_well` (wrong-MV rejection), and `festival_of_embers` (`own_turn_only`). Remaining low-risk sub-cases recorded as notes in `## Deferred findings`.
7. **[MET] Run full post-fix handoff checks at final HEAD (`24d57c0b3`):**
   - Verified directly in Pass 2: `scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv` (29/30 ready, 1 blocked: Heirloom Epic — `creatures_pay_mana-solver`, 0 problems); `scripts/rulings_census.py --set blb --set eld --set iko --set m11` (1221 tested, 0 missing, 0 stale); `scripts/judge_qa_census.py check` (0 missing, 0 stale); `scripts/public_api.py check`; `pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py tests/semantic/test_text_observation.py` (340 passed); `pytest tests/model/test_input_readings.py tests/model/test_admission.py tests/model/test_pinned_pilot.py` (10 passed); `cargo fmt --all -- --check`; `printings::` (4), `catalog` (67), `observability` (120), `a_c blb::artifacts_and_auras` (63), `d_g eld::charmed_sleep` (1), `h_l iko::colossification` (2), `m m11::sword_of_vengeance` (1), `conformance_tests` (6), `rules_tests` (`oracle_rulings_ledger_is_valid`, `cr_citations` 3). Pass 1 handoff also ran `cargo clippy --workspace --all-targets`, `state_edit`, `mechanic_rulings`, and `semantic_conformance -- coverage` at `24d57c0b3`.

## Deferred findings

- **Two-decision observability gap for changed/departed entries (separate outcome):** Between Decision 1 (Frog enters) and Decision 2 (Frog becomes a Food via Sugar Coat or dies while Lilypad Village is in hand or tapped), `Observation` / `PolicyInput` / `text_observation` / `Academy` carry `PermanentData.entered_this_turn` only on live permanents with their current characteristics (`observability.rs:945`), so the historical entry type disappears until Lilypad Village's legal offer appears. Projecting turn-entry history across all `PermanentsEnteredThisTurn` cards belongs to a dedicated policy/observation Task.
- **Heirloom Epic (`creatures_pay_mana-solver`, separate outcome):** Remains blocked on the missing activation creature-tap mana-payment solver mechanic (rulings `08dd82f155a2`, `71faf2717c63`, `87378af5e1cd`; 29/30 ready, 1 blocked). Listed in PR #1300 body alongside the slice-5 blocker details.
- **`external_position.rs` entry-LKI omission (dropped):** External positions only carry a boolean `entered_this_turn` per live permanent and do not have historical entry characteristics; `matching_entries` cleanly falls back to live characteristics when `entered_as` is `None`. (The earlier simultaneous-entry batch snapshot order note was fixed in `c0ab48cb7`.)
- **`interchangeable.rs` entry-LKI comparison breadth (dropped):** `same_permanent_state_cheap` compares `copiable`, `transforms`, `creature_types`, `keywords`, and `granted_abilities` on `entered_characteristics`, omitting `battlefield` (`types`/`subtypes`/`colors`), `power`/`toughness`, `counters`, and `designations`. Only observable if two copies of a `PermanentsEnteredThisTurn { another: true }` card entered under different transient non-creature-type layers and later converged to identical current state; no BLB 1 card uses `another: true`.
- **Minor additional witness sub-cases (dropped):** `blb.stocking_the_pantry` 2 counters in 1 event -> 1 supply / opponent putting +1/+1 counter on your creature, `blb.wishing_well` `CountersPut` guard on source departure before resolution, and `blb.builders_talent` L2 simultaneous-batch trigger rely on shared engine primitives already verified elsewhere.

## Review pass 1 fixes (progress)
- Targets 1-4 done (commit b7b8e0b30): Colossification printing + witness moved to iko.rs, Builder's Talent L3 none_of + L2/L3 tests, Heaped Harvest if_declined shuffle + test, Hidden Grotto mana_abilities + real test; test_check_scryfall passes.
- Target 5 done (next commit): `entered_characteristics` is `Vec<PermanentLki>`, CR 603.6a/400.7 cite, `same_permanent_state_cheap` compares entry lki; Lilypad Bear-becomes-Frog negative, Otter-token+Sugar Coat, snapshot-restore tests pass.
- Remaining: target 6 (untested abilities/edge cases in blb.rs) then target 7 (full handoff checks: fmt, clippy, conformance_tests, printings::, catalog, observability, rules_tests, state_edit, d_g eld::, h_l iko::, m m11::, semantic_conformance coverage, coverage.py, rulings_census, judge_qa_census, public_api, test_card_coverage_audit; extension rebuilt already at b7b8e0b30 plus src edits need rebuild).
- Target 6 done (78d3d4f9b): 10 new witnesses in blb.rs (Monolith, Tumbler, Hoarder's x2, Blacksmith L2 attach/no-creature/illegal-target + L3 opp turn, Pantry negatives, Wishing Well MV mismatch, Festival own-turn). Not covered: Wishing Well CountersPut guard (no counter-prevention card in catalog) and Pantry two-counters-one-event (no cheap fixture).
- Target 7 done at final code HEAD 24d57c0b3 (+ plan note): extension rebuilt, fmt clean, clippy warnings only, conformance/printings/catalog (blb.json canonicalized)/observability/rules_tests/state_edit/blb/eld/iko/m11/semantic_conformance coverage pass; coverage.py (Heirloom Epic blocked only), rulings_census (0 missing), judge_qa_census, public_api, card_coverage_audit + check_scryfall pass.

## Compression handoff at 608735bd52b52412d4caf9a7ce9f37686ff9e6fb

Shared TurnState::entered_as between predicate and interchangeability checks. Removed settle_taking and used the existing choice helpers. The first focused run caught Wishing Well declining its cast window. The test now selects Bolt and targets the opponent directly. Both Colossification cases run under the Oracle-linked name.

- Final focused tests passed (63 BLB, 1 ELD, 1 IKO with both tap states, 1 M11). Changed-file rustfmt and git diff --check passed.
- Rust handoff passed (4 printings, 67 catalog, 120 observability, 6 conformance, 1 Oracle ledger, 2 mechanic rulings, 3 CR citations, 29 state edits). Package-only rules_tests initially lacked Scenario snapshot/restore. Rebuilt with --features fixtures,managym-test-support/fixtures and ran the binaries outside the build locks.
- Release extension rebuilt. Printing and Scryfall inputs unchanged from the previous refresh. Infrastructure checks passed (88), text observation labels/fields (20), model input readings (5).
- Batch report before census found 29 printed, eligible and ready, 1 blocked (Heirloom Epic, creatures_pay_mana-solver), no problems. TRK trophy corpus warning is informational. Catalog census snapshot 2026-12-27T10:00:33.386+00:00 (6493 cards, 16357 tested rulings, 1 ignored, 245 needs, 888 out of scope) found zero missing or stale rows. Judge Q&A found zero missing or stale rows.
- Logs in .lf/scratch/compress.log and compress-rules.log. Prior deferred findings remain open.

## Card performance at 608735bd5 against 27fa9e8f3

mini-heart, default uninstrumented release examples, same package selection and default workloads, sccache and both locks in plan order with one job per Task brief. Ran executables after releasing locks under /usr/bin/time -l. Base archived from the main merge base including content/semantic. First build lacked that setup fixture. Discarded a stress run that reused the base catalog. Rebuilt all changed crates and checked blb.stocking_the_pantry in both head binaries and absent from base. Stress uses a separate target. Outputs in .lf/scratch/perf/.

| workload | base instructions | head instructions | change | base / head seconds |
|---|---:|---:|---:|---:|
| bench_steps | 25,847,206,194 | 25,856,189,023 | +0.035% | 3.176 / 3.196 |
| bench_search | 275,355,661,748 | 275,589,112,365 | +0.085% | 51.739 / 43.590 |

Steps matched at 512 games, 119452 steps, zero capped, digest 143573614047661880. Search matched action counts, cap hits, digests (seeds 1–3 respectively 315857608085864485, 4742163620004439216, 17561986124750677614) and all three BLAKE3 score digests. Shared-host wall times are descriptive only. Leave paired Linux timing to Engine Budget. The small instruction increases alone don't identify a global regression. zones.rs gates snapshots on ENTERED_PERMANENTS. Check the extra history test per entry and empty history bookkeeping if profiling shows meaningful absent-mechanic cost.

### Stress results and engine-measure scope

Release bench_states with benchmark feature, default layers, seven sequential samples. Median microseconds at N = 4 / 8 / 16. Raw sample*.ndjson and summary in .lf/scratch/perf. No Heirloom Epic definition or payment solver exists to benchmark. Leave that board with the dependency in slice 5.

| board and checkpoint | median µs | witness |
|---|---|---|
| city-rabbits priority actions | 10.88 / 12.00 / 17.12 | 12 solver calls, one plan each. Hill Giant castable. Zero-Rabbit control 1.13 µs with no cast |
| festival-spells priority actions | 6.46 / 9.33 / 17.54 | 7 / 11 / 20 offers including graveyard casts |
| tumbler-tokens activation | 24.75 / 24.38 / 28.50 | identical tokens skip through payment to priority |
| tumbler-distinct activation | 10.50 / 11.92 / 15.25 | 4 / 8 / 16 payment choices |
| gossip-hits damage | 25.29 / 34.88 / 54.21 | 4 / 8 / 16 trigger choices, order fork 2.33 / 2.58 / 3.33 |
| pantry-counters resolution | 18.08 / 21.88 / 31.50 | 4 / 8 / 16 trigger choices, order fork 2.21 / 2.42 / 3.04 |
| lilypad-rats resolution-trigger | 28.96 / 44.79 / 87.67 | 4 / 8 / 16 boards |
| vren-rats resolution-trigger | 23.04 / 29.00 / 42.08 | one board each |

Route optimize for Lilypad Village. Reproduce with bench_states lilypad-rats vren-rats --sizes 16,32,64 --layers actions,step,clone. Seven-run medians in rats*.ndjson. For 4× the entrants, step:resolve grew 7.77× (85.04 / 213.04 / 660.42 µs), rebuilding 16 / 32 / 64 boards. The existing Vren comparison has different lands and no Village. It took 44.29 / 67.71 / 118.75 µs with one board each. Both had N source plans. Fork times tracked one another (2.42 / 2.88 / 3.92 vs 2.42 / 2.83 / 4.04 µs).

### Engine measurement at 532928cb7

Reused the card-perf pair above against 27fa9e8f3. The last commit changes only bench_states fixtures. Sampled the same uninstrumented release head executables with macOS sample at 1 ms. Compared profile.steps and profile.search with both saved logs. All workload counts, caps, result and score digests match. Use the unsampled logs for instructions and timing.

- perf/steps.sample, 2 seconds, 1,466 main-thread samples. Leading leaves include Observation::permanent_data (130), memmove (86) and project_full_board (43).
- perf/search.sample, first 10 seconds, 7,423 main-thread samples. Leading leaves include priority_actions (266), evaluate_board (167) and perform_state_based_batch (142). Neither default workload isolates meaningful entry history overhead. No branch regression established for these shared paths.
- perf/lilypad.sample, release benchmark fixture, sizes 4 through 64, actions,step,clone. Of 93 main-thread samples, the 33-sample resolve_top_of_stack subtree includes 29 in commit_zone_move and 28 in snapshot_permanent → layer_view, with 27 in one layer_board frame. Small sample, corroborated by exact board counts. perf/verify.ndjson reproduces the 16/32/64 counts above and all seven runs' digest d403383a75ca3901c8670b0b2da1d638bbe3fac78b14c74731f2cbb2df1df536.

#### Slice 1 — Share layer evaluation for simultaneous entries

Hypothesis. In zones.rs each inserted permanent invalidates the board before identity.rs snapshots its entry characteristics. Evaluating one settled board for a simultaneous token batch should remove the repeated scans of a growing battlefield.

Delete the per-object snapshot call on that batch path. Use the existing event batch boundary in proposed_event.rs to collect successful entrant ObjectIds in order, capture all facts from the same board before writing history, then record them before any dependent trigger or choice reads them. Keep the ENTERED_PERMANENTS guard. Preserve eager capture for sequential moves and any path with an intervening reader. Never share across separate events or replace entry facts with later or departure characteristics.

Focused check. Run the lilypad_village_ tests in managym/cards/tests/cards/blb.rs. Cover simultaneous entrants affected by a shared static, separate entries with an intervening change, replacement preventing entry, original controller and appearance, snapshot restore, fork isolation and replay. Repeat the seven paired fixture runs above. Require constant board builds across sizes, lower median resolution cost at 64, unchanged fixture digest and one board for Vren alone. Repeat both default release workloads with matching actions, caps and digests. Preserve complete ordered offers, observations, skip_trivial and debug assertions.

Stop there. The nested entered_as lookup in value.rs and turn.rs has quadratic worst-case comparisons, but measured actions cost only 1.75 / 2.50 / 4.25 µs and no distinct lookup hotspot appeared. Reconsider only with fresh profile evidence after the batch change.

#### Slice 1 result at 532928cb7 — advance for replanning

Rejected and reverted shared capture. The assumption that the same simultaneous board preserves entry history failed. In a focused debug run of a_c with Lilypad Village added to the Vren three-Rat fixture, all four lilypad_village_ tests and vren_rats_scale_with_each_other_rat passed before and after. Live Rats ended at 4/4 in both. Recorded entry stats and snapshot state_digest differed.

- Eager capture recorded 2/2, 3/3, 4/4. Digest 7db6d57463775b18602e869a0c68bafb14b65fba58ac5f5b836869e6fe6d7c80.
- Shared capture recorded 4/4, 4/4, 4/4. Digest 0debb05fd8676eff85270b406cb00547a11e7aab2f0c395ad9e2346dbbfffeb5.

Reproduce locally with the blb.rs hunk of .lf/scratch/entry-trial.patch followed by bash .lf/scratch/check-rats.sh, then apply the two flow hunks and repeat. See before-rats.log and after-rats.log in scratch. identity.rs snapshots layer power and toughness into PermanentLki. state/hash.rs serializes the full entered_characteristics slice. bench_states includes state_digest in surface. Stopped at the debug digest failure before release measurements. No performance claim. Replan around preserving prefix facts or handle simultaneous entry as a separate rules and replay compatibility decision with renewed evidence. Keep the digest gate intact. No additional Work per brief.

### Performance review pass 1 at 532928cb7 — `iterate`

- **What held:**
  - Uninstrumented release `bench_steps` (`25,847,206,194` -> `25,856,189,023` retired instructions, `+0.035%`, matching digest `143573614047661880`, 512 games, 119,452 steps, 0 capped) and `bench_search` (`275,355,661,748` -> `275,589,112,365`, `+0.085%`, matching action counts, 0 cap hits, all 3 seed digests and BLAKE3 score digests) show no global regression vs merge base `27fa9e8f3`.
  - Default profiles (`steps.sample`, `search.sample`) are dominated by pre-existing global engine paths (`Observation::permanent_data`, `project_full_board`, `priority_actions`, `evaluate_board`, `perform_state_based_batch`), with no branch-introduced hotspot; keep out of scope here (no additional Work per brief).
  - Six of seven BLB 1 stress boards (`city-rabbits`, `festival-spells`, `tumbler-tokens`, `tumbler-distinct`, `gossip-hits`, `pantry-counters`) scale linearly with 1 board build.
  - Slice 1 correctly declined to claim a behavior-identical speedup when `state_digest` changed on `vren_rats_scale_with_each_other_rat + Lilypad Village`.
- **What did not hold (why `iterate`):**
  - No optimization landed on HEAD (`532928cb7`). The branch-introduced O(N²) superlinear regression in `lilypad-rats` remains unfixed: `step:resolve` grows `7.77×` for `4×` entrants (`85.04 / 213.04 / 660.42 µs` at `N = 16 / 32 / 64`, rebuilding `16 / 32 / 64` layer boards vs `vren-rats`'s `44.29 / 67.71 / 118.75 µs` and `1 / 1 / 1` board; 28/33 `resolve_top_of_stack` samples in `commit_zone_move -> snapshot_permanent -> layer_view -> layer_board`).
  - **Root cause of Slice 1's digest shift:** `entered_characteristics` does **not** exist on `main` (`27fa9e8f3`); it was added on this unmerged branch (`57be5bf2f`). Recording `[(2,2), (3,3), (4,4)]` for Vren's three simultaneously-entering Rat tokens was an unmerged **CR 603.6a / 611.3c rules bug** caused by eager per-event snapshotting inside `zones.rs::commit_zone_move` (already noted in Review Pass 2 `Deferred findings`), NOT a `main` replay invariant to preserve. Under CR 603.6a / 611.3c, simultaneous entrants see each other as they enter (all three Rats enter as `4/4`). Do **not** preserve the buggy prefix facts `[(2,2), (3,3), (4,4)]`.
  - `commit_zone_move` has a single caller in the entire workspace (`proposed_event.rs::commit_proposed_event` inside `commit_batch`; even `move_object_with_entry` wraps a 1-event `EventBatch`), and `record_entry_characteristics` only calls `note_turn_or_stack_write` (which does not invalidate `DerivedCache.board`).

#### Slice 2 complete at c0ab48cb7 — advance. Snapshot committed entrants together in advance_event_batch. 788 debug checks passed, 1 ignored, fmt passed. Lilypad boards 1/1/1, 64 Rats 660.42 → 167.08 µs, seven paired digests bfaaa05484b96481b5f1a53fd4526e17d35f04e257846de3efc6f6d035e45b1d after correcting branch-only prefix facts. Main workload digests match, instructions +0.007% / +0.088%. See .lf/scratch/perf/helper-results.md for trials, profile and verification. Heirloom Epic remains blocked separately.

### Performance review pass 2 at c0ab48cb7 — `advance`

- **What held:**
  - **Superlinear regression eliminated with real speedup:** Extracting `snapshot_batch_entries` in `managym/src/flow/proposed_event.rs::advance_event_batch` (after `refresh_control()` and `record_entering_blockers()`, gated on `HistoryMask::ENTERED_PERMANENTS`) and removing eager per-move snapshotting from `zones.rs::commit_zone_move` collapsed `lilypad-rats` `step:resolve` layer board builds from `[16, 32, 64]` to `[1, 1, 1]`. Seven-run medians (`rats0..6` -> `helper-rats0..6`) dropped from `85.04 / 213.04 / 660.42 µs` (`7.77×` for `4×` entrants) to `53.33 / 86.92 / 167.08 µs` (`3.13×`, **3.95× faster at N=64**). A fresh back-to-back paired run of saved release binaries confirmed `95.58 / 232.04 / 708.04 µs` -> `60.17 / 88.04 / 145.50 µs` (`2.42×`, **4.87× faster at N=64**, total process retired instructions `730,767,176 -> 687,165,588`, `-43.6M`), closely tracking `vren-rats` (`75.00 / 73.67 / 134.33 µs`, `boards = [1, 1, 1]`).
  - **No global regression, exact main digests:** Uninstrumented release `bench_steps` vs merge base `27fa9e8f3`: `25,847,206,194 -> 25,849,006,299` retired instructions (`+0.007%`, down from `+0.035%`; fresh paired re-run `25,929,934,205 -> 25,930,271,709`, `+0.0013%`), matching 512 games / 119,452 steps / 0 capped / digest `143573614047661880` (extracting the helper avoided the repeatable `+0.55% / +0.64%` instruction increase seen in the inline trial). `bench_search`: `275,355,661,748 -> 275,597,492,726` retired instructions (`+0.088%`), all 3 seed digests (`315857608085864485`, `4742163620004439216`, `17561986124750677614`), all 3 BLAKE3 score digests, action counts, simulations, and 0 cap hits match identically.
  - **No semantic regressions:** The `bench_states` digest shift (`d403383a...` -> `bfaaa054...`) reflects fixing the unmerged branch-only CR 603.6a / 611.3c bug (`[(2,2),(3,3),(4,4)]` -> `[(4,4),(4,4),(4,4)]` for simultaneous Vren Rats, covered across cold restore by `lilypad_village_records_simultaneous_rats_at_full_size` in `managym/cards/tests/cards/blb.rs`). Audited `snapshot_batch_entries`: `commit_zone_move` has a single caller (`commit_proposed_event` inside `advance_event_batch`), replaced/non-battlefield arrivals are filtered via `result.committed` and `snapshot_current_permanent`, empty batches skip `record_entry_characteristics`, and `actions`/`clone`/`step:activate` outputs and witness digests (`8821116574094278207`) are unchanged.
  - **Other stress boards:** All 6 remaining BLB 1 stress boards (`city-rabbits`, `festival-spells`, `tumbler-tokens`, `tumbler-distinct`, `gossip-hits`, `pantry-counters`) already scale linearly with 1 board build.
- **Ruled out / out of scope (no worthwhile branch headroom remains):**
  - `helper.sample` shows 22 of 42 `resolve_top_of_stack` samples in the single remaining `layer_board -> evaluate_board` build (dominated by `layers::build_seed` cloning `StaticAbility`/`EffectValue`/`ObjectSelector` across 64 Rat tokens, shared with `vren-rats`). That and the default-workload leaders (`Observation::permanent_data`, `project_full_board`, `priority_actions`, `evaluate_board`, `perform_state_based_batch`) are pre-existing global engine paths outside this card-perf branch (no additional Work per brief).
  - `matching_entries` / `TurnState::entered_as` linear lookup is `1.88 / 2.79 / 4.50 µs` (`2.39×` for `4×` entrants) and only 2 of 354 samples in `helper.sample` — not worth complicating.
- **Deferred to CI:** Linux paired wall-clock timing via `Engine Budget`.
