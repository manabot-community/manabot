# Plan: Unify board-row `definition_key` onto Rust `observed_definition_key` and add face-down presentation key tests

Follow-up from PR #1053 (`46f7a544f`, task `82cd31`).

## Outcome & demo

- `decision_surface_view` and `seat_hand_view` in `managym/experience_projection.py` get every board row's `definition_key` from Rust `Game::observed_definition_key` instead of joining `content_pack_manifest()` by `registry_key` in Python. One rule answers "which catalog definition does this object show" (`Game::observed_definition`) for board rows, arrange panels (`DecisionCard`), and history labels (`PresentationLabels`). History keeps exactly one further filter, in `object_label`: a renamed copy drops its key, because a label carries only a name and a key and has no `copy_of` to show the copied face under the copy's own name.
- Direct Rust regression tests in `managym/tests/rules/presentation_events.rs` lock in key omission and safe naming for dying face-down permanents, face-down spells (cast, resolved, targeted, and countered), and renamed copies (live and departed).
- Sideboard candidates inspected through `academy/ui/src/lib/board/inspect.ts` carry `{ of: 'card', target: name }` so a sideboard card sharing a name with a token resolves to the card printing.

### Headless acceptance checks

```bash
# 1. Rust rules & identity tests + Python-feature check
(cd managym && CARGO_BUILD_JOBS=2 cargo check -p managym --features python \
  && CARGO_BUILD_JOBS=2 cargo nextest run --profile ci --ignore-default-filter --test-threads 2 \
     -E 'test(presentation_events) | test(observed_definition) | test(board_definition_keys)')

# 2. Rebuild native extension atomically and run Python Academy + public-API checks
uv run python scripts/build_managym_extension.py
uv run python -m pytest tests/academy/test_decision_surface.py tests/academy/test_card_art.py \
  tests/academy/test_presentation.py tests/academy/test_experience_protocol.py \
  tests/test_public_api_contract.py

# 3. Academy UI unit tests
(cd academy/ui && npx vitest run src/lib/board/inspect.test.ts src/lib/board/view.test.ts)
```

## Source of truth & affected surfaces

