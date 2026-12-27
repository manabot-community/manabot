# DSK 3 — Duskmourn Instants and Sorceries (36 cards)

Task `75df59` · Starting snapshot `a90dd059c7` (reconciled on `HEAD` `3ff111fc39`).
Batch manifest: `.lf/scratch/batch.tsv` (36 assigned Oracle IDs, 0 already admitted, 0 blocked, 0 cross-engine refactors).

## Environment & Locks

- **Host**: Local MacBook (2 dedicated local worker slots).
- **Native build lock**: Prefix every Cargo build, test, and Maturin extension rebuild with:
  ```bash
  /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 <cmd>
  ```
- **Build cache & Python**: `uv run --no-sync`, `sccache`, bounded fixtures only, leave >= 1/8 host RAM free.
- **Local Scryfall bulk snapshot**: `/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz`.
- **Coverage target / `review.jsonl` note**: `dsk` is not yet a recorded target list in `.lf/wave/coverage/targets.tsv`, and none of the 36 assigned Oracle IDs appear in `.lf/wave/coverage/review.jsonl`. Per `managym/cards/tests/cards/README.md` and `docs/development.md`, leave `.lf/wave/coverage/review.jsonl` untouched when admitting cards.
- **Limited closure**: Does not apply — DSK is still in progress across multiple batches; no unrelated admissions (specifically, do not admit `Altanak, the Thrice-Called` for `Say Its Name`).
- **0.4.x compatibility**: Append any new enum variants (`How::Revealed`), default-omit new optional struct fields (`PaymentCost::ExileFromGraveyard { another }`), preserve both `card_frames` layouts, replay digests, and all quality gates.

## Shared mechanisms

### 1. Conditional numeric expressions (`EffectValue::If`) — unlocks `Let's Play a Game`

- **CR rule & noun**: CR 700.2a / 601.2b ("choose one" vs "choose one or more instead" based on a condition checked as modes are chosen) and CR 608.2h (conditional numeric expressions evaluated at announcement or resolution).
- **Reference engines**:
  - **Phase** (`9afbeabdbb819761a01ea3b4b3267247befe4f8d`): `crates/engine/src/game/casting.rs:23415-23445` uses `ModalSelectionCondition` (`crates/engine/src/types/ability.rs`) to gate extra modes when a condition holds at announcement.
  - **Forge** (`068513f95dba4820cd02d9c7c96581559f364fda`): `forge-gui/res/cardsfolder/l/lets_play_a_game.txt` sets `MinCharmNum$ 1 | CharmNum$ Count$Delirium.3.1`, expressing the mode cap as a conditional integer value (`3` if Delirium else `1`).
  - **XMage** (`2fa03deedc0950efa2a41563ea01c86823962524`): `Mage.Sets/src/mage/cards/l/LetsPlayAGame.java` calls `getModes().setMoreCondition(3, DeliriumCondition.instance)` (`Mage.Tests/.../DeliriumTest.java` tests card-type counting, spell-on-stack exclusion, DFC front-face-only counting, and Aura-on-battlefield timing).
- **Single owner**: `EffectValue::If { condition: Box<Condition>, then: Box<EffectValue>, otherwise: Box<EffectValue> }` in `managym/state/src/ability.rs`. `Modes.up_to` ALREADY takes `Option<EffectValue>` and evaluates `self.effect_value(limit, &frame)` at announcement in `managym/src/flow/modes.rs:46-56`. Adding `EffectValue::If` avoids adding a parallel conditional-mode field onto `Modes` (or overloading `WhenKicked`) and composes cleanly across `Modes.up_to`, `DealDamage`, `DrawCards`, `CostModification`, etc.
- **Hot path & size**: Boxed fields keep `EffectValue` within its size ceiling; `Modes` evaluation already avoids heap allocation when `up_to` is `None`.
- **Managym choice & announcement timing**:
  - `Let's Play a Game` uses `Modes { min: 1, up_to: Some(EffectValue::If { condition: Delirium, then: 3, otherwise: 1 }), modes: [m0, m1, m2] }`.
  - Verify CR 601.2a -> 601.2b timing in `managym/src/flow/play.rs` (`spell_mode_selection`): when casting `Let's Play a Game` from the graveyard (e.g. via `Walk-In Closet // Forgotten Cellar` or Flashback) where it was the 4th card type (Sorcery) in the graveyard, moving it onto the stack in CR 601.2a leaves 3 card types in the graveyard before CR 601.2b mode selection, so only 1 mode is offered (not 1–3). Also verify `value_reads_zones` in `managym/state/src/cost_modification.rs` handles `EffectValue::If`.
- **Consumer projection**:
  - `managym/state/src/ability.rs`: `Walk`, `Authoring`, `CatalogBin`, `Serialize`, `reads()`, `needs()`.
  - `managym/src/flow/value.rs`: evaluate `Condition` via `env.game()`/`ValueEnv` (using `Game::condition_holds` in `GameValueEnv` or a `ValueEnv::condition` hook so announcement/resolution/static callers stay consistent).
  - `managym/src/agent/ability_description.rs`: describe `EffectValue::If` in text and mode-header wording (`Choose one, or up to three if ...`).
  - `managym/src/cards/tokens.rs` / `managym/src/policy_input/`: definition-derived program tokens via `Walk` + `Serialize`; register witness in `observability.rs` / `record_vocabulary.rs`.
  - `Observation`, `Experience`, `text_observation`, `Academy`: chosen modes already project via `StackObject.modes` and `Action::ChooseMode` / `Action::Decline` offers; verify both `card_frames` layouts.
- **Rust fixture scenarios**:
  1. Without Delirium (3 types in GY): only 1 mode may be chosen (immediate completion after 1 pick; `Decline` never offered before 1 pick; no 2nd mode offered).
  2. With Delirium (4+ types, including multi-type cards like an Artifact Creature + Instant + Sorcery): 1, 2, or 3 modes may be chosen in printed order (each subset legal, `Decline` finishes after >= 1 mode).
  3. Casting `Let's Play a Game` from the graveyard (via Flashback / graveyard play grant) when it is the sole Sorcery making 4 types: CR 601.2a moves it to the stack first, so Delirium is false at CR 601.2b and only 1 mode is offered.
  4. DFC in graveyard counts only front-face card types (XMage `DeliriumTest::noDeliriumWithDoubleFacedCardsTest`).
  5. Both `card_frames` layouts, `text_observation`, fork isolation, and snapshot replay parity.

### 2. Paid-cost reveal contribution & departed paid-card inspection (`How::Revealed`, `Union` over `Paid`, departed `Paid(How::Discarded)`) — unlocks `Monstrous Emergence` & `Grab the Prize`

- **CR rule & noun**:
  - CR 118.1 / 601.2b / 701.20a: revealing a card from hand as an additional cost (`CostComponent::Reveal`) is distinct from the `behold` keyword action (CR 701.4a). Do NOT overload `PaymentCost::Behold` for `Monstrous Emergence`.
  - CR 608.2h / 400.7: when an effect reads a characteristic of an object chosen, revealed, or discarded to pay a cost, it reads live characteristics if the object is still in that zone, or last known information (printed/card characteristics for a hand/graveyard card, battlefield LKI for a permanent) if it left before resolution.
- **Reference engines**:
  - **Phase** (`9afbeabdbb819761a01ea3b4b3267247befe4f8d`): `crates/engine/src/types/ability.rs:1028-1053` (`CostPaidObjectSnapshot`) captures `(object_id, lki, incarnation)` at cost-payment time; `casting.rs:32506, 37725-37736` keeps `AbilityCost::Reveal` distinct from `AbilityCost::Behold`; `casting.rs:39885-40001` preserves discarded-card LKI across later zone moves.
  - **Forge** (`068513f95dba4820cd02d9c7c96581559f364fda`): `forge-game/src/main/java/forge/game/cost/Cost.java:522-537` keeps `RevealOrChoose<...>` (`new CostReveal(..., "Hand,Battlefield")`, used by `monstrous_emergence.txt`) distinct from `CostBehold` (`CostBehold.java`); `grab_the_prize.txt` uses `Discard<1/Card>` with `Discarded$Valid Card.nonLand`.
  - **XMage** (`2fa03deedc0950efa2a41563ea01c86823962524`): `MonstrousEmergence.java` defines a dedicated `MonstrousEmergenceCost` storing the chosen permanent or revealed card; `GrabThePrize.java` checks `DiscardCardCost::getCards` for `!card.isLand(game)`.
- **Single owner**:
  - `How::Revealed` appended to `How` in `managym/state/src/payment.rs` (append-only preserves every existing `How` discriminant and token).
  - `CostComponent::Reveal(_)` in `managym/src/flow/payment.rs:2221` calls `receipt.contribute(object, How::Revealed, Toward::Printed)` alongside `self.reveal_hand_cards(player, &[object])`.
  - `GameValueEnv::property` in `managym/src/flow/resolution.rs:948` recurses into `ObjectSelector::Union` when its members include `ObjectSelector::Paid(_)` (using `paid_property`, which already reads live permanent -> battlefield LKI -> live card -> `departed_card_property`).
  - `GameValueEnv::objects` in `managym/src/flow/resolution.rs` handles `ObjectSelector::Matching { of: Paid(How::Discarded), in_zone: None, .. }` by inspecting `retained_base` when `paid_appearance` is `None` (a discarded card subsequently exiled from graveyard before resolution), while keeping `Game::select(Paid(How::Discarded))` live-only so movement verbs never revive departed cards.
