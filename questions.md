# Assumptions & passed-over choices (`edec8c`)

1. **Full-catalog `judge_qa_census.py` gate vs backlog (`check` vs `mine`):**
   - **Chosen:** Keep `SETS = ("fdn", "tla", "fra", "hob")`, `FOUNDATIONS_COLUMNS`, and `QUIZ_COLUMNS` as the mandatory zero-missing gate in `check`, while expanding `mine` (default) and `check` row admission to the full live catalog (964 playable questions after resolving front/back/inset/split names). `check` validates every curated full-catalog row and prints the unmined catalog count.
   - **Passed over:** Making all 964 full-catalog questions immediately mandatory in `check`, which would break `test_real_catalog_judge_qa_ledger_is_closed` and CI `python_unit` unless ~880 unrelated questions were triaged in one Task.

2. **Cross-card ruling transfer location:**
   - **Chosen:** Add `--transfer` mode directly to `scripts/rulings_census.py` (offline, zero network calls), reusing `ledger()`, `*.none.txt` parsing, `tests/infra/test_rulings_census.py`, and existing `scripts/verify_plan.py` / CI routing.
   - **Passed over:** Creating a separate `scripts/ruling_transfer.py` script that would duplicate shard loading and require new CI selection wiring.

3. **`external_census.py` pre-existing baseline on `main`:**
   - **Chosen:** Add `cards/replacement/ShieldCounterTest.java` to `XMAGE_SUITES` (all 4 tests covered) and add curated CR 615.12 / prevention / redirection scenarios from `ConditionalPreventionTest.java`, `HarmsWayRedirectDamageTest.java`, and `PantherHabitTest.java` / `PreventDamageRemoveCountersTest.java` to `external_scenarios.jsonl`. Verify zero missing/stale rows for every touched XMage file without triaging the 280 pre-existing missing and 17 stale rows on `main` from unrelated card sets.
   - **Passed over:** Triaging all 297 unrelated pre-existing `external_census.py` deltas on `main`.

4. **Census vocabulary and filters (concept review, plan pass):**
   - **Chosen:** `required` (closed gate, was `in_scope`) and `candidate` (full catalog, was planned as `playable`); `mine --card NAME` instead of `--rule PREFIX`; no `--scope` flag.
   - **Passed over:** Keeping `in_scope`, which collides with the `out-of-scope` row status once rows exist outside the gate; a rule filter, which matches nothing because 949 of 964 candidates carry no citations.

5. **Transfer report size:**
   - **Chosen:** Default family ceiling of 25 cards (`--max-family N`), sparse threshold fixed at `<= 1` ruling.
   - **Passed over:** An uncapped default (2,124 target lines) and a `--max-rulings` flag.


6. **Catalog stream and native checks (implementation pass 1).** The initial two reads exceeded the timing target on the loaded host. Both censuses now share external_census.catalog_cards and face_names. catalog_faces retains its strict XMage behavior. Judge --card compares catalog keys so either half matches combined links. The current managym/AGENTS.md specifies /tmp/manabot-native-build.lock and CARGO_BUILD_JOBS=2, superseding the plan's older lock and job count. Two 45s lock waits timed out. Leave Rust execution to the next pass or CI.

7. **New Way Forward timing (pass 1b).** Record 4380#q17, 4383#q12 and 4386#q14 under CR 704.3, the rule that puts state-based actions before waiting triggers and applies all losses simultaneously. CR 615.6 explains why prevention triggers the ability. The two draw answers share the six-damage, three-card-library witness. The other combat uses two 5/5 Tolarian Terrors in place of generic Elephant tokens. The choice of a damage source does not target.

8. **XMage substitutions (pass 2).** Use Stomp for the two unpreventable burn spells. Redirect it to a shielded Runeclaw Bear so prevention at the destination would change the outcome. Panther Habit's CR 615.12 row follows the existing Doubling Season precedent and tests the counter effect using Anti-Venom, including five marked damage and five counters before lethal is checked. Equipment attachment remains outside that witness. Oathsworn Knight, Undergrowth Champion and Protean Hydra need their card definitions. The three topic suites remain curated and only ShieldCounterTest joins whole-file discovery.

9. **Continuous modifications and transfer data (pass 3).** Group temporary ApplyContinuous effects with matching StaticAbility::Continuous/<Modification> families and inspect granted statics too. JSON targets map keys to counts and cousins map keys to summaries. The current 7,463 cards each have either rulings or a none entry. In text, reserve “none” for confirmed zero-ruling entries, showing “0 rulings” for a new card awaiting ledger coverage.

10. **Verification (pass 4).** Keep the README's illustrative count as catalog totals continue to change. Under host contention Judge check, mine and transfer took 18.11, 6.95 and 10.03 wall seconds (0.74, 0.69 and 0.81 CPU seconds). Defer the two-second wall target to a quieter host. The same native build held the lock throughout verification. Run these from the root when available. The filter covers all new references, the whole Harm's Way module after its helper change and the five rules checks.

```sh
.lf/scratch/native fmt --all -- --check
set -- -p managym-cards --test a_c --test d_g --test h_l --test m --test s_z --test tdm --test vow -p managym --test rules_tests
.lf/scratch/native test --locked --no-run "$@" &&
.lf/scratch/native nextest run --locked --profile ci --ignore-default-filter --test-threads 2 "$@" -E "$(cat .lf/scratch/pass4-filter)"
```

11. **Compression.** Preserve the current CLI, candidate order, mandatory coverage, reports and ledger references. Treat the internal Python selection helpers as private to the census and its tests. The saved pass 4 reports provide a byte comparison for unmined questions and transfer text.

Compression verification. All 11 selected Judge and ruling transfer pytest cases passed. Both mine --unmined (891 lines) and --transfer (54 families) match the saved pass 4 reports byte for byte. rustfmt --edition 2021 --check passed on snc.rs. Both 45-second lock waits for the s_z prebuild exited 75 before Cargo ran. CI still needs to run the five Disciplined Duelist / shield cases, including disciplined_duelist_enters_with_a_shield_counter in addition to the pass 4 filter.

12. **Judge 4344#q1, Containment Priest vs ninjutsued Kaito (QA).** The column says Kaito is not exiled; the engine exiles him. Chosen: keep the engine, since CR 306.5b counters make him a creature and 616.1f / 616.2 then apply Priest, and record a `disagreement` on the row. Passed over: filing an engine bug with an ignored witness asserting the column's answer. Worth a rules-savvy second look; flipping it means an engine change.
13. **QA filter errors.** `mine --card/--set` and `--transfer --primitive` with no match in the catalog now exit 1 instead of printing nothing.
