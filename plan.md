# MOM 1 — MOM enchantments, artifacts, lands, battles and planeswalkers part 1 of 2 (19 cards)

Task: `4b1480` · Base commit: `3dc4f8fc0c` · Batch manifest: `.lf/scratch/batch.tsv`

## Scope and environment

- **Assigned cohort (19 Oracle IDs):** 0 already supported in `managym/cards/data/mom.json` (23 unrelated MOM cards exist) or `managym/cards/src/printings/`; 19 to author; 0 blocked on cross-engine refactors.
- **New supporting catalog entries:**
  - `token.knight_2_2_wu_vigilance` in `managym/cards/data/tokens.json` — 2/2 white and blue Knight creature token with vigilance (`tmom`, Scryfall id `88439bfc-8942-473b-9e4f-863017788476`), used by Invasion of Belenon and Invasion of New Phyrexia. Existing tokens cover all other needs (`token.soldier_1_1_w_lifelink`, `token.treasure`, `token.incubator`, `token.zombie_2_2_b`, `token.thopter_1_1_c_flying`).
  - `emblem.teferi_akosa_of_zhalfir` in `managym/cards/data/emblems.json` — `"Knights you control get +1/+0 and have ward {1}."` (`tmom`, label `"Emblem — Teferi Akosa of Zhalfir"`).
- **Build & test execution discipline:**
  - Host: this MacBook, `uv run` (or `uv run --no-sync` / `uv run --no-project` for pure-Python scripts), `sccache`.
  - Local Scryfall snapshot: `/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz`.
  - Wrap every foreground native build, measurement, test, and extension rebuild in `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3`, releasing the lock between commands. Keep every test execution under five minutes (`perl -e 'alarm 285; exec @ARGV' -- ...`). Bounded fixtures only; never induce artificial load.
  - Preserve `0.4.x` compatibility (omitted-by-default fields on existing AST variants, no changes to unrelated cards, receipts, Academy fixtures, conformance pins, or `.lf/wave/coverage/review.jsonl`), both `card_frames` policy layouts, exact legal offers, hidden information, replay digests, and Engine Budget / Stress States budgets.
- **Limited closure:** Not applicable to this PR — this is part 1 of 2 for MOM noncreatures, and MOM remains an open set. Collation, trophy corpus, and `CLOSED_LIMITED_SETS` promotion wait for the MOM closure PR.

## Shared mechanisms

### 1. Entering transformed (`TriggerCondition::EntersTheBattlefield { transformed_only }` + `GameEvent::CardMoved::entered_transformed`)

- **Unlocked card:** `mom.corruption_of_towashi` (`242c39b4-5ef0-469a-a852-738f79d93bd6`).
- **CR rule and noun:** CR 712.14 / CR 701.28 — *"enters transformed"* means a transforming double-faced permanent enters the battlefield with its back face up. Modal double-faced permanents entering back-face up (CR 712.12) and melded permanents (CR 712.13 / 712.14) do **not** enter transformed; turning face up/down is not transforming (CR 701.28a). Distinct from Huntmaster-style `TriggerCondition::Transforms { or_enters: true }` ("enters or transforms into [name]"), which fires on front-face entry too.
- **Precedents:**
  - **Phase:** `crates/engine/src/game/trigger_matchers.rs:5251–5265` (`TriggerMode::Transformed` matches `GameEvent::Transformed { object_id }`); no dedicated `EntersTransformed` trigger matcher precedent (entries track back face via entry state).
  - **Forge:** `forge-gui/res/cardsfolder/c/corruption_of_towashi.txt` uses two separate triggers sharing `ResolvedLimit$ 1`: `T:Mode$ Transformed` and `T:Mode$ ChangesZone | Destination$ Battlefield | ValidCard$ Permanent.Transformed+YouCtrl | Secondary$ True`.
  - **XMage:** `Mage.Sets/src/mage/cards/c/CorruptionOfTowashi.java:60–78` (`CorruptionOfTowashiTriggeredAbility`) checks `event.getType() == ENTERS_THE_BATTLEFIELD && ((EntersTheBattlefieldEvent) event).getTarget().isTransformed()` or `TRANSFORMED`, with `setDoOnlyOnceEachTurn(true)`. No dedicated XMage MOM test file.
- **Single owner:**
  - Event fact: `GameEvent::CardMoved::entered_transformed: bool` (`#[serde(skip)]`, zero wire/v16 impact) in `managym/src/flow/event.rs`, populated in `managym/src/flow/zones.rs` solely when `to == ZoneType::Battlefield && from != Some(ZoneType::Battlefield) && entry.face == EntryFace::Transformed` (already distinct from `EntryFace::ModalBack`, `EntryFace::Melded`, `EntryFace::FaceDown`).
  - Trigger AST: omitted-by-default `#[serde(default, skip_serializing_if = "std::ops::Not::not")] pub transformed_only: bool` on `TriggerCondition::EntersTheBattlefield` in `managym/state/src/ability.rs`.
  - Trigger matching: `managym/src/flow/triggers.rs` checks `(!*transformed_only || *entered_transformed)` in the `EntersTheBattlefield` arm (and batch ETB matching).
- **Managym choice:** Keep `or_enters` on `Transforms` untouched for "enters or transforms into X" cards, and add `transformed_only` to `EntersTheBattlefield` rather than inventing a duplicate `EntersTransformed` trigger variant or overloading `or_enters`. Corruption of Towashi composes `TriggerCondition::AnyOf([Transforms { subject: Matching(controlled_by: You) }, EntersTheBattlefield { subject: Matching(controlled_by: You), transformed_only: true }])` with existing `Effect::MayOnceEachTurn { effects: [DrawCards(1)] }` (which already suppresses further triggers once accepted per `triggers.rs:2097–2115`). Zero extra bytes in `Permanent` or hot-path state; `CardMoved` adds one skipped bool.
- **Consumer projection:**
  - `Observation` / `Experience` / `Academy`: unchanged wire schema (`entered_transformed` is `#[serde(skip)]`).
  - `PolicyInput` (both `card_frames` layouts): `transformed_only: false` is skipped in serialization so existing definitions/tokens are byte-identical; `transformed_only: true` emits its serde field token automatically via `Walk`. Add witness to `observability.rs` and `record_vocabulary.rs`.
  - `text_observation`: update `managym/src/agent/ability_description.rs` so `EntersTheBattlefield { transformed_only: true, .. }` describes `"enters transformed"`.