- **Hot path & size**: `How` remains a 1-word `Copy` enum; `PaymentReceipt` already holds `contributions: Vec<Contribution>` inside `Option<Arc<Paid>>` (zero overhead on empty receipts).
- **Managym choice**:
  - `Monstrous Emergence`: `AdditionalCost::Pay(PaymentCost::AnyOf([PaymentCost::Choose(creature you control), PaymentCost::Reveal(creature card)]))` + `DealDamage { amount: Property(Union([Paid(Chosen), Paid(Revealed)]), Power, Sum), what: Target(creature) }`. Notice `Monstrous Emergence` itself is the damage source (`by: None`, matching Oracle text `"Monstrous Emergence deals damage..."`).
  - `Grab the Prize`: `AdditionalCost::Pay(PaymentCost::Discard)` + `DrawCards(2)` + `If(Compare(Objects(Matching(Paid(Discarded), nonland)), Ge, 1), [DealDamage(2, Players(EachOpponent))])`.
- **Consumer projection**:
  - `How::Revealed`: add arms in `ability_description.rs`, `effect_execution.rs`, `execution_note.rs`, `record_vocabulary.rs`, `policy_input/mod.rs` (`AnswerLabel::Revealed`), `policy_input/words.rs`, and `payment.rs:4967` (`unreachable!("not a source cost")`).
  - Privacy (`known_hand` / `known_decklist` / `Observation` / `Academy`): revealing a creature card from hand updates opponent's public hand knowledge (`reveal_hand_cards`) at cast time without leaking other hand cards; choosing a battlefield creature reveals nothing from hand. Verify both viewers in `Observation`, `PolicyInput` (both `card_frames` layouts), `text_observation`, and `DecisionContext`.
