# Reversible choices and assumptions

1. **Zero-dependency pure-Rust text matching in `definitions.rs` vs adding `regex` dev-dependency.**
   - Assumption: Pure-Rust ASCII word-boundary and phrase matching helpers (matching `managym/tests/conformance_tests.rs`) are sufficient for all four phrasing lints, keep `managym/cards/Cargo.toml` and `Cargo.lock` untouched, and avoid extra compile time.
   - Reversible: Adding `regex` to `[dev-dependencies]` later is trivial if future lints need complex grammars.

2. **Respelling (same play, one spelling) the 4 legacy `vow.*` `OnceEachTurn` + `"one or more"` cards to `per: "Batch"` vs exempting `OnceEachTurn` in Rule 4.**
   - Assumption: 18 other `OnceEachTurn` + `"one or more"` cards in the catalog already set `per: "Batch"` and `managym/src/flow/triggers.rs` already implements `Per::Batch` (`EventKind::Simultaneous`) for `EntersTheBattlefield`, `Sacrificed`, and `PutIntoGraveyard`. Updating `vow.anje_maid_of_dishonor`, `vow.blood_hypnotist`, `vow.crawling_infestation`, and `vow.welcoming_vampire` keeps the lint rule clean with zero allowlist entries.
   - Reversible: If `vow` tests or `bench_states` show any regression from moving those 4 triggers to `Simultaneous`, revert the `vow.json` edits and check `OnceEachTurn` as equivalent in Rule 4.

3. **Hosting the new lints inside `managym/cards/tests/cards/definitions.rs` (inline `mod oracle_lints`) vs a new `tests/cards/*.rs` file.**
   - Assumption: Keeps `scripts/card_tests.py` (`CATALOG_MODULES`) untouched and matches the task Goal and Verification (`definitions::*`).
   - Reversible: Can be split out into a `CATALOG_MODULES` file later if `definitions.rs` grows further.

4. **Lints read `PrintedCharacteristics::text_box`, not the Scryfall fixture (concept review).**
   - Assumption: `conformance_tests.rs` already pins `text_box` to Scryfall `oracle_text` for every printed face, so a second fixture loader and face pairing in `definitions.rs` would duplicate an owned concept and miss CI selection on fixture-only changes. The Task text says "cross-check Scryfall `oracle_text`"; the two-step chain (fixture == `text_box`, `text_box` vs AST) delivers that.
   - Reversible: if a lint ever needs text that `text_box` drops, read the fixture then.

5. **Catalog sync.** Both sides append independent tests to `definitions.rs`. Keep the existing Oracle test paths and give their fixture fields parent-module visibility so the synthetic test can construct `Facts`.