- **Rust fixture scenarios:**
  - Transforming a controlled TDFC (front→back and back→front, plus an Incubator token) triggers Corruption of Towashi.
  - A controlled TDFC entering transformed (e.g., defeated Siege cast transformed, or Daybound entering transformed at Night) triggers Corruption of Towashi.
  - An MDFC entering back-face up does **not** trigger; a melded permanent entering does **not** trigger; a face-down permanent turning face up (morph/manifest/disguise) does **not** trigger.
  - Declining the `MayOnceEachTurn` draw leaves the ability able to trigger again later the same turn; accepting it draws a card and stops further triggers for the rest of the turn (and makes any already-stacked occurrence unable to draw); resets on the next turn.
  - Opponent transforming or entering transformed does not trigger.

### 2. Layer-evaluated attachment & object controller/owner selectors (`LayerValueEnv::players` + `ValueNeeds`)

- **Unlocked card:** `mom.disturbing_conversion` (`adde6737-516c-4d6f-9363-388ad37d4114`).
- **CR rule and noun:** CR 613.1b (Layer 2 control-changing effects), CR 613.1g (Layer 7c P/T modification), CR 303.4 / 604.2 — *"its controller"* on an Aura's static ability continuously reads the current layered controller of the enchanted permanent.
- **Precedents:**
  - **Phase:** `crates/engine/src/game/layers.rs:1847` (enchanted recipient context) and `crates/engine/src/game/quantity.rs:2646` (`QuantityRef::GraveyardSize` read during layer evaluation).
  - **Forge:** `forge-gui/res/cardsfolder/d/disturbing_conversion.txt` uses `S:Mode$ Continuous | AffectedDefined$ Enchanted | AddPower$ -X` with `SVar:X:Count$ValidGraveyard Card.EnchantedControllerCtrl`.
  - **XMage:** `Mage.Sets/src/mage/cards/d/DisturbingConversion.java:71–101` uses a bespoke `DisturbingConversionValue` reading `sourcePermanentOrLKI.getAttachedTo() -> getControllerId() -> getPlayer().getGraveyard().size()`. No dedicated XMage MOM test file.
- **Single owner:** Existing `PlayerSelector::{AttachedController, EnchantedPlayer, ControllerOf, OwnerOf}` in `managym/state/src/ability.rs` and `LayerValueEnv::players` in `managym/src/flow/layers.rs`.
- **Managym choice:** No new AST variant! Fix the existing split where `PlayerSelector::AttachedController` / `EnchantedPlayer` declared `Needs::FRAME` instead of `Needs::SOURCE`, `ControllerOf(what)` / `OwnerOf(what)` added `Needs::FRAME` unconditionally instead of `what.needs()`, and `LayerValueEnv::players` passed `frame = None` to `Game::players_for_selector` (returning `None` for all four variants). In `LayerValueEnv::players`:
  - `AttachedController`: read `self.source -> attached host -> self.eval.controller(host)` (layered Layer 2 controller, falling back to `None` when unattached/phased out).
  - `EnchantedPlayer`: read `self.source -> attached player`.
  - `ControllerOf(what)` / `OwnerOf(what)`: iterate via `self.for_each_object(what, ...)` using `self.eval.controller(id)` for battlefield permanents and `game.source_controller`/`object_owner` otherwise, returning deduplicated seats in APNAP order.
  - Verify `FactMask::GRAVEYARD` (`compiler/facts.rs:348`) invalidates cached board characteristics whenever either graveyard changes, and that `Layer 2` control changes recompute Layer 7c `ModifyPt` via `self.eval.controller(host)`.
  - Disturbing Conversion composes `Modification::ModifyPt { power: Arithmetic(Sub, 0, Player { who: AttachedController, quantity: CardsInGraveyard }), toughness: 0 }` (or `ControllerOf(Affected)`).