- **Rust fixture scenarios**:
  1. `Monstrous Emergence` choosing a battlefield creature: deals its current power at resolution (buffed/debuffed in response changes damage).
  2. `Monstrous Emergence` choosing a battlefield creature that leaves the battlefield in response: uses LKI power as it last existed on the battlefield (WotC ruling).
  3. `Monstrous Emergence` revealing a creature card from hand: deals its power (including `*/*` CDA creature card in hand), reveals the card publicly to opponent (`known_hand`), and still deals its power if the revealed card leaves hand in response (e.g., instant-speed discard or flash cast).
  4. `Monstrous Emergence` cannot be cast with no creature on battlefield and no creature card in hand; casting with both offers both branches cleanly under `skip_trivial`; copying the spell (`Leyline of Resonance` / `Fork`) retains the chosen/revealed contribution (CR 707.10).
  5. `Monstrous Emergence` damage source is `Monstrous Emergence` itself (e.g., protection from green prevents it, not the chosen creature's color/deathtouch/lifelink).
  6. `Grab the Prize` discarding a nonland card deals 2 to opponent; discarding a land card deals 0; discarding a nonland card that is exiled from the graveyard in response (e.g., `Ghost Vacuum` / `Relic of Progenitus`) or replaced by `Rest in Peace` STILL deals 2 damage (CR 608.2h).

### 3. Graveyard-exile self-exclusion (`PaymentCost::ExileFromGraveyard { another }`) — unlocks `Say Its Name`

- **CR rule & noun**: CR 602.2b / 601.2h / 118.3 ("Exile this card and two other cards named [Name] from your graveyard"): the source card committed to its own exile cost cannot also satisfy the "other cards" graveyard-exile cost.
- **Reference engines**:
  - **Phase** (`9afbeabdbb819761a01ea3b4b3267247befe4f8d`): no direct `Say Its Name` precedent; `casting.rs:2052` (`can_pay_escape_additional_cost`) excludes the card being cast from its own graveyard-exile pool.
  - **Forge** (`068513f95dba4820cd02d9c7c96581559f364fda`): `forge-gui/res/cardsfolder/s/say_its_name.txt` writes `Cost$ ExileFromGrave<1/CARDNAME> ExileFromGrave<2/Card.Other+YouOwn+namedSay Its Name>` and `Origin$ Library | OriginAlternative$ Graveyard,Hand` (explicit `Other` exclusion on graveyard exile + optional library search).
  - **XMage** (`2fa03deedc0950efa2a41563ea01c86823962524`): `Mage.Sets/src/mage/cards/s/SayItsName.java` pairs `ExileSourceFromGraveCost` with `ExileFromGraveCost(2, filter)` where `filter` has `AnotherPredicate.instance` + `NamePredicate("Say Its Name")`.
- **Single owner**: Add `#[author(default = false)] #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub another: bool` to `PaymentCost::ExileFromGraveyard` (`managym/state/src/ability.rs`) and `CostComponent::ExileFromGraveyard` (`managym/src/flow/payment.rs`), mirroring `SacrificeCost.another` and `TapCost.another`. Pass `excluded = another.then_some(source).flatten()` (and also exclude `source` whenever `CostComponent::Source(How::Exiled)` is present in the activation's costs) in all four sites in `managym/src/flow/payment.rs`: `cost_objects` (L1923), `can_pay_component` (L2376), `can_select_payment_object` (L2559), and `graveyard_shortfall` (L3011).
- **Hot path & size**: `bool` field fits inside existing struct padding; omitted from serde when `false`, preserving all existing catalog tokens and digests.
- **Managym choice for `Say Its Name`**:
  - Spell effect: `MillCards(3)` + `SelectCards(from: Zone(Graveyard), predicate: Creature or Land, min: 0, max: 1, may: true, effects: [Move(Selected, Hand)])`.
  - Graveyard activation (sorcery speed, `zone: Graveyard`): `costs: [PaymentCost::source(How::Exiled), PaymentCost::ExileFromGraveyard { predicate: named("Say Its Name"), count: 2, another: true }]`.
  - Resolution: `Effect::ChooseOne` with two options:
    - Option 0 (no library search, no shuffle): `SelectCards(from: Union([Zone(Graveyard), Zone(Hand)]), predicate: named("Altanak, the Thrice-Called"), min: 0, max: 1, may: true, effects: [Move(Selected, Battlefield)])`.
    - Option 1 (searches library, always shuffles): `SelectCards(from: Union([Zone(Graveyard), Zone(Hand), Zone(Library)]), predicate: named("Altanak, the Thrice-Called"), min: 0, max: 1, may: true, effects: [Move(Selected, Battlefield), ShuffleLibrary], if_declined: [ShuffleLibrary])`.
    - Rationale: in 2-player Magic, only including `Library` triggers library-search rules/shuffling (`Opposition Agent`, `Aven Mindcensor`, `Ashiok`, `ShuffleLibrary`), so choosing whether to include the library is the exact rules-meaningful choice (CR 701.23a-b).
- **Consumer projection**:
  - `PaymentCost::ExileFromGraveyard { another }` serialized only when `true` (zero token churn for existing cards); update `ability_description.rs` ("other"), `observability.rs`, `record_vocabulary.rs`.
  - `ChooseOne` options and `SelectCards` privacy (`Zone(Library)` vs `Zone(Graveyard) | Zone(Hand)`) already project to `Observation`, `PolicyInput`, `text_observation`, and `Academy`.
- **Rust fixture scenarios**:
  1. `Say Its Name` spell mills 3 and optionally returns a creature or land card (either freshly milled or already in GY; non-creature/non-land ineligible; may decline).
  2. Graveyard activation NOT offered with only 1 or 2 copies of `Say Its Name` in graveyard (proves `source` cannot pay for one of the "two other cards").
  3. Graveyard activation offered at sorcery speed only (not instant speed / opponent's turn / non-empty stack) when 3 copies are in graveyard; exiles all 3 as cost before resolution (countering leaves all 3 exiled).
  4. Choosing Option 0 (graveyard/hand only) does NOT shuffle the library (known top card stays on top) and does not trigger library-search effects; choosing Option 1 searches library and shuffles even when failing to find.
  5. Rules unit test verifying `SelectObjects` over `Union([Graveyard, Hand, Library])` with `CardPredicate.named` moves a matching card from any of the three zones onto the battlefield and shuffles iff Option 1 was chosen.

---

## Slices

### `slice-1` — DONE (commit pending hash below): 20 cards + token.glimmer/token.gremlin authored via /tmp-free JSON edits; tests in `dsk.rs` `mod dsk3_slice1` (21 pass) and `m13.rs` murder. Findings: gold cost must be canonical order ({2}{W}{R}); Beastie Beatdown keeps counters when only the opponent's creature is illegal; use `Hill Giant` (not the battlefield Gray Ogre) to plant graveyard types; `spend_colorless` after `cast` before `pass_until(LookAndSelect)`. Rulings witnesses/handoff checks (refresh_printings, fixtures, rulings census) still deferred to final slice.

### `slice-2` — DONE (eea2cfa51c + follow-up commit): all 12 cards; 15 tests in `dsk3_slice2`, catalog test passes (66). Findings: `Move.under` default is You — authoring it fails `authored_programs_set_only_fields_the_engine_reads`; delayed-trigger cards must be added to `V11_DELAYED_CODES` in `definitions.rs`; `cast` helper pulls the spell from the library so don't diff library length around it; Trial of Agony = `EachPlayerChooses{from:Targets,chooser:TargetController}` + `Selected`/`Unselected`. Rulings witnesses (fizzle/illegal-target cases, Cathartic zero-target shuffle, Trial single-remaining, Untimely redirect) still deferred to the final handoff.

### (original slice-2 spec)

- **Cards (12)**:
  - `dsk.break_down_the_door` — Break Down the Door (`dsk #170`, `209e9bbc-a15d-47fc-b149-6b0c57dd09ea`)
  - `dsk.cathartic_parting` — Cathartic Parting (`dsk #171`, `6afc250a-854d-4555-ba78-db9283fa7c22`)
  - `dsk.come_back_wrong` — Come Back Wrong (`dsk #86`, `72ee3b45-aa4e-4c5b-a9e6-608bfbd93f8b`)
  - `dsk.rite_of_the_moth` — Rite of the Moth (`dsk #229`, `0e79123f-accd-4193-8c72-b750e0d6f3fa`)
  - `dsk.seized_from_slumber` — Seized from Slumber (`dsk #28`, `24456083-0c76-46c5-9b18-8d468702df69`)
  - `dsk.trial_of_agony` — Trial of Agony (`dsk #159`, `fa62f67a-d20f-4d99-b0a2-327634299c9f`)
  - `dsk.twist_reality` — Twist Reality (`dsk #77`, `644714dd-7a0b-4d4b-9a61-8f6e505b1d22`)
  - `dsk.untimely_malfunction` — Untimely Malfunction (`dsk #161`, `857bfb0e-17dc-4dda-bc37-3df927a9eae6`)
  - `dsk.unwanted_remake` — Unwanted Remake (`dsk #39`, `7b54447f-1daf-4352-b5c3-3c0ec8b8f4d0`)
  - `dsk.vanish_from_sight` — Vanish from Sight (`dsk #82`, `5254988b-3113-42f7-b751-517ffb3b40f0`)
  - `dsk.vengeful_possession` — Vengeful Possession (`dsk #162`, `d6918d50-a4c3-40d8-9480-343f14773a69`)
  - `dsk.waltz_of_rage` — Waltz of Rage (`dsk #165`, `abf17d8b-12bc-4122-865d-50cf91f04f67`)
- **Non-trivial external/rules scenarios to reproduce**:
  - `Cathartic Parting` (XMage `CatharticParting.java` + WotC ruling): targets 0 graveyard cards and STILL optionally shuffles your library; declining `May` with targeted GY cards leaves them in GY without shuffling; opponent's permanent becomes illegal while GY target stays legal -> opponent does not shuffle, you still may shuffle your GY targets; 0 GY targets + illegal opponent permanent -> spell fizzles.
  - `Come Back Wrong` (Forge `come_back_wrong.txt` + XMage `ComeBackWrong.java` + WotC ruling): destroys opponent's creature and immediately returns it under YOUR control with no priority window in between, then sacrifices it at beginning of your next end step; negative cases: (a) creature token does NOT return, (b) indestructible creature does NOT return, (c) creature exiled by `Rest in Peace` / Finality counter does NOT return, (d) animated noncreature permanent (e.g. animated land) is NOT a creature card in graveyard so does NOT return, (e) returned creature blinked or stolen before your end step is NOT sacrificed (`Remembered` + CR 701.21a).
  - `Rite of the Moth`: returns creature card from your GY with a finality counter; dying with finality counter exiles it instead (and returning to hand does not); Flashback `{3}{W}{W}{B}` casts from GY and exiles on leaving stack.
  - `Seized from Slumber`: costs `{1}{W}` targeting a tapped creature, `{4}{W}` targeting an untapped creature.
  - `Trial of Agony` (XMage `TrialOfAgony.java` + WotC ruling): opponent chooses 1 of the 2 targeted creatures -> chosen takes 5 damage, other can't block this turn; if 1 target becomes illegal before resolution, opponent must choose the remaining legal creature, which takes 5 damage (WotC ruling).
  - `Untimely Malfunction` (WotC rulings x3): Mode 1 destroys artifact; Mode 2 redirects single-target spell or ability, chooses new target at resolution, must change if another legal target exists, does nothing if none exists, and CANNOT target a multi-target spell even if all but one target became illegal; Mode 3 prevents 1 or 2 creatures from blocking (does not remove already-blocking creatures from combat).
  - `Unwanted Remake` (Forge `unwanted_remake.txt` + WotC ruling): target's controller (using LKI after destruction) manifests dread; even if target is indestructible and survives, its controller still manifests dread; if target becomes illegal, spell fizzles and nobody manifests dread; manifests dread on your own creature lets you manifest dread.
  - `Vanish from Sight` (WotC ruling): owner chooses top or bottom of library, then caster surveils 1; illegal target fizzles so no surveil.
  - `Vengeful Possession` (WotC rulings x3): can target untapped creature or your own creature; gaining control does not steal attached Auras/Equipment; illegal target fizzles so no rummage; optional discard -> draw 1.
  - `Waltz of Rage` (XMage `WaltzOfRageTest.java` ALL 4 tests + WotC rulings x4):
    1. `test_OriginalTargetDies_ExilesAndPlayableUntilNextTurn`: target deals power damage to each other creature (not itself), creature is the damage source (e.g. lifelink/deathtouch applies), power read at resolution, dying creatures trigger exile-top playable until end of your next turn with normal timing (lands at sorcery speed).
    2. `test_AnotherCreatureDiesAfterTargetBlinked_ExilesCard`: blinking the original target after resolution doesn't disable the delayed trigger for other creatures you control dying this turn.
    3. `test_OpponentCreatureDies_DoesNotExile`: opponent's creatures dying do NOT trigger exile.
    4. `test_CreatureDiesNextTurn_DoesNotExile`: delayed trigger expires at end of turn (`DelayedExpiry::ThisTurn`).
    5. Plus WotC ruling: illegal target fizzles entire spell — no damage and no delayed trigger created.
  - `Break Down the Door` / `Twist Reality`: modal choices including Manifest Dread (private look, face-down 2/2, turn face up).
- **Card test roots**: `d_g` (`managym/cards/tests/cards/dsk.rs`), `catalog`.
- **Focused `cargo test` filters**:
  ```bash
  /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 \
    sh -c 'cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog && cargo test -p managym-cards --test d_g dsk::dsk3_slice2 -- --test-threads 2'
  ```
- **Deleted symbols**: None.

### `slice-3` — DONE: Let's Play a Game authored with NO engine change: `Modes.up_to = 1 + 2*Min(1, Max(0, distinct GY card types - 3))` (existing Arithmetic ops), so `EffectValue::If` is not needed (rejected as surplus surface). Test `dsk3_slice2::lets_play_a_game_offers_more_modes_only_with_delirium` (2/3/4 types). Graveyard-cast CR 601.2a case untested (deferred to final witnesses). Next: slice 4.

### (original slice-3 spec) Conditional `EffectValue::If` + `Let's Play a Game` (1 card)

- **Engine edits**:
  - `managym/state/src/ability.rs`: add `EffectValue::If { condition: Box<Condition>, then: Box<EffectValue>, otherwise: Box<EffectValue> }` (`reads()`, `needs()`, `Walk`, `Authoring`, `CatalogBin`, `Serialize`).
  - `managym/state/src/cost_modification.rs`: add `EffectValue::If` arm to `value_reads_zones`.
  - `managym/src/flow/value.rs` & `managym/src/flow/resolution.rs`: evaluate `EffectValue::If` cleanly in `ValueEnv` / `GameValueEnv`.
  - `managym/src/flow/play.rs`: verify `spell_mode_selection` evaluates `EffectValue::If` after CR 601.2a stack move (so casting `Let's Play a Game` from graveyard does not count itself for Delirium).
  - `managym/src/agent/ability_description.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/cards/tests/cards/observability.rs`: description + exhaustive vocabulary witness.
- **Card (1)**: `dsk.lets_play_a_game` — Let's Play a Game (`dsk #105`, `645911b4-7728-4380-9097-e4139b986423`).
- **Card test roots**: `d_g`, `catalog`, `observability`, plus `managym-engine` unit tests (`modes` / `value` / `record_vocabulary`).
- **Focused `cargo test` filters**:
  ```bash
  /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 \
    sh -c 'cd managym && cargo test -p managym-engine --lib record_vocabulary -- --test-threads 2 && cargo test -p managym-cards --test observability -- --test-threads 2 && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog && cargo test -p managym-cards --test d_g dsk::dsk3_slice3 -- --test-threads 2'
  ```
- **Deleted symbols**: None.

### `slice-4` — DONE: `How::Revealed` (appended; `Reveal` cost now contributes it), `property` reads `Union` of `Paid` members via `paid_property`, `objects` counts `Matching{Paid(Discarded)}` from the printing once the discard left the graveyard. Monstrous Emergence + Grab the Prize authored; `dsk3_slice4` (4 tests) + catalog (66) + observability (120) + engine agent/policy_input pass. Untested: copy of Monstrous Emergence retaining the contribution (CR 707.10), protection-from-green source check, Rest in Peace replacement. Next: slice 5.

### `slice-5` — DONE (commit below): Say Its Name authored with NO engine change; `another` field dropped — `graveyard_exile_source` already excludes the source when `Source(How::Exiled)` is a cost, and tests (1/2 copies not offered, 3 offered, all 3 exiled as cost) prove it. Spell-mode test (mill 3 + return) and Altanak search branches still owed in the final-witness list. Remaining: handoff checks (refresh_printings, refresh_card_fixture, judge_qa_census, coverage report, rulings census, rust handoff list) + owed witnesses.

- **Engine edits**:
  - `managym/state/src/ability.rs`: add `#[author(default = false)] #[serde(default, skip_serializing_if = "std::ops::Not::not")] another: bool` to `PaymentCost::ExileFromGraveyard` (update `PaymentCost::reads` to report `ContextRead::SourceObject` when `another` is true).
  - `managym/src/flow/payment.rs`: thread `another: bool` onto `CostComponent::ExileFromGraveyard` and exclude `source` when `another` is true (or `Source(How::Exiled)` is owed) across `cost_objects`, `can_pay_component`, `can_select_payment_object`, and `graveyard_shortfall`.
  - `managym/src/agent/ability_description.rs`: format `"other"` when `another` is true.
- **Card (1)**: `dsk.say_its_name` — Say Its Name (`dsk #197`, `94c58683-b5f2-4863-9562-6f6be1ec21fe`).
- **External ledger updates**:
  - Add XMage's 4 `WaltzOfRageTest.java` rows (`test_OriginalTargetDies_ExilesAndPlayableUntilNextTurn`, `test_AnotherCreatureDiesAfterTargetBlinked_ExilesCard`, `test_OpponentCreatureDies_DoesNotExile`, `test_CreatureDiesNextTurn_DoesNotExile`) to `managym/tests/fixtures/external_scenarios.jsonl` linked to our `cards::dsk::...` witnesses.
  - Check `uv run --no-project python scripts/external_census.py` for any newly unlocked rows.
- **Card test roots**: `d_g`, `m`, `catalog`, `observability`, `rules_tests`, `conformance_tests`.
- **Card-batch handoff checks (run on final slice under native build lock)**:
  1. Rebuild native extension & refresh printings + Scryfall snapshot (using local bulk archive):
     ```bash
     /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 \
       uv run --no-sync python scripts/build_managym_extension.py
     uv run --no-sync python scripts/cards/refresh_printings.py \
       "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
     uv run --no-sync python scripts/refresh_card_fixture.py \
       --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
     ```
  2. Update Oracle rulings ledgers (`managym/tests/fixtures/oracle_rulings/dsk.jsonl` and `m13.jsonl` / zero-ruling audit) using `scripts/rulings_census.py --set dsk --dump-missing` and `--set m13 --dump-missing`.
  3. Run Rust handoff checks (under `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2`):
     - `cargo fmt --all -- --check`
     - `cargo clippy --workspace --all-targets`
     - `cargo test -p managym --test conformance_tests -- --test-threads 2`
     - `cargo test -p managym-cards --lib printings:: -- --test-threads 2`
     - `cargo test -p managym-cards --test catalog -- --test-threads 2`
     - `cargo test -p managym-cards --test observability -- --test-threads 2`
     - `cargo test -p managym-cards --test d_g dsk:: -- --test-threads 2`
     - `cargo test -p managym-cards --test m m13:: -- --test-threads 2`
     - `cargo test -p managym --test rules_tests oracle_rulings -- --test-threads 2`
     - `cargo test -p managym --test rules_tests mechanic_rulings -- --nocapture --test-threads 2`
     - `cargo test -p managym --test rules_tests cr_citations -- --test-threads 2`
     - `cargo test -p managym --test rules_tests "cr_examples_ledger_is_valid|external_scenarios_ledger_is_valid" -- --test-threads 2`
     - `cargo test -p managym-engine --lib state_edit -- --test-threads 2`
     - `cargo test -p managym-engine --lib "record_vocabulary|effect_execution" -- --test-threads 2`
  4. Run Python handoff checks:
     - `uv run --no-sync --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
     - `uv run --no-sync python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
     - `uv run --no-project python scripts/rulings_census.py --set dsk` and `--set m13`
     - `uv run --no-project python scripts/judge_qa_census.py check`
     - `uv run --no-sync --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
     - `uv run --no-sync --extra dev pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`
     - Verify both `card_frames` layouts (`card_frames=False` and `card_frames=True`), legal offer order, viewer privacy, sampled worlds, forks, and snapshot replay!
- **Deleted symbols**: None.

---

## Authoritative Oracle Rulings Plan (80 WotC rulings)

Cached raw rulings snapshot: `.lf/scratch/dsk3_rulings.json` (fetched from Scryfall 2026-12-26).

### Shared Mechanic Rulings (52 rulings — reuse verified shared witnesses)
- **Manifest Dread (16 rulings × 3 cards = 48 rulings)**: `Break Down the Door`, `Twist Reality`, `Unwanted Remake`. Reuse the exact established `dsk.manifest_dread` witness classifications in `managym/tests/fixtures/oracle_rulings/dsk.jsonl` (11 `tested`, 4 `needs` for `disguise`/`morph`/`forced-turn-face-up`/`face-down-reveals`, 1 `out-of-scope` `table procedure`), PLUS add card-specific witnesses for each card's own Manifest Dread paths (including `Unwanted Remake`'s opponent-controlled manifest dread).
- **Finality counters (4 rulings)**: `Rite of the Moth`. Reuse verified finality witnesses (`cards::fin::finality_counters_exile_any_dying_permanent_once_and_only_from_dying`, `cards::tdm::hundred_battle_veteran_enters_with_finality_that_only_replaces_death`) plus a dedicated `Rite of the Moth` finality + flashback witness.

### Card-Specific Rulings (28 rulings — dedicated Rust witness per ruling)
| Card | # | Ruling summary (CR) | Planned witness |
|---|---:|---|---|
| `Beastie Beatdown` | 2 | (1) Must target both your creature and opp's creature to cast; (2) If either is illegal at resolution, no damage; if yours is illegal, no +1/+1 counters even with Delirium (CR 608.2b). | `cards::dsk::dsk3_slice1::beastie_beatdown_requires_both_targets_and_skips_illegal_parts` |
| `Cathartic Parting` | 1 | May target 0 cards in graveyard and still choose to shuffle library (CR 701.24). | `cards::dsk::dsk3_slice2::cathartic_parting_zero_graveyard_targets_can_still_shuffle` |
| `Come Back Wrong` | 1 | No priority window between destroy and return under your control (CR 608.2c). | `cards::dsk::dsk3_slice2::come_back_wrong_returns_immediately_without_priority_window` |
| `Coordinated Clobbering` | 1 | Illegal friendly creature (removed or tapped) deals 0; illegal opp creature -> no damage (CR 608.2b). | `cards::dsk::dsk3_slice1::coordinated_clobbering_skips_illegal_attacker_or_target` |
| `Demonic Counsel` | 1 | With Delirium, searched card is NOT revealed (CR 701.23b). | `cards::dsk::dsk3_slice1::demonic_counsel_delirium_does_not_reveal_searched_card` |
| `Drag to the Roots` | 1 | Cost reduction locks at cast announcement; opponents cannot respond before cost payment (CR 601.2f). | `cards::dsk::dsk3_slice1::drag_to_the_roots_locks_delirium_discount_on_cast` |
| `Enter the Enigma` | 1 | Illegal target fizzles spell -> no draw (CR 608.2b). | `cards::dsk::dsk3_slice1::enter_the_enigma_fizzles_without_drawing` |
| `Impossible Inferno` | 1 | Exiled card played under normal cost & timing rules (lands at sorcery speed) (CR 601.3, 305.2). | `cards::dsk::dsk3_slice1::impossible_inferno_delirium_exile_obeys_land_and_spell_timing` |
| `Jump Scare` | 1 | Flavor/pointer ruling ("versatility... Boo!"): test full pump + flying + Horror enchantment creature type addition until EOT. | `cards::dsk::dsk3_slice1::jump_scare_grants_pump_flying_and_horror_enchantment_creature` |
| `Midnight Mayhem` | 1 | Affects only Gremlins controlled at resolution, not later Gremlins (CR 611.2c). | `cards::dsk::dsk3_slice1::midnight_mayhem_affects_only_gremlins_present_at_resolution` |
| `Monstrous Emergence` | 1 | Chosen BF creature uses power at resolution, or LKI if it left BF (CR 608.2h). | `cards::dsk::dsk3_slice4::monstrous_emergence_uses_resolution_power_and_lki_on_departure` |
| `Peer Past the Veil` | 1 | X counted after discarding hand; Peer Past the Veil on stack does not count itself (CR 608.2h). | `cards::dsk::dsk3_slice1::peer_past_the_veil_counts_discarded_hand_but_not_itself` |
| `Trial of Agony` | 1 | If 1 of 2 targets becomes illegal, opponent must choose the remaining creature, which takes 5 damage (CR 608.2b). | `cards::dsk::dsk3_slice2::trial_of_agony_single_remaining_target_takes_five_damage` |
| `Untimely Malfunction` | 3 | (1) New target chosen at resolution, mandatory if legal alternative exists, unchanged if none (CR 115.7a); (2) Cannot target multi-target spell even if only 1 target remains legal (CR 115.9a); (3) Can't-block mode doesn't remove existing blockers (CR 509.1b). | `cards::dsk::dsk3_slice2::untimely_malfunction_redirect_and_cant_block_rulings` |
| `Unwanted Remake` | 1 | Illegal target fizzles spell -> controller does not manifest dread (CR 608.2b). | `cards::dsk::dsk3_slice2::unwanted_remake_fizzles_without_manifest_dread` |
| `Vanish from Sight` | 1 | Illegal target fizzles spell -> no surveil (CR 608.2b). | `cards::dsk::dsk3_slice2::vanish_from_sight_fizzles_without_surveil` |
| `Vengeful Possession` | 3 | (1) Illegal target fizzles -> no discard/draw (CR 608.2b); (2) Can target untapped or own creature; (3) Does not gain control of attached Auras/Equipment (CR 303.4, 301.5). | `cards::dsk::dsk3_slice2::vengeful_possession_targeting_attachments_and_fizzle_rulings` |
| `Waltz of Rage` | 4 | (1) Illegal target fizzles -> no damage & no delayed trigger (CR 608.2b); (2) Creature is damage source (CR 120.2); (3) Power read at resolution (CR 608.2h); (4) Exiled cards follow normal cost & timing rules (CR 305.2). | `cards::dsk::dsk3_slice2::waltz_of_rage_source_timing_fizzle_and_delayed_trigger` |
| `Winter's Intervention` | 1 | Illegal target fizzles -> no life gain (CR 608.2b). | `cards::dsk::dsk3_slice1::winters_intervention_fizzles_without_lifegain` |
| `Withering Torment` | 1 | Illegal target fizzles -> no life loss (CR 608.2b). | `cards::dsk::dsk3_slice1::withering_torment_fizzles_without_lifeloss` |
| Zero-ruling cards (14) | 0 | `Commune with Evil`, `Don't Make a Sound`, `Emerge from the Cocoon`, `Final Vengeance`, `Give In to Violence`, `Glimmerburst`, `Grab the Prize`, `Horrid Vigor`, `Let's Play a Game`, `Live or Die`, `Murder`, `Say Its Name`, `Seized from Slumber`, `Twist Reality` (card-specific; Twist Reality has 16 shared Manifest Dread rulings). Audited in zero-ruling list when admitted. | Dedicated behavior tests in slices 1–5. |

---

## Stress shapes

For `card-perf` — boards and choices in this batch that can grow offers, copies, or trigger batches:

1. **Modal subset enumeration under Delirium (`Let's Play a Game`)**:
   - **Cards**: `Let's Play a Game` with 4+ card types in graveyard (especially alongside `Modes.up_to` evaluation on priority / `EffectValue::If` in `play.rs`).
   - **Step**: Cast announcement (`Action::CastSpell` / `spell_mode_selection` / `mode_selection`).
   - **Growth axis**: Graveyard size scanned for distinct card types (`Property(Each(Graveyard), CardTypes, Distinct)`) on every priority check while `Let's Play a Game` is castable in hand/graveyard.
2. **Multi-target combinatorial targeting (`Cathartic Parting`, `Coordinated Clobbering`, `Trial of Agony`, `Untimely Malfunction` mode 3)**:
   - **Cards**: `Cathartic Parting` (up to 4 graveyard targets), `Coordinated Clobbering` (1–2 untapped creatures + 1 opponent creature), `Trial of Agony` (2 opponent creatures), `Untimely Malfunction` (1–2 creatures).
   - **Step**: Target announcement (`Decision::SelectTarget`) on wide graveyards (20+ cards) or wide boards (10+ creatures).
   - **Growth axis**: Linear offer count per step (`O(G)` graveyard / `O(C)` battlefield), with sequential target-slot picking (never Cartesian pre-enumeration).
3. **Mass death trigger + impulse exile (`Waltz of Rage`)**:
   - **Cards**: `Waltz of Rage` + high-power creature on a wide token board (e.g., `Midnight Mayhem` Gremlins + 10+ creatures dying simultaneously to SBAs).
   - **Step**: Post-resolution SBA deaths -> simultaneous delayed trigger ordering (`Decision::OrderTriggers`) -> N sequential `Move(LibraryTop(1), Exile)` + `GrantPlay` records.
   - **Growth axis**: Number of dying friendly creatures `N` (grows trigger-ordering offers `O(N)`, delayed-trigger stack entries `O(N)`, and active `GrantPlay` continuous/exile records `O(N)`).
4. **Additional-cost `AnyOf` candidate scanning (`Monstrous Emergence`)**:
   - **Cards**: `Monstrous Emergence` with wide board (10+ creatures) + full hand (7+ creature cards).
   - **Step**: Priority castability check (`can_pay_component` on `AnyOf([Choose, Reveal])`) and payment choice (`Decision::PayCost`).
   - **Growth axis**: `O(C_bf + C_hand)` scanned on priority and payment; verify `AnyOf` short-circuits in `can_pay_component` on the first payable branch.
5. **Graveyard-exile `another` self-exclusion scanning (`Say Its Name`)**:
   - **Cards**: 3–4 copies of `Say Its Name` in a large graveyard (20+ cards) + repeated priority passes during controller's main phases.
   - **Step**: Priority activation availability check (`can_pay_component` / `graveyard_exile_matches` scanning graveyard for `named("Say Its Name")` excluding `source`).
   - **Growth axis**: Graveyard size `G` × copies of `Say Its Name` in graveyard (`O(G)` scan per copy per priority pass).

### `final-handoff` pass A (commits: spell-half witness, printings/fixture refresh, Q&A links, zero-ruling lists)
Done: Say Its Name spell-half test; refresh_printings + refresh_card_fixture; judge_qa_census check clean (Murder rows 4318#q18, 3912#q1 tested in `j22`); coverage report clean; zero-ruling lists (dsk.none.txt, m13.none.txt).
Altanak modes: DEFERRED (Altanak not admitted here by plan; no stand-in card named it).
Next pass: rulings census for dsk — 80 missing rows dumped in `.lf/scratch/dsk_missing.jsonl` (rows with `status` are prefilled; 3 shared manifest hashes 2341bf1c3af0/7db57e19b0a1/c4203de8e125 reuse the tested rows of dsk.manifest_dread). Remaining ~30 card-specific rows need witnesses (fizzle tests for Unwanted Remake, Vanish, Vengeful, Waltz, Winter's, Withering; Beastie illegal targets, Cathartic zero-target, Come Back Wrong, Coordinated, Demonic Counsel, Drag lock, Impossible Inferno timing, Trial single target, Untimely x3, Vengeful untapped/own, Waltz source/power/timing) in one `dsk3_rulings` mod, then append rows to oracle_rulings/dsk.jsonl; then Rust handoff list, XMage Waltz rows in external_scenarios.jsonl, pinned-pilot test.

### `final-handoff` pass B (commits 2988e15a19, next: Demonic Counsel reclass)
Done: `dsk3_rulings` mod (19 witnesses) in dsk.rs; 80 rows appended to oracle_rulings/dsk.jsonl; rulings census dsk+m13 clean; Demonic Counsel delirium-find reveal classified out-of-scope/informational (engine emits CardRevealed there; harmless, optional per ruling). Rust handoff list all green (fmt, clippy, conformance, printings, catalog, observability, d_g dsk:: 257, m m13:: 13, rules_tests via `cargo test --workspace --test rules_tests` — `-p managym` alone lacks the fixtures feature). Python: infra tests, coverage report, judge_qa, test_text_observation (label|every_observed_field), model input_readings/admission/pinned_pilot all green (installed pytest/fastapi/httpx into .venv with `uv pip`; tests/model/test_effect_vocabulary.py does not exist).
Next pass (owed witnesses, then advance): Monstrous Emergence copy retaining its choice (CR 707.10); Monstrous Emergence source = spell (protection from green prevents it); Grab the Prize discard under Rest in Peace; Monstrous Emergence revealing a `*/*` CDA creature card; 4 XMage WaltzOfRageTest rows in managym/tests/fixtures/external_scenarios.jsonl (plan line 178). Rerun d_g dsk::, rules_tests external_scenarios_ledger_is_valid and cr_citations afterward.

---

## Review targets

Pass 3 (`card-review` on `8360a40457`, no new concepts since Pass 2 — concept page unchanged).
All 5 Pass 2 targets are **met** on `8360a40457`:

1. **`d_g` compilation error (`managym/cards/tests/cards/dsk.rs`)** — **Met** (`2e950baeaf` added `cast_at` in `mod dsk3_rulings`; `cargo test -p managym-cards --test d_g dsk::` passes 277/277).
2. **`external_scenarios.jsonl` sort order (`managym/tests/fixtures/external_scenarios.jsonl:619-622`)** — **Met** (`2e950baeaf` sorted `test_AnotherCreatureDiesAfterTargetBlinked_ExilesCard` first; `external_scenarios_ledger_is_valid` passes).
3. **`Midnight Mayhem` late-entering Gremlin witness (`managym/cards/tests/cards/dsk.rs:6448`)** — **Met** (`2e950baeaf` creates `token.gremlin` after resolution and asserts no `Menace`/`Lifelink`/`Haste`).
4. **`Come Back Wrong` opponent-turn flash & token witnesses (`managym/cards/tests/cards/dsk.rs`)** — **Met** (`8360a40457` added `dsk3_witnesses::come_back_wrong_on_the_opponents_turn_sacrifices_at_your_next_end_step` and `come_back_wrong_does_not_return_a_creature_token`).
5. **Remaining Pass 1 witness gaps & full Rust/Python handoff checks** — **Met** (`8360a40457` added `rite_of_the_moth_flashback_is_cast_then_exiled`, `cathartic_parting_shuffles_the_library_when_the_artifact_target_is_gone`, `lets_play_a_game_counts_a_graveyard_dfc_by_its_front_face`, `lets_play_a_game_cast_from_graveyard_does_not_count_itself`, `monstrous_emergence_revealed_card_survives_snapshot_restore`, `say_its_name_is_sorcery_speed_and_option_one_shuffles`, `don_t_make_a_sound` surveil assertion, and `fork_observed`/`fork_unobserved` checks in `policy_input::tests`). Verified on `8360a40457`: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets`, `catalog` (66), `observability` (120), `d_g dsk::` (277), `m m13::` (13), `h_l j22::` (13), `printings::` (4), `revealed_cost_card_stays_public` (1), `state_edit` (29), `record_vocabulary` (5), `effect_execution` (26), `rules_tests` (`oracle_rulings`, `mechanic_rulings`, `external_scenarios_ledger_is_valid`, `cr_examples_ledger_is_valid`, `cr_citations`), `conformance_tests` (6), `coverage.py report --batch .lf/scratch/batch.tsv` (36/36 Ready, 0 Problems), `rulings_census.py` (`dsk` 374/374, `m13` 38/38), `judge_qa_census.py check`, `public_api.py check`, and pytest infra/model suite incl. `test_pinned_pilot.py` (98/98).

No blocking targets remain; ready to **advance**.

## Deferred findings

Non-blocking items noted for `ship-review` / future batches:

- **`EffectValue::If` vs. arithmetic `Modes.up_to` on `Let's Play a Game`**: Keeping `Let's Play a Game` on existing `Arithmetic` avoided vocabulary/schema churn with exact CR cast-time behavior (`text_observation` prints the card's `text_box`). Only synthesized `ability_description::modes_description` renders the arithmetic formula; introduce `EffectValue::If` if a second conditional-mode card lands later.
- **`PaymentCost::ExileFromGraveyard { another }` omitted for `Say Its Name`**: `graveyard_exile_source` (`managym/src/flow/payment.rs:3019-3025`) already excludes `source` whenever `source_leaves()` is true, so no extra field is needed unless a future card exiles "other" cards from graveyard without exiling itself.
- **`departed_card_property` for `*/*` CDA creature cards that leave hand after reveal**: `managym/src/flow/resolution.rs:1770-1787` reads `printing.power.unwrap_or(0)` when a revealed hand card leaves hand before `Monstrous Emergence` resolves. In-hand CDA (tested with `Tarmogoyf`) and fixed-power departures both work; two-step reveal-then-discard of a `*/*` CDA card is a deferred edge case.
- **`Say Its Name` -> `Altanak, the Thrice-Called` end-to-end retrieval**: Deliberately deferred until `Altanak` is admitted in its DSK creature batch.
- **`Coordinated Clobbering` redundant `Max(..., 0)` wrapper**: `DealDamage` already clamps non-positive damage; safe to simplify during `compress`.
- **`Cathartic Parting` zero-target witness library-order assertion**: `dsk.rs:7299` exercises the zero-graveyard-target `May=true` path and `resolution.rs:6309-6329`/`3691-3695` confirms `EventBinding::Shuffle` shuffles `You`'s library even with 0 moved objects; optionally add a `library(&s, 0) != before` assertion in `compress` or follow-up.
- **Deferred to CI**: `tests/semantic/test_text_observation.py` cannot be collected in the local `.venv` due to an unrelated `anyio` / `typing_extensions.sentinel` mismatch.

## Review-fix pass 2 (commit above)
Done: targets 1–5 (Revealed pin + policy_input witness, Clobbering untapped, Demonic Counsel min/unrevealed + ruling bf9d403ef5e5 tested, Commune unrevealed, Come Back Wrong `whose: You` + Rest in Peace witness). Not done: Come Back Wrong opponent-turn flash/token witness; target 6 (Waltz of Rage XMage row + external_scenarios.jsonl, strengthening Midnight Mayhem, Cathartic Parting, Let's Play a Game, Rite of the Moth, Don't Make a Sound, Say Its Name). Then rebuild extension and rerun handoff checks.
Review-fix pass 2 done: commit 05a0faa0f3; handoff checks pass (coverage report no problems, census ok); Come Back Wrong opponent-turn/token witnesses, and Cathartic/Let's Play/Don't Make a Sound/Say Its Name strengthening not done.

### Pass 4 (owed witnesses built)
Done: mod dsk3_witnesses (dsk.rs), fork assertions in policy_input test, Don't Make a Sound surveil check. d_g dsk:: 277, m13 13, catalog 66, observability 120, rules_tests oracle/external/cr_citations 5, coverage report clean, fmt clean. Not rerun: clippy workspace; test_text_observation anyio import stays CI.

## Compress handoff on 8c713beb21

- The spell tests now live under `dsk::spells::`. Each of the 25 Oracle and four external links to this module resolves once. The batch matches 36 Oracle IDs and names exactly, with two printed tokens, unchanged preexisting definitions and no printing removals. Kept Palace Jailer's base SLD printing. No new printing keys or Scryfall inputs since the recorded refresh.
- Come Back Wrong now returns matching graveyard cards directly. The tightened first-priority assertion caught a forced LookAndSelect in the prior version. Coordinated Clobbering relies on damage handling, including negative power. Let's Play a Game caps the integer quotient of type count divided by four at one before granting two extra modes. Exact mana separates spell modes from ManaSpend, which also uses ChooseMode. Cathartic Parting checks the actual shuffle with zero graveyard targets.
- Focused Rust passed under both native locks, two build jobs, two test threads, sccache. Spell tests 79, J22 13, Murder 1, catalog 66, observability 120, printings 4, engine 61 (state_edit, record_vocabulary, effect_execution, revealed_cost_card_stays_public with both layouts), conformance 6, rules 8 (Oracle, mechanic, CR citations, examples, external). Changed Rust files passed rustfmt and git diff --check passed. Existing unused imports in m20.rs are outside this cut.
- Rebuilt the Python extension atomically. Batch report has no problems. Rulings snapshot 2026-12-26T22:00:31.616+00:00 has zero missing or stale rows. DSK 374 (307 tested, 50 needs, 17 out of scope), M13 38 (37 tested, 1 needs), both zero ignored. Judge Q&A has no missing or stale rows. Pytest passed 88 infra, 20 text and 5 input readings. The local AnyIO import failure was resolved with `uv run --no-sync --with anyio==4.12.1 python -m pytest tests/semantic/test_text_observation.py -k 'label or every_observed_field' -q` using the lockfile version in an isolated overlay.
- The prior Altanak admission and revealed variable-power card departure limits remain. Workspace lint and full suites stay with CI.

## Card-perf — optimize (2026-12-26)

Waltz of Rage's full sequence takes **7.21× the time and 8.85× the allocation traffic for 4× the deaths**. The first resolution alone scales within linear growth. The other seven recipes show bounded or linear decision widths, with no Cartesian offer enumeration observed. Added only the missing `bench_states` cohort and tests in `4ffad64aa5`. Engine under test is `8c713beb21`.

### Non-mechanic comparison

Apple M4 Max, 128 GiB, rustc 1.98.1, sccache. Used the Workspace base `3ff111fc39` from `git archive` and the checkout, same locked default workspace build on each. Used both locks in this order for each sequential native command.

```sh
native() {
  /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 /usr/bin/lockf -k /tmp/manabot-native-build.lock "$@"
}
native cargo build --release --locked --example bench_steps --example bench_search --manifest-path managym/Cargo.toml
native /usr/bin/time -l managym/target/release/examples/bench_steps
native /usr/bin/time -l managym/target/release/examples/bench_search
```

| Release, no benchmark feature | Base | Branch | Retired instructions Δ |
| --- | ---: | ---: | ---: |
| Steps, instructions | 25,484,510,677 | 25,488,153,705 | +0.0143% |
| Steps/s | 64,076.7 | 63,881.8 | |
| Steps, reversed order repeat, instructions | 25,451,690,826 | 25,454,201,081 | +0.0099% |
| Search, instructions | 289,603,531,730 | 289,621,507,645 | +0.0062% |
| Search total / worst (s) | 23.394 / 0.567 | 23.393 / 0.558 | |

Exact agreement on 512 games, 119,452 steps, digest `143573614047661880`, zero capped. Search seeds 1/2/3 each took 40 decisions with 6,400 / 6,912 / 6,464 simulations, zero cap hits. All action counts and full BLAKE3 score digests matched. Integer digests were `315857608085864485`, `4742163620004439216`, `17561986124750677614`. Raw data and saved binary pairs are in `.lf/scratch/perf/`. Small positive whole-process deltas do not isolate any one change. CI Engine Budget owns paired Linux timing.

### Stress measurements

```sh
native cargo run --release --locked --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- delirium-modes parting-targets clobbering-targets agony-targets malfunction-targets waltz-deaths emergence-payment say-its-name --sizes 4,8,16
native uv run --no-sync python scripts/stress_states.py --suites dsk_spells --artifact .lf/scratch/perf/nightly
```

717 rows. Timed and separate `--allocations` runs match digest `88109016ae18f57639068efcaeddc2ae4679919486fefafd062700135b41785d`. Raw rows in `perf/states.jsonl` and `perf/alloc.jsonl` under scratch. Nightly runner 8/8, no work ceiling failures. Debug example tests for DSK sizes, name uniqueness and suite coverage passed 3/3. Rustfmt and diff checks passed.

| State and measured operation, median µs of three | 4 | 8 | 16 |
| --- | ---: | ---: | ---: |
| delirium-modes cast | 11.79 | 9.33 | 10.50 |
| parting-targets first graveyard pick | 5.50 | 5.58 | 7.71 |
| clobbering-targets first pick | 6.33 | 7.25 | 10.71 |
| agony-targets first pick | 4.75 | 5.79 | 7.88 |
| malfunction-targets first pick in mode 3 | 5.21 | 6.21 | 8.08 |
| waltz-deaths initial resolution to order | 19.33 | 27.04 | 44.33 |
| waltz-deaths first order choice | 8.92 | 11.54 | 18.50 |
| waltz-deaths last trigger resolution | 10.17 | 13.42 | 20.00 |
| waltz-deaths resolve-batch/step:resolve | 81.54 | 196.08 | 588.12 |
| waltz-deaths granted/actions | 0.88 | 1.62 | 2.92 |
| waltz-deaths granted/search | 824.67 | 2,022.25 | 5,956.29 |
| emergence-payment priority/actions | 2.17 | 3.46 | 6.21 |
| emergence-payment choose / reveal payment | 13.71 / 13.96 | 15.58 / 16.29 | 26.21 / 22.79 |
| say-its-name priority/actions | 6.83 | 6.75 | 7.58 |
| say-its-name activation | 22.04 | 19.62 | 21.21 |

- Delirium reaches three sequential mode choices. Parting has N down to N−3 graveyard targets, Clobbering N, N−1, N, Agony and Malfunction N, N−1. Search does four simulations per offer, so growing the menu and the board together also raises search cost. First Clobbering pick search 239 / 478 / 1,143 µs for 16 / 32 / 64 simulations.
- Emergence offers two additional costs before targeting, then N selections in the chosen zone. `payment.rs::can_pay_component` short-circuits AnyOf via `any`. Spell casting expands alternatives in `play.rs::spell_cost_branches`, tests affordability via `find_map` in `payable_spell_cost_where_it_is`, and must publish both payable options at announcement.
- Say Its Name has four sources plus N filler cards. Six raw priority actions persist, trivial skipping pays interchangeable copies and three cards reach exile. The 24-card extension in `perf/large.jsonl` measured 12.29 µs delirium cast, 8.54 µs Parting cast and 27.00 µs Say Its Name activation with 24 fillers.

## Engine measurement after sync (2026-12-26)

**Plan three independent experiments on Waltz of Rage.** The first two address repeated observation work during trigger ordering and resolution. The third addresses search after a land play. No change proposed to reveal receipts or to other DSK spells.

### Release comparison

The sync brought in compiled faces and read masks. Retain the original card-perf pair above. Rebuilt the same locked default workspace examples without the benchmark feature from the synced base archive `86bc346138` and candidate `fc4207749c` on this Mac, using sccache and both locks as above. Raw binaries, scripts and logs live under `.lf/scratch/perf/measure/` (called `p` below). Timings and retired instructions come from separate runs from the 1 ms `sample` profiles.

| Workload | Base | Candidate | Retired instructions, base → candidate |
| --- | ---: | ---: | ---: |
| Steps/s, base first | 64,869.5 | 63,839.5 | 25,457,690,233 → 25,763,153,004 (+1.20%) |
| Steps/s, candidate first | 65,068.6 | 65,182.5 | 25,426,210,733 → 25,427,544,374 (+0.0052%) |
| Search total / worst, s | 23.000 / 0.560 | 22.999 / 0.556 | 287,465,075,704 → 287,481,224,696 (+0.0056%) |

`check.py` compared every non-timing field against the original card-perf base, including both sampled runs. Identical 512 games, 119,452 steps, digest `143573614047661880`, 120 search replies, action counts, all three full BLAKE3 score digests and simulation counts as above. No caps. The first steps difference did not repeat. The profiles do not isolate a regression from the extra `paid_as` pass. Only 3/1,423 candidate step samples named `stack_revealed_hand_objects` or its closures (base 6/1,405), none in either search. Keep Beheld, Revealed, splice, copy exclusion and hand checks intact.

### Scaling and attribution

Ran `sh "$p/states.sh"` with the same eight states, sizes 4,8,16 and `cargo run --release --locked --features benchmark --example bench_states --manifest-path managym/Cargo.toml`. All 717 work records matched the earlier run and the separate allocation pass, digest `88109016ae18f57639068efcaeddc2ae4679919486fefafd062700135b41785d`. The focused `waltz-deaths --sizes 4,8,16 --layers step,actions,search` repeat gave digest `4e1397c9ccaa1a559004421245f9002996697bdfb45d0da477a5141a0c09189b`.

| Waltz measure | 4 deaths | 8 | 16 |
| --- | ---: | ---: | ---: |
| Initial resolution, µs | 19.75 | 28.67 | 47.88 |
| All 2N steps, µs | 83.04 | 205.42 | 602.75 |
| Same batch, focused repeat, µs | 83.75 | 205.33 | 600.83 |
| Allocations / bytes | 1,278 / 248,118 | 3,998 / 694,694 | 13,934 / 2,197,566 |
| Order choices / stacked rows shown across steps | 9 / 13 | 35 / 57 | 135 / 241 |
| Granted actions, µs | 0.96 | 1.67 | 3.08 |
| Granted search, µs / simulations | 830 / 24 | 2,113 / 40 | 6,163 / 72 |

The batch rebuilds one board at each size. A scratch driver linked against the uninstrumented release library replays the fixture's resolution path from a fresh fork with trivial skipping on. `waltz.sample` covers 4,096 bounded N=16 batches. Of 1,751 inclusive Env::step samples, 1,388 entered Observation::try_build. Only 10 samples named flush_triggers. `probe.rs` recorded every post-step state digest, scalar view, both seat views with history and continuation frames. `check.py` found one distinct token/text pair across 22 / 92 / 376 waiting and stacked trigger rows, with unique continuation indices within each ordering menu. The output itself grows quadratically. Keep every occurrence, response window, event context, grant and viewer boundary.

**Slice 1 done in `7943601941`** — Borrow trigger rules and reuse equal unconditional effects within one viewer's frames. At 16 deaths, 29–37% fewer batch instructions and 34% fewer allocations. Both viewer traces and all focused and curated digests matched. Debug tests 6 continuation and 7 Waltz passed. For slice 2 compare against `.lf/scratch/perf/measure/projection/` (saved binaries, views and result.md).

**Review pass 1 (verified Slice 1, iterate to Slice 2).**
- **What held:** Code audit of `7943601941` confirms semantic equivalence (`FramePrograms::write_trigger` reuses only `(None, Program::Effects(effects))` within one viewer's append-only frame list, matching `TriggerRule::shown` + `ProgramProjection::of_trigger` and preserving `pending_trigger_program`/`stacked_trigger_program` visibility and catalog-join gates). Independent same-machine uninstrumented ABBA re-run of `waltz` (N=16, 2,048 batches): `23.755B / 24.460B` (`1.31s / 1.34s`) → `15.159B / 15.160B` (`0.84s / 0.86s`), a 36–38% instruction and ~35% wall-time win; `cmp` confirmed byte-for-byte view parity for N=4, 8, 16. Uninstrumented `bench_steps` matched digest `143573614047661880` across base `86bc346138`, head `fc4207749c`, and `7943601941`, improving slightly (`25.430B` / `25.428B` → `25.338B`, -0.36%); paired `bench_search` matched all three digests (`315857608085864485`, `4742163620004439216`, `17561986124750677614`) within noise (`287.417B` → `287.476B`, +0.021%; base `287.465B`). Focused `bench_states waltz-deaths` matched all 66 work rows and digest `4e1397c9ccaa1a559004421245f9002996697bdfb45d0da477a5141a0c09189b` (-15.0% / -26.1% / -34.2% allocations at N=4/8/16).
- **What remains (why iterate):** Post-Slice-1 CPU profile (`.lf/scratch/perf/measure/projection/waltz_post1.sample`, 1,450 `Env::step` samples) shows `ProgramProjection::of` fell from 447/1,751 (25.5%) to 77/1,450 (5.3%), leaving **`TriggerDescriptions::describe` at 351/1,450 (24.2%)** (`stacked` 235, `pending` 123; `effects_description_in` 251) as the top avoidable bottleneck (Slice 2). Separately, `waltz-deaths[16]/granted/search` remains untouched and superlinear per simulation (85.6 µs/sim at N=16 vs 34.6 µs/sim at N=4; `priority_actions_for_object` 1,110/2,004 and `permitted_priority_casts` ~758/2,004 in `granted.sample`), queued for Slice 3 after Slice 2. For Slice 3, verify per-`profile` land gating via `spell_face(card, profile)` preserves face-down/alternative spell faces.
- **Inherited follow-ups (out of DSK scope):** Pre-existing global hotspots remain documented under `engine-performance, inherited` below (no additional Work created under the Task directive).

**Slice 2 done in `e057ba5241`** — Reused equal nonmodal delayed descriptions per named face. Versus `7943601941` at 16 deaths, 20–21% fewer instructions, 16–17% less in-step time and 49.6% fewer allocations. All 56 views, labels, 66 work rows, curated digests and scores matched, 14 focused debug tests passed. Curated search time rose 3.4% and 1.0% with nearly flat instructions. For Slice 3 compare to `.lf/scratch/perf/measure/descriptions/` (saved drivers, examples, views, focus.jsonl, alloc.jsonl and result.md). Granted search still takes 83.8 µs/sim at 16 versus 34.3 at 4.

**Review pass 2 (verified Slice 2, iterate to Slice 3).**
- **What held:** Code audit of `e057ba5241` (`managym/src/agent/ability_description.rs`) confirms semantic equivalence: `TriggerDescriptions::describe` caches only when `!face.name.is_empty()`, `rule.modes().is_none()`, and `trigger.inline.is_none() || matches!(rule.event, TriggerCarrier::Delayed)`, matching on `std::ptr::eq(*last_face, face)`, `ability_index`, `x`, `triggering_amount`, and full value equality `last.inline == trigger.inline`; every input to `trigger_description` is identical on a hit (`unnamed` and `chosen_modes` are unused), while grantor suffixes, viewer-specific `trigger_event_label`, `source_power`, and `paid_amount` remain per-occurrence. `cmp` confirmed byte-for-byte parity of `views` and `labels` at N=4/8/16 against both `before` (`fc4207749c`) and `projection` (`7943601941`). Independent same-machine uninstrumented ABBA re-run of `waltz` (N=16, 2,048 batches): `15.190B / 15.160B` (`0.88s / 0.85s` real, `0.85s / 0.84s` user) → `12.180B / 12.332B` (`0.72s / 0.72s` real, `0.70s / 0.72s` user), a **-18.7% to -19.8% retired-instruction** and **-15% to -18% time** win over Slice 1 (~49% instruction and ~45% wall-time cumulative reduction vs pre-Slice-1 `fc4207749c`). Focused `bench_states waltz-deaths` matched all 66 work rows and digest `4e1397c9ccaa1a559004421245f9002996697bdfb45d0da477a5141a0c09189b` with allocations dropping -19.2% / -34.4% / -49.6% vs Slice 1 (`9,171 → 4,618` at N=16; -66.9% cumulative vs `13,934`). Independent paired uninstrumented `bench_steps` matched digest `143573614047661880` (`base 86bc346138` `25.460B` → `proj 7943601941` `25.361B` → `desc e057ba5241` `25.360B`, flat vs Slice 1, -0.39% vs base); saved forward/reverse curated `bench_search` pairs matched all three digests (`315857608085864485`, `4742163620004439216`, `17561986124750677614`), score hashes, action counts, and simulations with flat retired instructions (`-0.047%` / `+0.002%`; the `+3.4%` / `+1.0%` wall-time jitter was host noise, as `TriggerDescriptions` does not run during unobserved search rollouts).
- **What remains (why iterate):** Post-Slice-2 CPU profile (`.lf/scratch/perf/measure/descriptions/waltz_post2.sample`, 2,264 `Env::step` samples) shows `TriggerDescriptions::describe` fell from 24.2% (`351/1,450`) to ~6.7% (`120` stacked + `41` pending), with no remaining single avoidable hotspot in the `waltz` resolution-batch observation loop (`Game::step` 755/2,264, `Observation::try_build` 1,482/2,264 spread across permanents, cards, stack, action options, continuation frames, and decision view). However, `waltz-deaths[16]/granted/search` remains untouched and superlinear per simulation (**83.8 µs/sim** at N=16 vs **34.3 µs/sim** at N=4; 6,036 µs / 72 sims vs 824 µs / 24 sims), and `.lf/scratch/perf/measure/granted.sample` shows `priority_actions_for_object` (~1,115/2,004) and `permitted_priority_casts` (~758/2,004, ~38%) wasting route construction on land faces when `!window.land_available`. Audit of `managym/src/flow/action.rs::priority_actions_for_object` and `CastChoices::spell` confirms per-`profile` gating via `crate::cards::content_pack::spell_face(card, profile)` before `permitted_priority_casts` is exact (checking `window.land_available` for land faces, and `window.locked || !face.types.is_castable()` for non-land faces) while preserving face-down (`SpellProfile::FaceDown` resolves to a 2/2 creature face), modal double-faced spell/land cards, extra land plays, and overlapping route order. Proceed to Slice 3.

**Slice 3 done in `e9fdbaa7ed`** — Check each face before enumerating priority routes. At 16 deaths granted search fell from 83.8 to 43.0 µs/simulation with 46% fewer retired instructions in both orders and 44.9% fewer allocations. All 56 resolution views and labels, 34 choices and successors, 66 work rows, scores and curated digests matched. All 23 focused debug cases passed. Resolution allocation counts varied from 4,618 to 4,778 on the same binary and curated timing reversed with run order. See `.lf/scratch/perf/measure/routes/result.md`. All three planned experiments are built.

**Slice 4 done in `04225dc9e8`** — Index exact grants lazily per priority window, keep routes inline and deduplicate live exile slots. At 16 grants Waltz search used 6.5% fewer instructions, 33% fewer allocations and 42.54 → 39.15 µs/sim. Inside Information used 15% fewer allocations and 26.34 → 25.93 µs/sim. All 61 choices, scores, successors, 56 Waltz views and labels, 78 work rows and curated digests matched. All 31 debug cases passed. General pricing still resolves grants by key. No general wall-time win claimed. See `.lf/scratch/perf/measure/grants/result.md`.

**Slice 5 done in `217a4a5fa4`** — Skip impossible timing before constructing routes, summarize grants per player, reuse resolved Sneak keywords and pull overlapping casts directly. Versus `04225dc9e8` at 16 grants Waltz used 14.1–14.9% fewer instructions and 39.37 → 32.74 µs/sim, Inside Information 26.09 → 22.88 µs/sim. All 56 views/labels, 61 choices/scores/successors, 78 work rows and curated digests matched. Curated search used 0.65% fewer instructions, wall time varied. All 45 focused debug tests passed. Per-simulation cost still rises with grant count. All planned slices built. See `.lf/scratch/perf/measure/timing/result.md`.

**Slice 6 done in `1ca8450d62`** — Share immutable terms (880 → 152 bytes per grant), gather exile candidates once, screen plain faces and competing costs early. Against `217a4a5fa4` at 16 grants Waltz used 18.4% fewer instructions and 32.52 → 26.86 µs/sim, Inside Information 22.50 → 20.26. Eight inline slots added 1,624 allocations per Waltz search, 16 restored parity with a 17-land spill test. All 56 views/labels, 61 choices/scores/successors, 78 work rows and curated digests matched. 36 engine and 32 card tests passed. Search instructions fell 0.58%, steps rose 0.04–0.13%, wall times varied. All passes built. See `.lf/scratch/perf/measure/inline/result.md`.

**Review pass 6 (verified Slice 6, advance).**
- **What held:** Code audit of `1ca8450d62` (`managym/src/flow/{action.rs,cast_permission.rs,play.rs,resolution.rs,resolution_tests.rs}`, `managym/src/policy_input/tests.rs`, `managym/cards/tests/cards/{akh,fdn,tla,war}.rs`) confirms exact semantic equivalence: `PlayGrant.terms: Arc<PlayTerms>` (152 bytes, guarded `<= 160`) preserves identical `Serialize`/`state_digest` (via `serde` `rc` feature) and value-based `PartialEq`/`Eq`; `Effect::GrantPlay` hoists loop-invariant `reads_source`, `source`, and `Arc<PlayTerms>`; `grant_player` keeps identical behavior with `#[inline(always)]` fixed-player match and `#[inline(never)]` `source_grant_player`; `ExilePlays` + `static_exile_plays` + `library_plays` preserve exact candidate order (`grants` → `marked` → `linked` → `chosen` → `exile` → `own` → `library_plays`) and first-visit `[u64; 4]` + `BTreeSet` dedup (`SmallVec<[ObjectId; 16]>` avoids 16-grant spills while the 17-land test covers overflow); `front_only = card.inset.is_none() && !card.modal_back && card.statics.is_empty()` mathematically implies `cast_profiles` yields strictly `[SpellProfile::Front]` and `spell_face(card, Front) == Some(card)` (checked by `debug_assert!`), so pre-screening `window.face_available(self, card, card)` in `priority_actions_for_object` is exact; `play_cost_permits_profile` matches `play_terms_cast(profile, Some(terms)).is_some()` across all 13×11 `PlayCost`×`SpellProfile` pairs (since `PlayCost::is_alternative()` is `*self != Self::Normal`), and short-circuiting `terms.predicate.is_default()` is exact. `check_probes.py` and `check.py` confirmed byte-for-byte parity across all 56 Waltz views/labels, all 61 Waltz + Inside Information choices/scores/successors, all 66 `waltz-deaths` rows (digest `4e1397c9ccaa1a559004421245f9002996697bdfb45d0da477a5141a0c09189b`), and all 12 `inside-information` rows (digest `0e970047cc409d79d7257deb05bf2836d518d74b7a76c5191ebfab3d69751c72`). Independent same-machine uninstrumented ABBA re-run of `granted` (N=16, 256 reps) dropped from `10.426B / 10.427B` (`0.63s / 0.63s` real, `0.62s / 0.63s` user) to `8.501B / 8.503B` (`0.53s / 0.54s` real, `0.52s / 0.53s` user; **-18.5% retired instructions**, **-15% time**); independent ABBA `bench_steps` matched digest `143573614047661880` (`25.271B / 25.259B` → `25.258B / 25.255B`, `-0.03%`, clearing the earlier noisy +0.04–0.13%; **-0.80% cumulative** vs synced base `86bc346138` `25.458B`); saved forward/reverse `bench_search` matched all three digests (`315857608085864485`, `4742163620004439216`, `17561986124750677614`) and dropped **-0.58%** (`284.074B / 284.009B` → `282.422B / 282.376B`; **-1.77% cumulative** vs synced base `287.465B`); `bench_states` cut `waltz-deaths[16]/granted/search` `32.52 → 26.86 µs/sim` (-17.4%; **-68.0% cumulative** vs pre-Slice-3 `83.8 µs/sim`) and `inside-information[16]/grants/search` `22.50 → 20.26 µs/sim` (-9.9%), with matching allocation counts and -12.7% / -14.9% allocated bytes. `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`, `scripts/public_api.py check`, `cargo check --workspace --all-targets`, `cargo check -p managym --features python`, and `cargo check -p managym --features benchmark --examples` all passed.
- **What was ruled out (why advance):** Post-Slice-6 CPU profile (`.lf/scratch/perf/measure/inline/granted_post6.sample`, 2,235 `flat_mc_scores` samples) shows `priority_actions` down from ~60% (pre-Slice-3) and 31.0% (post-Slice-5) to **21.5%** (`480/2,235`, of which `145/2,235` is genuine legal-route enumeration in `priority_play_routes`/`permitted_priority_casts`), and `Vec<PlayGrant>::clone` gone from the profile. Rollout time is now dominated by core game simulation (`perform_turn_based_actions` 17.0%, `execute_action`/`play_land` 14.1%, `turn_tick` transitions 12.3%, `check_state_based_actions` + `layer_board` 9.8%, `clone_branch` + `drop_glue` 8.5%, `fold_action_space` 6.2%). Total grant-count scaling on `waltz-deaths` is now only +2.4% at N=8 (`24.15` vs `23.58 µs/sim` at N=4) and +13.9% at N=16 (`26.86 µs/sim`, only `3.28 µs/sim` total headroom); `inside-information` scales sublinearly with real legal choices (`5 → 8 → 14` offers, `16.23 → 18.11 → 20.26 µs/sim`). Micro-optimizing the remaining `priority_actions` grant loop (`ExilePlays::insert` inlining `29/2,235`, inline `flash` bit on `PlayGrant`, or caching per-player grant summaries on `CastPermissions`) was ruled out: small ceiling (<3–5% on synthetic 16-grant boards, ~0% on curated decks) vs added invalidation complexity. Pre-existing global hotspots remain documented under `engine-performance, inherited` below. Deferred to later steps / CI: full Rust `cargo nextest`, Python extension rebuild (`scripts/build_managym_extension.py`) + pytest, and Linux CI `Engine Budget`.

**engine-performance, inherited.** On the curated matchup, permanent projection accounts for 200/1,405 base and 212/1,423 candidate step samples. Search priority enumeration accounts for 4,324/17,329 and 4,347/17,313 samples, with payment frames at 3,955 and 3,892 and layer_board at 2,064 and 2,065. These are inclusive counts. Keep general payment, layer and permanent work outside DSK. If investigating the inherited grant scans, replay `waltz-deaths` and compare to `inside-information` with mixed land/spell grants, requiring equal ordered offers and scores plus lower per-simulation cost. No additional Work under this Task's directive.
