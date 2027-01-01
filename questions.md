# Questions and assumptions

Concept review of the plan, 2026-12-31 (headless; simpler option taken each time).

- **Lock name.** The Task brief says `/tmp/manabot-local-native.lock`; `managym/AGENTS.md` says `/tmp/manabot-native-build.lock`. Hold both with local-native outermost. Native-build outermost deadlocked against another checkout during pass 1.
- **`regular_upkeep_skipped` dropped.** Assumed acceptable that "regular upkeep skipped, Obeka connects, Paradox Haze attached" treats the first upkeep-only phase as not the turn's first until a `history.upkeeps` counter lands at `0.5.0`. No catalog card skips an upkeep.
- **Digest shape ships once.** `{"upkeep_only": n}` inside `additional_combats` becomes the state-hash shape for upkeep-only phases without a `MATCH_STATE_HASH_VERSION` bump. Assumed fine; changing it later needs the bump.
- **Obeka's rulings were not read.** The local Scryfall snapshot carries no rulings and `managym/tests/fixtures/oracle_rulings/otj.jsonl` has no Obeka rows yet. The plan's "5 rulings" and "ruling #5" come from the plan author; `implement` must take the text from the ledger refresh, not from memory.
- Moved the before-attackers check beside the combat-damage check on TurnState to keep turn progress in one place. The engine uses a 32-bit PhaseKind, so the optional phase is not a one-byte field as estimated. Check existing size gates.
- Pass 2 keeps the existing judge census scope. Both Obeka answers are cited at the card tests. The judge ledger would reject them as stale, and expanding the set list changes the project-wide census.
- Pass 3 uses the atomic installer from scripts/build_managym_extension.py with --release removed in memory to respect the implement step’s debug-only constraint. Seeded printings via refresh(definitions=...) from authored IDs before building because Rust embeds the TSV. Verify through the normal native refresh command after building.
- Compress assumes the unshipped Obeka authoring shape can change. Use AdditionalStep::UpkeepAfterPhase instead of a flag that also admits an unsupported end step. Keep the two existing step names, omitted count, and saved schedule keys. Keep legacy combat-before-repeat policy ordering for games without Obeka.