- **Canonical producer:** `Game::observed_definition` and `Game::observed_definition_key` in `managym/src/flow/identity.rs`.
  - Widen `observed_definition_key` from `pub(super)` to `pub(crate)`.
  - Fix a probed gap for departed face-down spells (`SpellCountered` fires after `ZoneMove` to graveyard, when `self.state.live(object)` and `object_lki` are both `None` and only `self.state.spell_lki` remains):
    - `Game::observed_face_down` also checks `self.state.spell_lki.get(&object).is_some_and(|lki| lki.profile == SpellProfile::FaceDown)`.
    - `Game::observed_source_definition` checks `self.state.spell_lki.get(&object)` (`lki.definition_id.catalog_id()`) before falling back to `self.state.source_base(object)`.
    - Without this fix, a countered face-down spell drops its `Countered` line (`default_content_pack().definition(ANONYMOUS)` returns `None`) or leaks `source_base` through `observed_object_name`. No serialized `SpellLki` field is added, so the state-hash contract does not move.
    - **The name fix alone publishes the card's own id.** `named_spell` builds its `StackRenderId` from `object_event_ref(object).entity`. A live face-down spell answers with `spell.id` (the stack entry alias, `observed_identity`'s second branch). Once the spell has left the stack — countered, or resolved into a still-face-down permanent (`SpellResolved` is emitted after the permanent enters) — `observed_identity` falls to its last branch and answers `provenance(object).0`, the card's own `PublicId`: the id its hand row had and its graveyard row will have. Today the line is dropped, so nothing is published. After the name fix the `Resolved`/`Countered` line would appear under a different stack id than `Cast`, and that id names the physical card behind a morph that is still face down (CR 708.4).
    - Required behavior: `Cast`, `Targeted`, `Resolved`, and `Countered` for one face-down spell cite the same `StackRenderId`, and it is never the card's own `PublicId`. Try, in order: (a) recover the stack alias without new serialized state (for a resolved spell the slot now holds the permanent whose `entered_face_down` alias is already public; check whether the stack entry id survives anywhere after departure); (b) if no existing state holds it, keep dropping the departed face-down spell's line (today's behavior), test that it stays dropped, and stop — adding the stack id to `SpellLki` moves the state hash and is a declared break a person decides (`.lf/scratch/questions.md` #4).
  - `named_spell` in `managym/src/flow/presentation_lines.rs` computes a key inline from `spell_info(object).definition_id`. Once `observed_source_definition` reads `spell_lki`, switch it to `observed_object_name` + `observed_definition_key` so stack labels use the same rule. If a spell profile (Adventure, Omen, back face) makes the two disagree, keep the inline read and say which profile in a comment on `named_spell`.
- **Board-row key map:** Add `Game::board_definition_keys(&self, viewer: PlayerId) -> BTreeMap<u32, String>` (backed exclusively by `self.observed_definition_key`):
  - Both seats' battlefield permanents via `self.iter_battlefield_including_phased_out(side)` -> keyed by `permanent.id.0`.
  - Viewer-visible off-battlefield cards via `visit_visible_cards(self, &self.visible_objects(viewer), ...)` -> keyed by `self.state[object].id.0`.
  - Stacked spells (`StackObject::Spell(spell)` in `self.state.stack_objects`) -> keyed by `self.observed_object_id(spell.object).0`.
  - All three live in one monotonic `PublicId` space (`state.id_gen`).
  - This walk repeats the enumeration `Observation::project_full_board` already does (`project_permanents`, `project_cards`, `populate_stack_objects`). A row the board shows and the map misses fails soft — the UI falls back to the name, the bug #1053 fixed — so a parity test must hold the two together (see Pass 2).
  - Expose `Env::board_definition_keys(&self, viewer: usize) -> Result<BTreeMap<u32, String>, AgentError>` in `managym/src/agent/env.rs` (returning `AgentError` for `viewer >= 2` or before reset, matching `permanent_details` and `decision_board`).
  - Bind privately in `managym/src/python/bindings.rs` as `#[pyo3(name = "_board_definition_keys")]` returning `PyResult<BTreeMap<u32, String>>` (direct `dict[int, str]`, no JSON round-trip) and declare `def _board_definition_keys(self, viewer: int) -> Dict[int, str]: ...` in `managym/__init__.pyi` next to `_decision_board`. Using a private underscore method keeps published `Env` in `tests/public_api.json` patch-clean.
- **Python consumers (`managym/experience_projection.py`):**
  - `decision_surface_view(env, viewer)` fetches `keys = env._board_definition_keys(viewer)` and applies `_attach_definition_keys(rows, keys)` (keyed by `row["id"]`) to both seats' `battlefield`, `hand`, `graveyard`, `exile`, `command`, `stack`, and `inspected`. `env.content_pack_manifest()` remains only for `names` (`stack_objects` and `definition_names`).
  - `seat_hand_view(env, seat)` fetches `keys = env._board_definition_keys(seat)` and applies `_attach_definition_keys(hand, keys)` without touching `content_pack_manifest()`.
  - Default `serialize_observation(obs)` stays untouched and omits `definition_key`.
- **Rust presentation tests (`managym/tests/rules/presentation_events.rs`):**
  - Dying face-down permanent (`Manifest Dread` + `Lightning Bolt`): `Targeted`, `Damage`, and `Died` name it `"a face-down permanent"` and omit `object_keys` for that object across both viewers.
  - Face-down spell naming (`Grim Haruspex` cast face down via Morph):
    - Cast & resolve: `Cast` names it `"a face-down permanent"` and leaves `object_keys` and `stack_keys` empty for both viewers. `Resolved` either does the same under the **same `StackRenderId` as `Cast`**, or stays absent (fallback (b) above).
    - Cast & countered (`Counterspell`): `Cast` and `Targeted` name the face-down spell `"a face-down permanent"` and omit its key from `stack_keys` for both viewers (while Counterspell retains its own key). `Countered` follows the same rule as `Resolved`: same stack id as `Cast`, or absent.
    - In every face-down spell test, assert that no `StackRenderId` or object ref in any line equals the card's own `PublicId` (read it from the hand row before casting).
    - The label string stays `"a face-down permanent"` (`FACE_DOWN_NAME`) for spells; recordings store label strings, so renaming it for spells is a separate decision (`.lf/scratch/questions.md` #5).
  - Renamed-copy key omission (`Chameleon, Master of Disguise` copying `Gray Ogre`, then killed by `Lightning Bolt`): live `Targeted`/`Damage` and departed `Died` keep `"Chameleon, Master of Disguise"` in `labels.objects` and omit its entry from `labels.object_keys`, while `Lightning Bolt` retains its key (and an un-renamed copy retains the copied key).
- **UI sideboard inspection (`academy/ui/src/lib/board/inspect.ts` & `inspect.test.ts`):**
  - Replace `OfferedCard.definition_key?: string` with `OfferedCard.ref?: CardRef`.
  - `offeredCards` attaches `ref: { of: 'card', target: item.candidate.name }` for tray sideboard candidates and `ref: { of: 'key', target: card.definition_key }` for keyed `DecisionCard` items (omitting `ref` for unkeyed items).
  - `inspected` forwards `card.ref` as `faceRef` and `artRef`.
- **Absent/error semantics:**
  - Face-down permanents (including after game over), face-down spells (live or departed), face-down exiled cards (even with look-at permission), face-up copies of face-down permanents, and definitions with empty `key` are absent from `board_definition_keys` and omit `definition_key`.
  - Renamed copies on the battlefield keep the copied definition's `definition_key` (because `PermanentState` also carries `copy_of`, letting `cardRef(..., 'face')` resolve the copied face while `cardRef(..., 'art')` uses the copy's own name); history lines omit `object_keys` for renamed copies because they carry no `copy_of`.

## Boundaries & security

- **Viewer privacy:** `board_definition_keys(viewer)` visits only public battlefield permanents, public stack spells, and `visit_visible_cards(self, &self.visible_objects(viewer), ...)` — the same permission boundary as `Observation`, with face-down definitions unconditionally excluded. Determinization of opponent hidden zones leaves `board_definition_keys(viewer)` invariant.
- **Zero hot-path / hash impact:** `Observation`, `observation_json.rs`, `scene/coverage.rs`, `protocol/experience-v1.schema.json`, `SpellLki`, and `tests/public_api.json` do not change. `board_definition_keys` runs only on Academy's Python projection boundary, never inside training or search rollouts.
- **`lf security-review`:** Not needed (no auth, secrets, outbound data, or untrusted input).

## What goes

- In `managym/experience_projection.py`:
  - Delete `keys = {row["card_def_id"]: row["key"] ...}` from `decision_surface_view` and `seat_hand_view`.
  - Delete the per-permanent `if not observed.face_down and (key := keys.get(observed.registry_key))` branch in `decision_surface_view`.
  - Delete `_attach_card_definition_keys` (replaced by `_attach_definition_keys(rows, keys)` joining on `row["id"]`).
- In `academy/ui/src/lib/board/inspect.ts`:
  - Delete `OfferedCard.definition_key` in favor of `OfferedCard.ref?: CardRef`.
- **Exclusions:** No `Observation` / `CardData` / `PermanentData` / `StackObjectData` fields, no `PermanentDetails` schema changes, no `tests/public_api.json` updates, no fixture or recording re-records.

## Passes

### Pass 1 — Rust authority, departed face-down spell fix, and Rust regression tests

1. `managym/src/flow/identity.rs`:
   - Widen `observed_definition_key` to `pub(crate)`.
   - Consult `self.state.spell_lki` in `observed_face_down` and `observed_source_definition`.
   - Implement `Game::board_definition_keys(&self, viewer: PlayerId) -> BTreeMap<u32, String>` calling `observed_definition_key` across permanents, `visit_visible_cards`, and stacked spells; add focused unit tests.
2. `managym/src/agent/env.rs`, `managym/src/python/bindings.rs`, `managym/__init__.pyi`:
   - Add `Env::board_definition_keys` and private PyO3 `_board_definition_keys`.
3. `managym/tests/rules/presentation_events.rs`:
   - Add direct regression tests for dying face-down permanents, face-down spell naming (cast/resolve and cast/target/countered), and renamed-copy key omission (live and departed).
4. Run `cargo check -p managym --features python` and targeted `cargo nextest run` (including `presentation_events`, `identity`, and `ktk`/`dsk`/`spm` face-down & copy tests to confirm zero regressions from the `spell_lki` fix).

### Pass 2 — Python projection switch, `inspect.ts` sideboard lookup, and full verification

1. Rebuild the native extension via `uv run python scripts/build_managym_extension.py`.
2. `managym/experience_projection.py`:
   - Replace the Python manifest `registry_key` joins in `decision_surface_view` and `seat_hand_view` with `env._board_definition_keys(...)` and `_attach_definition_keys`.
3. `tests/academy/test_decision_surface.py`:
   - Add a parity test: over a played game with permanents, graveyard, exile, hand, and a spell on the stack, for both viewers, every row of `decision_surface_view` that is not face down carries the `definition_key` the old manifest join gave (`manifest key of row["registry_key"]`), and no face-down row carries one. Write the expected value from the manifest inside the test; do not keep the old join in production code.
   - Add tests covering `seat_hand_view`, face-down permanent / face-down spell / face-down exile key omission, renamed-copy battlefield key retention, and determinization invariance of `_board_definition_keys`.
4. `academy/ui/src/lib/board/inspect.ts` & `academy/ui/src/lib/board/inspect.test.ts`:
   - Switch `OfferedCard` to `ref?: CardRef`, emit `{ of: 'card', target: item.candidate.name }` for sideboard candidates, and add a unit test covering sideboard candidate inspection alongside keyed/unkeyed group items.
5. Run the acceptance checks above plus `uv run --no-sync python scripts/verify_plan.py run`.

## Review targets

Set by the plan-stage concept review (2026-12-12). Each is a checkable behavior.

1. **One stack id per face-down spell.** `Cast`, `Targeted`, `Resolved`, `Countered` for a spell cast face down cite one `StackRenderId`, never the card's own `PublicId`; or the departed lines stay absent and a test pins that. No `SpellLki` field without a person's decision.
2. **Board keys match board rows.** The parity test in Pass 2 passes for both viewers.
3. **No inline key rule in `named_spell`**, or a comment naming the spell profile that needs it.

## Deferred findings

- History drops the key for a renamed copy while the board keeps it. Closing that needs `PresentationLabels` to carry the copied name (or the UI to learn definition names), which changes `protocol/experience-v1.schema.json`. Separate outcome.
- Sideboard candidates already carry `registry_key`; `{ of: 'card', target: name }` is exact enough because a candidate is always a card. A keyed lookup would need the candidate row to carry `definition_key`. Note only.
- A face-down permanent's controller sees the printing in `registry_key` but gets no `definition_key`, so their own morph shows no art on inspection. Unchanged by this work. Note only.

## Docs

- `docs/academy.md` (`### Card art`): offered sideboard cards (such as Lessons in a Learn tray) resolve among cards rather than tokens.
- `managym/academy/README.md` (`## Run it`): `decision_surface_view` and `seat_hand_view` draw `definition_key` from the engine's `observed_definition_key` authority alongside `PresentationLabels` and `DecisionCard`, offered sideboard candidates use `of=card`, renamed copies keep the copied key on the battlefield while omitting it in `PresentationLabels`, and face-down permanents/spells/exiled cards and face-up copies of face-down permanents omit `definition_key` everywhere.
