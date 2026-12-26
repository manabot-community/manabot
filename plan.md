# Plan: BLB 2 — Bloomburrow instants and sorceries part 1 of 2 (26 cards)

Task: `dabc15` (`dabc150d-71d3-80b8-a596-b1b26c667700`)
Base snapshot audited: `b2d26802c` (`origin/main`; reconciled from brief snapshot `a90dd059c7`).
Assigned cohort: 26 Standard-legal paper instants printed in BLB (24 first-printed in `blb`, 1 reprint first-printed in `kld` (`kld.flame_lash`), 1 reprint first-printed in `dmu` (`dmu.shore_up`)). None are yet admitted or in `printings/*.tsv` at `b2d26802c`. No cards are blocked and no cross-engine refactors are required. BLB is a partial set (206 paper identities still missing), so Limited closure does not apply to this batch.

## Host, lock, and verification rules (carry across every pass)

- Run on `mini-heart` with `sccache` and one shared native build slot.
- Prefix every native build, measurement, test, and extension rebuild with the exact lock pair in order, releasing both locks between commands:
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 ...
  ```
- Bound native tests and seeded QA after the locks (macOS lacks GNU `timeout`):
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 perl -e 'alarm 290; exec @ARGV' -- ...
  ```
- If compilation needs a separate step, pre-build the targeted binary with `cargo test --no-run` under the same locks first. When one test binary serves several focused filters, run them together in one bounded command and record the matched checks.
- Run Python via `uv run --no-sync` against the rebuilt checkout extension.
- Local verified Scryfall Default Cards snapshot (quote path):
  `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
- Preserve 0.4.x compatibility, both `card_frames` settings of the single graph policy input, exact legal offers, viewer privacy, forks, replay, and unaffected digests.
- After the last Rust edit before any push, run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`. Because Slice 1 appends a variant to `GiftKind` in `managym-state`, compile all targets with the CI clippy command (`cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`) under the native locks before pushing.
- Run `uv run --no-sync python scripts/judge_qa_census.py check` with the rebuilt extension before publishing.
- Keep `.lf/wave/coverage/review.jsonl` untouched (no entries for these 26 cards; card PRs do not add planning rows to `review.jsonl`).

## Shared mechanisms

### `GiftKind::Food` (extending Gift — CR 702.174)

- **CR rule & noun:** CR 702.174 ("gift", specifically CR 702.174a–b, 702.174d "gift a Food", 702.174j, 702.174m). An optional additional cost promised to an opponent during CR 601.2b; for an instant or sorcery, the promised opponent receives the gift as the spell resolves before its other effects (CR 702.174b).
- **External engine audit:**
  - **Phase:** `crates/engine/src/types/ability.rs` models `Effect::GiftDelivery { .. }` and carries `pub gift_recipient: Option<PlayerId>` (CR 702.174a) on cast/stack metadata; no separate `GiftKind` enum exists in `crates/engine/src/types/casting_costs.rs`.
  - **Forge:** `forge-game/src/main/java/forge/game/cost/CostPromiseGift.java` implements `CostPromiseGift` (choosing an opponent with `paymentOrder() = -1`), paired with `Keyword.GIFT` (`Keyword.java:96`) and per-card `SVar:GiftAbility` scripts (e.g. `forge-gui/res/cardsfolder/n/nocturnal_hunger.txt` and `c/crumb_and_get_it.txt` use `DB$ Token | TokenScript$ c_a_food_sac | TokenOwner$ Promised | GiftDescription$ a Food`). Conditional-target gift spells (`c/consumed_by_greed.txt`, `p/peerless_recycling.txt`, `s/sazacaps_brew.txt`) branch targets on `Count$PromisedGift`.
  - **XMage:** `Mage/src/main/java/mage/abilities/keyword/GiftAbility.java` implements `OptionalAdditionalSourceCosts` over `Mage/src/main/java/mage/constants/GiftType.java` (`CARD`, `FOOD`, `TREASURE`, `TAPPED_FISH`, `OCTOPUS`, `EXTRA_TURN`), where `GiftType.FOOD` creates `new FoodToken()` for the promised opponent. `Mage.Tests/src/test/java/org/mage/test/cards/abilities/keywords/GiftTest.java` tests `Dawn's Truce` (`testNoGift`, `testGift`), `Nocturnal Hunger` (`testNoGiftToken`, `testGiftToken`), `Blooming Blast` (`test_CastWithConvoke_PromisedGift`, `test_CastWithConvoke_NotPromisedGift`, mana-ability rollback keeping promised gift), and conditional-target gift spells (`testLongRiversPull`, `testNoGiftExtraTarget`, `testGiftExtraTarget`).
