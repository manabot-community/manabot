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

## Review targets

None open. Concept review (2026-12-17, `.lf/scratch/concept-review.page.html`) found every brief deliverable met on `main` (`b094b5ad5`) and no finding that blocks the outcome. Loop decision if asked: `advance`.

## Deferred findings

For `ship-review`. Recorded direction was no scope expansion and no new Tasks, so none of these is filed. All are from reading code; none has a probe test.

1. **`KnownDecklist::admit` judges companions on the battlefield face — reachable today** (Kaheera, Umori and Grist are all in the pool).
   - `managym/src/known_decklist.rs:438-445` reads `card(name).printed` from `ContentPack`; `Game::companion_candidates` (`managym/src/flow/opening.rs:269-275`) reads the object after `show_zone_face(ZoneType::Library)`.
   - Reproducer: opponent companion `Kaheera, the Orphanguard` with `Grist, the Hunger Tide` in the main deck is admitted but the opening rejects it; `Umori, the Collector` with all creatures plus Grist is rejected but the opening accepts it.
   - Shape of the fix: one `ContentPack` accessor for the library face, shared with `policy_input/objects.rs:267` and `selection_sampling.rs:742`, which each call `face_in` by hand.
2. **A copy of Grist keeps the face it was copied with (CR 707.2 + 113.6b) — reachability unproven.**
   - `Object::show_zone_face` (`managym/state/src/game_object.rs:1163-1169`) guards on `is_card() && form.is_none()`. `mint_appearance` flips a resolving `ObjectKind::Copy` to `Token` just before calling it, so a spell copy of Grist stays a 1/1 Insect creature planeswalker on the battlefield.
   - The ability, not the object kind, should decide: `face_in` already returns `None` without the static. Whether the `form.is_none()` half can go needs a directed test (a copy of a Grist card in a graveyard entering the battlefield).
   - The only copy witness (`cr_707_2_a_copy_of_grist_is_a_noncreature_planeswalker`) copies battlefield Grist and never reaches the guard. Which of the pool's `CopySpell` (35), `CreateTokenCopy` (88) and `BecomeCopy` (14) cards can copy a permanent spell or graveyard card was not established.
3. **Note: `Game::target_property` post-move fallback (`managym/src/flow/resolution.rs:1349-1362`) reads the battlefield face** for a graveyard target that already moved (CR 608.2h). Wrong for power, toughness and card types; no pool card is known to ask (Reanimate asks mana value, 3 on both faces).
4. **Note: `face_in(Battlefield)` rebuilds the battlefield face by subtraction** (`managym/state/src/card.rs:5124-5130`). Lossy for a future card whose printed face shares a listed type or has its own power. Revisit when a second card uses the ability.

## Passes

None required — Task `66e06b` is complete as delivered by `b094b5ad5`.

For any future pass if reopened on `mini-heart`, run all native builds, measurements, tests, and extension rebuilds in the foreground under:
`/usr/bin/lockf -k /tmp/manabot-cube-native.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache <command>`
and use `uv run` for Python.
