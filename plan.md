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

### `slice-1` — Core composing DSK instants/sorceries & `Murder` (20 cards + 2 tokens)

- **Cards (20)**:
  - `dsk.beastie_beatdown` — Beastie Beatdown (`dsk #210`, `5f889c95-46af-4fd9-aff2-573d5384fd58`)
  - `dsk.commune_with_evil` — Commune with Evil (`dsk #87`, `9ab94ebe-b51b-4c6f-af43-0ed80e2808a3`)
  - `dsk.coordinated_clobbering` — Coordinated Clobbering (`dsk #173`, `d498cd5d-5807-4297-bc8a-c0941f2f5ce2`)
  - `dsk.demonic_counsel` — Demonic Counsel (`dsk #92`, `ff79c845-4115-4fbf-b20f-37470f2bf7fb`)
  - `dsk.dont_make_a_sound` — Don't Make a Sound (`dsk #49`, `b5f42e59-7315-41cb-9c41-346e44f0c5fb`)
  - `dsk.drag_to_the_roots` — Drag to the Roots (`dsk #213`, `46f46095-6479-46b0-9e59-194d83f86a46`)
  - `dsk.emerge_from_the_cocoon` — Emerge from the Cocoon (`dsk #5`, `3ba16fbf-2d44-4337-87cb-6ff6b84a258a`)
  - `dsk.enter_the_enigma` — Enter the Enigma (`dsk #52`, `cf5479c7-9e46-4a57-abe7-8cc670de89e4`)
  - `dsk.final_vengeance` — Final Vengeance (`dsk #99`, `648da934-71f6-4945-a08f-09698414417b`)
  - `dsk.give_in_to_violence` — Give In to Violence (`dsk #101`, `00ac1759-d4cc-41d5-a9b7-a89b80d2190c`)
  - `dsk.glimmerburst` — Glimmerburst (`dsk #62`, `fe1ab8db-3994-4b6d-9eaf-75243a78b715`) + `token.glimmer` (`tdsk #4`, `475c7449-2c95-4873-94de-68a5e06cdfb8`)
  - `dsk.horrid_vigor` — Horrid Vigor (`dsk #184`, `c175c998-7b80-4187-bdbc-5b6e0d7eac91`)
  - `dsk.impossible_inferno` — Impossible Inferno (`dsk #140`, `a35248f9-9a4e-4758-a4c1-0e0c83e3fd75`)
  - `dsk.jump_scare` — Jump Scare (`dsk #17`, `a2dd8903-31ca-470d-b2ff-280f6d40c794`)
  - `dsk.live_or_die` — Live or Die (`dsk #107`, `cd81e438-e38f-42a1-b677-202dbcb3837c`)
  - `dsk.midnight_mayhem` — Midnight Mayhem (`dsk #222`, `4fc0b94f-08b3-4fb6-9b09-2f3a215203ca`) + `token.gremlin` (`tdsk #11`, `d948b503-890a-49d5-a3cf-cb6e604851b8`)
  - `m13.murder` — Murder (`m13 #101`, `c8676f02-cf1e-4d40-a0c5-6e5a97417898`) in `managym/cards/data/m13.json`
  - `dsk.peer_past_the_veil` — Peer Past the Veil (`dsk #226`, `874eadb6-602e-47dc-8094-82e37ac89c94`)
  - `dsk.winters_intervention` — Winter's Intervention (`dsk #123`, `b33d38fa-bbcf-4bcc-93a8-adbfd9c93faa`)
  - `dsk.withering_torment` — Withering Torment (`dsk #124`, `38048d14-3463-4157-951f-1d68ec78a64e`)