- **Single owner:** `GiftKind` in `managym/state/src/card.rs`, stored inside `AdditionalCost::Gift(GiftKind)` on printed cards and carried on stack spells via the 8-byte `AnnouncedCosts` (`Option<Arc<Vec<AnnouncedCost>>>` -> `AnnouncedPrintedCost::Gift(GiftKind)`) alongside `SpellOnStack.gift_recipient: Option<PlayerId>`. Existing variants are `Treasure`, `Card`, `TappedFish`; ordinary spells allocate nothing on the hot path.
- **Managym choice:** Append `GiftKind::Food` to `GiftKind` (preserving discriminants and existing learning-token identities for `Treasure`, `Card`, `TappedFish`), returning `Effect::create_tokens("token.food", 1)` from `GiftKind::delivery_effect` and `"a Food"` from `GiftKind::name`. Reuse `AdditionalCost::Gift(GiftKind)` + `Condition::GiftPromised` (for same-target or untargeted spells) and `Program::Modes { when_kicked: Some(WhenKicked::Instead), .. }` (already established by `blb.into_the_flood_maw` and `blb.long_rivers_pull`, and excluded from modal-spell checks in `flow/modes.rs` and `flow/zones.rs`) for gift-conditional targets (`Consumed by Greed`, `Peerless Recycling`, `Sazacap's Brew`).
- **Consumer projection:**
  - `Observation` / `Experience` / Academy: `StackObjectData.gift_recipient` (`managym/src/agent/observation.rs`, `observation_json.rs`, `experience.rs`) already projects the promised opponent; no new wire columns or schema bumps.
  - `PolicyInput` (both `card_frames=False` and `card_frames=True`): `gift_recipient => Edge(EdgeKind::Affects)` (`managym/src/policy_input/coverage.rs`, `mod.rs`) and program tokens via `TokenWriter`. Register `AnnouncedPrintedCost::Gift(GiftKind::Food)` in `managym/src/agent/record_vocabulary.rs` and `AdditionalCost::Gift(GiftKind::Food)` in `managym/cards/tests/cards/observability.rs`.
  - `text_observation` / `DecisionContext`: `CastCostPrompt::Additional(_, _, AdditionalCost::Gift(gift))` (`managym/src/flow/action.rs`) formats `"Promise an opponent a gift: a Food"` via `gift.name()`.
- **Rust fixture scenarios:**
  - `Crumb and Get It` with and without `Gift a Food`: Food token created for opponent before `+2/+2` and indestructible; Food is an artifact (not creature) and can be sacrificed for `{2}, {T}` to gain 3 life; fizzled/countered spell creates no Food.
  - `Nocturnal Hunger` with and without `Gift a Food`: with gift, opponent creates a Food token before destruction and caster loses no life; without gift, caster loses 2 life and opponent gets no Food; fizzled spell neither creates Food nor loses life.
  - `Sazacap's Brew` combining `AdditionalCost::Gift(TappedFish)` + mandatory `AdditionalCost::Pay(Discard)` + `WhenKicked::Instead`: verify cast-announcement order (promise gift -> choose targets -> discard), ungifted cast succeeds with no creatures on board, gifted cast requires a creature you control and fails/is not offered without one, tapped Fish enters before target player draws 2.
  - `Consumed by Greed` and `Peerless Recycling` conditional targeting: ungifted cast ignores extra/replacement target requirements; gifted cast enforces them; partial illegality on `Consumed by Greed` still delivers gift and resolves legal target, while all targets illegal fizzles with no gift.
  - Copy of a gifted spell (`Fork` / `CopySpell`): copy keeps promised gift and recipient (CR 707.10).
  - Verify `record_vocabulary`, `observability::every_effect_variant_reaches_the_learning_tokens`, and both `card_frames` layouts for a stack spell with `GiftKind::Food`.

## Slices

### Slice 1 — `gift-spells` (1 local primitive + 8 BLB cards)

- **Status:** done (commit see git log; 9 `gift_instants` tests pass, catalog+observability green). Deferred to Slice 2 handoff: rulings witnesses, printings refresh, clippy, record_vocabulary lib test.
- **Engine changes:**
  - `managym/state/src/card.rs`: append `GiftKind::Food` to `GiftKind` (`delivery_effect` -> `token.food`, `name` -> `"a Food"`).
  - `managym/src/agent/record_vocabulary.rs`: add `Gift(crate::state::card::GiftKind::Food)` witness.
  - `managym/cards/tests/cards/observability.rs`: add `AdditionalCost::Gift(GiftKind::Food)` witness.
  - Deleted symbols: none.