- **Consumer projection:** Zero new AST variants, columns, tokens, or wire fields; `Observation` card rows, `PolicyInput` (both layouts), `text_observation`, and `Academy` already project layered power/toughness and `PlayerSelector::AttachedController` + `CardsInGraveyard` (`ability_description.rs:3029, 3999`).
- **Rust fixture scenarios:**
  - Enchanting opponent's creature shrinks its power by **opponent's** graveyard size (not Aura controller's graveyard size), immediately reflecting the ETB mill-2.
  - Adding/removing cards from enchanted creature's controller's graveyard updates power dynamically (ruling `6ea1a36de448`); changing the Aura controller's graveyard does not.
  - Gaining control of the enchanted creature (Layer 2 control-changing effect) immediately switches X to the new controller's graveyard size (CR 613.1b → 613.1g).
  - `LayerValueEnv` read-availability contract test in `layers.rs` covers `AttachedController`, `ControllerOf(Affected)`, and `OwnerOf(Affected)`.

### 3. Creature-type sharing with triggering object (`SourceRelation::SharesCreatureTypeWithTriggering`)

- **Unlocked card:** `mom.invasion_of_new_capenna` / Holy Frazzle-Cannon (`530dc119-e266-4525-abe9-7fab599e9de2`).
- **CR rule and noun:** CR 205.3m (creature types; typeless creatures share no creature type even with Changeling), CR 608.2h (use LKI if the triggering permanent left the battlefield before resolution).
- **Precedents:**
  - **Phase:** `crates/engine/src/game/filter.rs:424` (`FilterProp::SharesCreatureTypeWithCommander`, no general triggering variant yet) and `crates/engine/src/game/quantity.rs:3609` (CR 205.3m creature-type sharing).
  - **Forge:** `forge-gui/res/cardsfolder/i/invasion_of_new_capenna_holy_frazzle_cannon.txt` (`ValidCards$ Creature.TriggeredAttacker,Creature.YouCtrl+sharesCreatureTypeWith TriggeredAttackerLKICopy`) and `forge-game/src/main/java/forge/game/card/Card.java:6065` (`sharesCreatureTypeWith`).
  - **XMage:** `Mage.Sets/src/mage/cards/i/InvasionOfNewCapenna.java:96–101` custom effect calling `permanent.shareCreatureTypes(game, creature)` with LKI lookup. No dedicated XMage MOM test file.
- **Single owner:** `SourceRelation::SharesCreatureTypeWithTriggering` in `managym/state/src/predicate.rs` + `PredicateSource::triggering_creature_types: Option<&'a CreatureTypes>`, reusing `CreatureTypes::shares` (already implemented for `Except::SelectedAndKin` in `managym/src/flow/resolution.rs:9102`).
- **Managym choice:** Append `SharesCreatureTypeWithTriggering` to `SourceRelation` (1-byte `Copy` enum; `CardPredicate` remains 64 bytes with zero heap allocation on hot paths). Populate `PredicateSource.triggering_creature_types` when building a `PredicateSource` from `Asker::Frame(frame)` (reading the triggering permanent's layered `CreatureTypes` if live, or its `departed_permanent_lki` `CreatureTypes` if departed, CR 608.2h; `None` outside a trigger frame). `CardPredicate` matches iff `source.triggering_creature_types.is_some_and(|t| target.creature_types().shares(t))`. Holy Frazzle-Cannon's attack trigger composes as a single simultaneous `Effect::PutCounters` over `ObjectSelector::Union([ObjectSelector::Triggering, ObjectSelector::Each(Battlefield, controlled_by: You, Creature, except: Triggering, source: SharesCreatureTypeWithTriggering)])`.
- **Consumer projection:**
  - `PolicyInput` (both layouts): `SourceRelation` serializes via `WirePredicate` (`Walk`); appending a variant keeps all existing token indices unchanged. Add witness to `observability.rs` and `record_vocabulary.rs`.
  - `text_observation`: add arm in `managym/src/agent/ability_description.rs` (`"that shares a creature type with the triggering creature"`).
  - `Observation` / `Academy`: no new state fields (counters project via existing `CounterKind::PlusOnePlusOne`).
- **Rust fixture scenarios:**
  - Equipped Human Soldier attacks alongside another Human, a Soldier, a Human Soldier (gets only **one** +1/+1 counter, ruling `259e95e8f4be`), a Goblin (gets none), and an opponent's Human (gets none).
  - Changeling shares a creature type with any creature that has a creature type; a typeless creature (e.g., animated non-creature artifact with no creature subtypes) gets a counter itself as `Triggering` but shares no creature type with any other creature (including Changeling).
  - Equipped creature removed before the attack trigger resolves: LKI creature types still buff matching controlled creatures (CR 608.2h).

### 4. Generalized `SelectObjects` `OutsideGame` + zone unions (`resolution.rs`, `view.rs`, `selection_sampling.rs`)

- **Unlocked card:** `mom.invasion_of_arcavios` (`9794e31f-e73d-4aa0-a421-dc496080c987`).
- **CR rule and noun:** CR 400.11 (outside the game / sideboard), CR 701.19 (search; conditional shuffle *"If you search your library this way, shuffle"*), CR 724.4 (a player controlling another player cannot look at or choose cards from outside the game).
- **Precedents:**
  - **Phase:** `crates/engine/src/game/triggers.rs:8061` has outside-game lookup, no multi-zone `library, graveyard, and/or outside the game` search precedent.
  - **Forge:** `forge-gui/res/cardsfolder/i/invasion_of_arcavios_invocation_of_the_founders.txt` + `forge-game/src/main/java/forge/game/ability/effects/ChangeZoneEffect.java:155–164` (`Origin$ Library | OriginAlternative$ Graveyard,Sideboard | ShuffleNonMandatory$ True`).
  - **XMage:** `Mage.Sets/src/mage/cards/i/InvasionOfArcavios.java` custom `InvasionOfArcaviosEffect` chaining `WishEffect` and `SearchLibraryGraveyardPutInHandEffect`. No dedicated XMage MOM test file.
- **Single owner:** `Effect::SelectObjects` (`managym/src/flow/resolution.rs:5339–5565`), `Game::selection_zones` (`resolution.rs:3669`), `View::inspects_zone` / `hides_search_picks` (`view.rs:473–510`), and `rebind_decision_selection` (`selection_sampling.rs:1290–1370`).
- **Managym choice:** Generalize the existing `Union([Zone(Library), OutsideGame])` path (`tmt.turtles_forever`) rather than adding a new decision kind or duplicating search code:
  1. Replace `searches_both` (`OutsideGame && Library`) with `includes_outside` (`Union` containing `OutsideGame`) and `searches_library` (any union member is `Zone(Library)` or `ZoneOf { zone: Library, .. }`). Emit `GameEvent::LibrarySearched` **only** when `searches_library` is true (never for `Union([Graveyard, OutsideGame])`).
  2. Under `controlled_search` (CR 724.4: another player controls the searching player), strip **only** `OutsideGame` from the union members rather than replacing the whole union with `&library` (preserving `Graveyard` alongside `Library`, or `Graveyard` alone).
  3. Let `selection_zones` collect all in-game zones from a `Union` even when `OutsideGame` is also present (so `from: Some(SelectionDomain)` is populated for `Union([Library, Graveyard, OutsideGame])` and `Union([Graveyard, OutsideGame])`), and in `selection_sampling.rs` `rebind_decision_selection`, when `origin == SelectionOrigin::OutsideGame` and `from == Some(domain)`, preserve rebound outside-game objects in `pool` and `candidates` alongside recomputed in-game `domain` objects!
  4. Apply `cards_only` to in-game zone members of the union.
  5. Compose Invasion of Arcavios's ETB as `ChooseOne`:
     - Branch 0 (do **not** search library — no library inspection, no shuffle): `SelectCards` from `Union([Zone(Graveyard), OutsideGame])`, `predicate: Instant or Sorcery`, `min: 0, max: 1`, `effects: [Reveal, Move to Hand]`.
     - Branch 1 (search library — library inspected, mandatory shuffle): `SelectCards` from `Union([Zone(Library), Zone(Graveyard), OutsideGame])`, `predicate: Instant or Sorcery`, `min: 0, max: 1`, `effects: [Reveal, Move to Hand, ShuffleLibrary]`, `if_declined: [ShuffleLibrary]`.
  - This satisfies ruling `c275507cb2cb` exactly: searching your library opens one unified selection across library + graveyard + sideboard without forcing an up-front zone commitment, while Branch 0 lets you skip searching/shuffling your library (even to pick nothing and keep a scried top card) and still choose freely between graveyard and sideboard.
- **Deleted / simplified code:** Replace the narrow `searches_both` special case in `resolution.rs:5343–5354` with `includes_outside` + `searches_library`, and tighten `observation.rs:5155` so `from: Some(domain)` handles in-game library visibility uniformly through `view.inspects_zone`.
- **Consumer projection:**
  - `Observation`: chooser sees library cards (via `from: Some(domain)`) + graveyard + eligible sideboard cards; waiting opponent sees **none** of chooser's library or sideboard cards until the chosen card is revealed.
  - `PolicyInput` (both `card_frames` layouts): `policy_input/objects.rs:400–415` already projects `SelectionOrigin::OutsideGame` with `zone_of(object)` (keeping Library/Graveyard zones for in-game offers and `None` for outside-game offers); verify both layouts and waiting-seat privacy.
  - `text_observation` & `Academy`: existing `DecisionContext` (`outside_game` / `select_cards`) and `SelectCard` actions work unchanged; verify rendered action labels and privacy.
  - `known_decklist` & `possible_worlds` sampling: test waiting-seat resampling while chooser is mid-search (library cards resample, outside-game/graveyard offers stay valid, fork & replay digests match).
- **Rust fixture scenarios:**
  - Branch 0 picks from graveyard without shuffling (pinned library top order preserved) or picks from sideboard without shuffling, or declines without shuffling.
  - Branch 1 searches library, sees library + graveyard + sideboard together, and may pick from library, graveyard, sideboard, or decline — shuffling the library in every case (ruling `c275507cb2cb`).
  - Controlled player (CR 724.4) cannot see or choose outside-game cards in either branch, while still able to choose from graveyard (and library in Branch 1).
  - Waiting-seat visibility check (`Observation`, `PolicyInput` both layouts, `DecisionContext`, `recent_events`), possible-worlds resampling, and fork/replay parity during the suspended search.
  - Regression check on `tmt.turtles_forever` (`--test s_z tmt::turtles_forever`).

## Slices

### `slice-1` — Composing MOM enchantments, artifacts, planeswalker & Sieges (15 cards + 1 token + 1 emblem)

**Catalog additions:**
- `managym/cards/data/tokens.json`: `token.knight_2_2_wu_vigilance` (`88439bfc-8942-473b-9e4f-863017788476`, 2/2 W/U Knight with vigilance).
- `managym/cards/data/emblems.json`: `emblem.teferi_akosa_of_zhalfir` (`Knights you control get +1/+0 and have ward {1}.`).
- `managym/cards/data/mom.json` (15 cards, sorted by `key`):
  1. `mom.archangel_elspeth` (`0b2481d6-97a0-4f92-b7e5-3451863fd7fb`) — `+1` `token.soldier_1_1_w_lifelink`; `−2` 2 `+1/+1` counters + indefinite `AddSubtypes(["Angel"])` + indefinite `AddKeywords([Flying])`; `−6` return all nonland permanent cards with `mana_value <= 3` from your graveyard to battlefield.
     - *Scenarios (incl. Forge/XMage & rulings):* `+1` creates 1/1 lifelink Soldier; `−2` persists across turns until permanent leaves battlefield (`ab4985bef841`), and if target stops being a creature (e.g., crewed Vehicle ending turn) it loses Angel until creature again while keeping flying (`f488669c3895`); `−6` returns nonland permanents with MV ≤ 3 including `{X}` permanent cards where X=0 (`552d4438641c`), excluding lands, instants/sorceries, and MV ≥ 4 permanents.
  2. `mom.astral_wingspan` (`a054b6ed-f6ca-4436-a433-89771ffdd2d6`) — `Convoke`, Enchant creature, ETB draw 1, static `+2/+2` + `flying`.
     - *Scenarios:* Convoke cast with summoning-sick/multicolored creatures pays `{U}`/`{1}`; ETB draws 1; grants `+2/+2` and flying; creature tapped for mana cannot also convoke.
  3. `mom.beamtown_beatstick` (`035e33ab-adfe-4831-bdbc-52f4ddc7ffe8`) — Equipment `{R}`, Equip `{2}`, static `+1/+0` + `menace`, `AnyOf` combat damage to player or battle (`mom.deeproot_wayfinder` pattern) → `token.treasure`.
     - *Scenarios:* Menace requires ≥2 blockers; combat damage to opponent creates Treasure; combat damage to a Siege battle creates Treasure; noncombat damage or combat damage to a planeswalker/creature does not.
  4. `mom.bladed_battle_fan` (`c4614b6c-5e77-465f-996f-504121ea8eff`) — `Flash`, Equipment `{1}{B}`, Equip `{1}`, ETB target creature you control: attach + indestructible until EOT, static `+1/+0`.
     - *Scenarios:* Flash cast in response to removal attaches and grants indestructible; creature keeps indestructible until EOT even if Battle-Fan is destroyed or re-equipped to another creature (`ba53af37f68f`); +1/+0 moves when re-equipped.
  5. `mom.blighted_burgeoning` (`5e10fd35-9768-48e4-8cdb-95224ad33b9b`) — Enchant land, ETB `Incubate(2)`, `triggered_mana_abilities: [{"enchanted": true, "output": "AnyColor"}]` (`mkm.buried_in_the_garden` pattern).
     - *Scenarios:* ETB creates Incubator with 2 `+1/+1` counters that transforms for `{2}` into 2/2 Phyrexian artifact creature; tapping enchanted land for mana adds 1 additional mana of any color for the land's controller (usable in mana payment solver; enchant opponent's land gives opponent the extra mana).
  6. `mom.city_on_fire` (`41eec4e8-92d3-4f98-9346-3a3e3cc602ce`) — `Convoke`, `ModifyDamage` `Triple` for sources you control to any permanent or player (`m21.fiery_emancipation` pattern).
     - *Scenarios:* Convoke reduces cost; triples combat and noncombat damage to players, creatures, planeswalkers, and battles; opponent's sources are not tripled; two Cities on Fire multiply by 9 (`f8765f836bd4`); trample assigns unmodified lethal first then triples both portions (`d4d6bc714ebc`); divided damage divides unmodified then triples (`1eb31e4d3927`).
  7. `mom.crystal_carapace` (`06a6130f-f27b-4db0-915d-decd9a7d3c15`) — Enchant creature, static `+3/+3` + `GrantStatic(Ward(Mana("{2}")))`, `Cycling {2}`.
     - *Scenarios:* Grants `+3/+3` and Ward `{2}` (opposing spell countered unless `{2}` paid); Cycling `{2}` discards and draws 1.
  8. `mom.failed_conversion` (`e0930791-72b0-4d8b-b242-7b4094fed14e`) — Enchant creature, static `-4/-4`, `Dies(Attached)` → `Surveil(2)`.
     - *Scenarios:* Kills 4-toughness creature via SBA and triggers Surveil 2; can keep all, bin all, or split (`adf16346ac10`); exiling enchanted creature does not trigger.
  9. `mom.flywheel_racer` (`0399b932-2a59-471c-828e-2b16614e0dae`) — Vehicle 3/2, `vigilance`, `{T}: Add one mana of any color` with `restrictions.condition: SourceMatches(Creature)`, `Crew 1`.
     - *Scenarios:* Cannot tap for mana while uncrewed (neither directly nor via payment solver); once crewed, taps for any color (and obeys summoning sickness while it is a creature!); attacks without tapping via vigilance and can still tap for mana post-combat.
  10. `mom.gift_of_compleation` (`c00a13cc-3c2b-473f-801c-3cfcca642ac0`) — ETB `Incubate(3)`, `Dies(Matching(controlled_by: You, subtype: Phyrexian))` → `Surveil(1)`.
      - *Scenarios:* ETB creates Incubator with 3 `+1/+1` counters; transformed Incubator dying triggers Surveil 1; untransformed Incubator (subtype Incubator, not Phyrexian) or opponent's Phyrexian dying does not trigger.
  11. `mom.invasion_of_belenon` (`e462e78d-2d26-4a2d-8d8f-5f31abe5c924`) — Battle — Siege (Def 5), ETB `token.knight_2_2_wu_vigilance`; Back `Belenon War Anthem` (White Enchantment): creatures you control get `+1/+1`.
      - *Scenarios:* ETB creates 2/2 W/U vigilance Knight; defeating Siege exiles and casts Belenon War Anthem free; anthem buffs your creatures `+1/+1` and not opponent's.
  12. `mom.invasion_of_innistrad` (`a3c1af66-63c8-41ec-a401-a3da1131dc67`) — `Flash`, Battle — Siege (Def 5), ETB target creature an opponent controls gets `-13/-13` until EOT; Back `Deluge of the Dead` (Black Enchantment): ETB two `token.zombie_2_2_b`; `{2}{B}` exile target card from a graveyard, if `TargetCardExiled(Creature)` (`cmd.scavenging_ooze` pattern) create `token.zombie_2_2_b`.
      - *Scenarios:* Flash cast during opponent's combat kills creature via `-13/-13`; defeating casts Deluge of the Dead which makes two 2/2 Zombies; `{2}{B}` exiling creature card makes a Zombie while exiling noncreature card does not.
  13. `mom.invasion_of_kaladesh` (`bc6f4f73-e10c-44ae-926d-9e5f6ddc14be`) — Battle — Siege (Def 4), ETB `token.thopter_1_1_c_flying`; Back `Aetherwing, Golden-Scale Flagship` (U/R Legendary Artifact — Vehicle `*/4`): `flying`, CDA `SetBasePt { power: Objects(Each(Battlefield, controlled_by: You, Artifact)) }` (`dft.lumbering_worldwagon` pattern), `Crew 1`.
      - *Scenarios:* ETB creates 1/1 flying Thopter; defeating casts Aetherwing; Aetherwing counts itself as an artifact (`f8bfa1d7e28e`) and updates dynamically as artifacts enter/leave; Crew 1 animates it as `N/4` flying artifact creature.
  14. `mom.invasion_of_kaldheim` (`66914a34-59b3-48a0-9305-ebd956d34f02`) — Battle — Siege (Def 4), ETB `Move(Zone(Hand), Exile)` → `DrawCards(Objects(Moved))` + `GrantPlay(Moved, ThroughYourNextTurn, play_lands: true)`; Back `Pyre of the World Tree` (Red Enchantment): `DiscardMatching(Land)`: deal 2 to any target; `Discards(You, Object, Land)` → exile top of library + `GrantPlay(Moved, ThisTurn, play_lands: true)`.
      - *Scenarios:* Exiles entire hand (0 cards draws 0), draws equal count, lets you play exiled lands (respecting land-play limit, `42a81f3af350`) and spells (paying costs & obeying timing, `c365a4d99959`) through end of your next turn even after Invasion leaves battlefield (`26769ec97ae5`), unplayed cards remain exiled (`315a99ff6355`); Pyre triggers on **any** land discard including cycling/spell discard (`1657fa2b7b39`) and cleanup-step hand-size discard, granting priority in cleanup (`9d65e61f3f28`); activated ability discards land to deal 2 to creature/player/planeswalker/battle and triggers Pyre itself.
  15. `mom.invasion_of_new_phyrexia` (`480ea052-87d7-4fea-ac97-b6121b78f863`) — `{X}{W}{U}` Battle — Siege (Def 6), ETB create `X` `token.knight_2_2_wu_vigilance`; Back `Teferi Akosa of Zhalfir` (W/U Legendary Planeswalker — Teferi, Loyalty 4): `+1` draw 2 + `OptionalPayment(DiscardMatching(Creature), if_declined: Discard(2))` (`vow.thirst_for_discovery` pattern); `−2` `CreateEmblem(emblem.teferi_akosa_of_zhalfir)`; `−3` `SelectCards(Each(Battlefield, controlled_by: You, Creature, untapped: true), min: 0, max: 2147483647, effects: [Tap(Selected), WhenYouDo(x: Objects(Selected), [TargetClause(Battlefield, Opponent, nonland, max_mana_value: X) -> ShuffleIntoLibrary(TargetOwner, Target)])], if_declined: [WhenYouDo(x: 0, [...])])`.
      - *Scenarios:* Casting with X=0 makes 0 Knights, X=3 makes 3 2/2 W/U vigilance Knights; `+1` allows discarding 1 creature OR discarding 2 cards (including declining to discard a creature in hand to discard 2 other cards); `−2` emblem buffs Knights `+1/+0` and grants `Ward {1}` permanently even after Teferi dies; `−3` chooses no target on activation, taps 0 (even with 0 creatures!) to trigger reflexive ability with X=0 targeting a MV 0 nonland permanent (`98d4eca11f47`), or taps K creatures to shuffle an opponent's nonland permanent with MV ≤ K into its **owner's** library (even if opponent stole your permanent!), rejecting MV > K and lands.

**Test roots & focused commands (locked):**
```bash
/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 \
  perl -e 'alarm 285; exec @ARGV' -- sh -c 'cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog'
/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 \
  perl -e 'alarm 285; exec @ARGV' -- sh -c 'cd managym && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-cards --test m -E "test(mom::)"'
```

---

### `slice-2` — `enters_transformed` trigger + Corruption of Towashi (1 card)

- **Engine edits:**
  - `managym/state/src/ability.rs`: add omitted-by-default `transformed_only: bool` on `TriggerCondition::EntersTheBattlefield`.
  - `managym/src/flow/event.rs` & `managym/src/flow/zones.rs`: add `#[serde(skip)] entered_transformed: bool` on `GameEvent::CardMoved`, true iff `to == Battlefield && from != Some(Battlefield) && entry.face == EntryFace::Transformed`.
  - `managym/src/flow/triggers.rs`: honor `transformed_only` in `EntersTheBattlefield` single and batch matching.
  - `managym/src/agent/ability_description.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/cards/tests/cards/observability.rs`: projection & exhaustive witness.
- **Card addition:** `mom.corruption_of_towashi` (`242c39b4-5ef0-469a-a852-738f79d93bd6`).
- **Tests:** All scenarios in Shared Mechanism #1 (`cards::mom::corruption_of_towashi_*` covering rulings `03ef270cd21e`, `5ae5f3720a96`, `c262e66023ca`, `fb99aa1f606a`, plus `observability`).

**Test roots & focused commands (locked):**
```bash
/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 \
  perl -e 'alarm 285; exec @ARGV' -- sh -c 'cd managym && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-cards --test m --test catalog --test observability -E "test(mom::corruption_of_towashi) | binary(catalog) | binary(observability)"'
```

---

### `slice-3` — Layer-evaluated attachment/object controller selectors + Disturbing Conversion (1 card)

- **Engine edits:**
  - `managym/state/src/ability.rs`: update `PlayerSelector::needs` so `AttachedController` / `EnchantedPlayer` require `Needs::SOURCE` (not `Needs::FRAME`) and `ControllerOf(what)` / `OwnerOf(what)` require `what.needs()` (not `Needs::FRAME`).
  - `managym/src/flow/layers.rs`: resolve `AttachedController`, `EnchantedPlayer`, `ControllerOf(what)`, and `OwnerOf(what)` in `LayerValueEnv::players` using layered `self.eval.controller(id)` (Layer 2 before Layer 7c); verify graveyard-revision invalidation when `FactMask::GRAVEYARD` is present; add unit test in `layers.rs`.
- **Card addition:** `mom.disturbing_conversion` (`adde6737-516c-4d6f-9363-388ad37d4114`).
- **Tests:** All scenarios in Shared Mechanism #2 (`cards::mom::disturbing_conversion_*` covering ruling `6ea1a36de448` + Layer 2 control change + both graveyards + Flash).

**Test roots & focused commands (locked):**
```bash
/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 \
  perl -e 'alarm 285; exec @ARGV' -- sh -c 'cd managym && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-engine --lib -E "test(layers::)" && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-cards --test m -E "test(mom::disturbing_conversion)"'
```

---

### `slice-4` — `SourceRelation::SharesCreatureTypeWithTriggering` + Invasion of New Capenna // Holy Frazzle-Cannon (1 card)

- **Engine edits:**
  - `managym/state/src/predicate.rs` & `managym/state/src/predicate/wire.rs`: append `SourceRelation::SharesCreatureTypeWithTriggering` and `PredicateSource::triggering_creature_types: Option<&'a CreatureTypes>`, matching via `CreatureTypes::shares`.
  - `managym/src/flow/statics.rs` & `managym/src/flow/resolution.rs`: populate `triggering_creature_types` from `Asker::Frame(frame)` using live layered characteristics or `departed_permanent_lki` (CR 608.2h).
  - `managym/src/agent/ability_description.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/cards/tests/cards/observability.rs`: projection & exhaustive witness.
- **Card addition:** `mom.invasion_of_new_capenna` (`530dc119-e266-4525-abe9-7fab599e9de2`).
- **Tests:** Front ETB reflexive trigger (`ef813a3f122e` — no target on stack until sacrifice paid, declining skips exile, opponent can respond to reflexive trigger); back Holy Frazzle-Cannon attack trigger covering all Shared Mechanism #3 scenarios (`259e95e8f4be`, Changeling, typeless attacker, LKI after attacker leaves, Equip `{1}`).

**Test roots & focused commands (locked):**
```bash
/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 \
  perl -e 'alarm 285; exec @ARGV' -- sh -c 'cd managym && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-cards --test m --test observability -E "test(mom::invasion_of_new_capenna) | binary(observability)"'
```

---

### `slice-5` — Generalized `SelectObjects` `OutsideGame` + zone unions + Invasion of Arcavios // Invocation of the Founders + handoff checks (1 card)

- **Engine edits:**
  - `managym/src/flow/resolution.rs`: generalize `searches_both` → `includes_outside` + `searches_library`; emit `LibrarySearched` only when `searches_library`; strip only `OutsideGame` under `controlled_search` (CR 724.4); let `selection_zones` collect in-game zones alongside `OutsideGame` so `from: Some(SelectionDomain)` is populated; apply `cards_only` to in-game zone members.
  - `managym/src/flow/selection_sampling.rs`: in `rebind_decision_selection`, preserve rebound outside-game objects in `pool` and `candidates` when recomputing `from: Some(domain)` for `origin == SelectionOrigin::OutsideGame`.
  - `managym/src/agent/observation.rs`: remove/tighten the now-redundant `from: None` library fallback where `from: Some(domain)` handles library visibility through `view.inspects_zone`.
- **Deleted / simplified symbols:** `searches_both` local branch in `managym/src/flow/resolution.rs:5343`.
- **Card addition:** `mom.invasion_of_arcavios` (`9794e31f-e73d-4aa0-a421-dc496080c987`).
- **Tests:** All Shared Mechanism #4 scenarios (`c275507cb2cb`, no-shuffle Branch 0, unified-search + shuffle Branch 1, CR 724.4 control privacy, waiting-seat privacy across `Observation` / both `PolicyInput` layouts / `DecisionContext`, possible-worlds resampling, fork & replay parity), Invocation of the Founders copying instant/sorcery cast from hand (and NOT from exile/graveyard/flashback, `May` decline, `MayChooseNew` targets, copies X/modes/division, copy is not cast), plus `tmt::turtles_forever` regression.
- **Final slice handoff checks** (run after all 5 slices are complete; see `docs/development.md#card-batch-handoff-checks` and `## Handoff checklist` below):
  - Rebuild native extension (locked), refresh printings & Scryfall fixture with local snapshot `/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz`.
  - Author all 141 Oracle rulings in `managym/tests/fixtures/oracle_rulings/mom.jsonl` and 6 zero-ruling keys in `managym/tests/fixtures/oracle_rulings/mom.none.txt`.
  - Run all Rust & Python card-batch handoff checks, including both `card_frames` layouts, `coverage.py report --batch .lf/scratch/batch.tsv`, `rulings_census.py --set mom`, `judge_qa_census.py check`, `cargo fmt --all -- --check`, and `cargo clippy --workspace --all-targets`.

## Authoritative Oracle rulings plan

Fetched from Scryfall WotC rulings bulk for all 19 assigned Oracle IDs: **141 total ruling rows** across 13 cards + **6 zero-ruling cards**.

### Zero-ruling cards (`managym/tests/fixtures/oracle_rulings/mom.none.txt`)
- `mom.beamtown_beatstick`
- `mom.blighted_burgeoning`
- `mom.crystal_carapace`
- `mom.flywheel_racer`
- `mom.gift_of_compleation`
- `mom.invasion_of_belenon`

### Reused existing ruling hashes (116 rows — verify each witness applies or attach card-specific witness)
- **Shared Siege rulings (16 hashes × 6 Battles = 96 rows):** `087183e8c828`, `118f12c8f3ca`, `1360631422ff`, `178a6a1f63c8`, `1b773d36dff7`, `311292845256`, `3506a8500e69`, `3b48ff0778ce`, `6e15f429bb49`, `80f9db023c19`, `ae26c5c46d3c`, `b8d7dcf0b839`, `caf5f6621d5a`, `de7bc5be0260` (out-of-scope: multiplayer), `ec65bd393642` (out-of-scope: two-seat single opponent), `eef8effc1323` — already audited in `mom.jsonl` on `mom.invasion_of_{amonkhet,gobakhan,ikoria}`.
- **Shared Convoke rulings (6 hashes × 2 cards = 12 rows):** `06cdd5a6c4c1`, `38e89535a02b`, `7ac32ca0de6c`, `82f7375440f1`, `918640b23789`, `9f4d824c4378` on `mom.astral_wingspan` and `mom.city_on_fire` — already audited across `oracle_rulings/*.jsonl`.
- **Shared Copy-spell rulings (7 hashes on `mom.invasion_of_arcavios`):** `085730883633`, `1bab401a1880`, `3ce0fc4c92bc`, `597a99e48a21`, `62ea6d1fea2b`, `82f8ee201479`, `b82e19f5458c` — already audited on spell-copiers (`mom.chandra_hopes_beacon`, etc.); add Invocation-specific witnesses for key interactions.
- **Shared Surveil ruling (1 row on `mom.failed_conversion`):** `adf16346ac10` — already audited (`cards::mom::pile_on::surveil_two_may_keep_all_bin_all_or_split` or Failed Conversion witness).

### Distinct new ruling hashes (25 hashes — each gets a planned disposition & witness)

| Card | Hash | Planned status | Planned witness / reason |
|---|---|---|---|
| `mom.archangel_elspeth` | `552d4438641c` | `tested` | `cards::mom::archangel_elspeth_ultimate_treats_x_as_zero_in_graveyard` |
| `mom.archangel_elspeth` | `ab4985bef841` | `tested` | `cards::mom::archangel_elspeth_minus_two_lasts_indefinitely_until_departure` |
| `mom.archangel_elspeth` | `f488669c3895` | `tested` | `cards::mom::archangel_elspeth_angel_type_drops_while_target_is_not_a_creature` |
| `mom.bladed_battle_fan` | `ba53af37f68f` | `tested` | `cards::mom::bladed_battle_fan_indestructible_persists_after_unattaching` |
| `mom.city_on_fire` | `1eb31e4d3927` | `tested` | `cards::mom::city_on_fire_divides_unmodified_damage_before_tripling` |
| `mom.city_on_fire` | `d4d6bc714ebc` | `tested` | `cards::mom::city_on_fire_trample_assigns_unmodified_lethal_then_triples` |
| `mom.city_on_fire` | `f8765f836bd4` | `tested` | `cards::mom::two_cities_on_fire_multiply_damage_by_nine` |
| `mom.corruption_of_towashi` | `03ef270cd21e` | `tested` | `cards::mom::corruption_of_towashi_triggers_on_tdfc_entering_transformed_not_mdfc_or_meld` |
| `mom.corruption_of_towashi` | `5ae5f3720a96` | `tested` | `cards::mom::corruption_of_towashi_triggers_transforming_either_direction` |
| `mom.corruption_of_towashi` | `c262e66023ca` | `tested` | `cards::mom::corruption_of_towashi_stops_triggering_after_accepting_draw_but_not_on_decline` |
| `mom.corruption_of_towashi` | `fb99aa1f606a` | `tested` | `cards::mom::corruption_of_towashi_ignores_turning_face_down_or_face_up` |
| `mom.disturbing_conversion` | `6ea1a36de448` | `tested` | `cards::mom::disturbing_conversion_x_tracks_enchanted_controllers_graveyard_dynamically` |
| `mom.invasion_of_arcavios` | `5eaa93d0ce02` | `out-of-scope` | `unmodeled casual collection and tournament sideboard policy` (matches `eld.fae_of_wishes`, `tmt.turtles_forever`; tournament sideboard path is tested directly) |
| `mom.invasion_of_arcavios` | `c275507cb2cb` | `tested` | `cards::mom::invasion_of_arcavios_searches_library_and_picks_from_graveyard_or_sideboard_without_upfront_commitment` |
| `mom.invasion_of_kaladesh` | `f8bfa1d7e28e` | `tested` | `cards::mom::aetherwing_counts_itself_as_an_artifact` |
| `mom.invasion_of_kaldheim` | `1657fa2b7b39` | `tested` | `cards::mom::pyre_of_the_world_tree_triggers_on_land_discard_from_any_cause` |
| `mom.invasion_of_kaldheim` | `26769ec97ae5` | `tested` | `cards::mom::invasion_of_kaldheim_and_pyre_exile_grants_persist_after_source_leaves` |
| `mom.invasion_of_kaldheim` | `315a99ff6355` | `tested` | `cards::mom::invasion_of_kaldheim_unplayed_exiled_cards_stay_exiled_after_expiry` |
| `mom.invasion_of_kaldheim` | `42a81f3af350` | `tested` | `cards::mom::invasion_of_kaldheim_exiled_land_respects_land_play_limit` |
| `mom.invasion_of_kaldheim` | `9d65e61f3f28` | `tested` | `cards::mom::pyre_of_the_world_tree_cleanup_land_discard_gives_priority_and_extra_cleanup` |
| `mom.invasion_of_kaldheim` | `c365a4d99959` | `tested` | `cards::mom::invasion_of_kaldheim_exiled_cards_obey_timing_and_costs` |
| `mom.invasion_of_new_capenna` | `259e95e8f4be` | `tested` | `cards::mom::holy_frazzle_cannon_gives_one_counter_even_with_multiple_shared_types` |
| `mom.invasion_of_new_capenna` | `ef813a3f122e` | `tested` | `cards::mom::invasion_of_new_capenna_reflexive_trigger_targets_only_after_sacrifice` |
| `mom.invasion_of_new_phyrexia` | `98d4eca11f47` | `tested` | `cards::mom::teferi_akosa_minus_three_triggers_reflexive_even_tapping_zero_creatures` |
| `mom.invasion_of_new_phyrexia` | `a51fd9e20f95` | `out-of-scope` | `informational: Oracle text update note` (matches `mom.invasion_of_amonkhet` `fe7b32e2ca1f`) |

## Stress shapes

Boards from this cohort that can grow copies, triggers, layer recomputations, or decision choices (for `card-perf`):

1. **Wide tribal attack with creature-type sharing (`Holy Frazzle-Cannon`)** — *Step:* declare attackers & trigger resolution · *Growth axis:* N controlled creatures sharing/not sharing creature types with equipped attacker (including Changelings). Verifies `SourceRelation::SharesCreatureTypeWithTriggering` stays O(N) with zero heap allocations per creature.
2. **Wide untapped token board on Teferi Akosa `−3` + Knight emblem (`Invasion of New Phyrexia // Teferi Akosa of Zhalfir`)** — *Step:* loyalty activation `SelectObjects` ("tap any number of untapped creatures you control") and Layer 6/7c emblem evaluation · *Growth axis:* X Knight tokens (e.g., X = 10–30) granting `+1/+0` and `Ward {1}` plus unbounded multi-select offers under `ActionSpace` capacity.
3. **Stacked damage multipliers on wide combat (`City on Fire`)** — *Step:* combat damage assignment & replacement batch · *Growth axis:* K copies of City on Fire (3^K multiplier, check overflow saturation) × N attacking/blocking trample creatures.
4. **Graveyard churn under dynamic Aura (`Disturbing Conversion`)** — *Step:* repeated mill/discard/exile mutations on a populated board · *Growth axis:* M graveyard mutations × N battlefield permanents, verifying `FactMask::GRAVEYARD` invalidation does not trigger unnecessary layer work when Disturbing Conversion is absent and stays bounded when present.
5. **High-volume transforms / transformed entries (`Corruption of Towashi`)** — *Step:* batch Incubator transforms / Siege entries · *Growth axis:* N simultaneous or sequential transforms in one turn, verifying `MayOnceEachTurn` suppresses trigger evaluation once accepted and `CardMoved::entered_transformed` adds zero overhead to ordinary non-battlefield moves.
6. **Large multi-zone + sideboard search (`Invasion of Arcavios`)** — *Step:* ETB `SelectObjects` over `Union([Library, Graveyard, OutsideGame])` and possible-world resampling · *Growth axis:* 60-card library + large graveyard + 15-card sideboard; verify single-pass candidate filtering, `PolicyInput` encoding, and waiting-seat resampling latency.
7. **Bulk hand exile + repeated land-discard exile (`Invasion of Kaldheim // Pyre of the World Tree`)** — *Step:* ETB `GrantPlay` batch & repeated land discards · *Growth axis:* N exiled cards with active `ThroughYourNextTurn` play grants evaluated at priority offers.
8. **Mass graveyard return (`Archangel Elspeth` `−6`)** — *Step:* simultaneous `Move` batch from graveyard to battlefield · *Growth axis:* N nonland permanents with MV ≤ 3 entering together with ETB triggers.

## Handoff checklist

To be executed and recorded with tested commit SHA on `slice-5` (wrapping every native build/test in `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3` and `<5 min` timeout):

- [ ] Rebuild extension: `uv run python scripts/build_managym_extension.py`
- [ ] Refresh printings: `uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
- [ ] Refresh Scryfall fixture: `uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
- [ ] Rust formatting & Clippy: `(cd managym && cargo fmt --all -- --check && cargo clippy --workspace --all-targets)`
- [ ] Rust handoff checks:
  - `(cd managym && cargo test -p managym --test conformance_tests)`
  - `(cd managym && cargo test -p managym-cards --lib printings::)`
  - `(cd managym && cargo test -p managym-cards --test catalog)`
  - `(cd managym && cargo test -p managym-cards --test observability)`
  - `(cd managym && cargo test -p managym --test rules_tests oracle_rulings)`
  - `(cd managym && cargo test -p managym --test rules_tests mechanic_rulings -- --nocapture)`
  - `(cd managym && cargo test -p managym --test rules_tests cr_citations)`
  - `(cd managym && cargo test -p managym-engine --lib state_edit)`
  - `(cd managym && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-cards --test m -E "test(mom::)")`
- [ ] Python handoff checks:
  - `uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
  - `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
  - `uv run --no-project python scripts/rulings_census.py --set mom`
  - `uv run --no-project python scripts/judge_qa_census.py check`
  - `uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
  - `uv run --extra dev pytest tests/model/test_input_readings.py -q`
  - Both `card_frames` policy layouts, legal offers & order, visibility, sampled worlds, forks, and replay verified.


## Pass log
- Pass 1 (commit: slice-1 authored): all 15 slice-1 cards + `token.knight_2_2_wu_vigilance` + `emblem.teferi_akosa_of_zhalfir` in data; catalog parses. Targeted `max_mana_value: "X"` lives on the TargetRequirement (not spec). Only 9 smoke tests exist in `mom.rs::mom_permanents`; city_on_fire test is a placeholder. Still TODO for slice-1: real witnesses (Teferi +1/-2/-3 via defeated/cast Siege, Flywheel Racer crew-gated mana, Beatstick/Battle-Fan, Blighted Burgeoning extra mana, Deluge/Aetherwing/Pyre, Invasion of New Phyrexia X), then slices 2-5, printings refresh, rulings fixtures. Cards `mom.json` name field = front face only (matches existing Sieges).
- Pass 2 (commit: City on Fire witness): real tripling test (0/1/2 own, 1 opposing) passes. Build ~3min under lockf. Still TODO: witnesses for Teferi, Flywheel, Beatstick, Battle-Fan, Burgeoning (copy mkm Buried in the Garden helpers: buried_forest/tap/choose_mode), Deluge, Aetherwing, Pyre, New Phyrexia X; slices 2-5; handoff checks.
- Pass 3 (commit: Equipment witnesses): Beamtown Beatstick / Bladed Battle-Fan +1 power witnesses via `equip_to` helper (attached_to injection, like mkm `buried_forest`); 11 mom_permanents tests pass (~2.5min build). Still TODO: Beatstick menace/Treasure trigger, Teferi +1/-2/-3, Flywheel crew-gated mana, Burgeoning extra mana, Deluge, Aetherwing, Pyre, New Phyrexia X; slices 2-5; handoff checks (catalog format-write, printings, rulings, coverage.py, Python, fmt, clippy).
- Pass 4 (Aetherwing witness): power = artifacts controlled (Sol Ring as artifact; 'Treasure Token' not a decklist name). Still TODO: Beatstick menace/Treasure, Teferi, Flywheel crew mana, Burgeoning, Deluge, Pyre, New Phyrexia X; slices 2-5; handoff checks.
- Pass 5 (Beatstick menace + Flywheel crew-gated mana witnesses, unverified): added `keywords(..).has(Keyword::Menace)` assert and `flywheel_racer_taps_for_mana_only_while_crewed` (can_activate false with no crew creature; after crewing with the only creature, ogre tapped, can_activate true = mana ability). `cargo test -p managym-cards --test m mom_permanents` queued >10 min behind the shared native lock (other works' builds); result not seen — first action next pass: read /private/tmp/claude-501/.../tasks/b1yrc29v1.output or rerun. Still TODO: Beatstick Treasure trigger, Teferi, Burgeoning, Deluge, Pyre, New Phyrexia X; slices 2-5; handoff checks.
