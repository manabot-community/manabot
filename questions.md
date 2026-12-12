# Headless choices (320bf6 kickoff)

1. **Private `Env._board_definition_keys(viewer)` vs public method or `PermanentDetails` field:** Bound `_board_definition_keys` privately on `PyEnv` (matching `_decision_board`), returning `dict[int, str]` directly. Passed over adding a public method on `Env` (keeps `tests/public_api.json` patch-clean) and adding `definition_key` to `PermanentDetails` (which only covers battlefield permanents and would still need a separate card/stack/hand path).
2. **Departed face-down spell fix in `identity.rs`:** Included checking `self.state.spell_lki` in `observed_face_down` and `observed_source_definition` without adding fields to `SpellLki` (preserving the state-hash contract). The presentation decision is recorded in item 4.
3. **Sideboard `{ of: 'card' }` lookup in `inspect.ts`:** Included in Pass 2 by replacing `OfferedCard.definition_key?: string` with `OfferedCard.ref?: CardRef`, unifying `{ of: 'key' }` group items and `{ of: 'card' }` sideboard candidates in one field.

# Plan-stage concept review (2026-12-12)

4. **Stack alias after departure:** Resolution presentation reads the live entry via `presentation_resolving`. Countered events run after the entry is removed. `SpellLki` has no stack ID and the full departed spell is retained only for certain triggers. The test pins omission of the face-down Countered line. Adding an ID to `SpellLki` would change the state hash.
5. **Label for a face-down spell:** `FACE_DOWN_NAME` is `"a face-down permanent"` and is also what a face-down spell on the stack is called (CR 708.4 calls it a face-down spell). Kept as is; the new tests assert the current string. Recordings store label strings, so a rename should be decided once, not drift in through tests.

# Implementation choices

6. Move both Python projections in the Rust binding commit so the new map has real consumers immediately. Keep board parity and sideboard inspection in the second pass.

7. Build the extension with Maturin's debug profile and reuse the atomic wheel installer because the standard rebuild script forces a release build. Keep the signed anonymous registry sentinel normalization at the validated Academy decision projection boundary to preserve legacy serialization.