- **Non-trivial external/rules scenarios to reproduce**:
  - `Beastie Beatdown`: requires both targets to cast; if either becomes illegal at resolution, no damage is dealt; if your creature becomes illegal, no counters placed even with Delirium (WotC rulings); with Delirium, counters apply BEFORE damage so damage uses boosted power.
  - `Coordinated Clobbering`: 1 or 2 untapped creatures; if one becomes tapped/removed in response, it becomes an illegal target and deals 0 while the remaining legal creature still taps and deals its power; if opponent's creature becomes illegal, no damage is dealt (WotC ruling); multi-creature simultaneous damage batch with distinct powers (`DealDamage` with `by: ClauseTarget(0)` + `Property(Affected, Power)`).
  - `Demonic Counsel`: without Delirium, searches for Demon and REVEALS it (opponent's `known_hand` sees it); with Delirium, searches for ANY card and does NOT reveal it (opponent's `known_hand` stays empty; WotC ruling); always shuffles even on fail-to-find.
  - `Don't Make a Sound`: opponent pays `{2}` -> spell stays on stack AND caster surveils 2; opponent declines/can't pay -> spell countered and NO surveil.
  - `Drag to the Roots`: Delirium discount locks during casting (CR 601.2f, WotC ruling); targets any nonland permanent (cannot target lands).
  - `Midnight Mayhem`: only Gremlins controlled at resolution gain menace/lifelink/haste (a Gremlin entering later in the turn does not; WotC ruling).
  - `Peer Past the Veil`: discards entire hand first, THEN counts distinct card types in graveyard (so discarded cards count, while `Peer Past the Veil` itself on the stack does NOT count; WotC ruling, XMage `DeliriumTest::noDeliriumTest`).
  - `Impossible Inferno`: Delirium impulse play window lasts until end of your next turn and respects normal land/spell timing (WotC ruling).
  - `Enter the Enigma`, `Winter's Intervention`, `Withering Torment`: illegal target fizzles the entire spell (no draw / no life gain / no life loss; WotC rulings).
  - `Jump Scare`: layer 4 adds Enchantment + Creature + Horror in addition to existing types; layer 6 adds flying; layer 7c adds +2/+2; all expire at cleanup (triggers Eerie? No, permanent didn't enter; interacts with `Withering Torment` enchantment targeting).
- **Card test roots**: `d_g` (`managym/cards/tests/cards/dsk.rs`), `m` (`managym/cards/tests/cards/m13.rs`), `catalog`.
- **Focused `cargo test` filters**:
  ```bash
  /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 \
    sh -c 'cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog && cargo test -p managym-cards --test d_g dsk::dsk3_slice1 -- --test-threads 2 && cargo test -p managym-cards --test m m13::murder -- --test-threads 2'
  ```
- **Deleted symbols**: None.

### `slice-2` — Complex composing DSK spells (12 cards)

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

### `slice-3` — Conditional `EffectValue::If` + `Let's Play a Game` (1 card)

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

### `slice-4` — `How::Revealed` & departed paid-card inspection + `Monstrous Emergence` & `Grab the Prize` (2 cards)

- **Engine edits**:
  - `managym/state/src/payment.rs`: append `How::Revealed`.
  - `managym/src/flow/payment.rs`: `CostComponent::Reveal(_)` records `receipt.contribute(object, How::Revealed, Toward::Printed)`; add `How::Revealed` to `CostComponent::Source` exhaustive match.
  - `managym/src/flow/resolution.rs`:
    - `GameValueEnv::property`: handle `ObjectSelector::Union` over `ObjectSelector::Paid(_)` via `paid_property` (live / LKI / `departed_card_property`, CR 608.2h).
    - `GameValueEnv::objects`: handle `ObjectSelector::Matching { of: Paid(How::Discarded), in_zone: None, .. }` falling back to `retained_base` when the discarded card already left graveyard/exile before resolution (CR 608.2h).
  - Projections: `managym/src/agent/ability_description.rs`, `managym/src/agent/effect_execution.rs`, `managym/src/agent/effect_execution/execution_note.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/src/policy_input/mod.rs`, `managym/src/policy_input/words.rs`.
- **Cards (2)**:
  - `dsk.grab_the_prize` — Grab the Prize (`dsk #138`, `50895202-f1a1-4840-a11a-55b78b8b5929`)
  - `dsk.monstrous_emergence` — Monstrous Emergence (`dsk #191`, `b999eb47-b842-47f1-be91-c79fc46e1896`)
- **Card test roots**: `d_g`, `catalog`, `observability`, plus `managym-engine` `record_vocabulary` / `effect_execution` / `policy_input` tests.
- **Focused `cargo test` filters**:
  ```bash
  /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 \
    sh -c 'cd managym && cargo test -p managym-engine --lib "record_vocabulary|effect_execution" -- --test-threads 2 && cargo test -p managym-cards --test observability -- --test-threads 2 && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog && cargo test -p managym-cards --test d_g dsk::dsk3_slice4 -- --test-threads 2'
  ```
- **Deleted symbols**: None.

### `slice-5` — `ExileFromGraveyard { another }` + `Say Its Name` (1 card) + Handoff Checks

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
