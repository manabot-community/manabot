# Headless choices (320bf6 kickoff)

1. **Private `Env._board_definition_keys(viewer)` vs public method or `PermanentDetails` field:** Bound `_board_definition_keys` privately on `PyEnv` (matching `_decision_board`), returning `dict[int, str]` directly. Passed over adding a public method on `Env` (keeps `tests/public_api.json` patch-clean) and adding `definition_key` to `PermanentDetails` (which only covers battlefield permanents and would still need a separate card/stack/hand path).
2. **Departed face-down spell fix in `identity.rs`:** Included checking `self.state.spell_lki` in `observed_face_down` and `observed_source_definition` without adding fields to `SpellLki` (preserving the state-hash contract). Passed over leaving countered face-down spells untested or dropping their `Countered` presentation line.
3. **Sideboard `{ of: 'card' }` lookup in `inspect.ts`:** Included in Pass 2 by replacing `OfferedCard.definition_key?: string` with `OfferedCard.ref?: CardRef`, unifying `{ of: 'key' }` group items and `{ of: 'card' }` sideboard candidates in one field.

# Plan-stage concept review (2026-12-12)

4. **Stack id of a face-down spell after it leaves the stack (irreversible if answered with state):** `SpellLki` does not keep the stack entry id, so `observed_identity` answers a departed face-down spell with the card's own `PublicId`. The plan now tries existing state first and otherwise keeps today's dropped line. Adding `stack_id` to `SpellLki` would give `Resolved`/`Countered` lines for morphs but moves the state hash — a person decides (`scripts/pinned_pilot.py record`).
5. **Label for a face-down spell:** `FACE_DOWN_NAME` is `"a face-down permanent"` and is also what a face-down spell on the stack is called (CR 708.4 calls it a face-down spell). Kept as is; the new tests assert the current string. Recordings store label strings, so a rename should be decided once, not drift in through tests.