- **Cards (`managym/cards/data/blb.json`, sorted by `key`):**
  1. `blb.blooming_blast` (`blb #126`, `0cd92a83-cec3-4085-a929-3f204e3e0140`): `Gift(Treasure)`; 2 damage to target creature; if `GiftPromised`, 3 damage to `TargetController`.
  2. `blb.consumed_by_greed` (`blb #87`, `e50acc41-3517-42db-b1d3-1bdfd7294d84`): `Gift(Card)`; `WhenKicked::Instead` — ungifted: `TargetClause(Opponent)` -> `ForPlayer { player: TargetClause(0), effects: [EachPlayerChooses { from: Each(Battlefield, Creature), own: true, chooser: You, min: 1, max: 1, greatest: Power, effects: [Sacrifice(You, Selected)] }] }`; gifted: same + `TargetClause` returning target creature card from your graveyard to hand.
  3. `blb.crumb_and_get_it` (`blb #8`, `3c7b3b25-d4b3-4451-9f5c-6eb369541175`): `Gift(Food)`; target creature you control gets `+2/+2` EOT; if `GiftPromised`, also gains `indestructible` EOT.
  4. `blb.dawns_truce` (`blb #9`, `8f72bfa0-efef-48ce-aff8-d5818ed71ba6`): `Gift(Card)`; `ApplyContinuous` `Hexproof` to `Players(You)` and `AddKeywords([hexproof])` to `Each(Battlefield, You)` EOT; if `GiftPromised`, `AddKeywords([indestructible])` to `Each(Battlefield, You)` EOT.
  5. `blb.nocturnal_hunger` (`blb #102`, `742c0409-9abd-4559-b52e-932cc90c531a`): `Gift(Food)`; destroy target creature; if `Not(GiftPromised)`, lose 2 life.
  6. `blb.parting_gust` (`blb #24`, `1086e826-94b8-4398-8a38-d8eacca56a43`): `Gift(TappedFish)`; exile target nontoken creature (`token: false`); if `Not(GiftPromised)` and `Condition::Moved`, `CreateDelayedTrigger` at next end step (`NextEndStep`, `Once`, capturing `Moved`) returning `Remembered` to `Battlefield` `under: Owner` `with_counters: [plus_one_plus_one]`.
  7. `blb.peerless_recycling` (`blb #188`, `5f72466c-505b-4371-9366-0fde525a37e6`): `Gift(Card)`; `WhenKicked::Instead` — ungifted: return 1 target permanent card (`card_types_any: [Artifact, Battle, Creature, Enchantment, Land, Planeswalker]`) from your graveyard to hand; gifted: return 2 target permanent cards (`min: 2, max: 2`) from your graveyard to hand.
  8. `blb.sazacaps_brew` (`blb #151`, `6d963080-b3ec-467d-82f7-39db6ecd6bbc`): `additional_costs: [Gift(TappedFish), Pay(Discard(1))]`; `WhenKicked::Instead` — ungifted: target player draws 2; gifted: target player draws 2 + target creature you control gets `+2/+0` EOT.
- **Non-trivial XMage/Forge & rules test scenarios:**
  - `Blooming Blast`: targeting your own creature deals 3 damage to you (`TargetController`) while opponent still receives the Treasure (XMage `GiftTest` convoke/gift scenarios); fizzled spell creates no Treasure and deals no damage.
  - `Consumed by Greed`: opponent with two creatures tied for greatest power chooses which to sacrifice (`f6fb0dfb9181`); opponent with no creatures still lets gifted graveyard return resolve; ungifted cast works with empty graveyard; gifted cast with empty graveyard is disallowed; making target opponent hexproof in response still draws gift card and returns graveyard creature (partial illegality).
  - `Dawn's Truce`: player hexproof prevents opponent targeting you (`Lightning Bolt`) and permanents you control (`Murder`); with gift, opponent draws before protection applies and permanents survive `Wrath of God` (`XMage GiftTest::testNoGift`, `testGift`).
  - `Parting Gust`: without gift, exiled creature returns at next end step as a new object with one `+1/+1` counter — prior Auras go to graveyard, prior Equipment detaches, prior counters are gone (`f041bae3a1c9`); casting during an end step returns at the following turn's end step; with gift, tapped Fish enters first and exiled creature does not return; nontoken filter rejects creature tokens.
  - `Peerless Recycling`: ungifted requires >=1 permanent card in graveyard (rejects instants/sorceries); gifted requires >=2 distinct permanent cards in graveyard (cannot promise gift with only 1 permanent card).
  - `Sazacap's Brew`: requires another card in hand to discard; ungifted cast allowed with empty battlefield; gifted cast requires a creature you control, gives tapped Fish before draw 2, pumps creature `+2/+0`; if creature leaves before resolution, target player still draws 2 and opponent still gets Fish.
- **Test roots & focused Cargo commands (under both locks + `perl` timeout):**
  - Card test root: `a_c` (`managym/cards/tests/cards/blb.rs`), plus `catalog`, `observability`, and `managym-engine --lib` (`record_vocabulary`, `effect_execution`, `policy_input`).
  - Filters:
    - `cargo test -p managym-cards --test catalog`
    - `cargo test -p managym-cards --test observability every_effect_variant_reaches_the_learning_tokens`
    - `cargo test -p managym-engine --lib 'record_vocabulary|effect_execution|bargain_does_not_promise_a_gift'`
    - `cargo test -p managym-cards --test a_c 'blb::blooming_blast|blb::consumed_by_greed|blb::crumb_and_get_it|blb::dawns_truce|blb::nocturnal_hunger|blb::parting_gust|blb::peerless_recycling|blb::sazacaps_brew'`

### Slice 2 — `blb-instants-composition` (18 composing cards + final handoff checks)

