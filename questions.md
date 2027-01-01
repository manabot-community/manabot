# Questions and assumptions

Concept review of the plan, 2026-12-31 (headless; simpler option taken each time).

- **Lock name.** The Task brief says `/tmp/manabot-local-native.lock`; `managym/AGENTS.md` says `/tmp/manabot-native-build.lock`. Assumed: hold both, AGENTS lock outermost. Which one is retired?
- **`regular_upkeep_skipped` dropped.** Assumed acceptable that "regular upkeep skipped, Obeka connects, Paradox Haze attached" treats the first upkeep-only phase as not the turn's first until a `history.upkeeps` counter lands at `0.5.0`. No catalog card skips an upkeep.
- **Digest shape ships once.** `{"upkeep_only": n}` inside `additional_combats` becomes the state-hash shape for upkeep-only phases without a `MATCH_STATE_HASH_VERSION` bump. Assumed fine; changing it later needs the bump.
- **Obeka's rulings were not read.** The local Scryfall snapshot carries no rulings and `managym/tests/fixtures/oracle_rulings/otj.jsonl` has no Obeka rows yet. The plan's "5 rulings" and "ruling #5" come from the plan author; `implement` must take the text from the ledger refresh, not from memory.
