# MOM 2 — Enchantments, Artifacts, Lands, Battles & Planeswalkers (Part 2 of 2, 19 cards)

Base reconciled at `3dc4f8fc0c`. All 19 assigned Oracle IDs are unadmitted on `main` and tracked in `.lf/scratch/batch.tsv` with zero blockers and zero cross-engine refactors.

- **First-printing catalog placement:**
  - `managym/cards/data/wwk.json` (`--test s_z`, `cards::wwk::*`): `wwk.kitesail` (`217a05a7-557f-4879-8fd1-d6c003f1751e`, first printed in Worldwake 2010-02-05, reprinted in MOM).
  - `managym/cards/data/mom.json` (`--test m`, `cards::mom::*`): the remaining 18 cards.
  - `managym/cards/data/emblems.json`: 1 new emblem `emblem.wrenn_and_realmbreaker` (`"You may play lands and cast permanent spells from your graveyard."`).
  - Existing tokens reused verbatim: `token.incubator` and `token.spirit_1_1_wb_flying` in `managym/cards/data/tokens.json`.
- **Host, lock & build constraints:**
  - Run all foreground native builds, tests, measurements, and extension rebuilds under `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3`, releasing the lock between commands. Use `uv run` and `sccache`.
  - Pass the local Scryfall snapshot `/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz` to `refresh_printings.py` and `refresh_card_fixture.py`.
  - Keep every test invocation under 5 minutes (use `perl -e 'alarm 285; exec @ARGV' -- ...` on macOS). Preserve `0.4.x` compatibility, both `card_frames` layouts, exact legal offers, hidden info, replay digests, and Engine Budget / Stress States budgets.
  - Leave `.lf/wave/coverage/review.jsonl` untouched (none of the 19 IDs have open defects). MOM is not a closing Limited set in this task.

---

## Shared mechanisms

### 1. Layer 6 granted replacement abilities (`Modification::GrantReplacement`)

- **CR rule & noun:** CR 613.1f (Layer 6, ability-adding and ability-removing effects) + CR 604.1 / CR 614.1a (static ability generating a replacement effect). Distinct from CR 614.1a / CR 702.84a continuous replacement effects (`Modification::Replacement`), which are created by a resolving spell/ability rather than granted as an ability of the permanent and therefore survive `LoseAllAbilities` (e.g., Unearth on `bro.cityscape_leveler`, `mom.elspeths_smite`).
- **Why not reuse `Modification::Replacement`:** `Realmbreaker, the Invasion Tree` says *"It gains 'If this land would leave the battlefield, exile it instead of putting it anywhere else.'"* Reusing `Modification::Replacement(ReplacementEffect::ExileInstead)` would make one variant stand for two CR concepts and mis-evaluate the in-batch interaction where an opponent's land stolen by Realmbreaker is animated (e.g., by `Wrenn and Realmbreaker` `+1`) and then loses all abilities to `Stasis Field` (later Layer 6 timestamp): under CR 613.1f + 613.7, `Stasis Field` strips the granted replacement ability so destroying the land sends it to its owner's graveyard, whereas Unearth's continuous replacement still exiles the creature.
- **Engine precedents:**
  - **Phase** (`crates/engine/src/game/layers.rs`, `crates/engine/src/game/replacement.rs`): granted replacement definitions live in Layer 6 on `obj.replacement_definitions` alongside printed `base_replacement_definitions`; Layer 6 ability-removal clears them before later grants, while floating replacements (CR 702.84a / Unearth) live separately in `live_floating_replacements`.
  - **Forge** (`forge-gui/res/cardsfolder/r/realmbreaker_the_invasion_tree.txt`): uses `DB$ Animate | Replacements$ ReplaceLeaves | Defined$ Remembered | Duration$ Permanent` (`Event$ Moved | ActiveZones$ Battlefield | Origin$ Battlefield | ValidCard$ Card.Self | ReplaceWith$ Exile`), adding a replacement ability in the ability layer.
  - **XMage** (`Mage.Sets/src/mage/cards/r/RealmbreakerTheInvasionTree.java`, `Mage/src/main/java/mage/abilities/effects/common/replacement/LeaveBattlefieldExileSourceReplacementEffect.java`): wraps `LeaveBattlefieldExileSourceReplacementEffect("this land")` in `new SimpleStaticAbility(...)` via `GainAbilityTargetEffect(..., Duration.Custom)` (Layer 6), with `applies()` checking `from == BATTLEFIELD && to != EXILED`.
