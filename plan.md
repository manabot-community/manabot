# Plan — MTGO Pioneer 3 (`ee7874`, 18 cards)

- **Base commit:** `ed17ba7c21` (reconcile on fresh `main` after each `sync`; exclude any card already admitted on `main` while verifying its coverage and keeping its Oracle ID in `.lf/scratch/batch.tsv`).
- **Environment & locking:** Run all Python commands via `uv run` (or `uv run --no-project --offline python`), use `sccache`, read the local Scryfall bulk snapshot at `/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz`, and serialize every foreground native build, test, measurement, and extension rebuild with:
  ```sh
  /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 <cmd>
  ```
  Release the lock between commands. Keep each test execution under 5 minutes (`perl -e 'alarm 285; exec @ARGV' -- ...`).
- **Compatibility & contracts:** Preserve `0.4.x` compatibility (append enum variants; omit-default new fields on shared variants; keep existing digests/tokens/pinned pilots unchanged), both `card_frames` layouts, exact legal offers under `skip_trivial`, hidden-information / `known_decklist` invariants, replay digests, and `Engine Budget` / `Stress States` budgets. Leave `.lf/wave/coverage/review.jsonl` untouched on admission (none of the 18 IDs have open bug Tasks).
- **Limited closure:** Not applicable (constructed MTGO Pioneer full-75 batch spread across 15 already-existing set files; no Limited set closes here).
- **Cross-engine refactors:** None. All 18 cards are either direct compositions of existing `managym` primitives (15 cards, plus one 2-line CR 702.51d convoke-copy bugfix) or need small, local engine primitives (3 cards). Zero cards are blocked.

## Batch inventory (18 assigned Oracle IDs, all unbuilt at `ed17ba7c21`)

All 15 first-printing `managym/cards/data/<set>.json` files and `managym/cards/tests/cards/<set>.rs` files already exist. `token.zombie_2_2_b` already exists in `managym/cards/data/tokens.json`.

| Slice | Key | First printing | Test root | Rulings | Notes |
|---|---|---|---|---:|---|
| `slice-1` | `ktk.stubborn_denial` | `ktk` #56 (`6f8626c4-306f-4e9d-8840-2bb73fe87e87`) | `h_l` | 2 | Composes (`TargetClause` + `If` Ferocious) |
| `slice-1` | `frf.temporal_trespass` | `frf` #55 (`a08b7a1e-b404-41ea-875f-b3468501cb4b`) | `d_g` | 3 | Composes (`Delve` + `TakeExtraTurn` + `Move(This, Exile)`) |
| `slice-1` | `znr.valakut_awakening` | `znr` #174 (`228e551e-023a-4c9a-8f32-58dae6ffdf7f`) | `s_z` | 11 | Composes (MDFC; `SelectCards(Zone(Hand))` + `Move(Bottom)` + `Draw(Moved+1)`) |
| `slice-1` | `mom.volcanic_spite` | `mom` #170 (`69490262-afc2-4692-8fac-b771a972c8f8`) | `m` | 1 | Composes (`DealDamage` + optional `SelectCards(Zone(Hand))` + `Move(Bottom)` + `If(Moved, Draw)`) |
| `slice-1` | `dom.wizards_lightning` | `dom` #152 (`59bf371a-164c-4db8-9207-197c2e7c3c10`) | `d_g` | 1 | Composes (`CostModification::reduce(This, 2)` if control Wizard + 3 dmg any target) |
| `slice-1` | `mat.coppercoat_vanguard` | `mat` #1 (`d786f05d-78a2-41b6-a185-111e8c1b216b`) | `m` | 1 | Composes (`StaticAbility::Continuous` `other_you_control(Human)` `+1/+0` + `GrantStatic(Ward({1}))`) |
| `slice-1` | `jou.eidolon_of_the_great_revel` | `jou` #94 (`a6c10816-e825-452a-90b0-80eb9f20bd6d`) | `h_l` | 3 | Composes (`Casts { who: AnyPlayer, max_mana_value: 3 }` -> 2 dmg to `TriggeringPlayer`) |
| `slice-1` | `ori.faerie_miscreant` | `ori` #57 (`1c487f1a-a51d-449c-827d-c7b9381acb34`) | `n_r` | 1 | Composes (ETB `intervening_if` another creature you control named `"Faerie Miscreant"`) |
| `slice-1` | `neo.greasefang_okiba_boss` | `neo` #220 (`56a0d43b-4d38-40a7-be6c-8324ab3bf773`) | `n_r` | 1 | Composes (BOC trigger -> return Vehicle from GY + `Indefinite` haste + delayed end-step bounce) |
| `slice-1` | `ala.knight_of_the_white_orchid` | `ala` #16 (`642c6354-4dab-45c9-a1a6-57bd16f16e30`) | `a_c` | 2 | Composes (ETB `intervening_if` opp lands > your lands -> optional `SearchLibrary(Plains)` to battlefield) |
| `slice-1` | `mom.knight_errant_of_eos` | `mom` #26 (`ab2ad652-2406-491a-9f22-23e974f943d7`) | `m` | 8 | Composes via `PaidToward(Convoke)` + CR 702.51d `PaymentReceipt::without_mana` copy fix |
| `slice-1` | `mid.lunarch_veteran` | `mid` #27 (`d2704743-2e23-40b9-a367-c73d2db45afc`) | `m` | 7 | Composes (TDFC Disturb `{1}{W}`; front ETB gain 1, back LTB gain 1 + `GraveyardInstead(This, Exile)`) |
| `slice-1` | `neo.moon_circuit_hacker` | `neo` #67 (`c6e466d1-943d-41e6-a47d-c9d951ca4262`) | `n_r` | 7 | Composes (Ninjutsu `{U}`; combat-damage-to-player optional draw, discard unless `entered_this_turn`) |
| `slice-1` | `khm.reidane_god_of_the_worthy` | `khm` #21 (`3606519e-5677-4c21-a34e-be195b6669fa`) | `h_l` | 13 | Composes (MDFC; Snow land `EntersTapped`, opp noncreature MV>=4 `CostModification`, `Prevent(1)`, `BecomesTargeted` you/another perm) |
| `slice-1` | `soi.thalias_lieutenant` | `soi` #43 (`fe162594-2332-4816-a9e1-57eb19b12651`) | `s_z` | 1 | Composes (ETB +1/+1 on each other Human; when another Human enters, +1/+1 on self) |
| `slice-2` | `ogw.kalitas_traitor_of_ghet` | `ogw` #86 (`17a278d0-f601-4d57-bc3d-2972f8602a69`) | `n_r` | 4 | Local primitive: inline token creation on `ReplacementEffect::ExileIfWouldDie` (CR 614.6) |
| `slice-3` | `mid.dennick_pious_apprentice` | `mid` #217 (`35cf2d72-931f-47b1-a1b4-916f0383551a`) | `m` | 8 | Local primitive: `BoardFeatures`/`StaticMask` `u64` + `StaticAbility::ZoneCardsCantBeTargeted` (CR 115.1, 101.2) |
| `slice-4` | `one.soulless_jailer` | `one` #241 (`bf9991fd-ea6a-4ed7-b5f1-46a95f8d0634`) | `n_r` | 2 | Local primitives: `StaticAbility::CantEnterBattlefieldFrom` (CR 101.2, 110.4a, 305.1) + `Modification::CantCastFrom` unified into `CastProhibition` (CR 601.3) |

