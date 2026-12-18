# Plan: Grist `OffBattlefieldCharacteristics` migration (Task 66e06b)

## Status: Already delivered on `main` (`b094b5ad5`)

Reproduced and verified against freshly synced `main` (`b094b5ad55cc64c625cb54de080af33987d0cc78`, PR #1183, parent Task `f1d4ac`). The queued issue in Task `66e06b` is **no longer present on `main`** — every deliverable in the brief was folded into PR #1183 before it merged.

Per direction ("Confirm this queued issue is still present against main. Avoid speculative fixes or expanding scope. ... No additional tasks or workspaces"), no code changes are planned on `66e06b`.

## Verification against brief

1. **Stored printed face matches Scryfall (`managym/cards/data/mh2.json:404-493`)**
   - `mh2.grist_the_hunger_tide` already stores `"supertypes": ["Legendary"]`, `"types": ["Planeswalker"]`, `"subtypes": ["Grist"]`, `"loyalty": 3`, with no `power`/`toughness` fields and:
     ```json
     "statics": [
       {
         "static": "OffBattlefieldCharacteristics",
         "types": ["Creature"],
         "subtypes": ["Insect"],
         "power": 1,
         "toughness": 1
       }
     ]
     ```
2. **Scryfall exception already deleted (`managym/tests/fixtures/scryfall_exceptions.json`)**
   - Contains only four unrelated creator-set `*/*` token entries (`8ea4fc2f...`, `d791c7af...`, `e04ca01e...`, `fd0c9fb3...`); no entry exists for Grist (`69af2825-18c2-4463-b6ba-42eaa070ccc1`).
3. **Shared rule type & zone-face helper already in `managym/state`**
   - `StaticAbility::OffBattlefieldCharacteristics { types, subtypes, power, toughness }` at `managym/state/src/card.rs:4126-4131` (rated `AbilityRating::Listed`, `FunctionZones::NotBattlefield` in `managym/src/flow/functioning_abilities.rs:141`).
   - `PrintedCharacteristics::face_in(&self, zone: ZoneType) -> Option<PrintedCharacteristics>` at `managym/state/src/card.rs:5109-5144` (CR 113.6b).
   - `Object::show_zone_face(&mut self, zone: ZoneType)` at `managym/state/src/game_object.rs:1163-1169`, invoked at every object-creation and zone-entry authority (`ContentPack::instantiate_row` at `managym/src/cards/content_pack.rs:967`, `GameState::place_object` at `managym/src/flow/game.rs:295`, `Object::mint_appearance` at `managym/state/src/game_object.rs:1157`), plus `Game::assign_sampled_printing` (`managym/src/flow/selection_sampling.rs:742`) and `PolicyInput::card_count` (`managym/src/policy_input/objects.rs:267`). All `types.types` readers therefore see the effective zone face automatically without per-caller duplication.
4. **Witnesses & consumer tests pass on `main` (`b094b5ad5`)**
   - Host resources (`mini-heart`): 16 GiB RAM (`hw.memsize=17179869184`), 311 GiB free disk, `sccache` at `/opt/homebrew/bin/sccache`.
   - Command (under shared native build slot):
     ```bash
     /usr/bin/lockf -k /tmp/manabot-cube-native.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache \
       cargo test --manifest-path managym/Cargo.toml -p managym-cards --test m grist -- --test-threads=2
     ```
     Result: **10 passed, 0 failed** (0.04s) — covers off-battlefield/battlefield types & P/T, counterspells (`Essence Scatter` / `Negate`), creature tutor (`Eladamri's Call`), manifest (`CR 701.40b`), animation, copy (`Clever Impersonator`, `CR 707.2`), and `+1`/`-2`/`-5` loyalty abilities (`managym/cards/tests/cards/mh2.rs:2362-2641`).
   - Command (under shared native build slot):
     ```bash
     /usr/bin/lockf -k /tmp/manabot-cube-native.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache \
       cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib grist -- --test-threads=2
     ```
     Result: **2 passed, 0 failed** (0.25s) — `known_decklist::tests::sampled_grist_in_library_shows_its_off_battlefield_face` and `policy_input::tests::grist_in_hand_projects_its_off_battlefield_face_in_every_consumer` (both `card_frames=false` and `card_frames=true` plus `Observation`).

## Recorded systemic follow-ups (out of scope for `66e06b`; no new Tasks created)

Auditing callers of `PrintedCharacteristics` / `Object::show_zone_face` on `main` (`b094b5ad5`) turned up three narrow `OffBattlefieldCharacteristics` edge cases outside this Task's scope:

1. **`KnownDecklist::admit` companion check bypasses `face_in(ZoneType::Library)` (CR 113.6b)**
   - **Affected caller:** `managym/src/known_decklist.rs:438-445` reads `card(name).printed.as_ref()` directly from `ContentPack`, diverging from `Game::companion_candidates` at `managym/src/flow/opening.rs:269-275` (which reads `retained_definition().1` after `show_zone_face(ZoneType::Library)`).
   - **Smallest reproducer:** Call `KnownDecklist::admit` with opponent companion `Kaheera, the Orphanguard` (`CreaturesMatchSubtypes`) and a main deck containing `Grist, the Hunger Tide` (admitted because `printed` is Planeswalker-only, while `opening.rs` rejects it as an Insect creature), or `Umori, the Collector` (`NonlandsShareCardType`) with all creatures + Grist (rejected by `KnownDecklist::admit`, accepted by `opening.rs`).

2. **`Target::GraveyardCard` / `Target::ExiledCard` post-move LKI fallback reads post-battlefield `retained_base` (CR 608.2h + CR 113.6b)**
   - **Affected caller:** `managym/src/flow/resolution.rs:1349-1362` (`Game::target_property`).
   - **Smallest reproducer:** A resolving spell/ability targets Grist in the graveyard (`Target::GraveyardCard`), puts it onto the battlefield (where `mint_appearance` overwrites `self.definition` via `show_zone_face(ZoneType::Battlefield)`), and then queries `ObjectProperty::Power`, `Toughness`, or `CardTypes` on that target in the same resolution — reads `(0, 0)` / Planeswalker-only instead of `face_in(ZoneType::Graveyard)` (`1/1` Insect Creature Planeswalker). (`Reanimate` queries `ManaValue`, which is 3 on both faces.)

3. **Spell copy of Grist resolving to the battlefield skips `show_zone_face(ZoneType::Battlefield)` (CR 707.10f + CR 113.6b)**
   - **Affected callers:** `managym/state/src/game_object.rs:1154-1169` (`Object::mint_appearance` flips `ObjectKind::Copy` to `ObjectKind::Token` before calling `show_zone_face`, which guards `self.is_card()`), `managym/src/flow/zones.rs:994-1006` (`Game::create_spell_copy`).
   - **Smallest reproducer:** Create a spell copy of `Grist, the Hunger Tide` on the stack (`create_spell_copy`) and resolve it onto the battlefield; the resulting token keeps its copied stack face (`1/1` Insect Creature Planeswalker) on the battlefield instead of switching to the battlefield face (noncreature Planeswalker).

## Passes

None required — Task `66e06b` is complete as delivered by `b094b5ad5`.

For any future pass if reopened on `mini-heart`, run all native builds, measurements, tests, and extension rebuilds in the foreground under:
`/usr/bin/lockf -k /tmp/manabot-cube-native.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache <command>`
and use `uv run` for Python.
