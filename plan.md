# MTGO Pioneer 1 — Plan (20 cards)

## Scope & reconciliation

Reconciled against `main` (`8541a6fe8a`). All 20 assigned Oracle IDs are currently absent from `managym/cards/data/*.json`, `managym/cards/src/printings/*.tsv`, `.lf/wave/coverage/targets/*.tsv`, and `.lf/wave/coverage/review.jsonl`. None require a cross-engine refactor; 18 compose cleanly on existing primitives, and 2 (`Ashiok, Dream Render`, `Weathered Runestone`) add three compact, reusable local rules primitives.

- **Batch ledger:** `.lf/scratch/batch.tsv` (20 Oracle IDs across 4 slices; 0 blocked).
- **Host & build lock:** Run all foreground native builds, tests, measurements, and extension rebuilds under:
  ```sh
  /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 <cmd>
  ```
  Release the lock between commands. Use `uv run --no-sync` for Python checks after building the extension under the lock (so `uv run` never starts an unlocked native rebuild of `managym`), `sccache`, bounded fixtures, and `< 5 min` per test command.
- **Local Scryfall bulk snapshot:** `/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz`
- **0.4.x compatibility:** Keep all existing `StaticAbility`, `Modification`, `Observation`, and `PolicyInput` variants/columns intact (append-only `CONTINUOUS_EFFECT_KINDS`, no deleted public symbols, no changes to frozen evidence/receipts/Academy fixtures/review.jsonl). All 14 touched sets (`afr`, `apc`, `dmu`, `eld`, `hou`, `ice`, `khm`, `m10`, `m11`, `sok`, `war`, `woe`, `xln`, `znr`) already have `data/<set>.json`, `tests/cards/<set>.rs`, `oracle_rulings/<set>.jsonl`, `printings/<set>.tsv`, and active test-root mounts (`a_c`, `d_g`, `h_l`, `m`, `s_z`).
- **Existing subtypes & tokens verified:** `Ashiok`, `Beholder`, `Desert` already exist in `managym/state/src/subtype.rs`; `token.angel_4_4_w_flying_vigilance` already exists in `managym/cards/data/tokens.json`.

---

## Shared mechanisms

### 1. Library search prohibition (`Modification::CantSearchLibrary(SearchProhibition)`)

- **CR rule & noun:** CR 701.23 (Search), CR 101.2 ("can't" beats "can"), CR 608.2d (cannot choose an impossible optional action), CR 609.3 (impossible mandatory action is ignored while remaining instructions still execute).
- **Other engines:**
  - **Phase:** `crates/engine/src/game/effects/search_library.rs` (`StaticMode::CantSearchLibrary { cause, subject }` with `SearchProhibitionSubject::{Searcher, CauseController}`, `is_library_search_prohibited`, `optional_search_is_infeasible`, `offer_zone_choice`) and engine tests `ashiok_muzzles_opponent_caused_search`, `ashiok_permits_own_controller_search`, `muzzled_mixed_zone_search_drops_library_provenance`, `muzzled_mixed_search_keeps_hand_knowledge_without_library_provenance`.
  - **Forge:** `forge-gui/res/cardsfolder/a/ashiok_dream_render.txt` models Ashiok as a continuous opponent player keyword (`AddKeyword$ Spells and abilities you control can't cause you to search your library`).
  - **XMage:** `Mage.Sets/src/mage/cards/a/AshiokDreamRender.java` (`ContinuousRuleModifyingEffectImpl` on `SEARCH_LIBRARY`, checking `event.getPlayerId().equals(controller) && event.getTargetId().equals(controller) && sourceController.hasOpponent(controller)`).