Total WotC rulings across the 18 cards: **76** (many share hashes across Delve, Disturb, MDFC, Convoke, and Ninjutsu).

---

## Shared mechanisms

### 1. Convoke / Improvise spell-copy receipt isolation (`PaymentReceipt::without_mana`)
- **CR rule & noun:** CR 702.51d (*"If a spell with convoke is copied, the copy wasn't convoked. No creatures convoked the copy"*), CR 702.126 (improvise), CR 707.10 (copying spells).
- **Engine comparison:**
  - **Phase:** `crates/engine/src/game/casting_costs.rs` tracks convoke taps per cast payment and does not propagate convoke counts onto stack copies; `casting_tests.rs` exercises `ConvokeMode` through `ChooseXValue` and payment.
  - **Forge:** `forge-gui/res/cardsfolder/k/knight_errant_of_eos.txt` reads `SVar:X:Convoked$Amount` on the spell's own cast state (`SpellAbility`), which is 0 on copies or non-cast entries.
  - **XMage:** `Mage.Sets/src/mage/cards/k/KnightErrantOfEos.java` uses `ConvokedSourceCount.instance` (reading `ConvokeAbility` watcher keyed to the cast spell ZCC), returning 0 when not cast or copied.
- **Single owner:** `PaymentReceipt::without_mana()` in `managym/state/src/payment.rs` already strips `Toward::Alternative | Toward::BeamMeUp | Toward::LinkedExile | Toward::LinkedGraveyardExile | Toward::Delve` when creating a spell copy's receipt; it currently omits `Toward::Convoke` and `Toward::Improvise`. Adding `Toward::Convoke | Toward::Improvise` to that filter fixes the rule at its sole owner with zero extra state or runtime cost.
- **Managym choice:** Keep `ObjectSelector::PaidToward(Toward::Convoke)` + `EffectValue::Objects` for Knight-Errant of Eos (`paid_appearance` already resolves departed convoking creatures via LKI, satisfying the 2023-04-14 ruling), and strip `Toward::Convoke | Toward::Improvise` in `PaymentReceipt::without_mana()`.
- **Consumer projection:** Unchanged (`PaymentReceipt` already projects into `Observation`, `PolicyInput`, `text_observation`, and `Academy`; no new columns or tokens).
- **Rust fixture scenarios:**
  1. Convoke Knight-Errant of Eos with `k` creatures (including multicolored + summoning-sick + attacking creatures, and paying a tax with convoke): X = `k`, reveals up to 2 creature cards with MV <= `k`, shuffles even if 0 revealed.
  2. Creature that convoked Knight-Errant dies before the ETB resolves: still counts toward X (LKI).
  3. Non-cast entry (flicker/reanimate) or copied Knight-Errant spell on stack: X = 0 (can still reveal MV 0 creatures, cannot reveal MV 1+).