- **Status:** done (commits: 18 cards; rulings witnesses + printings). Handoff run: fmt, clippy (no new warnings in cards tests), conformance, printings, catalog, observability, rulings_census 0 missing, judge_qa, coverage report all green. `record_vocabulary` lib filter matches 0 tests (not run).
- **Engine changes:** none (pure catalog composition over existing primitives).
- **Deleted symbols:** none.
- **Cards:**
  - In `managym/cards/data/blb.json` (16 cards, test root `a_c`):
    1. `blb.conduct_electricity` (`blb #130`, `2f373dd6-2412-453c-85ba-10230dfe473a`): `TargetClause` 0 (`min: 1, max: 1`, Creature) + `TargetClause` 1 (`min: 0, max: 1`, Creature `token: true`, no `DistinctFromEarlier`) + `Simultaneously([DealDamage(6, ClauseTarget(0)), DealDamage(2, ClauseTarget(1))])`.
    2. `blb.dazzling_denial` (`blb #45`, `8739f1ac-2e57-4b52-a7ff-cc8df5936aad`): `TargetClause` (Stack spell) -> `If(Controls(Bird), CounterUnlessPays(Target, {4}), CounterUnlessPays(Target, {2}))`.
    3. `blb.dire_downdraft` (`blb #46`, `f1931f22-974c-43ad-911e-684bf3f9995d`): `CostModification` (`subject: This`, `target: Matching { predicate: { card_type: Creature, any_of: [{attacking: true}, {tapped: true}] } }`, reduce `{1}`) + `TargetClause` (Creature) + `OwnerPutsIntoLibrary { top: true }`.
    4. `blb.early_winter` (`blb #93`, `5030e6ac-211d-4145-8c87-998a8351a467`): `Program::Modes` — mode 0: exile target creature; mode 1: `ForPlayer(Target(Opponent), [SelectCards(Each(Battlefield, You, Enchantment), min: 1, max: 1, [Move(Selected, Exile)])])`.
    5. `blb.hazels_nocturne` (`blb #97`, `239363df-4de8-4b64-80fc-a1f4b5c36027`): `TargetClause` (`min: 0, max: 2`, Creature cards in your graveyard) -> `Move(Targets, Hand)` + `LoseLife(EachOpponent, 2)` + `GainLife(You, 2)`.
    6. `blb.high_stride` (`blb #176`, `09c8cf4b-8e65-4a1c-b458-28b5ab56b390`): target creature gets `+1/+3` and `reach` EOT; untap it.
    7. `blb.mabels_mettle` (`blb #21`, `5cfcf83f-089c-4e35-855e-b61b98bb1cd8`): `TargetClause` 0 (`min: 1, max: 1`, Creature -> `+2/+2` EOT) + `TargetClause` 1 (`min: 0, max: 1`, Creature, `relation: DistinctFromEarlier` -> `+1/+1` EOT).
    8. `blb.overprotect` (`blb #185`, `079e979f-b618-4625-989c-e0ea5b61ed8a`): target creature you control gets `+3/+3` and `trample`, `hexproof`, `indestructible` EOT.
    9. `blb.pawpatch_formation` (`blb #186`, `b82c20ad-0f69-4822-ae76-770832cccdf7`): `Program::Modes` — mode 0: destroy target creature with flying; mode 1: destroy target enchantment; mode 2: draw 1 + create `token.food`.
    10. `blb.polliwallop` (`blb #189`, `6bc4963c-d90b-4588-bdb7-85956e42a623`): `CostModification` (Affinity for Frogs: reduce `{1}` per Frog you control) + `TargetClause` 0 (Creature you control -> `Remember(Target)`) + `TargetClause` 1 (Creature opponent controls -> `If(Objects(Remembered) >= 1, DealDamage(Mul(Power(Remembered), 2), what: Target, by: Remembered))`).
    11. `blb.rabbit_response` (`blb #26`, `c4ded450-346d-4917-917a-b62bc0267509`): `Each(Battlefield, You, Creature)` gets `+2/+1` EOT; if you control a Rabbit, `Scry(2)`.
    12. `blb.rabid_gnaw` (`blb #147`, `2f815bae-820a-49f6-8eed-46f658e7b6ff`): `TargetClause` 0 (Creature you control -> `+1/+0` EOT, `Remember(Target)`) + `TargetClause` 1 (Creature opponent controls -> `If(Objects(Remembered) >= 1, DealDamage(Power(Remembered), what: Target, by: Remembered))`).
    13. `blb.scales_of_shale` (`blb #110`, `9ae14276-dbbd-4257-80e9-accd6c19f5b2`): `CostModification` (Affinity for Lizards: reduce `{1}` per Lizard you control) + target creature gets `+2/+0`, `lifelink`, `indestructible` EOT.
    14. `blb.sonar_strike` (`blb #32`, `a50da179-751f-47a8-a547-8c4a291ed381`): 4 damage to target creature with `any_of: [{attacking: true}, {blocking: true}, {tapped: true}]`; if you control a Bat, gain 3 life.
    15. `blb.spellgyre` (`blb #72`, `f6f6620a-1d40-429d-9a0c-aaeb62adaa71`): `Program::Modes` — mode 0: counter target spell; mode 1: `Surveil(2)` then `DrawCards(2)`.
    16. `blb.take_out_the_trash` (`blb #156`, `7a1c6f00-af4c-4d35-b682-6c0e759df9a5`): 3 damage to target creature or planeswalker; if you control a Raccoon, `May([Discard(1), If(Moved, DrawCards(1))])`.
  - In `managym/cards/data/kld.json` (1 card, test root `h_l`):
    17. `kld.flame_lash` (`kld #266`, `ac44e3cb-cc69-4222-87bc-ffa54b7ab34a`): 4 damage to any target (creature, planeswalker, battle, or player).
  - In `managym/cards/data/dmu.json` (1 card, test root `d_g`):
    18. `dmu.shore_up` (`dmu #64`, `9d933bf1-14f0-4150-a0d2-6b845b9624cf`): target creature you control gets `+1/+1` and `hexproof` EOT; untap it.