- **Single owner & managym choice:**
  - Add `SearchProhibition { Any, OwnEffectsOwnLibrary }` (`Copy`, `Authoring`, `CatalogBin`, `Walk`, `Serialize`) and `Modification::CantSearchLibrary(SearchProhibition)` in `managym/state/src/effect.rs`.
  - Ashiok authors `StaticAbility::PlayerHas { who: Opponent, modification: CantSearchLibrary(OwnEffectsOwnLibrary) }`. `Any` directly covers future Stranglehold / Mindlock Orb (`PlayerHas`) and turn-scoped Shadow of Doubt (`Effect::ApplyContinuous`).
  - Hot path: `LayerBoard::player_modifications` already holds player rules (`O(1)` empty check on ordinary boards); extend `BoardFeature::SearchControl` (or check `player_modifications[searcher.0]` directly inside search resolution, which only runs during library searches).
  - Resolution enforcement (`managym/src/flow/resolution.rs`):
    - Helper `Game::library_search_prohibited(&self, frame: &Frame, searcher: PlayerId, library_owner: PlayerId) -> bool`: reads both static `PlayerHas` and continuous `Affected::Player(searcher)` rules. `Any` returns `true`; `OwnEffectsOwnLibrary` returns `frame.env.resolving_controller == searcher && library_owner == searcher` (note `ForPlayer` preserves `frame.env.resolving_controller`, so P0's `Path to Exile` / `Field of Ruin` still lets P1 search!).
    - `Effect::SelectObjects`: when `searches_library && library_search_prohibited(frame, frame.actor, library_owner)`:
      - Library-only search (`!searches_both && zones.iter().all(|(_, z)| *z == ZoneType::Library)`): do NOT emit `GameEvent::LibrarySearched`, do NOT record `PlayerHistoryFact::SearchedLibrary`, do NOT inspect library or let `Opposition Agent` hijack/exile, and immediately take `if_declined` (which runs `ShuffleLibrary` on mandatory `"Search..., then shuffle"` spells/abilities per ruling `05bcec436e62`).
      - Multi-zone search (e.g., library + outside-game / graveyard / hand): drop `Library` from `zones` and `pool`, suppress `LibrarySearched`, and continue searching the remaining zone(s).
    - `can_choose` (`Effect::May`, `Effect::ChooseOne`): reject any branch whose first instruction is a library-only `Effect::SelectObjects` prohibited by `library_search_prohibited`. That prevents offering `"You may search..."` so declining leaves the library unshuffled (ruling `3b8432f56bd3`).
    - `search_and_exile_named` (`Decision::SearchNamed`): when `library_search_prohibited(frame, player, owner)`, do not emit `LibrarySearched` and exclude library cards from `SearchNamed` candidates while keeping hand/graveyard search intact.
    - Non-search top-of-library effects (`LibraryTop`, Scry, Surveil, `LookAt`, `Narset, Parter of Veils`) are untouched (`searches_library` is false; ruling `5d49266bde84`).
- **Consumer projection:**
  - `Observation` (`managym/src/agent/observation.rs`): append `"CantSearchLibrary"` to `CONTINUOUS_EFFECT_KINDS` and map `Modification::CantSearchLibrary(_)` in `ContinuousEffectData`.
  - `ability_description.rs`: human-readable wording for `CantSearchLibrary(Any)` and `CantSearchLibrary(OwnEffectsOwnLibrary)` (flows to `text_observation` and rendered `Academy`).
  - `record_vocabulary.rs`: register `CantSearchLibrary(SearchProhibition::Any)` and `CantSearchLibrary(SearchProhibition::OwnEffectsOwnLibrary)` in `witnesses!`.
  - `PolicyInput` (both `card_frames` layouts): projected via definition/runtime token streams (`Walk`); no fixed columns added, frozen layouts untouched.
  - `known_decklist` / hidden info: muzzled searches never reveal or record library cards to `View` or possible-world samplers.
- **Rust fixture scenarios:**
  - Opponent's mandatory search (`Evolving Wilds` / `Rampant Growth`) is prevented, emits no `LibrarySearched`, offers no choice, and STILL shuffles (`05bcec436e62`).
  - Opponent's optional search (`Effect::May` / `Demolition Field` / opponent's own `Path to Exile` on own creature) is not offered and does NOT shuffle (`3b8432f56bd3`).
  - Ashiok controller's own search (`Evolving Wilds`) works normally.
  - Ashiok controller's `Path to Exile` / `Field of Ruin` still lets the opponent search (`2df1d819c33b`).
  - Opponent's `Field of Ruin` stops opponent's own search (still shuffles) while letting Ashiok's controller search and put a basic land onto the battlefield (`2df1d819c33b`, `05bcec436e62`).
  - Opponent's `Bribery` / cross-owner search of Ashiok controller's library is NOT stopped (`library_owner != cause_controller`).
  - Opponent's `LookAt` / `LibraryTop` (e.g. `Narset, Parter of Veils` `-2`, `Opt`/scry) still works (`5d49266bde84`).
  - Ashiok + `Opposition Agent`: Ashiok prevents the search so Opposition Agent neither takes control nor exiles anything (CR 101.2).
  - Viewer privacy / fork / replay: muzzled search exposes zero library cards to either viewer and preserves fork/replay identity.

### 2. Zone-origin battlefield entry prohibition (`StaticAbility::CantEnterBattlefieldFrom`)