### 2. Inline token creation on death-to-exile replacements (`ReplacementEffect::ExileIfWouldDie.token`)
- **CR rule & noun:** CR 614.1a / 614.6 (replacement effect modifying a death event into exile plus an inline token creation, with no stack or priority window), CR 616.1 (affected permanent's controller orders competing replacement effects).
- **Engine comparison:**
  - **Phase:** `crates/engine/src/game/replacement.rs` (lines 26415–27040) runs Kalitas's replacement as an in-event continuation creating tokens through the replacement pipeline so token substitutes / doublers apply without disturbing the enclosing drain stack.
  - **Forge:** `forge-gui/res/cardsfolder/k/kalitas_traitor_of_ghet.txt` uses `R:Event$ Moved | Origin$ Battlefield | Destination$ Graveyard | ValidLKI$ Creature.!token+OppCtrl | ReplaceWith$ Exile` with `SubAbility$ DBToken` (`TokenScript$ b_2_2_zombie | TokenOwner$ You`) executed inline as part of the replacement.
  - **XMage:** `Mage.Sets/src/mage/cards/k/KalitasTraitorOfGhet.java` (`KalitasTraitorOfGhetEffect extends ReplacementEffectImpl`) intercepts `ZONE_CHANGE` from `BATTLEFIELD` to `GRAVEYARD` for opponent nontoken creatures and calls `moveCards(..., EXILED)` + `new CreateTokenEffect(new ZombieToken()).apply(...)` inline in `replaceEvent`.
- **Single owner:** `ReplacementEffect::ExileIfWouldDie` in `managym/state/src/card.rs` already owns battlefield death-to-exile replacements with inline `gain_life` (`ExileLinkGain` in `managym/src/flow/proposed_event.rs`). Adding an omitted-by-default `#[author(default)] #[serde(default, skip_serializing_if = "Option::is_none", rename = "token_name")] pub token: Option<String>` keeps one owner for the CR 614.6 rule without duplicating the replacement variant or changing any existing card digest/token.
- **Managym choice:** Carry `token: Option<String>` on `ExileLinkGain` (renamed if cleaner, e.g. `ExileDeathConsequence`, internal-only). In `commit_event_batch` (`proposed_event.rs`), when an arrival reaches `ZoneType::Exile` and `link.token` is `Some(key)`, push `ProposedEvent::CreateTokens { definition: Box::new(TokenSource::Registered { key, base_pt: None }), controller: link.controller, count: 1, added: None, entry: ZoneEntry::default() }` into `followups`. Executing via `followups` ensures: (a) no stack / priority window; (b) simultaneous board wipes exile opponent creatures and create Zombies *after* the wipe commits so the Zombies survive; (c) token-doubling replacements (Doubling Season / Mondrak) and ETB triggers fire naturally on the created tokens. Note: verify `advance_immediate_batch` / retained-caller batch loop handles `CreateTokens` in `followups` cleanly (including during SBAs and combat damage!).
- **Consumer projection:**
  - `managym/src/agent/record_vocabulary.rs`: populate `token: Some("token.zombie_2_2_b".into())` on the `ExileIfWouldDie` witness so the field token is registered.
  - `managym/src/agent/ability_description.rs`: describe the inline token creation in `ReplacementEffect::ExileIfWouldDie`.
  - `Observation`, `PolicyInput`, `text_observation`, `Academy`: `ExileIfWouldDie` projects through existing definition tokens & ability description; the created Zombie is an ordinary battlefield permanent. No hidden info (`known_decklist` unaffected).
- **Rust fixture scenarios:**
  1. Opponent's nontoken creature dies (destroy / lethal damage / 0 toughness SBA / sacrifice): exiled instead, Kalitas's controller creates a 2/2 black Zombie token immediately (no death triggers fire on the creature).
  2. Opponent's creature **token** dies: goes to graveyard as normal (death triggers fire), no Zombie created.
  3. Simultaneous board wipe (Wrath / lethal combat damage killing both Kalitas and opponent's nontoken creatures): opponent creatures are exiled and Kalitas's controller still creates that many Zombies, which survive the wipe.
  4. Competing replacement (Rest in Peace + Kalitas): opponent (affected creature's controller, CR 616.1) chooses order — picking Rest in Peace exiles without creating a Zombie; picking Kalitas exiles and creates a Zombie.
  5. Token multiplier (e.g. Doubling Season / Anointed Procession) doubles the Zombie created by Kalitas's replacement.
  6. Kalitas's `{2}{B}, Sacrifice another Vampire or Zombie` cannot sacrifice Kalitas itself even if Kalitas gains the Zombie subtype.

### 3. Zone-card targeting prohibition (`StaticAbility::ZoneCardsCantBeTargeted` + `BoardFeatures`/`StaticMask` `u64` widening)
- **CR rule & noun:** CR 115.1 (targets), CR 101.2 ("can't" beats "can"), CR 608.2b (target legality rechecked on resolution).
- **Engine comparison:**
  - **Phase:** `crates/engine/src/game/targeting.rs` (`can_target_off_battlefield` lines 5427–5443) checks `functioning_static_cant_be_targeted_prohibits` for off-battlefield objects (e.g., Ground Seal / Dennick: battlefield static whose `affected` filter names `Zone::Graveyard`).
  - **Forge:** `forge-gui/res/cardsfolder/d/dennick_pious_apprentice_dennick_pious_apparition.txt` uses `S:Mode$ CantTarget | AffectedZone$ Graveyard`.
  - **XMage:** `Mage.Sets/src/mage/cards/d/DennickPiousApprentice.java` uses `new SimpleStaticAbility(new CantBeTargetedCardsGraveyardsEffect())` (shared with Ground Seal & Silent Gravestone).
- **Single owner & hot-path encoding:**
  - `StaticAbility::ZoneCardsCantBeTargeted(ZoneType)` appended at the end of `StaticAbility` (`managym/state/src/card.rs`), preserving all 0.4.x discriminants. (Covers Dennick, Ground Seal, Silent Gravestone with one CR-named rule.)
  - **Hot-path gating:** Currently `BoardFeature` has 27 variants and `BoardFeatures.mechanics: u32` has bit 31 already occupied (`BoardFeature::COUNT + 4 == 31`). Widen `StaticMask(u64)` and `BoardFeatures.mechanics: u64` in `managym/src/flow/statics/board_features.rs` (+4 bytes on cold cached struct, 0 bytes on `Permanent`/`GameObject`) and add `BoardFeature::ZoneCardsCantBeTargeted`.
  - Enforced in `Game::target_is_legal` (`managym/src/flow/resolution.rs`) on `Target::GraveyardCard` (and `Target::ExiledCard` if `zone == ZoneType::Exile`): fast-path `self.may_have_board_feature(BoardFeature::ZoneCardsCantBeTargeted)` short-circuits in O(1) on ordinary boards; when present, checks functioning statics on the `LayerBoard` (respecting ability loss / phasing / Humility).
- **Managym choice:** Single `StaticAbility::ZoneCardsCantBeTargeted(ZoneType)` variant + `BoardFeature::ZoneCardsCantBeTargeted` check in `target_is_legal`. Both target enumeration (`targets_for_characteristics`) and resolution recheck (`target_fits_clause` / CR 608.2b) call `target_is_legal`, so flashing Dennick in response to a graveyard-targeting spell/ability automatically makes that target illegal on resolution.
- **Consumer projection:**
  - `managym/src/agent/record_vocabulary.rs` & `managym/cards/tests/cards/observability.rs`: register `StaticAbility::ZoneCardsCantBeTargeted(ZoneType::Graveyard)`.
  - `managym/src/agent/ability_description/static_ability.rs`: `"Cards in graveyards can't be the targets of spells or abilities."`
  - `managym/src/flow/functioning_abilities.rs` & `managym/src/flow/mana/profile.rs`: classify as functioning on battlefield (`AbilityRating::Listed`).
  - `Observation`, `PolicyInput`, `text_observation`, `Academy`: projected through `CharacteristicDetails.static_abilities` / definition tokens; legal targeting offers omit graveyard cards automatically. No hidden info (`known_decklist` unaffected).
- **Rust fixture scenarios:**
  1. While Dennick is on the battlefield, neither player can cast spells or activate/trigger abilities targeting cards in either graveyard (e.g., Reanimate / Greasefang / Snapcaster-style targeting).
  2. Non-targeting graveyard interactions still work: Disturb (including Dennick's own Disturb if another Dennick or similar is out), Delve (Temporal Trespass), Flashback, Rest in Peace, mass exile.
  3. Flashing Dennick onto the battlefield in response to a spell/ability targeting a graveyard card makes that target illegal on resolution (CR 608.2b).
  4. Dennick losing all abilities (e.g. Humility / Honest Work) or phasing out restores graveyard targeting immediately.

### 4. Zone-entry prohibition (`StaticAbility::CantEnterBattlefieldFrom`)
- **CR rule & noun:** CR 101.2 ("can't" beats "can"), CR 110.4a (permanent cards), CR 608.2c (impossible instruction is ignored), CR 305.1 (playing a land is impossible if it can't enter the battlefield), CR 614.6 (replacement effects do not apply to an impossible event).
- **Engine comparison:**
  - **Phase:** `crates/engine/src/game/static_abilities.rs` registers `StaticMode::CantEnterBattlefieldFrom`; `zone_pipeline.rs` (lines 12988, 13465, 13568) enforces it in `move_to_zone`, returning early without moving the card or rolling forward face-down preflights (tested with Grafdigger's Cage).
  - **Forge:** `forge-gui/res/cardsfolder/s/soulless_jailer.txt` uses `R:Event$ Moved | Layer$ CantHappen | ActiveZones$ Battlefield | Origin$ Graveyard | Destination$ Battlefield | ValidLKI$ Permanent | Prevent$ True`.
  - **XMage:** `Mage.Sets/src/mage/cards/s/SoullessJailer.java` (`SoullessJailerEnterEffect extends ContinuousRuleModifyingEffectImpl`) intercepts `ZONE_CHANGE` with `from == GRAVEYARD && to == BATTLEFIELD && card.isPermanent(game)`.
- **Single owner & hot-path encoding:**
  - `StaticAbility::CantEnterBattlefieldFrom { from: ZoneSet, predicate: CardPredicate }` appended to `StaticAbility` (`managym/state/src/card.rs`). One general rule covers Soulless Jailer (`from: Graveyard`, `predicate: permanent card`), Grafdigger's Cage (`from: Graveyard | Library`, `predicate: Creature`), and Weathered Runestone (`from: Graveyard | Library`, `predicate: nonland permanent`).
  - Gated by `BoardFeature::CantEnterBattlefieldFrom` on the widened `u64` `StaticMask`/`BoardFeatures` — O(1) zero-cost skip on all ordinary boards.
  - **Two enforcement sites (both calling one `Game::cant_enter_battlefield_from(&self, object, from)` helper):**
    1. `managym/src/flow/proposed_event.rs` (before entry replacements / `EnterZoneInstead` in `advance_event_batch`): when `ProposedEvent::ZoneMove { from: Some(from), to: ZoneType::Battlefield, object_id, .. }` matches an active `CantEnterBattlefieldFrom` static on the battlefield (and `object.is_card()`), the event is impossible -> suppress it cleanly so the card stays in `from` and neither `EnterZoneInstead` (Containment Priest) nor "as enters" choices fire (CR 101.2, 614.6).
    2. `managym/src/flow/play.rs` (`can_play_land` / `play_routes`): when playing a land from a non-hand zone (e.g. Graveyard via Crucible of Worlds), check `!self.cant_enter_battlefield_from(object, zone)` so illegal land plays are never offered (CR 305.1, 101.2).
  - **MDFC & casting edge cases:**
    - Casting a creature spell from graveyard (Disturb / Escape / Lurrus) moves Graveyard -> Stack -> Battlefield, so `from == Stack`, never blocked by `CantEnterBattlefieldFrom { from: Graveyard }`.
    - Tokens created by Embalm/Eternalize are not cards in graveyards -> never blocked.
    - Check permanent-card predicate against the card's characteristics in `from` (CR 110.4a, 712.8a).
- **Consumer projection:**
  - `record_vocabulary.rs`, `observability.rs`, `ability_description/static_ability.rs`, `functioning_abilities.rs`, `mana/profile.rs`.
  - `Observation`, `PolicyInput`, `text_observation`, `Academy`: projected via `CharacteristicDetails.static_abilities` and definition tokens; illegal land-from-graveyard offers are withheld.
- **Rust fixture scenarios:**
  1. Reanimation / Greasefang / Unearth / Persist trying to put a permanent card from graveyard onto battlefield while Soulless Jailer is out: impossible action, card stays in graveyard (Greasefang's haste & delayed trigger do not affect it).
  2. Playing a land from graveyard (Crucible of Worlds) while Soulless Jailer is out: not offered as a legal action; lands from hand still playable.
  3. Soulless Jailer + Containment Priest simultaneously: card stays in graveyard (prohibition beats replacement, CR 101.2 / 614.6 — Containment Priest does NOT exile it).
  4. Casting a creature spell from graveyard (e.g. Lunarch Veteran / Dennick via Disturb, or Escape/Lurrus creature) succeeds because it moves Graveyard -> Stack -> Battlefield.
  5. Soulless Jailer losing abilities (Humility / Honest Work) or leaving battlefield restores reanimation and graveyard land plays.

### 5. Origin-scoped cast prohibition (`Modification::CantCastFrom` unified into `CastProhibition`)
- **CR rule & noun:** CR 101.2 ("can't" beats "can"), CR 601.3 (casting prohibitions scoped to spell characteristics and origin zone).
- **Engine comparison:**
  - **Phase:** `crates/engine/src/game/casting.rs` (`is_blocked_from_casting_from_zone`, lines 47576–47625) checks `StaticMode::CantCastFrom { who }` with a filter naming the prohibited zones (`InAnyZone`), tested in `casting_tests.rs` (lines 31580–31660) for Drannith Magistrate and Grafdigger's Cage; `cast_prohibition` runs it alongside `CantBeCast` and `PerTurnCastLimit`.
  - **Forge:** `forge-gui/res/cardsfolder/s/soulless_jailer.txt` uses `S:Mode$ CantBeCast | ValidCard$ Card.nonCreature | Origin$ Graveyard,Exile`.
  - **XMage:** `Mage.Sets/src/mage/cards/s/SoullessJailer.java` (`SoullessJailerCastEffect`) intercepts `CAST_SPELL` when `!card.isCreature(game)` and `zone` is `GRAVEYARD` or `EXILED`.
- **Single owner & unification:**
  - `Modification::CantCastFrom { spells: Box<CardPredicate>, origin: CastOrigin }` appended at the end of `Modification` (`managym/state/src/effect.rs`), reusing the existing `CastOrigin` enum (`GraveyardOrExile` already exists in `managym/state/src/cost_modification.rs`!). Preserves 0.4.x `Modification::CantCast` and `Modification::CastOnlyFromHand` wire formats and pinned pilots.
  - **Internal unification:** Extend `CastProhibition` in `managym/src/flow/statics.rs` with `pub origin: CastOrigin` (default `CastOrigin::Any` for `CantCast` / `CantCastMoreThan`, `origin` for `CantCastFrom`), and update `Modification::cast_prohibition()` to return `Option<(&CardPredicate, u8, CastOrigin)>`. In `CastChoices::prohibited_by` (`managym/src/flow/play.rs`), check `prohibition.origin.matches(from_zone)` where `from_zone` reads `self.origin.map(|o| o.zone).or_else(|| game.state.zones.zone_of(object))` so it works identically before AND after moving to the stack (including X-spell announcements!).
  - Notice this evaluates against `self.spell(card)` (the cast spell's face on the stack!):
    - Casting **Valakut Awakening** (Instant) from exile -> noncreature spell -> **blocked**.
    - Playing **Valakut Stoneforge** (Land back face) from exile -> land play, not casting a spell -> **allowed**.
    - Casting an **Adventure** (Instant/Sorcery inset on a creature card) from exile/graveyard -> noncreature spell -> **blocked**.
    - Casting **Dennick, Pious Apparition** (Creature back face via Disturb) from graveyard -> creature spell -> **allowed**; casting an Aura Disturb back face from graveyard -> noncreature spell -> **blocked**.
    - Casting a creature spell from exile (e.g., impulse draw / foretell / plot) -> creature spell -> **allowed**; casting a noncreature spell from exile (foretell / plot / impulse / airbend / flashback / aftermath / madness) -> **blocked**.
- **Consumer projection:**
  - `managym/src/agent/observation.rs`: append `"CantCastFrom"` to the observed modification name list (`OBSERVED_MODIFICATION_NAMES` / matching arms).
  - `managym/src/agent/record_vocabulary.rs`: register `CantCastFrom { spells: predicate(), origin: CastOrigin::GraveyardOrExile }`.
  - `managym/src/agent/ability_description.rs`: format `"can't cast [predicate] spells from [origin]"` for LLM `text_observation` and `Academy`.
  - `managym/src/policy_input/`: verify `Modification::CantCastFrom` projects cleanly into policy graph facts without shifting existing columns; verify both `card_frames` layouts and `tests/model/test_input_readings.py` + `tests/semantic/test_text_observation.py`.
- **Rust fixture scenarios:**
  1. Noncreature spells (Flashback instant/sorcery, Foretold/Plotted/impulse-exiled noncreature, Madness noncreature) cannot be cast from graveyard or exile by either player.
  2. Creature spells cast from graveyard (Disturb creature, Escape/Lurrus creature) or exile (Foretell/impulse-exiled creature) remain legal.
  3. Modal / inset faces: Adventure half of a creature card cannot be cast from exile/graveyard, while the creature half can; Valakut Stoneforge (land back face) can still be played from exile while Valakut Awakening (instant front face) cannot be cast from exile.
  4. Hand casts of noncreature spells remain unaffected.
  5. Soulless Jailer's `CantCastFrom` is visible in `Observation`, `PolicyInput`, `text_observation`, and `Academy`, and works via both static (`PlayerHas`) and continuous record paths.

---

## Slices

### `slice-1` — 15 composing Pioneer cards + CR 702.51d convoke-copy fix
- **Engine edit (2 lines):** `managym/state/src/payment.rs` — exclude `Toward::Convoke | Toward::Improvise` in `PaymentReceipt::without_mana()`.
- **Cards authored (15 cards across 11 existing set files):**
  - `ala.json`: `ala.knight_of_the_white_orchid`
  - `dom.json`: `dom.wizards_lightning`
  - `frf.json`: `frf.temporal_trespass`
  - `jou.json`: `jou.eidolon_of_the_great_revel`
  - `khm.json`: `khm.reidane_god_of_the_worthy` (MDFC: front Creature — God, back Artifact Valkmira)
  - `ktk.json`: `ktk.stubborn_denial`
  - `mat.json`: `mat.coppercoat_vanguard`
  - `mid.json`: `mid.lunarch_veteran` (TDFC: front Human Cleric, back Spirit Cleric Luminous Phantom)
  - `mom.json`: `mom.knight_errant_of_eos`, `mom.volcanic_spite`
  - `neo.json`: `neo.greasefang_okiba_boss`, `neo.moon_circuit_hacker`
  - `ori.json`: `ori.faerie_miscreant`
  - `soi.json`: `soi.thalias_lieutenant`
  - `znr.json`: `znr.valakut_awakening` (MDFC: front Instant, back Land Valakut Stoneforge)
- **Key authoring checks & Forge/XMage scenarios to reproduce in card tests:**
  - **Stubborn Denial (`ktk`):** Noncreature spell countered unless pays `{1}` when no power>=4 creature; hard-countered (no `{1}` offer!) when controlling power>=4 creature; checked on resolution (if 4-power creature removed in response, falls back to unless-pays `{1}`; if pumped to 4 in response, upgrades to hard counter); cannot target creature spells.
  - **Temporal Trespass (`frf`):** Delve pays only generic (max 8 cards unless taxed), cannot delve `{U}{U}{U}`, MV stays 11 on stack; resolves to take extra turn and exile itself; if countered, goes to graveyard (not exile).
  - **Valakut Awakening // Valakut Stoneforge (`znr`):** Choosing 0 cards draws 1; choosing `k` cards bottoms `k` (owner orders them when `k > 1`, CR 401.4; hidden from opponent!) and draws `k + 1`; back face playable as land entering tapped and tapping for `{R}`; cannot transform MDFC; effect putting it on battlefield ignores instant front face.
  - **Volcanic Spite (`mom`):** Deals 3 to creature, planeswalker, or battle (not player); optional bottom 1 card -> if you do, draw 1 (decline draws 0; empty hand draws 0); if target becomes illegal on resolution, fizzles completely (no bottom, no draw).
  - **Wizard's Lightning (`dom`):** Costs `{R}` if controlling a Wizard, `{2}{R}` otherwise; deals 3 to creature, planeswalker, battle, or player; opponent cannot remove Wizard after announcement before cost is locked.
  - **Coppercoat Vanguard (`mat`):** Other Humans you control get +1/+0 and ward `{1}` (does not buff or grant ward to self); two Vanguards buff each other and stack two separate ward `{1}` triggers (CR 702.21b); removing Vanguard after ward triggers leaves the ward trigger on the stack.
  - **Eidolon of the Great Revel (`jou`):** Does not trigger on its own cast; triggers for both players on spells with MV <= 3 (including X spells with MV = base + X <= 3, and morphs with MV 0); does not trigger on MV >= 4 even if cost-reduced (e.g. Delve Temporal Trespass MV 11!).
  - **Faerie Miscreant (`ori`):** Intervening-if checks another creature named `"Faerie Miscreant"` at ETB and again on resolution (if the other Miscreant dies in response, draws 0; does not trigger when entering alone; triggers if two enter simultaneously).
  - **Greasefang, Okiba Boss (`neo`):** Triggers at beginning of combat on your turn (not opponent's); returns target Vehicle card from your graveyard to battlefield with **indefinite** haste (must still be crewed to attack); bounces that exact permanent to owner's hand at beginning of your next end step (if flickered/removed before end step, new incarnation is not bounced; if target becomes illegal / prevented from entering, no bounce).
  - **Knight of the White Orchid (`ala`):** Intervening-if checks opponent lands > your lands at ETB and resolution (if tied at resolution, does nothing); searches for any Plains card (including nonbasic Plains like duals/shocks!), puts onto battlefield untapped, shuffles; declining the "you may" neither searches nor shuffles.
  - **Knight-Errant of Eos (`mom`):** Convoke taps untapped creatures (including summoning-sick, multicolored, attacking creatures) and can pay additional/tax costs; X = number of creatures that convoked it even if a convoking creature leaves before ETB resolves; reveals up to 2 creature cards MV <= X from top 6 to hand and **shuffles** (even if 0 revealed); copied spell or non-cast entry has X = 0.
  - **Lunarch Veteran // Luminous Phantom (`mid`):** Front triggers on other creatures you control entering (not self), Disturb `{1}{W}` casts back face from graveyard with front MV 1; back triggers on other creatures you control leaving battlefield (including exile/bounce/death, not self); if back face would go to graveyard from anywhere (including countered on stack!), exiles instead.
  - **Moon-Circuit Hacker (`neo`):** Ninjutsu `{U}` only after blockers declared (declare blockers / first-strike combat damage / regular combat damage / end of combat), enters tapped and attacking same defender (no attack triggers), if it leaves hand before ninjutsu resolves does not enter; combat damage to player offers optional draw -> if drawn and did NOT enter this turn, discards 1; if entered this turn (including via Ninjutsu!), draws without discarding; if draw is declined, does not discard; if Hacker left battlefield before trigger resolves, LKI `entered_this_turn` still holds.
  - **Reidane, God of the Worthy // Valkmira, Protector's Shield (`khm`):** Front makes opponent's snow lands enter tapped (not controller's, not non-snow lands); raises opponent's noncreature spells with MV >= 4 by `{2}` (including X spells where base + X >= 4; does NOT tax creature spells or MV 3 spells taxed to 4). Back prevents 1 damage from each damage event by opponent-controlled sources to you or your permanents (combat & noncombat, not self-damage); triggers counter-unless-pays-`{1}` when an opponent's spell (incl. Aura) or ability targets you or another permanent you control (NOT Valkmira itself; multi-target spell hitting both you and your creature triggers twice).
  - **Thalia's Lieutenant (`soi`):** ETB puts +1/+1 counter on each other Human you control; triggers on another Human you control entering to put +1/+1 on self; simultaneous entry with another Human triggers both abilities (both get a +1/+1 counter).
- **Card test roots & focused cargo command:**
  ```sh
  cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 \
    perl -e 'alarm 285; exec @ARGV' -- \
    cargo test -p managym-cards --test a_c --test d_g --test h_l --test m --test n_r --test s_z --test catalog
  ```
  (Filter per set during iteration, e.g. `ktk::`, `frf::`, `znr::`, `mom::`, `dom::`, `mat::`, `jou::`, `ori::`, `neo::`, `ala::`, `mid::`, `khm::`, `soi::`.)
- **Rulings & fixtures:** Rebuild extension, refresh printings + Scryfall snapshot (`--bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`), classify all Oracle rulings for these 15 cards in `managym/tests/fixtures/oracle_rulings/<set>.jsonl` (reuse existing verified shared hashes for Delve/Disturb/MDFC/Convoke/Ninjutsu; mark Commander color-identity & MDFC triangle-icon & "Puff of smoke not included" informational rulings `out-of-scope`), and commit.

### `slice-2` — Inline token creation on `ExileIfWouldDie` + Kalitas, Traitor of Ghet
- **Engine edits:**
  - `managym/state/src/card.rs`: add optional `#[author(default)] #[serde(default, skip_serializing_if = "Option::is_none", rename = "token_name")] pub token: Option<String>` to `ReplacementEffect::ExileIfWouldDie`.
  - `managym/src/flow/proposed_event.rs`: carry `token: Option<String>` on `ExileLinkGain`, emit `ProposedEvent::CreateTokens` in `followups` when the replaced death arrives in Exile, and verify `followup_batch` / `complete_immediate_batch` / retained-frame followup loop handles `CreateTokens` cleanly (including during SBAs and combat damage).
  - `managym/src/agent/record_vocabulary.rs` & `managym/src/agent/ability_description.rs`: register field witness and human-readable text.
- **Card authored:** `managym/cards/data/ogw.json` — `ogw.kalitas_traitor_of_ghet` (using `token.zombie_2_2_b`).
- **Tests:** `managym/cards/tests/cards/ogw.rs` (root `n_r`) covering all 6 scenarios under Shared Mechanism #2 + all 4 WotC rulings; `observability` + `record_vocabulary` + `rules_tests oracle_rulings`.
- **Focused cargo command:**
  ```sh
  cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 \
    perl -e 'alarm 285; exec @ARGV' -- \
    cargo test -p managym-cards --test n_r ogw:: --test catalog --test observability
  ```

### `slice-3` — `BoardFeatures`/`StaticMask` `u64` + `ZoneCardsCantBeTargeted` + Dennick, Pious Apprentice // Dennick, Pious Apparition
- **Engine edits:**
  - `managym/src/flow/statics/board_features.rs`: widen `StaticMask(u64)` and `BoardFeatures.mechanics: u64`; add `BoardFeature::ZoneCardsCantBeTargeted`.
  - `managym/state/src/card.rs`: append `StaticAbility::ZoneCardsCantBeTargeted(ZoneType)`.
  - `managym/src/flow/resolution.rs`: enforce `ZoneCardsCantBeTargeted` in `target_is_legal` (gated by `may_have_board_feature(BoardFeature::ZoneCardsCantBeTargeted)`).
  - `managym/src/flow/functioning_abilities.rs`, `managym/src/flow/mana/profile.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/src/agent/ability_description/static_ability.rs`, `managym/cards/tests/cards/observability.rs`: register & project cleanly.
- **Card authored:** `managym/cards/data/mid.json` — `mid.dennick_pious_apprentice` (TDFC: front Lifelink + `ZoneCardsCantBeTargeted(Graveyard)` + Disturb `{2}{W}{U}`; back Flying + `OnceEachTurn(PutIntoGraveyard { whose: AnyPlayer, predicate: Creature, per: Batch })` -> `Investigate` + `GraveyardInstead(This, Exile)`).
- **Tests:** `managym/cards/tests/cards/mid.rs` (root `m`) covering all 4 scenarios under Shared Mechanism #3, back-face once-per-turn batch Investigate (including creatures dying from battlefield, milled, discarded, and multiple creatures put in simultaneously triggering once), Disturb exile-on-counter, and all 8 WotC rulings (7 shared Disturb hashes + 1 unique Dennick ruling).
- **Focused cargo command:**
  ```sh
  cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 \
    perl -e 'alarm 285; exec @ARGV' -- \
    cargo test -p managym-cards --test m mid:: --test catalog --test observability
  ```

### `slice-4` — `CantEnterBattlefieldFrom` + `CantCastFrom` (unified `CastProhibition`) + Soulless Jailer + Final Handoff Checks
- **Engine edits:**
  - `managym/state/src/card.rs`: append `StaticAbility::CantEnterBattlefieldFrom { from: ZoneSet, predicate: CardPredicate }`.
  - `managym/state/src/effect.rs`: append `Modification::CantCastFrom { spells: Box<CardPredicate>, origin: CastOrigin }`, update `Modification::cast_prohibition()` to return `Option<(&CardPredicate, u8, CastOrigin)>`.
  - `managym/src/flow/statics/board_features.rs`: add `BoardFeature::CantEnterBattlefieldFrom`.
  - `managym/src/flow/statics.rs` & `managym/src/flow/play.rs`: unify `origin: CastOrigin` on `CastProhibition`; enforce `origin.matches(from_zone)` in `CastChoices::prohibited_by`; enforce `cant_enter_battlefield_from` in `can_play_land` / `play_routes`.
  - `managym/src/flow/proposed_event.rs`: enforce `cant_enter_battlefield_from` before entry replacements so impossible battlefield entries stay in `from` without firing Containment Priest or entry choices.
  - `managym/src/flow/functioning_abilities.rs`, `managym/src/flow/mana/profile.rs`, `managym/src/agent/observation.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/src/agent/ability_description.rs`, `managym/src/agent/ability_description/static_ability.rs`, `managym/src/policy_input/`, `managym/cards/tests/cards/observability.rs`: register and project both mechanisms across `Observation`, `PolicyInput`, `text_observation`, and `Academy`.
- **Card authored:** `managym/cards/data/one.json` — `one.soulless_jailer`.
- **Tests:** `managym/cards/tests/cards/one.rs` (root `n_r`) covering all scenarios under Shared Mechanisms #4 and #5, including cross-batch interactions with Greasefang, Lunarch Veteran / Dennick Disturb, Valakut Awakening // Valakut Stoneforge, and both WotC rulings; plus cross-consumer `Observation` / `PolicyInput` / `text_observation` / replay / fork tests.
- **Final card-batch handoff checks (run on `slice-4`):**
  1. Format & build checks (under `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3`):
     - `cd managym && cargo fmt --all -- --check`
     - `cd managym && cargo clippy --workspace --all-targets`
     - `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog`
     - Rebuild extension: `uv run python scripts/build_managym_extension.py`
     - Refresh printings & Scryfall snapshot:
       ```sh
       uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
       uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
       ```
  2. Rust handoff checks (under lockf + 285s alarm):
     - `(cd managym && cargo test -p managym --test conformance_tests)`
     - `(cd managym && cargo test -p managym-cards --lib printings::)`
     - `(cd managym && cargo test -p managym-cards --test catalog)`
     - `(cd managym && cargo test -p managym-cards --test observability)`
     - `(cd managym && cargo test -p managym --test rules_tests oracle_rulings)`
     - `(cd managym && cargo test -p managym --test rules_tests mechanic_rulings -- --nocapture)`
     - `(cd managym && cargo test -p managym --test rules_tests cr_citations)`
     - `(cd managym && cargo test -p managym-engine --lib state_edit)`
     - All affected card test roots: `a_c`, `d_g`, `h_l`, `m`, `n_r`, `s_z` (and `record_vocabulary` / `effect_execution`).
  3. Python handoff checks (from repo root):
     - `uv run --extra dev python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
     - `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
     - `uv run --no-project python scripts/rulings_census.py --set ala --set dom --set frf --set jou --set khm --set ktk --set mat --set mid --set mom --set neo --set ogw --set one --set ori --set soi --set znr`
     - `uv run --no-project python scripts/judge_qa_census.py check` (add any newly qualified Q&A rows with witnesses!)
     - `uv run --extra dev python -m pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
     - `uv run --extra dev python -m pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`

---

## Stress shapes

For `card-perf` (`cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml` across sizes `4, 8, 16`, plus base vs branch `bench_steps` and `bench_search`):

1. **Human tribal static Ward + ETB trigger board (`Coppercoat Vanguard`, `Thalia's Lieutenant`, `Lunarch Veteran`)**
   - **Step:** Priority / ETB resolution & opponent spell targeting.
   - **Growth axis:** `N` Humans (`N = 4, 8, 16`) with 2 `Coppercoat Vanguard`s, `Thalia's Lieutenant`, and `Lunarch Veteran` on board; verify layer-6 granted `Ward({1})` triggers and ETB trigger fan-out scale linearly without redundant layer rebuilds.
2. **Hand-to-bottom subset selection & ordering (`Valakut Awakening`)**
   - **Step:** Spell resolution (`SelectObjects` over `Zone(Hand)` + `Move` to `LibraryEnd::Bottom` ordering).
   - **Growth axis:** `N` distinct cards in hand (`N = 4, 8, 16`); verify selection offer enumeration and library-bottom reordering stay linear per choice and do not blow up action space or fork cloning.
3. **Convoke payment solver board (`Knight-Errant of Eos`)**
   - **Step:** Casting announcement & manual/auto mana payment with Convoke (`{4}{W}`).
   - **Growth axis:** `N` untapped white/multicolored creatures (`N = 4, 8, 16`) on battlefield; verify Convoke payment planning and `PaidToward(Convoke)` counting scale linearly.
4. **Mass death replacement + inline Zombie creation (`Kalitas, Traitor of Ghet`)**
   - **Step:** Simultaneous `Destroy` / board wipe batch resolving `ExileIfWouldDie` + `followups` `CreateTokens`.
   - **Growth axis:** `N` opponent nontoken creatures (`N = 4, 8, 16`) dying simultaneously alongside `Kalitas, Traitor of Ghet`; verify replacement discovery, exile arrival, and followup token creation scale linearly.
5. **Tax + damage prevention + targeting trigger board (`Reidane, God of the Worthy // Valkmira, Protector's Shield`)**
   - **Step:** Combat damage step with `N` opponent attackers (each hitting `Prevent(1)`) and priority cast enumeration with `N` noncreature spells in hand (including X spells crossing MV 4).
   - **Growth axis:** `N` opponent attackers / hand spells (`N = 4, 8, 16`).
6. **Graveyard & exile lock board (`Dennick, Pious Apprentice` + `Soulless Jailer`)**
   - **Step:** Priority legal-action enumeration, graveyard targeting enumeration, and mass mill/reanimate attempts; plus **non-mechanic control board** (neither card present).
   - **Growth axis:** `N` cards in each graveyard and exile (`N = 4, 8, 16`); verify `BoardFeature` short-circuit leaves non-mechanic boards at zero overhead and active lock boards scale linearly.