- **Single owner & managym design:**
  - Add `Modification::GrantReplacement(Box<ReplacementEffect>)` in `managym/state/src/effect.rs` (appended after existing variants to keep `0.4.x` / pinned-pilot token stability; sits cleanly beside `GrantActivated`, `GrantTriggered`, `GrantStatic`).
  - `managym/src/flow/layers.rs`: classify `layer(Modification::GrantReplacement(_)) => Some(Layer::Ability)` and `writes => ABILITIES`. Store active granted replacements on the cold copy-on-write `CharacteristicDetails` (`granted_replacements: Vec<GrantedReplacement>` where each entry holds `(source, controller, timestamp, ReplacementEffect)`) so `size_of::<Characteristics>()` and hot boards without granted replacements pay zero bytes and zero allocations. Clear `details.granted_replacements` in `lose_nonmana_abilities` (and hence `lose_all_abilities`, which calls it).
  - `managym/src/flow/proposed_event.rs`: in `departure_replacements` (already skipped when `to == ZoneType::Exile` at line 6299, preserving flicker CR 614.1a "instead of putting it anywhere else"), read `board.view(id).granted_replacements` for `ReplacementEffect::ExileInstead` alongside `self.effects_on(id)` (which keeps Unearth's continuous replacement). Also expose general granted replacements in `functioning_replacements` / `replacement_sources` so future `GrantReplacement` cards compose automatically.
  - `managym/src/flow/effects.rs`: update `exiles_instead_of_dying` (or layer-aware helper) so callers inspecting leave-exile status see granted `ExileInstead` only while active in Layer 6.
  - `managym/src/flow/statics/board_features.rs` and `managym/src/flow/mana/profile.rs`: mirror `Modification::Replacement` for `GrantReplacement` so `BoardFeature` / payment profiles stay exact.
- **Consumer projection (all active consumers, zero new columns):**
  - `Observation` (`managym/src/agent/observation.rs`), `PolicyInput` (`managym/src/policy_input/mod.rs`, both `card_frames` layouts), `text_observation` / `ability_description.rs`, `Academy` (renders continuous effects via `Observation`), `managym/src/cards/tokens.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/src/flow/interchangeable.rs`: project `Modification::GrantReplacement` via the same continuous-effect fact-row / token path as `GrantStatic` and `Replacement`. Verify `tests/model/test_pinned_pilot.py`, `tests/model/test_effect_vocabulary.py`, `tests/model/test_input_readings.py`, and `tests/semantic/test_text_observation.py`.
- **Rust fixture scenarios:**
  1. `Realmbreaker` steals an opponent's land -> destroying (graveyard), bouncing (hand), or tucking (library) exiles it instead; flickering (`to == Exile`) still returns it to the battlefield under its owner's control.
  2. Animated stolen land enchanted with `LoseAllAbilities` (later Layer 6 timestamp, e.g., `Spider-Man No More` in slice 1 and `Wrenn +1` + `Stasis Field` in slice 3) loses the granted replacement ability and goes to its owner's graveyard on destruction; contrast with an unearthed permanent under `LoseAllAbilities`, which is still exiled (CR 702.84a vs CR 613.1f).
  3. Observation / `PolicyInput` (both `card_frames` layouts) / `text_observation` / fork & replay parity witness for a permanent carrying `GrantReplacement`.

### 2. Exercised existing mechanisms (no new engine types expected; verify edge cases)

- **Unbounded repeatable fee-only mana filter (`Urn of Godfire`, `{2}: Add one mana of any color.`):**
  - First catalog card with a non-tapping, non-`once_each_turn` mana-cost mana filter (all prior catalog filters such as `blb.three_tree_mascot` and `tla.barrels_of_blasting_jelly` are `once_each_turn: true`).
  - `managym/src/flow/mana/problem.rs` (`ability.limited` guard at line 893) and `coupled.rs` (`fixed_sources` fee-only filter note at line 1249) already model non-tapping, unlimited fee-only filters.
  - **Engine precedents:** Forge (`urn_of_godfire.txt`: `AB$ Mana | Cost$ 2 | Produced$ Any`), XMage (`UrnOfGodfire.java`: `AnyColorManaAbility(new GenericManaCost(2))`), Phase (`mana_sources.rs` / `mana_payment.rs`).
  - **Required verification in slice 3:** 2 Wastes + Urn pays `{U}`; 4 Wastes + Urn activates Urn **twice** in one payment to cast `{U}{R}` (both auto and manual payment); 3 Wastes + Urn cannot cast `{U}{R}` (no false offer); `bench_states` stress shape checks scaling with `N` Urns + `2N` Wastes. If a solver bug surfaces during slice 3, fix it locally inside `managym/src/flow/mana/` with unit tests in `mana/tests/`.
- **Non-targeting graveyard free-cast with stack-exit exile (`Sword of Once and Future`):**
  - Composes `Effect::Surveil(2)` + `Effect::MayCast(CastWindow { from: CastFrom::Graveyard, predicate: Instant|Sorcery, mana_value: Some(CastManaValue::Below(3)), cost: PlayCost::WithoutPayingManaCost, leave_stack: LeaveStack::ExileInsteadOfGraveyard })`.
  - `managym/src/flow/decision.rs:7137` evaluates `offer.below` per `SpellProfile` (supporting split halves and Adventure instants with MV <= 2 while rejecting MV >= 3 and ignoring sorcery timing). `proposed_event.rs:5789` exiles from stack on any graveyard move (resolved, countered, or fizzled).
  - **Engine precedents:** Forge (`sword_of_once_and_future.txt`: `DB$ Play | ValidZone$ Graveyard | ValidSA$ Instant.cmcLE2,Sorcery.cmcLE2 | WithoutManaCost$ True | ReplaceGraveyard$ Exile`), XMage (`SwordOfOnceAndFuture.java`: `CardUtil.castSpellWithAttributesForFree` + `SwordOfOnceAndFutureReplacementEffect`).
- **Emblem unlimited graveyard land-play + permanent-spell cast (`Wrenn and Realmbreaker` `-7`):**
  - Composes `emblem.wrenn_and_realmbreaker` with `StaticAbility::PlayPermission { from: Zone(Graveyard, You), who: You, terms: { predicate: card_types_any [Artifact, Battle, Creature, Enchantment, Land, Planeswalker], play_lands: true } }`.
  - **Engine precedents:** Phase (`crates/engine/tests/integration/issue_4786_wrenn_realmbreaker.rs` — verifies both graveyard land play and graveyard permanent spell cast with `CastFrequency::Unlimited` functioning from command zone), Forge (`wrenn_and_realmbreaker.txt` — also flags `-2` `Origin$ Graveyard,Exile` for milled cards replaced into exile under Rest in Peace, CR 701.13c), XMage (`WrennAndRealmbreaker.java`).
- **Permanent-spell copying (`Invasion of Vryn // Overloaded Mage-Ring`):**
  - Composes `Effect::CopySpell { what: Target (Stack, controlled_by: You), targets: CopyTargets::MayChooseNew }` (`retarget.rs`, `resolution.rs:5711`, `ObjectKind::Copy` becoming a token on resolution CR 608.3f / 707.10f).
- **ETB LKI power check (`Tribute to the World Tree`):**
  - Composes `Triggered(EntersTheBattlefield { Creature, You })` + `If { Compare(Property(Triggering, Power) >= 3), DrawCards(1), PutCounters(Triggering, +1/+1, 2) }`. `resolution.rs:1722` (`target_property`) reads live layered power or LKI if the creature departed before resolution (CR 608.2h), matching XMage (`TributeToTheWorldTree.java`: `getPermanentOrLKIBattlefield`) and Forge (`tribute_to_the_world_tree.txt`: `TriggeredCard$CardPower` + `TriggeredCardLKICopy`).

---

## Slices

### Slice 1 — `slice-1-grant-replacement` — PARTIAL (primitive + card + destroy/bounce/tuck/exile x LoseAllAbilities + {10} Praetor tests pass; remaining: printings/fixture refresh, vocabulary/observability/policy-input checks (`--test catalog --test observability`). Design note: granted replacement is read from its ContinuousEffect record with a timestamp check against later LoseAll/LoseNonMana records, not a details vector. Native builds take ~18 min behind the shared lock.)

- **Engine primitive:** Add `Modification::GrantReplacement(Box<ReplacementEffect>)` (CR 613.1f) across `managym/state/src/effect.rs`, `managym/src/flow/layers.rs`, `managym/src/flow/statics.rs`, `managym/src/flow/statics/board_features.rs`, `managym/src/flow/proposed_event.rs`, `managym/src/flow/effects.rs`, `managym/src/flow/mana/profile.rs`, `managym/src/flow/interchangeable.rs`, `managym/src/cards/tokens.rs`, `managym/src/agent/{ability_description,observation,record_vocabulary}.rs`, and `managym/src/policy_input/mod.rs`.
- **Card (`managym/cards/data/mom.json`):**
  - `mom.realmbreaker_the_invasion_tree` (`7b608134-cfc3-48bf-92d8-35d732fcde54`) — `{3}` Legendary Artifact.
    - `{2}, {T}`: `TargetClause(Opponent)` -> `MillCards(TargetClause(0), 3)` -> `SelectCards(ZoneOf(TargetClause(0), Graveyard), predicate: Land, min: 1, max: 1)` -> `Move(Selected, Battlefield, tapped: true, under: You)` + `ApplyContinuous(Moved, GrantReplacement(ExileInstead), Indefinite)`.
    - `{10}, {T}, Sacrifice`: `SelectCards(Library, predicate: {subtype: Praetor}, min: 0, max: None)` -> `Move(Selected, Battlefield)` + `ShuffleLibrary` (`if_declined: [ShuffleLibrary]`).
- **Deleted symbols:** none.
- **Test roots & focused filters:**
  - `managym/cards/tests/cards/mom.rs` (`--test m` filter `mom::realmbreaker_the_invasion_tree`):
    - Mills 3, takes either a just-milled land OR an already-present land (`9f0d9875be21`), enters tapped under your control; opponent with no lands in graveyard leaves board clean.
    - Destroyed / bounced / tucked stolen land is exiled instead; flickered stolen land (`to == Exile`) still returns to battlefield.
    - Layer 6 removal witness: animated stolen land losing all abilities at a later timestamp goes to owner's graveyard on destruction (while Unearth still exiles).
    - `{10}, {T}, Sacrifice`: searches library for 0, 1, or multiple Praetor cards (`Vorinclex`, etc.), puts them onto battlefield simultaneously, shuffles.
    - Observation / `PolicyInput` (both `card_frames`) / `text_observation` / fork & replay parity.
  - Rules & vocabulary checks:
    - `cargo test -p managym-cards --test catalog --test observability --test m mom::realmbreaker_the_invasion_tree`
    - `cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-engine --lib -E 'test(record_vocabulary) | test(effect_execution) | test(layers)'`
    - Rebuild extension + `uv run --extra dev python -m pytest tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py tests/model/test_input_readings.py -q`
- **Oracle rulings (2):**
  - `9f0d9875be21` -> `tested` (land may be just-milled or already in graveyard)
  - `9e3a5e526a8c` -> `out-of-scope` (multiplayer player-leaving-game rule)

---

### Slice 2 — `slice-2-equipment-incubate-auras` (12 composing cards)

- **Cards (`managym/cards/data/wwk.json` — 1 card; `managym/cards/data/mom.json` — 11 cards):**
  1. `wwk.kitesail` (`217a05a7-557f-4879-8fd1-d6c003f1751e`) — `{2}` Equipment, `+1/+0` & flying, Equip `{2}`. (0 rulings)
  2. `mom.kor_halberd` (`a4705327-ada6-4575-82fc-351e183d060e`) — `{W}` Equipment, `+1/+1` & vigilance, Equip `{1}`. (0 rulings)
  3. `mom.mirran_banesplitter` (`ee4d00b8-1373-47b2-9be5-2199e0b12540`) — `{R}` Equipment, Flash, ETB attach to target creature you control, `+2/+0`, Equip `{3}`. (0 rulings)
  4. `mom.ramosian_greatsword` (`efd6f04e-e83d-4580-ae3f-583ada848868`) — `{4}{R}` Equipment, Convoke, `+3/+1` & trample, Equip `{2}`. (6 shared Convoke rulings)
  5. `mom.marauding_dreadship` (`15625d6a-3844-4d23-ab35-ee3c3508db8d`) — `{2}{R}` Vehicle 4/1, Haste, ETB Incubate 2, Crew 2. (0 rulings)
  6. `mom.phyrexian_awakening` (`6b9ed068-b6bb-4c9e-a8c9-56aa9b62037a`) — `{2}{W}` Enchantment, ETB Incubate 4, Phyrexians you control have vigilance. (1 new ruling `e752e4e94140`)
  7. `mom.sculpted_perfection` (`594aefa2-7a5b-4ec1-841b-a6ef4f5aa2b1`) — `{2}{W}{B}` Enchantment, ETB Incubate 2, Phyrexians you control get `+1/+1`. (0 rulings)
  8. `mom.tangled_skyline` (`e08e0ef1-a8e0-4c0a-a996-3eee89e37fee`) — `{4}{G}` Enchantment, ETB gain 5 life & Incubate 5, Phyrexians you control have reach. (0 rulings)
  9. `mom.realmbreakers_grasp` (`67a41675-47dd-40ca-a30c-0fd0faa32b76`) — `{1}{W}` Aura, Enchant artifact or creature, `CantAttackOrBlock` + `CantActivateNonmanaAbilities` on `Attached`. (0 rulings)
  10. `mom.seal_from_existence` (`2ccc29cc-025d-402e-9fe3-75998eb290c9`) — `{1}{W}{W}` Enchantment, `Ward {3}`, ETB exile target nonland permanent opponent controls `UntilSourceLeaves`. (5 rulings: 2 shared, 2 new `tested`, 1 multiplayer `out-of-scope`)
  11. `mom.stasis_field` (`38211d78-ebac-4150-ac11-7613a0e9e1bc`) — `{1}{U}` Aura, Enchant creature, `LoseAllAbilities`, `AddKeywords([defender])`, `SetBasePt(0/2)` (definition order: loss before defender grant, CR 613.7a). (3 new rulings `6a382d5642e3`, `b8da116cfceb`, `d0fc6a8370f2`)
  12. `mom.tribute_to_the_world_tree` (`c0cdeaba-fc21-44e6-bf99-aa1ff379401b`) — `{G}{G}{G}` Enchantment, ETB creature you control -> if `Power(Triggering) >= 3` draw 1 else put two `+1/+1` counters on `Triggering`. (0 rulings)
- **Deleted symbols:** none.
- **Test roots & focused filters:**
  - `managym/cards/tests/cards/wwk.rs` (`--test s_z` filter `wwk::kitesail`): equips, grants `+1/+0` & flying, moves to another creature.
  - `managym/cards/tests/cards/mom.rs` (`--test m` filters for all 11 MOM cards):
    - `mirran_banesplitter`: cast with flash during combat after blockers, auto-attaches on ETB; fizzled target leaves it unattached; Equip `{3}` moves at sorcery speed.
    - `ramosian_greatsword`: convokes with summoning-sick/red/multicolored creatures; `+3/+1` & trample.
    - `marauding_dreadship`: Incubate 2 token transforms into 2/2 Phyrexian that crews the hasty 4/1 Vehicle same turn.
    - `phyrexian_awakening`: Incubate 4; grants vigilance to Phyrexians you control only; removing Awakening after a Phyrexian attacks leaves it untapped (`e752e4e94140`).
    - `sculpted_perfection`: Incubate 2; untransformed Incubator isn't a Phyrexian, transformed Phyrexian is 3/3 (0/0 + 2 counters + `+1/+1`).
    - `tangled_skyline`: gain 5 life + Incubate 5; Phyrexians you control block flyers with reach.
    - `realmbreakers_grasp`: enchants either artifact or creature; blocks attacks, blocks, and nonmana activated abilities (including Equip/Crew), while mana abilities (Llanowar Elves / Sol Ring) and triggered/static abilities keep functioning; falls off if animated non-artifact stops being a creature.
    - `seal_from_existence`: Ward `{3}` counters removal unless paid; leaving battlefield immediately returns exiled card with no stack trigger (`f2e57ce84184`); leaving before ETB resolves never exiles target (`7f707197a18b`); clears counters/attachments & exiled token ceases to exist (`169bd45e65af`, `3a5b07cd2956`).
    - `stasis_field`: Layer 7b timestamp overwrite against earlier & later base-P/T setters (`6a382d5642e3`); Layer 7c/7d `+1/+1` counters, pump (`Giant Growth`), and P/T switch still apply (`b8da116cfceb`); strips lord/ability-granting static abilities while keeping abilities granted after Stasis Field enters (`d0fc6a8370f2`); enchanted creature has defender and cannot attack.
    - `tribute_to_the_world_tree` (reproducing XMage/Forge LKI & dynamic power scenarios): power >= 3 draws (no counters), power <= 2 gets two `+1/+1` counters (no draw); static anthem / entering counters raising 2/2 -> 3/3 draws; in-response pump flips to draw & in-response shrink flips to counters; creature dying in response reads LKI power (>= 3 still draws, <= 2 does nothing); tokens trigger, transforming Incubator does not; opponent creatures do not trigger.
  - Run `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog` and `cargo test -p managym-cards --test s_z --test m` (filtered to the 12 cards).

---

### Slice 3 — `slice-3-sieges-sword-urn-wrenn` (6 composing cards + emblem + final handoff)

- **Cards (`managym/cards/data/mom.json` — 6 cards; `managym/cards/data/emblems.json` — 1 emblem):**
  1. `mom.invasion_of_shandalar` (`5f80764e-8fa2-44e2-84c6-3b55f1c40ee7`) // `Leyline Surge` — `{3}{G}{G}` Battle — Siege (Def 4). Front ETB: return up to 3 target permanent cards from graveyard to hand (`min: 0, max: 3`). Back (`Leyline Surge`, green Enchantment): beginning of your upkeep, optional `SelectCards(Hand, Permanent, max: 1)` -> `Move(Selected, Battlefield)`. (16 shared Siege rulings)
  2. `mom.invasion_of_tolvada` (`00255899-aaaf-46c6-8037-bd0e3c06250c`) // `The Broken Sky` — `{3}{W}{B}` Battle — Siege (Def 5). Front ETB: return target nonbattle permanent card from graveyard to battlefield (`none_of: [Battle]`, permanent types). Back (`The Broken Sky`, W/B Enchantment): `Creature tokens you control get +1/+0 and have lifelink`; beginning of your end step create `token.spirit_1_1_wb_flying`. (16 shared Siege rulings + 1 new `2f8803843013`)
  3. `mom.invasion_of_vryn` (`c0ef6737-8e85-42ca-8ee6-6a34f9462de3`) // `Overloaded Mage-Ring` — `{3}{U}` Battle — Siege (Def 4). Front ETB: draw 3, discard 1. Back (`Overloaded Mage-Ring`, blue Artifact): `{1}, {T}, Sacrifice`: `CopySpell { what: Target(Stack, controlled_by: You), targets: MayChooseNew }`. (23 shared Siege/copy rulings + 1 new `b62a05a0391b`)
  4. `mom.sword_of_once_and_future` (`1670393d-86f0-46fb-b577-f73a1da2a3ed`) — `{3}` Equipment, `+2/+2` + protection from blue & black; combat damage to a player triggers `Surveil(2)` then `MayCast(Graveyard, Instant|Sorcery, Below(3), WithoutPayingManaCost, ExileInsteadOfGraveyard)`; Equip `{2}`. (5 rulings: 3 shared + 2 new `6998906b4422`, `36ff64d5cf83`)
  5. `mom.urn_of_godfire` (`ff5f302e-d884-4995-ba3c-8c22f9045318`) — `{1}` Artifact; `{2}: Add one mana of any color.` (repeatable `ChooseOne` of `{W}/{U}/{B}/{R}/{G}`); `{6}, {T}, Sacrifice`: destroy target creature or enchantment. (0 rulings)
  6. `mom.wrenn_and_realmbreaker` (`6f807d91-b157-44e8-a431-49782184f876`) — `{1}{G}{G}` Legendary Planeswalker — Wrenn (Loyalty 4) + `emblem.wrenn_and_realmbreaker` (`emblems.json`).
     - Static: `GrantsAnyColorManaAbility(Land)`.
     - `+1`: `TargetClause(min: 0, max: 1, Land you control)` -> `ApplyContinuous(UntilYourNextTurn)`: `AddTypes([Creature])`, `AddSubtypes([Elemental])`, `SetBasePt(3/3)`, `AddKeywords([vigilance, hexproof, haste])`.
     - `-2`: `MillCards(3)` -> `SelectCards(CardsThisWay, Permanent, max: 1)` -> `Move(Selected, Hand)`.
     - `-7`: `CreateEmblem("emblem.wrenn_and_realmbreaker")` (`StaticAbility::PlayPermission` from own Graveyard, `play_lands: true`, permanent card types). (1 new ruling `ef2a7d6cf3b6`)
- **Deleted symbols:** none.
- **Test roots & focused filters (`managym/cards/tests/cards/mom.rs`, `--test m`):**
  - `invasion_of_shandalar`: ETB returns 0–3 permanent cards (rejects instant/sorcery); defeated Siege casts `Leyline Surge`; upkeep optionally puts creature / land (doesn't spend land play) / planeswalker (with loyalty) / Aura (CR 303.4f chooses legal host without targeting; CR 303.4g stays in hand with no legal host) / Battle (chooses protector) onto battlefield.
  - `invasion_of_tolvada`: ETB reanimates nonbattle permanent (rejects Battle in graveyard, Aura obeys CR 303.4f/g); defeated Siege casts `The Broken Sky`; end step creates 1/1 W/B flying Spirit (buffed to 2/1 flying lifelink); buffs other creature tokens you control (e.g., Phyrexian token) and not nontokens or opponent tokens (`2f8803843013`).
  - `invasion_of_vryn`: ETB draws 3 discards 1; defeated Siege casts `Overloaded Mage-Ring`; copies instant/sorcery with new targets (`b62a05a0391b`), copies creature/Aura/Siege permanent spell into a token (CR 608.3f / 707.10f), cannot target opponent's spell; copied modal/X/kicked spell preserves original choices.
  - `sword_of_once_and_future`: protection from blue & black; combat damage to player (not creature/battle) surveils 2 then optionally casts a sorcery/instant MV <= 2 during resolution ignoring sorcery timing (`6998906b4422`), from either just-surveilled or pre-existing graveyard card (`36ff64d5cf83`), rejects MV 3, forces X=0 (`6370f845511c`), requires mandatory additional cost (`bf5f69a27dcd`), supports split half / Adventure instant with MV <= 2, exiles resolved or countered spell instead of graveyard.
  - `urn_of_godfire`: `{2}` filter pays `{U}` from 2 Wastes and pays `{U}{R}` from 4 Wastes (two activations in one payment, auto and manual); rejects `{U}{R}` with 3 Wastes; `{6}, {T}, Sacrifice` destroys creature or enchantment (cannot target artifact/land).
  - `wrenn_and_realmbreaker` (reproducing Phase `issue_4786_wrenn_realmbreaker.rs` & Forge Rest-in-Peace mill):
    - Static lets Wastes/lands tap for any color while Wrenn is on battlefield.
    - `+1` ticks up with 0 targets; animates land into 3/3 Elemental creature land with vigilance, hexproof, haste until your next turn (expires at start of your next turn).
    - `-2` mills 3 and optionally returns a milled permanent (not instant/sorcery) to hand; under `Rest in Peace`, still returns a permanent card exiled by the replaced mill (`CardsThisWay`, CR 701.13c).
    - `-7` emblem lets you play lands and cast permanent spells from graveyard obeying normal timing & costs (`ef2a7d6cf3b6`), rejects instants/sorceries (and Adventure instant halves of creatures in graveyard), persists after Wrenn leaves.
    - Cross-card MOM witness: `Realmbreaker, the Invasion Tree` steals opponent land -> `Wrenn +1` animates it -> `Stasis Field` strips abilities -> destroying it sends it to owner's graveyard (CR 613.1f).
- **Final slice card-batch handoff checks (all local under native lock, released between commands):**
  1. Format catalog: `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog`
  2. Rebuild extension: `uv run python scripts/build_managym_extension.py`
  3. Refresh printings & Scryfall fixture with local snapshot:
     - `uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
     - `uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  4. Audit & close all Oracle rulings in batches (`mom.jsonl`, `mom.none.txt`, `wwk.none.txt`):
     - `uv run --no-project python scripts/rulings_census.py --set mom --set wwk --dump-missing`
     - Verify all 48 unique ruling hashes (34 shared + 12 new `tested` + 2 multiplayer `out-of-scope`: `9e3a5e526a8c`, `c8d410995616`) and all 9 zero-ruling cards (`wwk.kitesail`, `mom.kor_halberd`, `mom.marauding_dreadship`, `mom.mirran_banesplitter`, `mom.realmbreakers_grasp`, `mom.sculpted_perfection`, `mom.tangled_skyline`, `mom.tribute_to_the_world_tree`, `mom.urn_of_godfire`).
  5. Rust handoff checks (from `managym/`):
     - `cargo fmt --all -- --check`
     - `cargo clippy --workspace --all-targets`
     - `cargo test -p managym --test conformance_tests`
     - `cargo test -p managym-cards --lib printings::`
     - `cargo test -p managym-cards --test catalog`
     - `cargo test -p managym-cards --test observability`
     - `cargo test -p managym-cards --test m --test s_z`
     - `cargo test -p managym --test rules_tests oracle_rulings`
     - `cargo test -p managym --test rules_tests mechanic_rulings -- --nocapture`
     - `cargo test -p managym --test rules_tests cr_citations`
     - `cargo test -p managym-engine --lib state_edit`
  6. Python handoff checks (from repo root):
     - `uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
     - `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
     - `uv run --no-project python scripts/rulings_census.py --set mom --set wwk`
     - `uv run --no-project python scripts/judge_qa_census.py check`
     - `uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
     - `uv run --extra dev pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`
     - `uv run --no-project python scripts/card_tests.py`

---

## Stress shapes

Boards for `card-perf` (`bench_states` across sizes `4, 8, 16`) that grow copies, solver transitions, triggers, or choices from this batch:

1. **`urn_of_godfire_filter_chain`** — **Cards:** `N` copies of `Urn of Godfire` + `2N` `Wastes` + 1 colored spell (`{U}{R}` / `{W}{U}{B}{R}{G}`) in hand. **Step:** priority legal-action enumeration & payment search (`Action::CastSpell`). **Growth axis:** `N` identical unbounded non-tapping `{2}` mana filters (verifies symmetry folding & linear search cost without combinatorial filter-order blowup).
2. **`wrenn_emblem_graveyard_permanents`** — **Cards:** `emblem.wrenn_and_realmbreaker` + `N` distinct permanent cards (lands + creatures/artifacts) in controller's graveyard + `N` untapped lands. **Step:** main-phase priority legal-action enumeration (`PlayLand` + `CastSpell` from graveyard via `PlayPermission`). **Growth axis:** `N` graveyard permanent cards.
3. **`tribute_world_tree_token_batch`** — **Cards:** `Tribute to the World Tree` + `N` simultaneous creature entries (or `N` copies of `Tribute to the World Tree` + 1 entering creature). **Step:** ETB trigger queueing, `OrderTriggers`, and resolution evaluating layered power / LKI + counter placement. **Growth axis:** `N` concurrent ETB triggers & counter updates.
4. **`realmbreaker_granted_replacements`** — **Cards:** `N` stolen lands on battlefield carrying `Modification::GrantReplacement(ExileInstead)` (plus 1 `Stasis Field` / Layer 6 rebuild). **Step:** Layer 6 evaluation (`layer_board`) and batch departure check (mass land destruction / bounce). **Growth axis:** `N` permanents with Layer 6 granted replacement abilities (also verify 0 overhead on non-mechanic boards where `granted_replacements` is empty).
5. **`sword_once_and_future_graveyard_window`** — **Cards:** `Sword of Once and Future` equipped to unblocked attacker + `N` MV <= 2 instant/sorcery/split/adventure cards in graveyard. **Step:** combat damage trigger -> `Surveil(2)` -> `CastDuringResolution` offer enumeration from `CastFrom::Graveyard`. **Growth axis:** `N` graveyard spell candidates.
6. **`broken_sky_token_anthem`** — **Cards:** `Invasion of Tolvada // The Broken Sky` + `N` creature tokens on battlefield. **Step:** Layer 6/7 evaluation (`+1/+0` & lifelink on tokens) and combat declaration. **Growth axis:** `N` creature tokens.