- **CR rule & noun:** CR 101.2 ("can't" beats "can"), CR 400.7, CR 608.2d (object remains in its origin zone), CR 614.17c (a prohibited entry cannot be replaced by replacement effects), CR 701.40 / 701.58 (manifest/cloak from library), CR 712.8a (in graveyard/library, a DFC has only its front-face characteristics).
- **Other engines:**
  - **Phase:** `crates/engine/src/game/zones.rs` (`StaticMode::CantEnterBattlefieldFrom`, `is_blocked_from_entering_battlefield` checked before zone-change replacement/commit, with Grafdigger's Cage tests).
  - **Forge:** `forge-gui/res/cardsfolder/w/weathered_runestone.txt` (`R:Event$ Moved | Origin$ Graveyard,Library | Destination$ Battlefield | ValidLKI$ Permanent.nonLand | Prevent$ True | Layer$ CantHappen`).
  - **XMage:** `Mage.Sets/src/mage/cards/w/WeatheredRunestone.java` (`ContinuousRuleModifyingEffectImpl` on `ZONE_CHANGE` checking `to == BATTLEFIELD && (from == GRAVEYARD || from == LIBRARY) && !card.isLand && card.isPermanent`) and `GrafdiggersCageTest.java` (`testBeingPutOnBattlefieldFromGraveyard`).
- **Single owner & managym choice:**
  - Add `StaticAbility::CantEnterBattlefieldFrom { zones: ZoneSet, predicate: CardPredicate }` in `managym/state/src/card.rs` (same family as `StaticAbility::SuppressEntersTriggers(CardPredicate)` and `StaticAbility::UntapLimit`).
  - Weathered Runestone authors `zones: ["Graveyard", "Library"]`, `predicate: { card_types_any: ["Artifact", "Battle", "Creature", "Enchantment", "Planeswalker"], none_of: [{ card_type: "Land" }] }` (explicitly excluding dual-type lands such as Artifact Lands / Enchantment Lands / Creature Lands like Dryad Arbor or Urza's Saga!).
  - Hot path: add `BoardFeature::CantEnterFrom` bit in `managym/src/flow/statics/board_features.rs` and cache active `(ObjectId, ZoneSet, CardPredicate)` entries on `LayerBoard`. Ordinary boards pay one bitmask test (`!board.has_feature(BoardFeature::CantEnterFrom)`).
  - Enforcement (`managym/src/flow/proposed_event.rs`):
    - Check `self.cant_enter_battlefield_from(object, from, entry)` inside `current_zone_move` when `to == ZoneType::Battlefield`.
    - Because `current_zone_move` gates `proposed_event_is_legal` before replacements run, CR 614.17c holds automatically (e.g., `Containment Priest` cannot exile a creature blocked by `Weathered Runestone`).
    - Skip non-cards (tokens are never cards in graveyards/libraries).
    - Evaluate `predicate` against the card's **origin-zone front-face characteristics** (`PrintedCharacteristics` of the card in graveyard/library, CR 712.8a + ruling `f75197af2fe1`), NOT `battlefield_entry_face` — except when `entry.face == EntryFace::ModalBack` for a legal land play (wait: verify CR 712.11a vs `f75197af2fe1`: for effects putting a card onto the battlefield, `entry.face` is `Front` / `Transformed` / `FaceDown` / `Manifested` / `Cloaked`, so evaluating the front face handles TDFCs entering transformed AND Manifest/Cloak from library identically!). Specifically:
      - Manifesting/cloaking a nonland permanent card from library -> blocked, stays on top of library.
      - Manifesting/cloaking an instant, sorcery, or land card from library -> allowed, enters face down as 2/2.
      - Putting a land card (including Artifact Land / Creature Land) onto the battlefield from graveyard or library (`Field of Ruin`, `Rampant Growth`, `Crucible of Worlds`) -> allowed (`a8645af72e53`).
      - Returning a nonland permanent from exile or putting one from hand -> allowed (origin zone not in `{Graveyard, Library}`).
      - Also check in `can_play_land` so any future land-entry prohibition never offers an illegal land play.
- **Consumer projection:**
  - `ability_description/static_ability.rs`: human-readable description for `CantEnterBattlefieldFrom` (reaches `text_observation` and Academy).
  - `record_vocabulary.rs`: register `StaticAbility::CantEnterBattlefieldFrom` witness.
  - `mana/profile.rs`: match arm (no mana interaction).
  - `PolicyInput` (both `card_frames` layouts): emitted via `Walk` in card definitions; no fixed columns added.
- **Rust fixture scenarios:**
  - Reanimation (`Reanimate` / `Rise from the Grave` / `Unearth` activated ability) from graveyard: spell/ability resolves, creature/artifact/enchantment/planeswalker stays in graveyard; "if you do" (`Condition::Moved`) does not fire.
  - Library-to-battlefield (`Green Sun's Zenith`, `Chord of Calling`): card stays in library.
  - `Containment Priest` + `Weathered Runestone` (CR 614.17c): reanimated creature stays in graveyard, NOT exiled by Containment Priest.
  - Land entry from library (`Field of Ruin` / `Rampant Growth`) and playing a land from graveyard (`Crucible of Worlds`) STILL work (`a8645af72e53`).
  - Dual-type land (`Dryad Arbor` / Artifact Land) IS a land so it CAN still enter from library/graveyard.
  - Manifest / Cloak from library: nonland permanent card stays on top of library; instant/sorcery or land enters face down as 2/2.
  - DFC front-face check (`f75197af2fe1`): DFC with creature front face + land back face is blocked from entering from graveyard/library; DFC with land front face is allowed.
  - Entry from hand or exile (`Show and Tell`, flicker, `Temporary Lockdown` return) still works.
  - Removing `Weathered Runestone` immediately restores graveyard/library entry.

### 3. Zone-scoped cast prohibition (`Modification::CantCastFrom` unified into `CastProhibition`)

- **CR rule & noun:** CR 101.2 ("can't" beats "can"), CR 601.3 (player cannot begin to cast a prohibited spell).
- **Other engines:**
  - **Phase:** `crates/engine/src/game/casting.rs` (`StaticMode::CantCastFrom { who }`, `is_blocked_from_casting_from_zone`, unifying Grafdigger's Cage and Drannith Magistrate behind one zone-prohibition check).
  - **Forge:** `forge-gui/res/cardsfolder/w/weathered_runestone.txt` (`S:Mode$ CantBeCast | Origin$ Graveyard,Library`) + `StaticAbilityCantBeCast.java`.
  - **XMage:** `Mage.Sets/src/mage/cards/w/WeatheredRunestone.java` (`WeatheredRunestoneEffect2` on `CAST_SPELL` checking `zone == GRAVEYARD || zone == LIBRARY`) and `GrafdiggersCageTest.java` (`testFlashback`, `testFlashbackNonPermanent`).
- **Single owner & managym choice:**
  - Add `Modification::CantCastFrom { zones: ZoneSet, #[author(default)] #[serde(default, skip_serializing_if = "CardPredicate::is_empty")] spells: Box<CardPredicate> }` in `managym/state/src/effect.rs`.
  - Unify directly into `CastProhibition` (`managym/src/flow/statics.rs`): add `pub zones: ZoneSet` (empty = any zone) to `CastProhibition`, return `Option<(&CardPredicate, u8, ZoneSet)>` from `Modification::cast_prohibition()`, and check `prohibition.zones` in `CastChoices::prohibited_by` (`managym/src/flow/play.rs`) while `object` is still in its origin zone.
  - Keep `Modification::CastOnlyFromHand` untouched for 0.4.x backward compatibility (`iko.drannith_magistrate`).
  - Automatically covers every cast path: priority casts (`permitted_priority_casts`, `castable_mana_value`, `begin_cast`), resolution casts (`resolution_cast_candidates`), and `can_suspend` — with zero extra scans on ordinary boards (`cast_prohibitions.is_empty()`).
- **Consumer projection:**
  - `Observation` (`managym/src/agent/observation.rs`): append `"CantCastFrom"` to `CONTINUOUS_EFFECT_KINDS` and map in `ContinuousEffectData`.
  - `ability_description.rs`: human-readable wording for `CantCastFrom` (reaches `text_observation` and Academy).
  - `record_vocabulary.rs`: register `CantCastFrom` witness.
  - `PolicyInput` (both `card_frames` layouts): emitted via `Walk`; no fixed columns added.
- **Rust fixture scenarios:**
  - Flashback / Escape / Disturb spell in graveyard cannot be cast (never offered in legal actions; direct `Command` rejected), including non-permanent spells (`GrafdiggersCageTest::testFlashbackNonPermanent`).
  - Top-of-library spell cast permission (`Future Sight` / `Bolas's Citadel` / `Experimental Frenzy` / `Mystic Forge`) cannot cast spells from library.
  - Resolution cast from graveyard (`Effect::MayCast` from graveyard) is not offered.
  - Exiling from graveyard/library and casting from **exile** (Cascade / Discover / Madness / impulse draw / `2a6d9d35b8ce`) STILL works!
  - Playing a land from graveyard or library (`Crucible of Worlds` / `Courser of Kruphix`) is NOT casting a spell and STILL works (`a8645af72e53`).
  - Casting from hand works normally.

---

## Slices

### `slice-1-lands` — 12 composing mana-base lands

Zero engine changes; pure `managym/cards/data/*.json` + directed behavior tests + Oracle rulings witnesses.

| Key | Name | Set | Scryfall ID | Pattern / Notes |
|---|---|---|---|---|
| `khm.blightstep_pathway` | Blightstep Pathway // Searstep Pathway | `khm` | `0ce39a19-f51d-4a35-ae80-5b82eb15fcff` | MDFC land (`{B}` // `{R}`), matches `znr.brightclimb_pathway` |
| `znr.clearwater_pathway` | Clearwater Pathway // Murkwater Pathway | `znr` | `b4b99ebb-0d54-4fe5-a495-979aaa564aa8` | MDFC land (`{U}` // `{B}`) |
| `khm.darkbore_pathway` | Darkbore Pathway // Slitherbore Pathway | `khm` | `87a4e5fe-161f-42da-9ca2-67c8e8970e94` | MDFC land (`{B}` // `{G}`) |
| `khm.hengegate_pathway` | Hengegate Pathway // Mistgate Pathway | `khm` | `7ef37cb3-d803-47d7-8a01-9c803aa2eadc` | MDFC land (`{W}` // `{U}`) |
| `apc.caves_of_koilos` | Caves of Koilos | `apc` | `144dd08e-451e-4438-b572-7a138e1a15f3` | Pain land (`{C}`; `{W}`/`{B}` + 1 damage), matches `apc.battlefield_forge` |
| `apc.shivan_reef` | Shivan Reef | `apc` | `c3403143-2b4e-4408-b138-c856bbc1e9a5` | Pain land (`{C}`; `{U}`/`{R}` + 1 damage) |
| `ice.sulfurous_springs` | Sulfurous Springs | `ice` | `2fdeab50-b45f-412b-85a3-c6cf009ce567` | Pain land (`{C}`; `{B}`/`{R}` + 1 damage) |
| `ice.underground_river` | Underground River | `ice` | `92369d7e-5e5a-46f9-bb31-c57d62410283` | Pain land (`{C}`; `{U}`/`{B}` + 1 damage) |
| `m10.drowned_catacomb` | Drowned Catacomb | `m10` | `bdc6e950-38dd-46da-a1c3-58dc7495a9f9` | Check land: `EntersTappedUnless` Island or Swamp + `ChooseOne` `{U}`/`{B}` |
| `eld.castle_locthwain` | Castle Locthwain | `eld` | `195383c1-4723-40b0-ba53-298dfd8e30d0` | `EntersTappedUnless` Swamp; `{B}`; `{1}{B}{B}, {T}` draw 1 then lose life = hand size |
| `hou.ramunap_ruins` | Ramunap Ruins | `hou` | `af11d41a-0d29-45e9-9d27-a41282b9e292` | `Land — Desert`; `{C}`; `{T}, Pay 1 life: Add {R}`; `{2}{R}{R}, {T}, Sac a Desert`: 2 dmg to each opponent |
| `afr.hive_of_the_eye_tyrant` | Hive of the Eye Tyrant | `afr` | `9eb391dc-0378-4793-a5de-899b09792a4b` | Enters tapped if ≥2 other lands; `{B}`; `{3}{B}` animate 3/3 black Beholder w/ menace + attack GY exile trigger (matches `afr.den_of_the_bugbear`) |

- **Non-trivial external/rules scenarios to reproduce in tests:**
  - Pathways: play front face or modal back face from hand; direct put onto battlefield (`Effect::Move`) enters front face up; naming one face does not match the other face.
  - Pain lands: `{C}` deals 0 damage; colored mana ability deals 1 damage from colorless source off the stack during real spell payment (`talisman_pings_only_for_colored_mana` + colorless source check).
  - Drowned Catacomb: enters tapped with 0 Islands/Swamps; enters untapped with basic Island, basic Swamp, or nonbasic dual with Island/Swamp subtype (`Watery Grave` / `Blood Crypt`); simultaneous entry with a Swamp still enters tapped (`2edd0b0e4e8e`, `f95553637076`).
  - Castle Locthwain: enters tapped without Swamp, untapped with basic or nonbasic Swamp; activation draws first then loses life equal to post-draw hand size with no priority window between draw and life loss (`c9a6ef6ab8fe`), including 0-card hand -> draw 1 -> lose 1 life.
  - Ramunap Ruins: `{T}, Pay 1 life: Add {R}` pays real spell costs off the stack (and fails at 0 life); third ability can sacrifice itself or another Desert to deal 2 damage to each opponent (`8ce8907b098c`, `73016de18196`).
  - Hive of the Eye Tyrant: enters untapped with 0 or 1 other land, tapped with ≥2 other lands, ignoring simultaneous land entry (`d58178d57cb6`); animating on entry turn causes summoning sickness to prevent both attacking and `{T}: Add {B}` (`c192bd07cf2b`); activating animation twice grants two independent attack triggers (`5a282f9bf9bb`); menace requires ≥2 blockers; creature status/subtype/triggers expire at cleanup.
- **Test roots & focused commands:**
  - Roots: `a_c` (`afr`, `apc`), `d_g` (`eld`), `h_l` (`hou`, `ice`, `khm`), `m` (`m10`), `s_z` (`znr`), plus `catalog`.
  - Format + test:
    ```sh
    /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 bash -c 'cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog && cargo test -p managym-cards --test a_c afr::hive_of_the_eye_tyrant apc::caves_of_koilos apc::shivan_reef --test d_g eld::castle_locthwain --test h_l hou::ramunap_ruins ice::sulfurous_springs ice::underground_river khm::blightstep_pathway khm::darkbore_pathway khm::hengegate_pathway --test m m10::drowned_catacomb --test s_z znr::clearwater_pathway -- --test-threads 2'
    ```
- **Deleted symbols:** none.

### `slice-2-staples` — 6 composing Pioneer staples

Zero engine changes; pure `managym/cards/data/*.json` + directed behavior tests + Oracle rulings witnesses.

| Key | Name | Set | Scryfall ID | Pattern / Notes |
|---|---|---|---|---|
| `xln.field_of_ruin` | Field of Ruin | `xln` | `d72afb21-7bb0-4fd8-a529-ada92a654f61` | `{C}`; `{2}, {T}, Sac`: destroy target opponent nonbasic land + `ForPlayer(EachPlayer)` mandatory basic-land `SelectCards` -> `Move(Battlefield)` + `ShuffleLibrary` (`if_declined: ["ShuffleLibrary"]`) |
| `woe.hopeless_nightmare` | Hopeless Nightmare | `woe` | `2c2ee817-9ca9-4f09-bc71-7994c19a9470` | ETB each opponent discards 1 and loses 2 life; `Dies` (noncreature BF->GY) scry 2; `{2}{B}` sac self |
| `m11.leyline_of_sanctity` | Leyline of Sanctity | `m11` | `262de9ae-d641-4f0e-af6a-03ce0e1c91d3` | `StaticAbility::BeginOnBattlefield` + `StaticAbility::PlayerHas { who: You, modification: Hexproof }` |
| `war.parhelion_ii` | Parhelion II | `war` | `261ba80e-3aca-423e-a0b7-19c2d4b44dbf` | Legendary Artifact — Vehicle 5/5, flying/first strike/vigilance, `TapPower(4, Crew)`, attack trigger creates 2 `token.angel_4_4_w_flying_vigilance` with `attacking: true` (untapped!) |
| `sok.pithing_needle` | Pithing Needle | `sok` | `78eb9e1d-113e-45ff-8435-32ee42fa5631` | `AsEntersChoose { CardName }` + `StaticRestriction { ChosenName, CantActivateNonmanaAbilities, any_zone: true }` (matches `xln.sorcerous_spyglass` without hand look) |
| `dmu.temporary_lockdown` | Temporary Lockdown | `dmu` | `82b3088f-7b49-45e9-b447-129a597ceb75` | ETB `Move { what: Each(Battlefield, none_of: [Land], max_mana_value: 2), to: Exile, linked: UntilSourceLeaves }` |

- **Non-trivial external/rules scenarios to reproduce in tests:**
  - Field of Ruin (XMage `FieldOfRuin.java`, Forge `field_of_ruin.txt`, ruling `6fbd88abcf19`): cannot target basic land or own nonbasic land; when target becomes illegal before resolution, ability fizzles and NEITHER player searches or shuffles; when target is indestructible, target stays on battlefield and BOTH players still search and shuffle; failing to find still shuffles; APNAP search order.
  - Hopeless Nightmare (Forge `hopeless_nightmare.txt`, ruling `705188a27898`): opponent with empty hand still loses 2 life on ETB; self-sacrifice (and opponent enchantment destruction) triggers scry 2; exiling from battlefield does NOT trigger scry 2.
  - Leyline of Sanctity (Forge `leyline_of_sanctity.txt`, ruling `fd918095d73c`): opening-hand start on battlefield in turn order after mulligans; opponent's targeted burn/discard (`Thoughtseize` / `Lightning Bolt`) cannot target you; your own spells CAN still target you; non-targeting opponent effects (`Hopeless Nightmare` ETB) still affect you.
  - Parhelion II (XMage `ParhelionII.java`, Forge `parhelion_ii.txt`, rulings `f735956eea4d`, `bbb5f6bbabde`): Crew 4 taps creatures with total power ≥4; when attacking, creates two **untapped** 4/4 white Angels with flying and vigilance that are attacking (and can independently attack player or planeswalker); tokens do NOT trigger "whenever a creature attacks" abilities; Parhelion II does not tap when attacking due to vigilance.
  - Pithing Needle (XMage `PithingNeedle.java`, Forge `pithing_needle.txt`, rulings `6c8d3cfd7460`, `f49d86995b08`, `556b7b9f37fe`, `f709db8dfd4e`, `088320ffe374`): can name any legal card (even with no activated abilities), never a token-only name; blocks nonmana activated abilities in every zone (battlefield, loyalty, cycling in hand, graveyard activations) while allowing mana abilities (`Birds of Paradise`, pain lands, `Ramunap Ruins`'s mana abilities while blocking its Desert-sacrifice burn ability!), triggered abilities, and static abilities; leaving the battlefield immediately re-enables activations; naming one face of a Pathway/MDFC only affects that face.
  - Temporary Lockdown (XMage `TemporaryLockdown.java`, Forge `temporary_lockdown.txt`, rulings `a244a8fa7f2e`, `d5eee8352426`, `7ce8c551ecaf`, `1ca3450d0a03`, `9e37da7c474e`): exiles BOTH players' nonland permanents with MV ≤ 2 (including hexproof/ward permanents since untargeted) and leaves lands and MV ≥ 3 permanents; if Temporary Lockdown leaves before ETB resolves, nothing is exiled; counters vanish and tokens cease to exist (MV 0 non-copy tokens exiled, do not return); MV ≥ 3 Auras attached to exiled permanents go to graveyard and MV ≥ 3 Equipment unattaches; when Temporary Lockdown leaves, exiled non-token cards return simultaneously (one-shot, no stack trigger) and exiled Auras return attached to legal pre-existing permanents chosen by their owner without targeting (and cannot attach to permanents returning simultaneously).
- **Test roots & focused commands:**
  - Roots: `d_g` (`dmu`), `m` (`m11`), `s_z` (`sok`, `war`, `woe`, `xln`), plus `catalog`.
  - Format + test:
    ```sh
    /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 bash -c 'cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog && cargo test -p managym-cards --test d_g dmu::temporary_lockdown --test m m11::leyline_of_sanctity --test s_z sok::pithing_needle war::parhelion_ii woe::hopeless_nightmare xln::field_of_ruin -- --test-threads 2'
    ```
- **Deleted symbols:** none.

### `slice-3-search-prohibition` — `Modification::CantSearchLibrary` + `war.ashiok_dream_render`

Local rules primitive (Shared Mechanism 1) + 1 card (`war.ashiok_dream_render`, scryfall_id `f2df3258-c053-48a8-974f-d80899b2cd93`).

- **Engine files touched:**
  - `managym/state/src/effect.rs` (`SearchProhibition`, `Modification::CantSearchLibrary`)
  - `managym/src/flow/resolution.rs` (`library_search_prohibited`, `Effect::SelectObjects`, `can_choose`, `search_and_exile_named`), `managym/src/flow/decision.rs` (`SearchNamed` library skip when prohibited)
  - `managym/src/flow/statics/board_features.rs` (extend `SearchControl` feature check), `managym/src/flow/mana/profile.rs`
  - `managym/src/agent/observation.rs` (append `"CantSearchLibrary"`), `managym/src/agent/ability_description.rs`, `managym/src/agent/record_vocabulary.rs`
  - `managym/cards/data/war.json` + `managym/cards/tests/cards/war.rs` + `managym/tests/fixtures/oracle_rulings/war.jsonl`
- **Card & rules tests:**
  - All 5 Ashiok Oracle rulings (`2df1d819c33b`, `3b8432f56bd3`, `05bcec436e62`, `5d49266bde84`, `ce82f1d077a5`), including Ashiok `-1` targeting opponent (mills 4 then exiles all opponents' graveyards including those 4 with no priority window) and targeting self (mills 4, own graveyard stays, opponent's graveyard exiled).
  - Cross-card scenarios with `xln.field_of_ruin`, `con.path_to_exile`, `roe.evolving_wilds`, `cmr.opposition_agent`, `war.narset_parter_of_veils`.
  - Consumer projection checks: `Observation`, `PolicyInput` (both `card_frames` layouts), `text_observation`, `record_vocabulary`, `observability`, fork/replay/viewer-privacy invariance.
- **Test roots & focused commands:**
  - Roots: `s_z` (`war`), `catalog`, `observability`, plus `managym-engine --lib` (`record_vocabulary`, `effect_execution`, `policy_input`) and `rules_tests` (`oracle_rulings`).
  - Command:
    ```sh
    /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 bash -c 'cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog --test observability --test s_z war::ashiok_dream_render -- --test-threads 2 && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-engine --lib -E "test(record_vocabulary) | test(effect_execution) | test(policy_input)"'
    ```
- **Deleted symbols:** none.

### `slice-4-graveyard-library-lock` — `StaticAbility::CantEnterBattlefieldFrom` + `Modification::CantCastFrom` + `khm.weathered_runestone` + final handoff checks

Local rules primitives (Shared Mechanisms 2 & 3) + 1 card (`khm.weathered_runestone`, scryfall_id `0fc2478f-e624-46fb-85af-1254564cd4d2`) + full card-batch handoff checks.

- **Engine files touched:**
  - `managym/state/src/card.rs` (`StaticAbility::CantEnterBattlefieldFrom { zones: ZoneSet, predicate: CardPredicate }`)
  - `managym/state/src/effect.rs` (`Modification::CantCastFrom { zones: ZoneSet, spells: Box<CardPredicate> }`, `cast_prohibition()` returning `(&CardPredicate, u8, ZoneSet)`)
  - `managym/src/flow/statics.rs` + `managym/src/flow/statics/board_features.rs` (`BoardFeature::CantEnterFrom`, `LayerBoard` cache for `cant_enter_from`, `CastProhibition.zones`)
  - `managym/src/flow/proposed_event.rs` (`cant_enter_battlefield_from` in `current_zone_move`, checking origin-zone front-face characteristics before replacements)
  - `managym/src/flow/play.rs` (`CastChoices::prohibited_by` zone check, `can_play_land` alignment), `managym/src/flow/mana/profile.rs`
  - `managym/src/agent/observation.rs` (append `"CantCastFrom"`), `managym/src/agent/ability_description.rs` / `static_ability.rs`, `managym/src/agent/record_vocabulary.rs`
  - `managym/cards/data/khm.json` + `managym/cards/tests/cards/khm.rs` + `managym/tests/fixtures/oracle_rulings/khm.jsonl`
- **Card & rules tests:**
  - All 3 Weathered Runestone Oracle rulings (`a8645af72e53`, `2a6d9d35b8ce`, `f75197af2fe1`) plus all Shared Mechanism 2 & 3 scenarios (reanimation, library-to-BF, Unearth, `Containment Priest` CR 614.17c, Flashback/Escape/Disturb, top-of-library casting, Cascade/Discover exile cast allowed, `Crucible of Worlds` / `Field of Ruin` land entry allowed, dual-type land allowed, Manifest/Cloak from library, DFC front-face check, removal unlocks both).
  - Consumer projection checks: `Observation`, `PolicyInput` (both `card_frames` layouts), `text_observation`, `record_vocabulary`, `observability`, fork/replay/viewer-privacy invariance.
- **Test roots & focused commands:**
  - Roots: `h_l` (`khm`), `catalog`, `observability`, plus `managym-engine --lib`.
  - Command:
    ```sh
    /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 bash -c 'cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog --test observability --test h_l khm::weathered_runestone -- --test-threads 2'
    ```
- **Deleted symbols:** none.

#### Final-slice card-batch handoff checks (run on `slice-4-graveyard-library-lock`)

1. **Format, clippy, and native extension rebuild (under lock):**
   ```sh
   /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 bash -c 'cd managym && cargo fmt --all -- --check && cargo clippy --workspace --all-targets --all-features'
   /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 uv run python scripts/build_managym_extension.py
   ```
2. **Refresh printings & Scryfall fixture (using local bulk snapshot):**
   ```sh
   uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
   uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
   ```
3. **Rust handoff checks (under lock, bounded `< 5 min` each):**
   ```sh
   /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 bash -c 'cd managym && cargo test -p managym --test conformance_tests -- --test-threads 2'
   /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 bash -c 'cd managym && cargo test -p managym-cards --lib printings:: -- --test-threads 2 && cargo test -p managym-cards --test catalog --test observability -- --test-threads 2'
   /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 bash -c 'cd managym && cargo test -p managym --test rules_tests oracle_rulings -- --test-threads 2 && cargo test -p managym --test rules_tests mechanic_rulings -- --nocapture --test-threads 2 && cargo test -p managym --test rules_tests cr_citations -- --test-threads 2 && cargo test -p managym-engine --lib state_edit -- --test-threads 2'
   /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 bash -c 'cd managym && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-engine -p managym-cards --lib --test observability -E "test(record_vocabulary) | test(effect_execution) | test(observability::every_effect_variant_reaches_the_learning_tokens)"'
   ```
4. **Python & coverage/rulings/Q&A/vocabulary handoff checks:**
   ```sh
   uv run --extra dev python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q
   uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv
   uv run --no-project python scripts/rulings_census.py
   uv run --no-project python scripts/judge_qa_census.py check
   uv run --no-project python scripts/card_tests.py
   uv run --extra dev python -m pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q
   uv run --extra dev python -m pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q
   uv run python scripts/public_api.py check
   ```
   Note: `judge_qa_index.json` has 19 columns mentioning cards in this batch (`Field of Ruin`, `Hengegate Pathway`, `Hopeless Nightmare`, `Leyline of Sanctity`, `Parhelion II`, `Pithing Needle`, `Temporary Lockdown`, `Weathered Runestone`); resolve any newly in-scope Q&A rows reported by `judge_qa_census.py check` in `managym/tests/fixtures/judge_qa.jsonl`.
5. **Changed-card semantic conformance fuzzing (under lock):**
   ```sh
   base=$(git merge-base origin/main HEAD)
   cards=$(uv run --no-project python scripts/select_changed_cards.py "$base" HEAD)
   /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 cargo run --locked --manifest-path managym/Cargo.toml --bin semantic_conformance -- coverage --cards "$cards" --seed 24301 --max-commands 128 --report target/semantic-conformance/ability-coverage-changed.json --failure-dir target/semantic-conformance/changed-failures
   ```

---

## Authoritative rulings plan

All 20 cards' WotC rulings fetched from Scryfall (canonical hashes computed per `scripts/rulings_census.py`). Where an identical `ruling_hash` already exists in `managym/tests/fixtures/oracle_rulings/*.jsonl`, reuse its exact `summary` string and verified witness (or add a dedicated card witness where the card adds new behavior).

- **`war.ashiok_dream_render` (5 rulings — all new witnesses in `cards::war::*`):**
  - `2df1d819c33b` (tested): Opponent's spells/abilities can cause other players to search; Ashiok controller's spells/abilities can cause opponents to search.
  - `3b8432f56bd3` (tested): Optional opponent search ("you may search... then shuffle") cannot be chosen and does not shuffle.
  - `05bcec436e62` (tested): Mandatory opponent search ("search... then shuffle") does not search but still shuffles.
  - `5d49266bde84` (tested): Top-of-library look/reveal effects still work under Ashiok.
  - `ce82f1d077a5` (tested): `-1` targeting an opponent mills 4 and then exiles all opponents' graveyards (including those 4) with no action window between.
- **`khm.blightstep_pathway`, `znr.clearwater_pathway`, `khm.darkbore_pathway`, `khm.hengegate_pathway` (9 shared MDFC rulings each — reuse existing canonical dispositions from `znr.brightclimb_pathway` / `khm.birgi_god_of_storytelling`, plus dedicated Pathway tests in `khm.rs` / `znr.rs`):**
  - `dfd0e69739be` (`out-of-scope`: `informational note` — single/double triangle printing icon)
  - `0680c28c1745` (`out-of-scope`: `commander` — Commander color identity)
  - `0b47e5666330` (`out-of-scope`: `superseded by CR 712.3 and 712.11a`)
  - `e052b280c3c1`, `beeb8d6bd7d6`, `b88231c797ab`, `3ca798bf3d5b`, `a2b2e5000cb6`, `61a39d44bef2` (`tested`: existing CR 712 / Glasspool witnesses + per-card Pathway play/mana tests).
- **`eld.castle_locthwain` (3 rulings):**
  - `c9a6ef6ab8fe` (tested in `cards::eld::*`): No action between drawing a card and losing life equal to hand size.
  - `5055b1888336` (`out-of-scope`: applies to the ELD common cycle such as Mystic Sanctuary, not Castle Locthwain — verify existing ELD rare Castle disposition if any in `eld.jsonl` during implementation).
  - `e294c272207c` (`out-of-scope` or `tested` if matching existing ELD Castle disposition in `eld.jsonl`: common ELD lands have basic land types but aren't basic lands).
- **`apc.caves_of_koilos`, `apc.shivan_reef` (2 rulings each — reuse canonical summaries from `apc.battlefield_forge` + card tests in `cards::apc::*`):**
  - `da3c52345de5` (tested): Colorless land deals damage from a colorless source.
  - `9412b9338c78` (tested): 1 damage is part of the mana ability (off the stack, cannot be responded to).
- **`ice.sulfurous_springs`, `ice.underground_river` (0 WotC rulings):** Directed pain-land tests in `cards::ice::*`.
- **`m10.drowned_catacomb` (2 rulings — new witnesses in `cards::m10::*`):**
  - `2edd0b0e4e8e` (tested): Checks lands already on battlefield, not lands entering simultaneously.
  - `f95553637076` (tested): Checks Island/Swamp land types (including nonbasic duals), not card names.
- **`xln.field_of_ruin` (1 ruling — new witness in `cards::xln::*`):**
  - `6fbd88abcf19` (tested): Illegal target fizzles entire ability (no searches/shuffles); legal indestructible target still causes both players to search and shuffle.
- **`afr.hive_of_the_eye_tyrant` (3 rulings — new witnesses in `cards::afr::*`):**
  - `d58178d57cb6` (tested): Ignores lands entering simultaneously when counting ≥2 other lands.
  - `c192bd07cf2b` (tested): Summoning-sick animated Hive cannot attack or tap for `{B}`.
  - `5a282f9bf9bb` (tested): Multiple activations grant multiple independent attack exile triggers.
- **`woe.hopeless_nightmare` (1 ruling — new witness in `cards::woe::*`):**
  - `705188a27898` (tested): Opponent still loses 2 life on ETB even with empty hand.
- **`m11.leyline_of_sanctity` (1 ruling — reuse canonical summary from `m11.leyline_of_anticipation` + dedicated Leyline of Sanctity tests in `cards::m11::*`):**
  - `fd918095d73c` (tested): Opening hand is post-mulligan; starting player takes opening-hand actions first in any order, then opponent.
- **`war.parhelion_ii` (2 rulings — new witnesses in `cards::war::*`):**
  - `f735956eea4d` (tested): Controller chooses player or planeswalker independently for each attacking Angel token.
  - `bbb5f6bbabde` (tested): Attacking Angel tokens were never declared as attackers and do not fire "whenever a creature attacks" triggers.
- **`sok.pithing_needle` (5 rulings — new witnesses in `cards::sok::*`, reusing `088320ffe374` canonical summary):**
  - `6c8d3cfd7460` (tested): Blocks activated abilities (`[cost]: [effect]`), leaves triggered and static abilities working.
  - `f49d86995b08` (tested): Leaving the battlefield re-enables activated abilities of the named source.
  - `556b7b9f37fe` (tested): May name any legal card (even without activated abilities); cannot name a token-only name.
  - `f709db8dfd4e` (tested): Applies in every zone (hand cycling, graveyard activations, battlefield).
  - `088320ffe374` (tested): Leaves mana abilities of the named card activatable while blocking its nonmana activated abilities.
- **`hou.ramunap_ruins` (2 rulings — reuse canonical summaries from `hou.scavenger_grounds` / `hou.endless_sands` + dedicated tests in `cards::hou::*`):**
  - `8ce8907b098c` (tested): Can sacrifice itself to pay "Sacrifice a Desert".
  - `73016de18196` (tested): Desert subtype grants no intrinsic mana ability.
- **`dmu.temporary_lockdown` (6 rulings — 5 new witnesses in `cards::dmu::*`, 1 multiplayer out-of-scope):**
  - `a244a8fa7f2e` (tested): Single ETB ability creates two one-shot effects; return does not use the stack.
  - `d5eee8352426` (tested): Leaving before ETB resolves exiles nothing.
  - `7ce8c551ecaf` (tested): MV ≥ 3 Auras attached to exiled permanents go to graveyard; MV ≥ 3 Equipment unattaches; counters cease to exist.
  - `1ca3450d0a03` (tested): Exiled Auras return attached to legal pre-existing permanents chosen by owner without targeting, never to simultaneously returning permanents.
  - `9e37da7c474e` (tested): Exiled tokens (MV 0) cease to exist and do not return.
  - `650d989f041d` (`out-of-scope`: `multiplayer` — owner leaving a multiplayer game).
- **`khm.weathered_runestone` (3 rulings — all new witnesses in `cards::khm::*`):**
  - `a8645af72e53` (tested): Playing lands from graveyard and putting land cards onto battlefield from library/graveyard still work.
  - `2a6d9d35b8ce` (tested): Effects that exile a card from graveyard/library and cast it from exile still work.
  - `f75197af2fe1` (tested): Checks card's origin-zone front-face characteristics (DFC uses front face only).

---

## Stress shapes

Boards from this batch that can grow copies, triggers, or choices (for `card-perf`):

1. **Temporary Lockdown wide exile & simultaneous return:**
   - **Cards:** `Temporary Lockdown` + 20+ MV ≤ 2 nonland permanents (creatures, tokens, Auras, Equipment, ETB/LTB triggers) + instant-speed enchantment removal.
   - **Step:** Main phase (ETB batch exile, then immediate simultaneous LTB return + Aura host attachment choices + simultaneous ETB trigger placement).
   - **Growth axis:** `N` MV ≤ 2 permanents exiled/returned simultaneously (`exile_links` size, batch `ZoneMove` proposal/replacement scans, Aura re-attachment candidate offers, trigger queue size).
2. **Weathered Runestone zone-move & cast-prohibition gate under wide graveyards/libraries:**
   - **Cards:** `Weathered Runestone` + wide graveyard (20+ flashback/escape/reanimation targets) + top-of-library play permission + repeated graveyard/library `ZoneMove` batches (mass reanimation / mill / manifest loops).
   - **Step:** Main phase legal-action enumeration (`permitted_priority_casts` / `prohibited_by`) and batch `current_zone_move` checks.
   - **Growth axis:** Number of graveyard/library castable cards (`|cast_prohibitions| × |cast_candidates|`) and simultaneous `ZoneMove` events (`|cant_enter_from| × |zone_moves|`); verify zero overhead when `BoardFeature::CantEnterFrom` is unset and `cast_prohibitions` is empty.
3. **Pain lands + Ramunap Ruins mana-payment solver branching:**
   - **Cards:** 6–10 mixed pain lands (`Caves of Koilos`, `Shivan Reef`, `Sulfurous Springs`, `Underground River`) + `Ramunap Ruins` (colorless vs pay-1-life `{R}`) + `Castle Locthwain` + multi-pip hybrid/colored spells (`Ashiok, Dream Render` `{1}{U/B}{U/B}`).
   - **Step:** Main phase spell casting / mana payment enumeration (`bench_states` coupled mana solver).
   - **Growth axis:** Number of dual-mode damage/life-paying mana sources × colored pips (branching between painless `{C}` and painful colored outputs).
4. **Parhelion II multi-trigger / token-doubler combat expansion:**
   - **Cards:** `Parhelion II` + creatures to crew + token doubler (`Doubling Season` / `Mondrak`) + opponent planeswalkers.
   - **Step:** Declare attackers (crew `TapPower` subset choices + attack trigger creating `2^k` attacking Angel tokens, each requiring defender assignment across player + planeswalkers).
   - **Growth axis:** Number of crewing creatures (subset enumeration) and attacking tokens × legal defenders.
5. **Ashiok, Dream Render + repeated library search & mill/exile:**
   - **Cards:** `Ashiok, Dream Render` + multiple `Field of Ruin` / fetchlands / `Opposition Agent` + large libraries/graveyards.
   - **Step:** Main phase resolution of search effects and Ashiok `-1` graveyard exile batch.
   - **Growth axis:** Library/graveyard sizes (confirm muzzled searches skip candidate filtering and library inspection in `O(1)` without scanning the library).

## Pass log
- Pass 1 (slice-1-lands): 12 land defs appended (unformatted, unsorted) to `managym/cards/data/{khm,znr,apc,ice,m10,eld,hou,afr}.json` with tests in `tests/cards/*.rs` and `pathway_offers_both_faces` in `tests/support/cards.rs`. NOT yet built or run: `/tmp/manabot-local-native.lock` was held ~1h by other workspaces' cargo jobs (queue of 5), so no compile was possible. Next: run `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog` (sorts/formats data), then the slice-1 test command; fix failures (Hive attack test, Castle activate index, Ramunap ability indexes are guesses). Then slice-2. Rulings witnesses/printings still to do.