- **Non-trivial Forge/XMage & rules test scenarios:**
  - `Conduct Electricity` (Forge `c/conduct_electricity.txt`): targeting a single creature token with both clauses deals 6 + 2 = 8 damage to it (`c813f85197d7`); targeting 1 creature with 0 tokens still works; non-token creature cannot be chosen as second target.
  - `Dazzling Denial`: controlling 0 Birds taxes `{2}`, controlling 1 Bird taxes `{4}`, controlling 2+ Birds still taxes only `{4}` (`e57283270ca7`); Bird check happens on resolution (removing Bird in response drops tax back to `{2}`).
  - `Dire Downdraft` (Forge `d/dire_downdraft.txt`): costs `{2}{U}` targeting an attacking creature OR a tapped creature (and still `{2}{U}`, not `{1}{U}`, if both attacking and tapped), `{3}{U}` targeting an untapped non-attacking creature; target's owner chooses top vs bottom; melded permanent puts both cards on top or both on bottom in owner-chosen order (`4914c0ad7565`).
  - `Early Winter`: mode 1 exiles target creature (does not trigger dies); mode 2 lets target opponent choose among multiple enchantments they control and still resolves as a no-op if opponent controls 0 enchantments.
  - `Hazel's Nocturne`: cast with 0 targets still drains 2 life; cast with 1–2 targets where all become illegal fizzles with no life drain; cast with 2 targets where 1 becomes illegal still returns the other and drains 2 (`d359748ac9fe`).
  - `Mabel's Mettle` (Forge `m/mabels_mettle.txt`): second target must be distinct from first (`DistinctFromEarlier`); casting with only 1 target works.
  - `Polliwallop`: Affinity for Frogs reduces generic cost down to `{G}` (never reducing `{G}`); deals `2 * power` damage (reflecting layer buffs); if either target is illegal on resolution, no damage is dealt (`cd4fb84f8cfa`).
  - `Rabid Gnaw` (Forge `r/rabid_gnaw.txt`): pumps `+1/+0` first so damage uses boosted power; if opponent's creature is illegal on resolution, your creature still gets `+1/+0` with no damage; if your creature is illegal on resolution, nothing happens (`01bf3f808517`).
  - `Scales of Shale`: Affinity for Lizards reduces generic cost down to `{B}`; can target any creature (including opponent's); lifelink heals the creature's controller on combat damage.
  - `Sonar Strike`: legal targets include attacking (even with vigilance/untapped), blocking, and tapped creatures, rejecting untapped non-combat creatures; if target becomes illegal on resolution, spell fizzles and caster gains no life even with a Bat (`bc90c9f300eb`).
  - `Take Out the Trash`: targets creature or planeswalker (rejects player); Raccoon check on resolution; declining optional discard draws no card; empty hand skips/fails discard and draws no card.
  - `Shore Up` & `High Stride`: untapping an already-untapped creature is still legal; `Shore Up` rejects opponent's creatures whereas `High Stride` can target any creature.
- **Test roots & focused Cargo commands (under both locks + `perl` timeout):**
  - Card test roots: `a_c` (`blb::`), `h_l` (`kld::flame_lash`), `d_g` (`dmu::shore_up`).
  - Pass all affected roots in one invocation after `cargo test --no-run`.
- **Card-batch handoff checks (run on final slice and record commit + outputs here):**
  1. Canonicalize catalog JSON: `MANAGYM_CARDS_FORMAT=write` + `cargo test -p managym-cards --test catalog` (under locks).
  2. Rebuild native extension under locks:
     `/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 uv run --no-sync python scripts/build_managym_extension.py`
  3. Refresh printings & Scryfall snapshot from local bulk archive:
     - `uv run --no-sync python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
     - `uv run --no-sync python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  4. Verify batch completeness, Oracle rulings, and Judge Q&A:
     - `uv run --no-sync python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
     - `uv run --no-sync python scripts/rulings_census.py --set blb --set dmu --set kld --dump-missing` -> author rulings rows in `managym/tests/fixtures/oracle_rulings/{blb,dmu,kld}.{jsonl,none.txt}` -> rerun `uv run --no-sync python scripts/rulings_census.py --set blb --set dmu --set kld` (must report 0 missing, 0 stale).
     - `uv run --no-sync python scripts/judge_qa_census.py check`
  5. Rust handoff checks (under both locks + `perl -e 'alarm 290; exec @ARGV' --`):
     - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
     - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`
     - `(cd managym && cargo test -p managym --test conformance_tests)`
     - `(cd managym && cargo test -p managym-cards --lib printings::)`
     - `(cd managym && cargo test -p managym-cards --test catalog)`
     - `(cd managym && cargo test -p managym-cards --test observability)`
     - `(cd managym && cargo test -p managym --test rules_tests 'oracle_rulings|mechanic_rulings|cr_citations')`
     - `(cd managym && cargo test -p managym-engine --lib state_edit)`
  6. Python handoff checks (after final extension rebuild):
     - `uv run --no-sync pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
     - `uv run --no-sync pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
     - `uv run --no-sync pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`

## Authoritative Oracle rulings plan

Fetched from Scryfall WotC rulings for all 26 assigned cards:

- **Zero-ruling cards (10 cards -> append keys to `<set>.none.txt`):**
  - `blb.none.txt`: `blb.early_winter`, `blb.high_stride`, `blb.mabels_mettle`, `blb.overprotect`, `blb.rabbit_response`, `blb.scales_of_shale`, `blb.spellgyre`, `blb.take_out_the_trash`
  - `kld.none.txt`: `kld.flame_lash`
  - `dmu.none.txt`: `dmu.shore_up`
- **Shared Gift boilerplate rulings (8 hashes on each of the 8 Gift instants: `blooming_blast`, `consumed_by_greed`, `crumb_and_get_it`, `dawns_truce`, `nocturnal_hunger`, `parting_gust`, `peerless_recycling`, `sazacaps_brew`):**
  - `ae70792a834d` (promise as additional cost, not given while on stack): `tested` via each card's gift witness (or `blb::into_the_flood_maw_gift_gives_a_tapped_fish_and_bounces_any_nonland_permanent` / card's own witness verifying promise timing).
  - `39688066a60a` (instant/sorcery gift given before other effects on resolution): `tested` via card-specific gift-order witness.
  - `ae087cefcf0a` (countered / all targets illegal / leaves stack -> no gift and no other effects): `tested` via card-specific fizzle/counter witness.
  - `a2c8860b84ae` (cannot pay gift cost more than once): `tested` via gift cast witness confirming single yes/no gift offer.
  - `e5b49e1a42c7` (spell copy keeps promised gift; permanent copy does not): `tested` (`cards::blb::into_the_flood_maw_spell_copy_keeps_the_promised_gift` / `cards::hob::entering_as_a_copy_of_a_gift_permanent_does_not_promise_the_gift`, plus a copy witness on a batch card).
  - `da24d7410b25` (gift-conditional targets ignored unless gift promised): `tested` directly on `consumed_by_greed`, `peerless_recycling`, `sazacaps_brew`; `out-of-scope` on the 5 Gift instants with no gift-conditional targets (`blooming_blast`, `crumb_and_get_it`, `dawns_truce`, `nocturnal_hunger`, `parting_gust`), matching `blb.cruelclaws_heist`.
  - `883786ac0072` (permanent spells with gift trigger on entry): `out-of-scope` on all 8 instants (not permanent spells), matching `blb.into_the_flood_maw`.
  - `4ece1b60cbfd` (four main-set gift kinds + Commander Octopus/extra turn): `out-of-scope` informational note (matching existing `blb.jsonl` rows).
