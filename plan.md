# Plan: e9cc54 — Copy of an Incubator token (Phyrexian Metamorph) does not transform when its {2} ability resolves (CR 707.8a)

## Disposition: Not a bug / already superseded on `main` (`b094b5ad5`)

Reproduced and audited on freshly synced `main` (`b094b5ad5`, PR #1183 — parent Task `f1d4ac`). **No code changes are needed.** This Task should be closed without opening a PR.

### Why this issue is not present on `main`

1. **The reported behavior is required by the pinned Comprehensive Rules (`2026-11-06`):**
   - **CR 707.8a** applies only when an effect creates a **token** that is a copy of a transforming permanent (or a transforming double-faced card not on the battlefield): that resulting token is a transforming token with both faces and can transform.
   - **Phyrexian Metamorph** is a **nontoken single-faced card**. When it enters as a copy of an Incubator token, it copies only the currently-up front face's copiable values (`Incubator Token` with `{2}: Transform this artifact.`, CR 707.2) and has no back face.
   - **CR 701.27d** & **CR 712.7** (cited in older editions as CR 712.9): only permanents represented by transforming tokens or transforming double-faced cards can transform; instructing a single-faced permanent to transform does nothing.
2. **Both sides of the rule are already implemented and tested on `main` (`b094b5ad5`):**
   - `DefinitionKind::TokenBackFace` in `managym/src/cards/content_pack.rs` registers `token.incubator`'s back face (`Phyrexian Token`) with `is_token: true`, `card_of_face`, and `catalog_copiable_row`.
   - `ContentPack::transforming_faces` (`managym/src/cards/content_pack.rs:793-801`) returns `Some(TransformingFaces)` for the Incubator token and for token copies of it, and returns `None` for single-faced permanents copying it (`ObjectForm { backing: Some(...), faces: None, .. }`), which `Game::transformed_faces` (`managym/src/flow/zones.rs:2148-2173`) honors.
   - Parent Task `f1d4ac` originally filed `e9cc54` during Pass 21 while `cr_712_9_a_single_faced_copy_of_an_incubator_token_does_not_transform` was temporarily `#[ignore = "e9cc54"]`, then verified the CR / XMage rule before merging PR #1183 and recorded `e9cc54` in `b094b5ad5`'s commit message and `ship-review.page.html` as a superseded child Task to close after merge.
   - Token copies of an Incubator token **do** transform per CR 707.8a (`cr_707_8a_a_token_copy_of_an_incubator_token_transforms`), and copying a transformed Phyrexian token copies only its 0/0 back face without counters (`cr_707_8a_clone_of_phyrexian_token_copies_neither_counters_nor_the_other_face`).

## Outcome & demo

- **Outcome:** Confirm `main` (`b094b5ad5`) satisfies CR 701.27d / 712.7, CR 707.8a, CR 707.2, CR 701.53a, and CR 111.10i for Incubator tokens and their single-faced and token copies, with zero diffs and no speculative edits.
- **Headless acceptance check (already verified on `b094b5ad5`, 7 passed / 0 failed in 0.05s):**
  ```bash
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock env CARGO_BUILD_JOBS=1 cargo test --manifest-path managym/Cargo.toml -p managym-cards --test m -- mom::cr_712_9 mom::cr_707_8a mom::cr_701_53a mom::cr_712_1 --test-threads=2
  ```
  Verified tests in `managym/cards/tests/cards/mom.rs`:
  - `mom::cr_712_9_a_single_faced_copy_of_an_incubator_token_does_not_transform` — Phyrexian Metamorph copying an Incubator token keeps `{2}: Transform`, resolves `{2}`, and stays `Incubator Token` (CR 701.27d, 712.7).
  - `mom::cr_707_8a_a_token_copy_of_an_incubator_token_transforms` — Relm's Sketching token copy of an Incubator token transforms into `Phyrexian Token` on `{2}` and dies as a 0/0 without counters (CR 707.8a, 704.5f).
  - `mom::cr_707_8a_clone_of_phyrexian_token_copies_neither_counters_nor_the_other_face` — Clone copying a transformed Phyrexian token copies neither counters nor the Incubator face and dies as a 0/0 (CR 707.2, 707.8a).
  - `mom::cr_701_53a_sunfall_incubates_for_each_exiled_creature`, `mom::cr_701_53a_incubate_zero_makes_an_incubator_that_dies_when_transformed`, `mom::cr_701_53a_doubling_season_doubles_incubator_tokens_and_entry_counters`, `mom::cr_712_1_external_transform_flips_incubator_token_and_keeps_counters`.

## Source of truth & affected surfaces

- **Canonical rules types (unchanged):**
  - `managym/cards/data/tokens.json` (`token.incubator` + `back_face` `Phyrexian Token`)
  - `managym/src/cards/content_pack.rs` (`DefinitionKind::TokenBackFace`, `ContentPack::transforming_faces`, `ContentPack::copiable_values`, `ContentPack::catalog_copiable_row`)
  - `managym/state/src/game_object.rs` (`TransformingFaces`, `ObjectForm`, `Object::become_copy_of_values`, `Object::token_with_copiable_values`, `Object::show_transforming_face`)
  - `managym/src/flow/zones.rs` (`Game::can_transform`, `Game::transformed_faces`, `Game::transform_permanent`)
  - `managym/src/flow/proposed_event.rs` (entry copy replacement passes `transforming_faces` of the entering permanent, not the copied source)
  - `managym/src/flow/resolution.rs` (`Effect::Transform`, `Effect::CreateTokenCopy`, `Effect::Incubate`)
- **Affected surfaces:** None. 0.4.x compatibility, both `card_frames` policy-input layouts, legal offers, hidden information, replay, and all digests remain untouched.

## Boundaries & security

- Host environment verified on `mini-heart`: 311 GiB free disk, healthy free/inactive memory, `sccache` configured via `~/.cargo/config.toml`.
- All native builds, measurements, tests, and extension rebuilds on `mini-heart` must run in the foreground under:
  ```bash
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock env CARGO_BUILD_JOBS=1 <command>
  ```
  and all Python commands via `uv run`. Bounded fixtures only; no artificial load or full training.
- No auth, secrets, outbound data, or untrusted input paths touched; `lf security-review` is not needed.

## What goes

- Nothing deleted or added. Exclusions: do not rename existing test comments/names (`cr_712_9_*` / `CR 701.28`) in `managym/cards/tests/cards/mom.rs` since they are outside a bug fix and expanding scope into cosmetic churn is explicitly disallowed.

## Passes

### Pass 1 (verification & closure only — no code edits)

- **Native build/test constraint:** If any additional native check is run in a later step, prefix it with `/usr/bin/lockf -k /tmp/manabot-cube-native.lock env CARGO_BUILD_JOBS=1` in the foreground (using `sccache`, `--test-threads=2`, bounded fixtures only, and `uv run` for Python).
- **Action:** Keep the working tree clean (no speculative fixes or scope expansion). Do not publish an empty PR; close Task `e9cc54` as superseded / not a bug (already resolved and verified in PR #1183, `b094b5ad5`).
