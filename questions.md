# Reversible choices and assumptions

1. **Zero-dependency pure-Rust text matching in `definitions.rs` vs adding `regex` dev-dependency.**
   - Assumption: Pure-Rust ASCII word-boundary and phrase matching helpers (matching `managym/tests/conformance_tests.rs`) are sufficient for all four phrasing lints, keep `managym/cards/Cargo.toml` and `Cargo.lock` untouched, and avoid extra compile time.
   - Reversible: Adding `regex` to `[dev-dependencies]` later is trivial if future lints need complex grammars.

2. **Updating the 4 legacy `vow.*` `OnceEachTurn` + `"one or more"` cards to `per: "Batch"` vs exempting `OnceEachTurn` in Rule 4.**
   - Assumption: 18 other `OnceEachTurn` + `"one or more"` cards in the catalog already set `per: "Batch"` and `managym/src/flow/triggers.rs` already implements `Per::Batch` (`EventKind::Simultaneous`) for `EntersTheBattlefield`, `Sacrificed`, and `PutIntoGraveyard`. Updating `vow.anje_maid_of_dishonor`, `vow.blood_hypnotist`, `vow.crawling_infestation`, and `vow.welcoming_vampire` keeps the lint rule clean with zero allowlist entries.
   - Reversible: If `vow` tests or `bench_states` show any regression from moving those 4 triggers to `Simultaneous`, revert the `vow.json` edits and check `OnceEachTurn` as equivalent in Rule 4.

3. **Hosting the new lints inside `managym/cards/tests/cards/definitions.rs` (inline `mod oracle_lints`) vs a new `tests/cards/*.rs` file.**
   - Assumption: Keeps `scripts/card_tests.py` (`CATALOG_MODULES`) untouched and matches the task Goal and Verification (`definitions::*`).
   - Reversible: Can be split out into a `CATALOG_MODULES` file later if `definitions.rs` grows further.