- **Shared Food boilerplate rulings (3 hashes on `blb.nocturnal_hunger` and `blb.pawpatch_formation`):**
  - `6160c0b16c54` (Food is an artifact subtype, never a creature type): `tested` (`cards::fdn::cat_collector_food_is_an_artifact_and_can_only_be_sacrificed_once`).
  - `726b754ddfb8` (cannot sacrifice a Food to pay multiple costs): `tested` (`cards::eld::bake_into_a_pie_food_cannot_be_spent_for_two_costs`).
  - `710aaf83f2a7` ("don't eat the delicious cards"): `out-of-scope` informational note.
- **Card-specific rulings (9 distinct hashes -> dedicated Rust witnesses in `managym/cards/tests/cards/blb.rs`):**
  1. `blb.conduct_electricity` [`c813f85197d7`]: both targets may be the same creature if it is a token -> `cards::blb::conduct_electricity_can_target_same_creature_token_twice`.
  2. `blb.consumed_by_greed` [`f6fb0dfb9181`]: opponent chooses among creatures tied for greatest power -> `cards::blb::consumed_by_greed_opponent_chooses_among_greatest_power_ties`.
  3. `blb.dazzling_denial` [`e57283270ca7`]: multiple Birds still tax only `{4}` -> `cards::blb::dazzling_denial_taxes_four_once_for_multiple_birds`.
  4. `blb.dire_downdraft` [`4914c0ad7565`]: owner chooses top or bottom; melded permanent puts both cards on top or both on bottom in owner-chosen order -> `cards::blb::dire_downdraft_melded_creature_owner_orders_both_cards_top_or_bottom`.
  5. `blb.hazels_nocturne` [`d359748ac9fe`]: cast with 0 targets still drains 2; if any targets were chosen and all become illegal, spell fizzles with no life drain -> `cards::blb::hazels_nocturne_zero_targets_drains_but_all_illegal_targets_fizzle`.
  6. `blb.parting_gust` [`f041bae3a1c9`]: returned creature is a new object (Auras to GY, Equipment detaches, prior counters lost, enters with one `+1/+1` counter) -> `cards::blb::parting_gust_returns_as_new_object_dropping_auras_equipment_and_counters`.
  7. `blb.polliwallop` [`cd4fb84f8cfa`]: if either target creature is illegal on resolution, no damage is dealt -> `cards::blb::polliwallop_deals_no_damage_if_either_target_is_illegal`.
  8. `blb.rabid_gnaw` [`01bf3f808517`]: legal friendly + illegal enemy still gives `+1/+0` with no damage; illegal friendly + legal enemy does nothing -> `cards::blb::rabid_gnaw_partial_target_illegality_keeps_pump_only_when_yours_is_legal`.
  9. `blb.sonar_strike` [`bc90c9f300eb`]: illegal target fizzles spell so no life is gained even with a Bat -> `cards::blb::sonar_strike_fizzles_without_life_gain_even_with_a_bat`.

