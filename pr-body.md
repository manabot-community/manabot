Adds the remaining 26 Wilds of Eldraine creatures to `woe.json` (WOE: 237 → 263) along with the three engine mechanisms they still needed on current `main`: chosen-number power/toughness matching for Talion, CR 201.2b unique-name permanent matching (with lazy raw-`NameId` target-list indexing) for Yenna, and pool-gated per-object turn damage tracking + cross-consumer projection for Tangled Colony.

<!-- loopflow:task-pr-context:start -->
> [!NOTE]
> **Task:** WOE 8 — WOE creatures part 4 of 4 (26 cards) · c793e9
> **PR lifecycle:** The pull request is published for review; no Task settlement is requested.
<!-- loopflow:task-pr-context:end -->

## What changes

- **26 WOE creatures added** (WOE: 237 → 263), with printings in `woe.tsv`, Scryfall fixture rows, Oracle ruling ledger rows, and directed tests in `managym/cards/tests/cards/woe.rs`. (`token.sorcerer_role`, multi-host `CreateToken` batching, and resolution-locked `Modification::SpellCost` already landed on `main` before the final merge; this branch adds the cards, tests, and rulings that exercise them.)
- **Talion, the Kindly Lord:** two new `SourceRelation` variants, `PowerEqualsChosenNumber` and `ToughnessEqualsChosenNumber`, gated by `PredicateTarget::has_pt` (CR 208.3) so noncreature spells without printed P/T never match while Vehicles and CDA creatures on the stack do.
- **Yenna, Redtooth Regent:** new `SourceRelation::SharesNameWithAnotherPermanentYouControl` (CR 201.2b split-name matching, excluding the candidate itself and ignoring opponents' permanents). `TargetNames` in `managym/src/flow/statics.rs` defers building its sorted raw-`NameId` (`NameId::raw`) owner index until candidate 2, preserving live resolution rechecks (CR 608.2b) and avoiding priority-check overhead.
- **Tangled Colony:** new `ObjectProperty::DamageDealtThisTurn`, backed by pool-gated `TurnState::damage_received_this_turn` (`HistoryMask::DAMAGE_RECEIVED_AMOUNT`, keyed by exact `ObjectId`). The total survives regeneration (CR 701.19a) and departure (LKI, CR 608.2h), clears at cleanup, and does zero work in matches without a reader.
- **Projection:** additive `damage_received_this_turn` field (omitted when zero) across `Observation`, `Experience` (`protocol/experience-v1.schema.json`), Python bindings (`managym/__init__.pyi`, `tests/public_api.json`), `PolicyInput` (`TextTerm::DamageReceivedThisTurn`, both `card_frames` layouts), `text_observation.py`, and Academy (`types.ts`, `badges.ts`, `badges.test.ts`).
- **Stress benchmarks:** five WOE cohorts in `managym/examples/bench_states/woe_roles.rs` (`woe-sewer`, `woe-yenna`, `woe-will`, `woe-talion`, `woe-colony`).

**Model footprint:** three `SourceRelation` variants, one `ObjectProperty` variant, one `HistoryMask` bit, one `Option<Arc<Vec<(ObjectId, u32)>>>` field on `TurnState`, and one `PolicyInput` `TextTerm`. Nothing is added to `Permanent` or `PermanentLki`.

**Local benchmarks (mini-heart, macOS arm64, uninstrumented release, one `/usr/bin/time -l` run each at `059796308` vs parent `008d0a315`):**
- `bench_steps`: −0.639% retired instructions (`25,932,777,209 → 25,767,077,874`), digest `143573614047661880` unchanged.
- `bench_search`: −0.109% retired instructions (`273,967,866,789 → 273,670,244,548`), all three seed digests and BLAKE3 score digests unchanged.
- `woe-yenna` activation probe (`n = 64`): `103.33 → 44.75 µs` (2.31× faster); priority actions `1.88/1.38/1.46/1.50 µs` at sizes 4/8/16/32.
- Treat local timings as parity evidence under host contention; paired Linux `Engine Budget` CI is the timing gate.

## Risks and limits

- Every WOE ruling for these 26 cards has a witness (`rulings_census.py --set woe`: 0 missing/stale; `judge_qa_census.py check`: 0 missing/stale).
- `academy/ui` `check` and `test` could not run locally because `academy/ui/node_modules` is absent; CI is the first run.
- Re-running local Python tests after the final `c0ffa10c8` sync requires rebuilding `managym/_managym.cpython-313-darwin.so`.

## Pre-merge CI gates

- `Engine Budget` paired Linux timing on CI.
- `Academy UI` `check` and `test` covering `damage_received_this_turn` types and Inspect badge rendering.