## Stress shapes

Boards to benchmark in `card-perf` (`bench_states` scaling) where this batch's cards can grow choices, target checks, or continuous-effect records:

1. **Multi-target combinatorial offers on wide boards (`Conduct Electricity`, `Mabel's Mettle`, `Polliwallop`, `Rabid Gnaw`):**
   - **Step:** Priority / target-declaration offer enumeration and legality check when casting.
   - **Growth axis:** `N` creatures and creature tokens on both sides (`N = 4, 8, 16, 32`). `Conduct Electricity` and `Mabel's Mettle` pair two target clauses (`min: 1, max: 1` + `min: 0, max: 1` / `DistinctFromEarlier`); `Polliwallop` and `Rabid Gnaw` pair own creature × opponent creature plus Affinity Frog counting on `Polliwallop`.
2. **Graveyard multi-target offers (`Peerless Recycling` with gift, `Hazel's Nocturne`):**
   - **Step:** Priority / target-declaration (`min: 2, max: 2` permanent cards or `min: 0, max: 2` creature cards in graveyard) and `WhenKicked::Instead` legality probing.
   - **Growth axis:** `N` permanent/creature cards in caster's graveyard (`N = 4, 8, 16, 32`).
3. **Mass continuous protection + layer recalculation (`Dawn's Truce` with gift, `Rabbit Response`):**
   - **Step:** Resolution applying continuous effects (hexproof + indestructible across all permanents you control + player hexproof) and subsequent layer/targeting checks during the same turn.
   - **Growth axis:** `N` permanents controlled by caster (`N = 8, 16, 32, 64`).
4. **Greatest-power tie selection (`Consumed by Greed`):**
   - **Step:** Resolution `EachPlayerChooses { greatest: Power }` computing max power across opponent creatures and offering tied choices.
   - **Growth axis:** `N` creatures controlled by opponent tied at greatest power (`N = 4, 8, 16, 32`).
5. **Affinity + target-predicate cost modification (`Polliwallop`, `Scales of Shale`, `Dire Downdraft`):**
   - **Step:** Priority legal-action mana feasibility with `CostModification` counting Frogs/Lizards or probing `CostTarget::Matching` (`attacking` or `tapped`).
   - **Growth axis:** `N` Frogs / Lizards / attacking-or-tapped creatures on board (`N = 4, 8, 16, 32`).

## Review targets

Pass 1 (`card-review` on `20151fea8`, see `.lf/scratch/concept-review.html`):

1. **Fix `blb.take_out_the_trash` broken rummage condition (`managym/cards/data/blb.json`, `managym/cards/tests/cards/blb.rs`):**
   - `Effect::Discard` clears `frame.moved` and binds discarded cards to `EventBinding::ThisWay` (`managym/src/flow/decision.rs:5814`), so `"condition": "Moved"` never fires and accepting the Raccoon rummage discards without drawing.
   - Change `"condition": "Moved"` to `{"if": "CardsThisWayMatch"}` (matching `blb.artists_talent` at `blb.json:21-26`), canonicalize catalog JSON, and test: (a) Raccoon + accept discard -> discards 1 and draws 1; (b) Raccoon + decline `May` -> discards 0 and draws 0; (c) Raccoon + empty hand -> draws 0; (d) targeting a planeswalker works.
2. **Repair under-asserted Oracle-ruling witnesses and copy-pasted `"Gambit"` ledger summaries (`managym/cards/tests/cards/blb.rs`, `managym/tests/fixtures/oracle_rulings/blb.jsonl`):**
   - `blb.conduct_electricity` (`c813f85197d7`): prove a single creature token targeted by both clauses takes `6 + 2 = 8` damage (e.g., toughness 7–8 token dies to 8 damage instead of a 1/1 Fish that dies to 6), and prove a non-token creature is rejected for the second clause.
   - `blb.consumed_by_greed` (`f6fb0dfb9181`): assert `action_space().player == Some(PlayerId(1))` and that both tied greatest-power creatures are offered to the opponent before choosing one; also test empty-graveyard gift refusal, opponent with 0 creatures still returning graveyard creature, and partial illegality (hexproof opponent -> gift card + graveyard return still resolve).
   - `blb.dire_downdraft` (`4914c0ad7565`): assert exact library top vs. bottom order for owner choice and witness the melded-permanent ordering half of `4914c0ad7565` (either directly on `Dire Downdraft` or via `cards::fin::uncharted_voyage_lets_the_meld_owner_order_both_cards_privately` if covering both halves); also test attacking (untapped/vigilance) creature cost reduction and confirm attacking+tapped reduces once by `{1}` (not `{2}`).
   - `blb.parting_gust` (`f041bae3a1c9`): assert attached Aura goes to graveyard and attached Equipment detaches and remains on the battlefield (in addition to old counters disappearing), plus rejecting a creature token target and end-step cast returning at the next turn's end step.
   - Shared Gift rows in `managym/tests/fixtures/oracle_rulings/blb.jsonl`: point `39688066a60a` (gift given before other effects) and `a2c8860b84ae` (cannot pay gift more than once) at a witness that actually verifies event order and single-offer prohibition (e.g., `cards::hob::bilbos_gambit_gift_order_uncounterable_return_and_prohibition` or a dedicated BLB witness), and replace the copy-pasted `"Gambit"` / `"Treasure"` summaries on all 8 new BLB Gift instants.
3. **Cover untested card branches and Forge/XMage scenarios (`managym/cards/tests/cards/blb.rs`):**
   - `blb.early_winter`: Mode 1 with 2 opponent enchantments + 1 caster enchantment, asserting opponent chooses and exiles their own enchantment.
   - `blb.polliwallop` & `blb.scales_of_shale`: unfunded Affinity for Frogs and Affinity for Lizards tests reducing generic cost down to `{G}` / `{B}` (never reducing colored mana).
   - `blb.rabbit_response`: controlling a Rabbit triggers `ActionSpaceKind::Scry` for 2 cards.
   - `blb.sonar_strike`: controlling a Bat gains 3 life on resolution; attacking and blocking targets are legal; untapped non-combat creature is rejected.
   - `blb.pawpatch_formation` & `blb.spellgyre`: `Pawpatch Formation` mode 0 (destroys flying creature, rejects non-flyer) and mode 1 (destroys enchantment); `Spellgyre` mode 0 (counters target spell).
   - `blb.mabels_mettle`: second target clause rejects first target (`DistinctFromEarlier`) and casting with 1 target succeeds.
   - `blb.dawns_truce`: player hexproof prevents opponent targeting caster (`Lightning Bolt`), and gifted indestructible survives `Wrath of God` (`XMage GiftTest::testNoGift`, `testGift`).
   - `blb.peerless_recycling`: rejects instants/sorceries in graveyard and does not offer gift when only 1 permanent card is in graveyard (`XMage GiftTest`).
   - `blb.sazacaps_brew`: assert discard and draw-2 actually happen; reject casting with no other card in hand; allow ungifted cast with no creatures on board without offering gift; verify partial illegality (creature leaves before resolution -> draw 2 and tapped Fish still happen).
4. **Add `GiftKind::Food` cross-consumer projection test and revert unrelated `cn2.tsv` churn:**
   - Add a focused test projecting a stack spell cast with `GiftKind::Food` (`Crumb and Get It` or `Nocturnal Hunger`) confirming `DecisionContext` names `"a Food"`, `Observation` exposes `gift_recipient`, `PolicyInput` encodes cleanly under both `card_frames=False` and `card_frames=True` with zero missing program tokens, and the created Food token activates (`{2}, {T}, Sacrifice: gain 3 life`).
   - Revert the unrelated 1-line edit in `managym/cards/src/printings/cn2.tsv` (`cn2.palace_jailer` dropping `sld`).
   - Re-run all affected card test roots (`a_c`, `d_g`, `h_l`), `catalog`, `observability`, `rules_tests` (run from `managym/` without `-p managym` so workspace default `fixtures` applies), `managym-engine --lib` (`record_vocabulary`, `effect_execution`, `state_edit`), `conformance_tests`, `fmt`/`clippy`, extension rebuild, and Python handoff checks (`coverage.py --batch`, `rulings_census.py`, `judge_qa_census.py`, `test_check_scryfall.py`, `test_card_coverage_audit.py`, `test_text_observation.py`, `test_input_readings.py`, `test_pinned_pilot.py`), recording the tested commit in `plan.md`.

## Deferred findings

- None at Pass 1.
