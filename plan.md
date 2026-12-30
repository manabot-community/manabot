# LCI 2 — Enchantments, Artifacts, Lands & Planeswalkers (33 cards)

Task `224df1`: Implement 33 Standard-legal paper cards from *The Lost Caverns of Ixalan* (LCI) on base `045b369059`.

## Engine-performance-review pass 2 — advance

Verified `a39ff7ed3e` (no code edits in review) against both pass 1 (`17021afaf8`) and fresh workspace base (`933554deaa`). Source mtimes strictly precede the uninstrumented release builds and opposite-order triples in `.lf/scratch/engine-subtypes/`.

- **What held (speedup & profile):**
  - `bench_search` retired instructions dropped **−0.1153%** (−330.3M mean; −310.0M and −350.5M consistently across both opposite-order pairs) vs `17021afaf8`, landing at **−0.0187%** (−53.6M mean; `286,012,015,772` / `286,381,553,096` vs base `286,005,077,673` / `286,495,653,436`) — fully erasing the original +0.468% (+1.34B) LCI search regression and beating base on wall time in both pairs (`23.136s`/`24.583s` vs `23.281s`/`24.804s`, worst `0.550s`/`0.592s` vs `0.558s`/`0.602s`).
  - `bench_steps` retired instructions landed at **−0.3953%** (−104.1M mean) vs `933554deaa` base and **−0.1024%** (−26.9M mean; mixed +2.8M / −56.6M) vs `17021afaf8`.
  - Fresh 20s 1ms `sample` on uninstrumented `bench_search` (`.lf/scratch/engine-subtypes/after-search.sample`, 15,000 main-thread samples) eliminated the remaining subtype-lookup overhead: `added_creature_types` `9` (base) → `19` (`17021afaf8`) → `0` (`a39ff7ed3e`), `off_battlefield_matcher` `72` → `89` → `68`, `stack_spell_has_added_subtypes` `0` → `1` → `0`.
- **What held (semantic parity & invariants):**
  - Exact non-timing parity across all 6 `bench_steps` runs (512 games, 119,452 decisions, 0 caps, digest `143573614047661880`), all 6 `bench_search` runs + sample run (seeds 1–3, exact action counts, 6,400 / 6,912 / 6,464 sims, 0 caps, digests `315857608085864485`, `4742163620004439216`, `17561986124750677614`, full BLAKE3 score hashes), and all 486 `bench_states` rows (digest `b315dc3be9181a76056ac4aed9c6f4582adb007b92ec20f79880c8030c7bee02`, no LCI-introduced superlinear growth).
  - Audited `EffectRecords` mutation paths (`push`, `extend`, `bind_next_spell`, `retain`/`retain_remapped`, `begin_*`, damage shields): `has_added_subtypes` is kept strictly derived on every write/removal. Debug tests independently verified on `a39ff7ed3e`: `effect_records_tests` 7/7, `cache_tests::` 63/63, `h_l` `the_tomb_of_aclazotz` 3/3, plus compile-time `size_of` layout assertions.
- **Ruled out / deferred (no worthwhile LCI headroom remaining):**
  - CR 502.4 untap event drain (`flow/tick.rs`): empty queue already fast-pathed; Calendar requires pre-upkeep timing.
  - `tomb-permissions` multi-grant search width: folding independent `PlayRoute::Static` slots would alter serialized `Command`s, action ordering, and digests; pre-existing redundant `cast_keyword` board read already filed in `.lf/wave/engine/research/static-play-permissions-2026-12.md`.
  - `cave-producers` distinct mana spend observation scaling: pre-existing `flow/mana.rs` hotspot reproduced on base, already filed in `.lf/wave/engine/research/mana-producers-2026-12.md`.
  - Remaining top search leaves (`priority_actions`, `memmove`, `evaluate_board`, `fold_action_space`): shared pre-existing engine costs outside LCI scope.
  - Paired Linux CI `Engine Budget` timing: deferred to CI.

## Engine-implement pass 2 — advance

`a39ff7ed3e` summarizes AddSubtypes on push and retention to skip unrelated object reads and stack scans. All 11 focused debug tests and formatting passed. Two opposite-order Mac triples under both native locks with the same build settings as card-perf reduced mean retired instructions by 0.1153% search (310M and 351M fewer) and 0.1024% steps (mixed direction) vs `17021afaf8`, and 0.0187% search and 0.3953% steps vs a fresh `933554deaa` archive. Search is within run variation of base. All ordinary non-timing fields including full score hashes and all 486 constructed rows match the digests below. Fresh 20 s search sample at 1 ms (15,000 main-thread samples) saw added_creature_types 19 → 0, off_battlefield_matcher 89 → 68, stack_spell_has_added_subtypes 1 → 0. See `.lf/scratch/engine-subtypes/comparison.log` and `after-search.sample`. No remaining profiled LCI regression. Paired Linux timing stays with CI Engine Budget.

## Engine-measure at `1bd0d85ec0`

Engine-implement complete at `17021afaf8` — skipped unnecessary subtype scans and controller lookups, 17 focused debug tests passed. Two opposite-order Mac pairs vs the pre-change binaries averaged −0.341% search and +0.225% steps retired instructions (vs saved `933554deaa` base +0.116% and −0.339% respectively). All ordinary non-timing fields and 486 constructed rows matched, including the digest below. Keep the change. Logs in `.lf/scratch/engine-implement/comparison.log`. No further profiled slice.

### Measurements

Reused the card-perf baseline and ran a fresh head/base pair on this Mac with the same two locks, sccache, two build jobs, two Rayon threads and workspace selection documented below. The base was a fresh archive of `managym` and `content`. Ran uninstrumented release binaries directly under `/usr/bin/time -l`. Timings exclude lock waits. Logs, profiles and diagnostic scripts are in `.lf/scratch/engine-measure/`.

| Ordinary workload | Base instructions | Head instructions | Change | Base / head wall metric |
| --- | ---: | ---: | ---: | --- |
| Steps | 26,307,194,349 | 26,185,178,835 | −0.464% | 60,295 / 60,881 steps/s |
| Search | 285,972,595,010 | 287,317,075,769 | +0.470% | 23.711 / 24.431 s |

All non-timing fields matched the previous two pairs, including ordered action counts and full score hashes. No caps. Steps digest `143573614047661880` over 119,452 decisions in 512 games. Search seeds 1–3 returned `315857608085864485`, `4742163620004439216`, `17561986124750677614` over 40 decisions each and 6,400 / 6,912 / 6,464 simulations.

- Separate `sample` runs at 1 ms for the first second of steps and 20 seconds of search also matched. Steps led with `Observation::permanent_data` (63/721 base, 57/708 head) and memmove (45, 53). Search had 14,900 / 14,854 main-thread samples. Leading individual leaf symbols were `priority_actions` (532 / 538), memmove (499 / 483) and board evaluation (350 / 326). No evidence for changing those shared paths here.
- The layer card matcher had 25 / 63 leaf samples and `added_creature_types` 9 / 14. All 14 head samples came through the matcher. The new `stack_spell_has_added_subtypes` had 15, 13 from `unpriced_spell_cost_with` and two from `payable_spell_branch`. Small sample counts locate the calls but cannot attribute the full 1.34B extra instructions.
- In a separate temporary head archive, `count.py` added frequency counters only. Both workloads matched all non-timing fields. Search made 4,417,060 stack checks, 3,960,428 with empty effects or an empty stack, zero hits. All 8,214,869 visible subtype candidate checks had empty global vectors and zero effects on the object. Only 2,937,060 had an entirely empty table. Avoid controller lookup even when unrelated effects exist. Steps including warmup showed 316,217 stack checks and 204,071 candidate checks, again no additions. No counter-build times entered the comparison.
- Repeated the seven-state command below and two allocation passes. All 486 rows agreed on work and outputs, digest `b315dc3be9181a76056ac4aed9c6f4582adb007b92ec20f79880c8030c7bee02`. Allocation totals varied in 54 rows between repeats of the same binary, so use work counts and behavior digests for parity.

### Scope decisions

- **Untap.** The search sample has 113 inclusive samples directly from `perform_turn_based_actions` into `drain_pending_events`. Only 26 are from the added untap site (return offset +13768 after `untap_permanent`, confirmed with `llvm-objdump`). The other 87 are at +2812. The drain already skips empty queues. Pending untaps still need matching, and Calendar reads the step before upkeep. The inclusive cost does not show duplicate work. Keep the CR 502.4 boundary.
- **Tomb.** At N=16 with one, two and three grants, action generation took 6.54 / 11.67 / 16.88 µs, with 18 / 34 / 50 actions and no board builds. Search took 3.32 / 7.91 / 13.78 ms for 72 / 136 / 200 simulations. All of these short fixture simulations hit the configured cap. Three-grant action enumeration took 4.9 / 9.2 / 16.9 µs at N=4/8/16. The extra search width is real. Each `PlayRoute::Static` names a slot, `priority_play_routes` names overlapping routes, and `spend_play_route` records the selected one. Folding three offers into one would change serialized Commands, action order, simulation counts and the recipe digest. Withdraw the earlier 18-action target for this performance pass. Keep the three-cast witness and every independent route.
- **Other boards.** Median µs at N=4/8/16 for Jewel final choice 26.8 / 46.8 / 68.7, Locus resolution 20.7 / 29.3 / 44.9, Calendar transition 12.6 / 13.6 / 16.5 and Twists order pick 10.2 / 10.6 / 11.8. No runaway per-choice work here. Distinct mana spend observation again rises to 33.6 µs versus 6.5 for basics. The existing [engine-performance follow-up](../wave/engine/research/mana-producers-2026-12.md) reproduces that behavior on base. No global optimization in this batch.

The Tomb-only search profile (sizes 4 through 16) also showed 25/528 samples computing the board below a second permission read in `cast_keyword`. This path precedes the batch. Filed [static play permission reads](../wave/engine/research/static-play-permissions-2026-12.md) under engine-performance with the Serra Paragon control and the completed-payment check.

## Card-perf at `b6c340e53b` — optimize

### Ordinary play

Workspace and merge base `933554deaa` (archived `managym` and `content`) vs `b6c340e53b`. On this arm64 MacBook, ran each build and measurement sequentially through both `/usr/bin/lockf -k /tmp/manabot-local-native.lock` and `/usr/bin/lockf -k /tmp/manabot-native-build.lock`, Cargo-configured sccache, `CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=2`. Same workspace defaults on each side, `cargo build --locked --release --example bench_steps --example bench_search --manifest-path managym/Cargo.toml`, no benchmark feature. Ran the binaries directly with `/usr/bin/time -l` in head/base then base/head order. Counts include startup and warmup. Paired Linux timing remains with CI Engine Budget.

| Workload | Base retired instructions, two runs | Branch retired instructions, two runs | Mean change |
| --- | ---: | ---: | ---: |
| bench_steps | 26,313,216,372 / 26,273,296,030 | 26,169,024,830 / 26,134,448,241 | −0.538% |
| bench_search | 286,014,575,934 / 285,929,784,696 | 287,344,547,934 / 287,278,979,096 | +0.468% |

- Every non-timing output matched across both orders, including action counts and full score hashes. Steps 512 games, 119,452 decisions, no caps, digest `143573614047661880`. Search seeds 1–3 each completed 40 decisions with 6,400 / 6,912 / 6,464 simulations, no caps, digests `315857608085864485`, `4742163620004439216`, `17561986124750677614`.
- Local steps/s base 60,343 / 62,267 and branch 62,565 / 62,408. Search totals base 23.495 / 23.184 s and branch 25.004 / 23.398 s. Worst replies 0.562 / 0.569 vs 0.808 / 0.564 s. The contended host makes wall time secondary. Search retired an additional 1.330B and 1.349B instructions (+0.465% and +0.472%) with the same work.
- Profile before assigning cause. `flow/statics.rs` now scans spells in `stack_spell_has_added_subtypes` even with an empty effects table, and subtype predicates consult `spell_controller` even without global or per-object grants. Check an empty-effects fast path while preserving the Tomb's Vampire spell and global grants. Also check the cost of the extra untap event drain in `flow/tick.rs`, keeping CR 502.4 timing. Neither hypothesis is isolated by these aggregate counts.

### Constructed boards

```sh
cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- jewel-craft locus-copy calendar-untap twists-explore cave-producers basic-producers tomb-permissions --sizes 4,8,16
```

Same locks and job limits. Timed medians of three per cell in µs, triples in N order. All 486 rows completed. Separate `--allocations` pass matched digest `b315dc3be9181a76056ac4aed9c6f4582adb007b92ec20f79880c8030c7bee02`. Raw logs are local in `.lf/scratch/card-perf/`.

| Recipe | Timed steps or layers in µs | Work and interpretation |
| --- | --- | --- |
| jewel-craft | Activation 12.8 / 12.5 / 16.9, first pick 6.5 / 8.2 / 12.3, middle 6.2 / 8.2 / 11.8, final selection and commit 26.1 / 41.2 / 64.7 | N tapped, counter-distinguished Elves plus N named graveyard cards. 8 / 16 / 32 first picks, one activation plan. Midpoint has N remaining plus stop. Last pick has two choices and two board builds. N=12 separately offered 24. No subset enumeration. |
| locus-copy | Craft resolution 20.1 / 28.3 / 44.8, cold characteristics 2.1 / 3.2 / 5.5, actions 1.4 / 2.6 / 4.7, retarget 16.2 / 16.0 / 18.9 | Real Craft with N Zookeeper Mechans, 2N inherited abilities, N targeted activations plus pass, one cold board per size. N=12 also returned 24 abilities. |
| calendar-untap | End-step pass through upkeep 12.8 / 13.5 / 16.7, also 20.4 / 21.5 / 22.7 at N=20/30/40 | One source, one trigger and zero board builds throughout. Resolution checked N − floor(N/4) time counters with stun. |
| twists-explore | Initial resolution 12.2 / 14.5 / 19.3, order pick 10.1 / 10.7 / 11.9, first scry 14.1 / 14.7 / 20.0, last 18.1 / 20.6 / 27.3 | Both Maps reached N ordering offers. Sequential choices, no factorial list. The two-copy ruling test requires an ordering decision. Search at order 129 / 282 / 713 µs for 16 / 32 / 64 simulations. |
| cave-producers vs basic-producers | Cast 14.4 / 19.2 / 41.2 vs 9.8 / 10.0 / 11.5, spend observation 8.5 / 13.1 / 33.8 vs 5.0 / 6.4 / 6.2 | N distinguished basics plus two readers give 6 / 10 / 18 spend choices. Replacing both readers with basics keeps two choices. One payment plan throughout. See engine-performance below. |
| tomb-permissions | Actions with one grant 2.7 / 3.8 / 6.7, two 3.8 / 6.5 / 11.7, three 5.8 / 9.1 / 16.7 | N distinct creatures with a top Forest playable after The Belligerent attacks. At N=16 the same cards produce 16 / 32 / 48 casts plus land and pass for one / two / three Tomb activations. Search takes 3.39 / 7.99 / 13.98 ms for 72 / 136 / 200 simulations. |

**Search width.** First-pick Jewel search costs 273 / 721 / 2,013 µs for 32 / 64 / 128 simulations, and Locus priority costs 782 / 1,761 / 4,616 µs for 20 / 36 / 68. Both grow faster than N across a full reply because each simulation also sees a larger board. Jewel's final-pick search spans 36 / 384 / 1,337 payment calls in eight simulations as different donor abilities come online, while the single last selection takes 5 / 16 / 22. Keep per-decision work separate from reply width. No reason to cap choices.

### engine-performance follow-up

Filed [distinct mana producers](../wave/engine/research/mana-producers-2026-12.md) in the Engine wave, with reproducer and acceptance checks. No additional Work. At 10 / 18 / 34 origins, spend observation took 14.4 / 35.3 / 156.0 µs. A temporary copy of the recipe on the archived base used Barracks of the Thousand plus Island and alternating Plains/Islands, reproducing 17.6 / 37.8 / 161.5 µs. Both basics controls stayed below 9 µs. The producer comparisons in `flow/mana.rs` predate this batch. Keep that general investigation outside the LCI optimization pass.

**Validation.** Both benchmark registry tests passed in release with two test threads. Cargo format and diff whitespace checks passed. The installed lf 0.16.1 rejects the workflow checker's legacy `lf list skill --json`. A temporary PATH adapter forwarded just that call to `lf skill ls --json`. The unchanged `uv run --no-sync python scripts/check_loopflow_workflows.py` then passed all seven graphs. No workflow or engine source changed.

## Compress handoff at `b6c340e53b`

Death triggers carry departed identities directly. Craft shares the exile reservation and arrival lookups. The card tests use explicit choices and shared play helpers. Five overlapping LCI scenarios were consolidated. The Calendar resolution check previously named `the_counters_arrive_when_the_upkeep_trigger_resolves` now lives in `untapping_in_your_untap_step_adds_one_counter_per_permanent`.

- Focused Rust checks passed with two build jobs and two test threads. LCI 241, XLN 62, catalog 68, observability 123, printings 4, conformance 6, rules 6 (Oracle, mechanic rulings and CR citations), engine 49 including 29 state edits. Four CR 603.10a doubler cases also passed during the cut. Changed files passed rustfmt and diff whitespace checks.
- Python handoff checks passed with the existing extension for the unchanged catalog and observation schema. Scryfall, coverage audit and input readings passed 93 tests together. The text observation label and field selection passed 20. Rust tests exercised the changed engine. No new printings or fixtures since the previous refresh.
- `coverage.py report --batch .lf/scratch/batch.tsv` covered 33/33 in five slices with no problems. LCI and XLN snapshot `2026-12-29T22:00:34.236+00:00` covered 111 cards and 353 rulings, 331 tested, 22 out of scope, none ignored, needing work, missing or stale. Judge Q&A found 70 in scope, 66 tested, one blocked, three out of scope, zero missing or stale rows.

## Operational constraints & reconciliation

- **Reconciled on `045b369059`**: 0 of the 33 assigned Oracle IDs are currently in `managym/cards/src/printings/*.tsv`. All 33 are unblocked and assigned in `.lf/scratch/batch.tsv` (32 first-printed in `lci` → `managym/cards/data/lci.json` & `managym/cards/tests/cards/lci.rs` under `--test h_l`; 1 reprint `Growing Rites of Itlimoc // Itlimoc, Cradle of the Sun` first-printed in `xln` → `managym/cards/data/xln.json` & `managym/cards/tests/cards/xln.rs` under `--test s_z`).
- **Local host & lock**: Run all native builds, tests, measurements, and extension rebuilds on this MacBook using `uv run`, `sccache`, the local Scryfall bulk snapshot `/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz`, and the shared local native lock:
  ```sh
  /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 <cmd>
  ```
  Always release the lock between commands, bound test execution with `--test-threads 2`, use bounded fixtures only, and never induce artificial load.
- **0.4.x compatibility**: Append new enum variants (`CounterKind::Bore`, `CounterKind::Dread`, `ObjectProperty::PermanentTypes`, `ReplacementEffect::ExploreInstead`, `PaymentCost::Craft`, `Toward::Craft`) and use `#[serde(default, skip_serializing_if = ...)]` on all new opt-in struct/variant fields so unrelated cards keep byte-identical definitions, digests, learning tokens, receipts, and Academy fixtures.
- **Coverage records & Limited closure**: `.lf/wave/coverage/review.jsonl` contains 0 LCI entries and stays untouched per `docs/development.md`. LCI is an in-flight Standard set (41 cards currently in `lci.json`, creatures/instants/sorceries handled by other Tasks); this PR does **not** close LCI's Limited target.
- **Cross-engine refactors flagged**: None. Every required primitive is local to `managym/state/`, `managym/src/flow/`, and existing observation/token/policy projections.

---

## Review targets

None — all Pass 3 targets met and verified at `76cb86bed2` (Pass 4, **advance**; nothing to change conceptually since Pass 3):

- **Target 1 (3 misclassified `out-of-scope` rulings) — MET**: Reclassified `lci.the_enigma_jewel` `afdca6868772` (`exiled_materials_stay_linked_through_a_control_change`), `lci.etalis_favor` `bc3fa4f7ab17` (`etalis_favor_fizzles_without_discovering_when_its_creature_dies`), and `lci.the_enigma_jewel` `29fd34317fdf` (`keyword_activated_abilities_count_as_craft_materials`) to `tested` in `managym/tests/fixtures/oracle_rulings/lci.jsonl` (`52b4fff1b6`).
- **Target 2 (Locus & Skullspore witnesses) — MET**: Added `a_mana_ability_is_not_copied` (CR 605.1a), `the_copy_may_choose_new_targets` (CR 707.10c) (`52b4fff1b6`), and `the_skullspore_nexus_reads_power_after_the_creature_is_exiled_in_response` (CR 608.2h) (`76cb86bed2`).
- **Target 3 (Millennium Calendar & Twists and Turns witnesses) — MET**: Added `untapping_outside_the_untap_step_adds_no_counters`, `the_counters_arrive_when_the_upkeep_trigger_resolves`, `twists_and_turns_does_not_replace_a_noncreature_explore`, and `twists_and_turns_scries_before_a_departed_creature_explores` (`76cb86bed2`).
- **Verified gates at `76cb86bed2`** (only `lci.rs` and `lci.jsonl` changed since `91a857c203`; zero engine/card JSON/Python changes):
  - `cargo fmt --all -- --check`: PASS.
  - `cargo test -p managym-cards --test h_l lci:: -- --test-threads 2`: 246/246 PASS (0 warnings).
  - `cargo test -p managym --test rules_tests -- oracle_rulings cr_citations mechanic_rulings --test-threads 2`: 6/6 PASS.
  - `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`: 33/33 assigned Oracle IDs across 5 slices, 0 problems.
  - `uv run --no-project python scripts/rulings_census.py --set lci --set xln`: 111 cards (76 with 353 rulings, 35 with none), 331 tested, 0 ignored, 0 needs, 22 out-of-scope, 0 missing, 0 stale.
  - `uv run --no-project python scripts/judge_qa_census.py check`: 0 missing, 0 stale.
  - `uv run python scripts/public_api.py check`: matches `tests/public_api.json`.
  - Unchanged since `91a857c203` (zero engine/JSON/Python diff): freshly rebuilt `managym/_managym.cpython-313-darwin.so`, `conformance_tests` 6/6, `printings::` 4/4, `catalog` 68/68, `observability` 123/123, `state_edit` 29/29, `s_z xln::` 62/62, and Python handoff `pytest` 352/352 (`test_check_scryfall.py`, `test_card_coverage_audit.py`, `test_text_observation.py`, `test_input_readings.py`, `test_admission.py`, `test_pinned_pilot.py`).

## Deferred findings

Below-bar notes for `ship-review` / future work (do not block LCI 2):

- **`PaymentCost::Craft` upper bound**: Currently stores `min: u8` only (sufficient for `The Enigma Jewel`'s "four or more"). Future LCI slices with exact-count Craft ("Craft with artifact") can append `#[serde(default, skip_serializing_if = "Option::is_none")] max: Option<u8>` patch-cleanly on `0.4.x`.
- **Pre-existing `ask_next_may_not_untap` sequential untap (`managym/src/flow/zones.rs:396`)**: Untouched by LCI 2; untaps `MayNotUntap` permanents individually before `untap_all_permanents`, which could split a simultaneous untap-step batch if combined with `The Millennium Calendar`.
- **`DerivedStatus::Departed::has_activated_ability` (`managym/src/flow/layers.rs:5356`)**: Returns `false` for departed objects (fine for Craft, which only inspects live permanents and graveyard cards); record `has_activated_ability` on `BattlefieldFacts` if a future LKI predicate reads it.
- **`Song of Stupefaction` CR 701.17b guard**: Enforced in card JSON (`If(CardsInLibrary >= 2, May(MillCards(2)))`) rather than centrally in `Effect::May(MillCards)` for all optional mill cards; consider centralizing if more optional-mill cards are added.
- **`stack_spell_has_added_subtypes` departed-spell check (`managym/src/flow/statics.rs:1706`)**: Checks live `self.state.stack_objects` only; if a spell cast under per-object `AddSubtypes` leaves the stack before a later `recorded_predicate_subtypes` check, `has_off_battlefield_creature_types()` returns `false` unless another stack spell also carries `AddSubtypes` (`SpellCast` fires while the spell is still live on the stack, so current callers are unaffected).

---

## Shared mechanisms

### 1. Distinct permanent types count (`ObjectProperty::PermanentTypes`)

- **Unlocks**: `Matzalantli, the Great Door // The Core` (`{4}, {T}: Transform ... Activate only if there are four or more permanent types among cards in your graveyard`).
- **CR rule & noun**: CR 205.2a — *permanent types* (artifact, battle, creature, enchantment, land, and planeswalker; instant, sorcery, and kindred are not permanent types even on a card that also has a permanent type such as a Kindred Enchantment).
- **External precedents**:
  - **Phase**: `crates/engine/src/game/casting.rs:8167` (`CoreType::PERMANENT_TYPES`, CR 110.4 enumeration) and `layers.rs:11756` (`any_permanent_type`).
  - **Forge**: `matzalantli_the_great_door_the_core.txt` (`Count$ValidGraveyard Card.YouOwn$CardTypesPermanent` dedicated permanent-type distinct counter).
  - **XMage**: `CardType.isPermanentType()` filter over graveyard cards' distinct card types (`MatzalantliTheGreatDoor`).
- **Single owner**: `ObjectProperty::PermanentTypes` in `managym/state/src/ability.rs` (appended after `CrewersThisTurn`). Do **not** overload `ObjectProperty::CardTypes` with a flag — permanent types are a distinct CR 205.2a set.
- **Managym choice**: Reuse `PropertyValue::Set([u32; PROPERTY_SET_WORDS])` masking `CardTypes` to `CardType::PERMANENT_TYPES` (Artifact, Battle, Creature, Enchantment, Land, Planeswalker) so `Aggregate::Distinct` unions bitmasks across `ObjectSelector::Each` in O(graveyard size) with zero heap allocations.
- **Consumer projection**: Serializes via `ObjectProperty::PermanentTypes` into definition-derived catalog tokens (`managym/src/cards/tokens.rs`) and `ability_description.rs` (`"permanent types"`). No new observation column or policy-input schema bump; both policy-input layouts consume it automatically through program tokens.
- **Rust test scenarios**:
  1. Graveyard with 4 distinct permanent types (e.g., Artifact, Creature, Enchantment, Land) activates transform; 3 permanent types + Instant + Sorcery does **not** qualify.
  2. Dual-type permanent card (e.g., Artifact Creature) contributes 2 permanent types; Kindred Enchantment (or Instant/Sorcery) contributes only its permanent type(s), never Kindred/Instant/Sorcery.
  3. Transforming keeps Matzalantli tapped (no untap, same permanent — CR 701.27a).

### 2. Batch-death last-known battlefield power (`DeathBatch` departed-LKI binding)

- **Unlocks**: `The Skullspore Nexus` (`Whenever one or more nontoken creatures you control die, create a green Fungus Dinosaur creature token with base power and toughness each equal to the total power of those creatures`).
- **CR rule & noun**: CR 603.2c (batch death trigger), CR 603.10a & CR 608.2h (last known information on the battlefield for creatures that died simultaneously).
- **External precedents**:
  - **Phase**: No dedicated Skullspore test; `triggers.rs` binds pre-departure LKI snapshots on zone-change triggers.
  - **Forge**: `the_skullspore_nexus.txt` (`TriggerCount$ValidLKI` / `Remembered` summing LKI battlefield power of dying nontoken creatures controlled by you).
  - **XMage**: `TheSkullsporeNexus.java` & `TheSkullsporeNexusTest.java` (`test_trigger`: Damnation kills a 6/6 Grave Titan, two 2/2 tokens, a 1/1 Butcher Ghoul with undying, and opponent's 2/2 Grizzly Bears → only 6 + 1 = 7/7 Fungus Dinosaur token; second Damnation after Butcher Ghoul returns as 2/2 with +1/+1 counter → 2/2 token; `test_costreduction_opp_card`: casting opponent's exiled Nexus reads *caster's* greatest creature power, not owner's).
- **Single owner**: `TriggerMember` / `member_remembered` in `managym/src/flow/triggers.rs` (currently `DeathBatch` at `triggers.rs:2569` collects `death.arrival`, so `ObjectSelector::Remembered` in `resolution.rs:1026` falls back to printed graveyard power instead of `self.object_lki(death.departed)`!).
- **Managym choice**: Carry both `departed` and `arrival` in `DeathBatch` matching (or bind `death.departed` in `member_remembered` for `Dies { per: Per::Batch }`, matching `Dies { per: Per::Object }` which binds `departed` for LKI reads). Verify no existing `Dies { per: Per::Batch }` card reads `Remembered` for graveyard moves (audited: `dsk`, `mh3`, `blb`, `fin`, `hob` batch-dies triggers do not read `Remembered`). `CreateToken.base_pt` evaluates `EffectValue::Property { of: Remembered, property: Power, aggregate: Sum }` (clamping negative totals to 0 per CR 107.1b) onto new `token.fungus_dinosaur_0_0_g` (`tlci` #12, `f92f2858-e524-4d23-b947-d4dff20e7f59`).
- **Consumer projection**: `Remembered` bindings already project via `TriggerOccurrence.remembered` into `Observation`, `PolicyInput` (both layouts), `text_observation`, and `Academy`. Fork/replay identity preserves exact `ObjectId` bindings.
- **Rust test scenarios**:
  1. XMage `test_trigger`: board wipe kills a buffed 6/6 (or creature with +1/+1 counters), a 1/1, a 2/2 token, and an opponent's 2/2 → creates one token with base P/T equal to sum of *last-known battlefield powers* of your nontoken creatures only (counters/pumps counted; tokens & opponent creatures excluded).
  2. Creature exiled from graveyard in response before trigger resolves still contributes its last-known battlefield power (CR 608.2h).
  3. Zero/negative total power creates a 0/0 token that dies to SBAs (CR 107.1b, 704.5f).
  4. XMage `test_costreduction_opp_card`: casting opponent's Nexus from exile reduces by caster's greatest creature power, and cost locks before mana abilities change power (CR 601.2f-g).
  5. Activated ability doubles power by giving `+X/+0` where `X` is current power at resolution (including negative power and subsequent buffs).

### 3. Multi-grant `PlayPermission` slot identity & stack-spell `AddSubtypes`

- **Unlocks**: `Tarrian's Journal // The Tomb of Aclazotz` (`{T}: You may cast a creature spell from your graveyard this turn. If you do, it enters with a finality counter on it and is a Vampire in addition to its other types`).
- **CR rule & noun**: CR 601.2a / 611.2a (one-shot casting permission created by an activated ability, and continuous subtype modification applying to the spell on the stack and the permanent it becomes, CR 400.7a).
- **External precedents**:
  - **Phase**: `crates/engine/src/game/casting.rs:3503` tracks per-grant `once_per_turn_source` independently per granted permission instance.
  - **Forge**: `tarrians_journal_the_tomb_of_aclazotz.txt` creates a distinct effect object per activation with its own `MayPlay` permission and spell/permanent subtype + finality counter entry modifier.
  - **XMage**: `TarriansJournal.java` & `TarriansJournalTest.java` (`testFunctionality`: casting non-Vampire `Kraken Hatchling` from graveyard via Tomb triggers `Edgar Markov` "Whenever you cast another Vampire spell" on the stack, enters as a Vampire with a finality counter).
- **Single owner**:
  1. `managym/src/flow/statics.rs:1255`: `granted_play_statics` currently passes hardcoded `slot = 255` for every player-scoped `Modification::GrantStatic(PlayPermission)` effect, causing two activations of the same `The Tomb of Aclazotz` in one turn to collide on `PlayRoute::Static { source, slot: 255 }` and block the second cast! Assign distinct slots (`255u8.saturating_sub(ordinal)` per `(player, source)` in creation order, bounded below printed statics) so each activation creates an independent `PlayLimit::OnceEachTurn` permission.
  2. `managym/src/flow/statics.rs:2485` (`off_battlefield_matcher` / `added_creature_types` / `spell_creature_types`): read per-object `Modification::AddSubtypes` from `self.state.effects` targeting `Affected::Object(spell_object)` so `PlayTerms.entry_modifications` applied via `push_object_effect` (`play.rs:5533`) make the spell a Vampire **while on the stack** (checked by `SpellCast` triggers and stack-targeting predicates) as well as on the battlefield. Fast path: skip scan when `self.state.effects` has no `Affected::Object` `AddSubtypes` (zero overhead on ordinary boards).
- **Managym choice**: Author Tomb's ability using existing `ApplyContinuous(Players(You), GrantStatic(PlayPermission { from: Zone(Graveyard, You), limit: OnceEachTurn, terms: { predicate: Creature, enters_with: Some(Finality), entry_modifications: [AddSubtypes(["Vampire"])] } }), EndOfTurn)`.
- **Consumer projection**: Stack spell's added Vampire subtype is visible in `Observation` stack-card rows, `PolicyInput` (both layouts), `text_observation`, and `Academy`; distinct `PlayRoute::Static` slots remain legal and distinguishable under `skip_trivial` when two permissions overlap (with deduplication when permissions are identical in terms/cost, keeping one available after the first is spent!).
- **Rust test scenarios**:
  1. XMage `TarriansJournalTest`: cast non-Vampire creature from graveyard → triggers a "Whenever you cast a Vampire spell" watcher on the stack, resolves as a Vampire in addition to its other types with a finality counter, and exiles instead of dying when destroyed (even after losing abilities).
  2. Double activation of Tomb in one turn (untap + activate again) allows casting two creature spells from graveyard that turn, and interacts cleanly with a second independent graveyard-cast permission.
  3. Permission applies to creature cards put into your graveyard *after* Tomb's ability resolves, obeys sorcery timing (flash still allows instant speed), and expires at cleanup.
  4. Front face: discarding an empty hand legally transforms Tarrian's Journal.

### 4. Explore replacement (`ProposedEvent::Explore` + `ReplacementEffect::ExploreInstead`)

- **Unlocks**: `Twists and Turns // Mycoid Maze` (`If a creature you control would explore, instead you scry 1, then that creature explores`).
- **CR rule & noun**: CR 701.44 (explore), CR 614.1a & CR 614.5 (replacement effects replacing a keyword action, each applying at most once per event), CR 616.1 (affected player orders multiple applicable replacements).
- **External precedents**:
  - **Phase**: `crates/engine/src/game/replacement.rs:2717` routes explore through replacement checking with departed-explorer LKI support (CR 701.44c).
  - **Forge**: `forge-game/src/main/java/forge/game/replacement/ReplaceExplore.java` & `twists_and_turns_mycoid_maze.txt` (`R:Event$ Explore | ValidExplorer$ Creature.YouCtrl | ReplaceWith$ DBScry` → `Scry 1` then `Explore Defined$ ReplacedCard`).
  - **XMage**: `TwistsAndTurns.java` (`GameEvent.EventType.EXPLORE` replaced by `Scry 1` then original explore).
- **Single owner**: Mirror `ReplacementEffect::ConniveInstead` (`managym/state/src/card.rs:2045`) and `ProposedEvent::Connive` (`managym/src/flow/proposed_event.rs:6071, 7668`) directly:
  - Add `ReplacementEffect::ExploreInstead { whose: Whose, predicate: CardPredicate, effects: Vec<Effect> }` in `managym/state/src/card.rs`.
  - Add `ProposedEvent::Explore { explorer: ObjectId, controller: PlayerId }` in `managym/src/flow/proposed_event.rs` and route `Effect::Explore` (`resolution.rs:6960`) through `EventBatch` so CR 614.5 tracks applied replacement identities across nested `Effect::Explore` calls inside the replacement body!
- **Managym choice**: Reuses the exact `ProposedEvent` batch + `applied` set machinery built for `ConniveInstead` (zero new decision kinds, complete CR 616.1 ordering when multiple replacements apply, exact LKI check for departed explorers per CR 701.44c).
- **Consumer projection**: Register `ReplacementEffect::ExploreInstead` in `record_vocabulary.rs`, `ability_description.rs`, `functioning_abilities.rs`, `mana/profile.rs`, `observability.rs`, and `policy_input` coverage. No new observation column or schema version.
- **Rust test scenarios**:
  1. Single `Twists and Turns`: creature you control explores → scry 1 first, then explores using the post-scry top card (scrying a land to top draws it; scrying a nonland to bottom reveals next card).
  2. Two copies of `Twists and Turns`: scry 1, then scry 1 again, then explore (CR 614.5 — neither applies a second time; CR 616.1 choice order if distinct).
  3. Negative cases: opponent's creature exploring is not replaced; a noncreature permanent exploring (CR 701.44c / Twists ruling) is not replaced; a creature that left the battlefield before exploring still explores using LKI (if it was a creature you controlled when it left, Twists replaces it; no +1/+1 counter placed, nonland may still go to graveyard).
  4. Empty library exploring still puts a +1/+1 counter; exploring twice in a row with nonland left on top reveals the same card again; transforming on 7th land checks intervening-if at trigger and resolution.

### 5. Simultaneous untap-step batch trigger (`TriggerCondition::BecomesUntapped` + untap-step `Simultaneous`)

- **Unlocks**: `The Millennium Calendar` (`Whenever you untap one or more permanents during your untap step, put that many time counters on The Millennium Calendar`).
- **CR rule & noun**: CR 502.3 (active player untaps all their untapping permanents simultaneously during their untap step), CR 503.1a & CR 502.4 (triggers firing during untap step wait until beginning of upkeep and go on the stack alongside upkeep triggers), CR 603.2c (batch trigger counting simultaneously untapped permanents).
- **External precedents**:
  - **Phase**: `crates/engine/src/game/triggers.rs:225` (`UntapStep` turn-based action triggers queue and wait until upkeep, CR 503.1a).
  - **Forge**: `the_millennium_calendar.txt` (`T:Mode$ UntapAll | ValidCards$ Permanent | ValidPlayer$ You | Phase$ Untap | PlayerTurn$ True` with `TriggerCount$Amount`).
  - **XMage**: `TheMillenniumCalendar.java` (`BatchTriggeredAbility<UntappedEvent>` filtering `Step.UNTAP` + active player) & `TheMillenniumCalendarTest.java` (`test_untap_effect_not_triggering`: untapping via `Aphetto Alchemist` during upkeep puts 0 counters; `test_untap_trigger`: untapping 10 tapped Raging Goblins during untap step puts 10 time counters in one trigger).
- **Single owner**: Extend `TriggerCondition::BecomesUntapped` in `managym/state/src/ability.rs:961` with opt-in default-omitted fields (preserving all existing digests/tokens!):
  ```rust
  BecomesUntapped {
      subject: TriggerSubject,
      #[author(default = Per::Object)]
      #[serde(default, skip_serializing_if = "Per::is_object")]
      per: Per,
      #[author(default = false)]
      #[serde(default, skip_serializing_if = "std::ops::Not::not")]
      during_your_untap_step: bool,
  }
  ```
  (Or `step: Option<TurnStep>` + `whose: Actor` if cleaner; `during_your_untap_step` or `While(AllOf([YourTurn, DuringUntapStep]))` — note `Condition::DuringUntapStep` composes cleanly with `TriggerCondition::While` AND keeps `BecomesUntapped { subject, per }` orthogonal! **Choice**: add `per: Per` (default `Per::Object`) to `BecomesUntapped` and `Condition::DuringUntapStep` to `Condition`, so `While { holds: AllOf([YourTurn, DuringUntapStep]), condition: BecomesUntapped { subject: Matching(controlled_by(You), ...), per: Batch } }` expresses CR 502.3 cleanly with zero duplicate vocabulary!)
- **Managym choice**:
  1. Wrap `untap_all_permanents` (`zones.rs:344`) in a `GameEvent::Simultaneous` batch (emitting individual `PermanentUntapped` inside it — matching how `BecomesTapped { per: Per::Batch }` works via `EventMask::of(EventKind::Simultaneous)`!). Only permanents that actually transitioned tapped → untapped (not stun-counter removals, CR 122.1d, and not already-untapped permanents) emit `PermanentUntapped`, so the batch count (`TriggerMember::Cards` / `TriggeringAmount`) is exact.
  2. Verify `tick.rs` leaves triggers fired during `StepKind::Untap` in `pending_triggers` until `StepKind::Upkeep` begins (CR 502.4, 503.1a), so players can order Millennium Calendar's untap trigger relative to "at the beginning of your upkeep" triggers!
  3. Calendar's third ability uses existing `TriggerCondition::State(Compare(Property(This, Counters(Time)) >= 1000))`; `Counters` uses `i32` (`permanent.rs:425`), so 1,000+ time counters work natively without overflow (use saturating addition on doubling if needed).
- **Consumer projection**: Register `Condition::DuringUntapStep` and `BecomesUntapped.per` in `ability_description.rs`, `record_vocabulary.rs`, `policy_input/words.rs` (if referenced), `observability.rs`, and `triggers.rs` `condition_event_kinds`. `TriggeringAmount` projects through existing `TriggerOccurrence` fields.
- **Rust test scenarios**:
  1. XMage `test_untap_trigger`: 4 tapped permanents untap during your untap step → triggers once, waits until upkeep (orderable with an upkeep trigger), puts 4 time counters on Calendar.
  2. Stun counter on a tapped permanent removes the stun counter instead of untapping → does **not** count toward the time counters put on Calendar (CR 122.1d).
  3. XMage `test_untap_effect_not_triggering`: untapping a permanent outside your untap step (or during opponent's untap step via `UntapsDuringOtherUntapSteps`) puts 0 counters.
  4. `{2}, {T}` doubles time counters (and interacts with counter doublers as `PutCounters`); reaching 1,000+ triggers state trigger (sacrifices Calendar, opponent loses 1,000 life); if the state trigger is countered while Calendar still has 1,000+ counters, it immediately triggers again (CR 603.8, WotC ruling).

### 6. Craft (`PaymentCost::Craft`, `CardPredicate.has_activated_ability`, craft exile-links, `HasActivatedAbilitiesOf.once_each_turn`, `ActivatesAbility.any_zone`)

- **Unlocks**: `The Enigma Jewel // Locus of Enlightenment` (`Craft with four or more nonlands with activated abilities {8}{U}`; `Locus of Enlightenment has each activated ability of the exiled cards used to craft it. You may activate each of those abilities only once each turn.`; `Whenever you activate an ability that isn't a mana ability, copy it. You may choose new targets for the copy.`).
- **CR rule & noun**:
  - CR 702.167a-c — *Craft*: `"[Cost], Exile this permanent, Exile [materials] from among other permanents you control and/or cards in your graveyard: Return this card to the battlefield transformed under its owner's control. Activate only as a sorcery."` Linked abilities (CR 607.2a, 702.167b): exiled material *cards* (not tokens, CR 111.7) become linked to the transformed permanent returned by that craft ability's resolution. Non-transforming copies stay in exile (CR 712.14a).
  - CR 602.1 — *activated abilities* (`[Cost]: [Effect]`, including mana abilities and keyword activated abilities such as equip, crew, cycling, craft, station, loyalty).
  - CR 602.5b & CR 613.1f — Layer-6 inherited activated abilities with per-instance once-each-turn restriction (even across multiple copies of the same exiled donor card).
  - CR 602.2 & CR 109.2c — triggered ability watching any nonmana activated ability from any zone (battlefield, hand, graveyard, exile), copying it on the stack (CR 707.10) with optional new targets; copies are not "activated" so Locus never triggers on its own copies.
- **External precedents**:
  - **Phase**: `crates/engine/src/game/layers.rs:10420` (`expand_granted_activated_abilities` with orthogonal `cap: Option<&ActivationRestriction>`) and `layers.rs:27408` (`locus_grants_craft_pile_activated_abilities` using `ExileLinkKind::CraftMaterial` links scoped to Locus's craft pile, excluding other exiled cards).
  - **Forge**: `the_enigma_jewel_locus_of_enlightenment.txt` (`K:Craft:8 U XMin4 ExileCtrlOrGrave<X/Permanent.Other+nonLand+hasAbility Activated/...>`, `GainsAbilitiesOfDefined$ ExiledWith | GainsAbilitiesLimitPerTurn$ 1`, `T:Mode$ AbilityCast | ValidActivatingPlayer$ You | ValidSA$ SpellAbility.!ManaAbility`).
  - **XMage**: `CraftAbility.java`, `CraftTest.java` (`testExilePermanent`, `testExileCard`, `testEffigy`, `testEffigyMultiple`), `TheEnigmaJewel.java`, `TheEnigmaJewelTest.java` (`testTheEnigmaJewelCraft`: crafting with 4 permanents/cards grants all 4 activated abilities to Locus).
- **Single owners (four small, orthogonal additions — zero cramped flags)**:
  1. **`CardPredicate` leaf `has_activated_ability: bool`** (`managym/state/src/predicate.rs` `FastFlag::HasActivatedAbility` + `wire.rs`): on battlefield reads layered `view.activated_abilities` + `view.mana_abilities`; off battlefield reads printed `activated_abilities` + `mana_abilities` + intrinsic basic-land-type mana abilities (CR 305.6). Domain: `PredicateDomain::ABILITIES`.
  2. **`PaymentCost::Craft { predicate: CardPredicate, min: u8, max: Option<u8> }` + `Toward::Craft`** (`managym/state/src/ability.rs`, `payment.rs`, `managym/src/flow/payment.rs`):
     - Reuses `PaymentProgress`'s multi-step selection loop (same pattern as `CollectEvidence` / `ExileFromGraveyardCardTypes`): offers eligible other permanents you control (layered predicate, excluding `This`) and cards in your graveyard (off-battlefield predicate) one at a time, offering "finish" once `chosen.len() >= min` and stopping automatically at `max` (unbounded when `max: None`).
     - When payment finishes, exiles `This` and all chosen materials simultaneously (CR 601.2h, 602.2b), recording each exiled material card's exile arrival in `PaymentReceipt` under `(arrival, How::Exiled, Toward::Craft)` (tokens cease to exist and are omitted from card links per CR 111.7 & WotC ruling; `This`'s exile arrival is recorded under `(arrival, How::Exiled, Toward::Printed)`).
     - Resolution effect (`Effect::Move { what: Paid(How::Exiled) / This, to: Battlefield, transformed: true, under: Owner }` or `linked: Some(LinkedExile::CraftMaterials)`): verifies the exiled source card is still in exile (CR 400.7) and has a back face (CR 712.14a — non-TDFC clones stay in exile!), returns it transformed under its owner's control, and creates `ExileLink { source: returned_object, ability_set: self.printed_ability_set(returned_object), exiled_object, turn, returns: ExileReturn::None }` for each `Toward::Craft` card still in exile (CR 702.167b).
  3. **`StaticAbility::HasActivatedAbilitiesOf.once_each_turn: bool`** (`#[author(default = false)] #[serde(default, skip_serializing_if = "Not::not")]`, `managym/state/src/card.rs` & `layers.rs:4442`): sets `ability.restrictions.once_each_turn = true` on each donated activation (including donated mana abilities). Because `layers.rs:4434` already keys each donor card by `key.donated_by(donor)` (its unique exiled `ObjectId`), two copies of the same exiled card automatically yield two independent once-each-turn abilities!
  4. **`TriggerCondition::ActivatesAbility.any_zone: bool`** (`#[author(default = false)] #[serde(default, skip_serializing_if = "Not::not")]`, `managym/state/src/ability.rs` & `triggers.rs:5608`): when `any_zone: true`, skips the `permanent_of(*activated).is_some()` battlefield gate so hand (cycling/channel), graveyard (scavenge/unearth), and exile activations trigger too (CR 602.2, 109.2c). `GameEvent::AbilityActivated` is already emitted for all zones at `decision.rs:3444`.
- **Consumer projection**:
  - `PaymentCost::Craft` selections project through existing `Decision::Payment` (`ChooseObject` / `SelectCard` + `Finish`) into `Observation`, `PolicyInput` (both layouts), `text_observation`, and `Academy`, with `record_vocabulary.rs` and `observability.rs` updated.
  - Crafted `ExileLink`s project through existing `exile_links` / `InheritedActivated` / `AbilityGrant` paths (no new schema columns; viewer privacy unaffected since battlefield/graveyard/exile are public zones).
  - Verify `SpendPredicate::Activated { source: default, equip: false, permanent: false }` on The Enigma Jewel's `{T}: Add {C}{C}` allows paying craft, equip, cycling, graveyard activations, and battlefield activations while rejecting spell casts, special actions (morph/room unlock), and ward/resolution costs.
- **Rust test scenarios**:
  1. Front face: enters tapped; `{C}{C}` pays battlefield activation, hand cycling, graveyard activation, AND its own Craft ability, but cannot cast spells or turn a face-down creature face up.
  2. Craft payment & resolution (XMage `CraftTest` + `TheEnigmaJewelTest` + WotC rulings):
     - Craft using a mix of battlefield permanents and graveyard cards (4 exact, and 5 = "four or more"); excludes lands and cards without activated abilities; cannot exile Enigma Jewel itself as a material.
     - Exiling a token with an activated ability counts toward the 4 materials, ceases to exist, and donates no abilities to Locus.
     - A non-TDFC clone copying Enigma Jewel that activates Craft stays in exile and does not return (CR 712.14a).
     - Exiling Enigma Jewel from exile in response to the craft ability prevents its return (CR 400.7).
  3. Locus of Enlightenment inherited abilities (Phase `locus_grants_craft_pile_activated_abilities` + WotC rulings):
     - Has all activated abilities (including mana abilities and keyword activated abilities) of exiled craft materials, not triggered/static/non-activated keywords; ignores cards exiled by other sources.
     - Self-references by name act on Locus itself.
     - Two copies of the same exiled card grant two distinct instances, each usable once per turn; activating one does not lock the other; resets next turn.
     - Keeps craft links after controller change.
  4. Locus copy trigger (WotC rulings):
     - Copies nonmana activated abilities from battlefield, hand (e.g., cycling), and graveyard; does **not** copy mana abilities (including mana abilities costing mana); copy resolves before original; copy does not re-trigger Locus.
     - Preserves mode, X, and damage/counter division on the copy; allows choosing new targets or keeping existing targets; resolution-time choices are made separately for copy and original.

### 7. Minor vocabulary additions (no new rules mechanics)

- **`CounterKind::Bore`** (for `Brass's Tunnel-Grinder`) and **`CounterKind::Dread`** (for `Grasping Shadows // Shadows' Lair`): append at the end of `CounterKind` in `managym/state/src/permanent.rs` and `CounterKind::ALL` (no rules meaning of their own, CR 122.1; preserves all existing ordinals).
- **Two new tokens** in `managym/cards/data/tokens.json`:
  - `token.merfolk_1_1_u_hexproof` (`tlci` #5, `scryfall_id: "f5d353ad-7160-41fa-809c-d76b36478a2a"`, 1/1 blue Merfolk creature with hexproof — `Deeproot Pilgrimage`).
  - `token.fungus_dinosaur_0_0_g` (`tlci` #12, `scryfall_id: "f92f2858-e524-4d23-b947-d4dff20e7f59"`, 0/0 green Fungus Dinosaur creature, sized by `CreateToken.base_pt` — `The Skullspore Nexus`).
  (Note: `token.dinosaur_3_1_r`, `token.spirit_3_2_rw`, and `token.treasure` already exist in `tokens.json`.)

---

## Slices

All 33 assigned Oracle IDs map 1-to-1 to `.lf/scratch/batch.tsv`.

### Slice 1 — `slice-1-composing-caves-discover` (14 cards, pure catalog composition) — **DONE pass 1 (commit below); one witness per card in `lci::caves_and_discover`; rulings witnesses (stack/fizzle/Discover edge cases, Chimil counter, Zoetic Glyph Equipment/discover-on-leave, Monument mana/life, Cavernous Maw ruling) still to add in the rulings pass**

- **Cards** (all in `managym/cards/data/lci.json`, tests in `managym/cards/tests/cards/lci.rs`):
  1. `lci.captivating_cave` — Captivating Cave
  2. `lci.cavernous_maw` — Cavernous Maw
  3. `lci.chimil_the_inner_sun` — Chimil, the Inner Sun
  4. `lci.etalis_favor` — Etali's Favor
  5. `lci.forgotten_monument` — Forgotten Monument
  6. `lci.hidden_cataract` — Hidden Cataract
  7. `lci.hidden_courtyard` — Hidden Courtyard
  8. `lci.hidden_necropolis` — Hidden Necropolis
  9. `lci.hidden_nursery` — Hidden Nursery
  10. `lci.hidden_volcano` — Hidden Volcano
  11. `lci.promising_vein` — Promising Vein
  12. `lci.quintorius_kand` — Quintorius Kand
  13. `lci.volatile_fault` — Volatile Fault
  14. `lci.zoetic_glyph` — Zoetic Glyph
- **Notable Forge/XMage & rules scenarios to reproduce**:
  - **Discover (shared across Chimil, Etali's Favor, 5 Hidden Caves, Quintorius, Zoetic Glyph)**: face-up exile; mandatory exile with optional cast vs hand; uncastable spell (no legal target) goes to hand; `{X}` forced to 0; no alternative costs allowed, mandatory additional costs must be paid; split/Adventure/MDFC mana value check on exile vs face cast; illegal target on Etali's Favor/Zoetic Glyph Aura spell puts it into graveyard from stack (no ETB / no battlefield-to-graveyard trigger).
  - **Chimil**: Chimil itself can be countered on the stack; counterspell can still target your uncounterable spell and perform secondary effects (e.g. draw/scry).
  - **Zoetic Glyph**: animated Equipment unattaches from creature (CR 301.5c); overwrites earlier P/T-setting effects, overwritten by later ones, keeps counters/+X/+Y/P-T switch; summoning sickness follows battlefield control duration, not animation time.
  - **Volatile Fault**: illegal target fizzles whole ability (no Treasure); indestructible nonbasic land isn't destroyed yet opponent still searches basic land AND you still create a Treasure.
  - **Quintorius Kand**: `-6` exiles 0..N target graveyard cards, adds `{R}` per card actually exiled, grants play this turn obeying normal timing and costs; casting an exiled spell triggers Quintorius's passive 2 damage / 2 life.
  - **Cavernous Maw**: counts *other* Caves on battlefield + Cave cards in graveyard >= 3 (doesn't count itself).
  - **Forgotten Monument**: grants `{T}, Pay 1 life: Add any color` to *other* Caves you control only.
- **Test root & focused commands**:
  ```sh
  (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test catalog --test h_l lci:: -- --test-threads 2)
  ```
- **Deleted symbols**: None.

### Slice 2 — DONE (13 cards, CounterKind::Bore/Dread, token.merfolk_1_1_u_hexproof; tests `enchantments_and_flips` + xln `growing_rites`)

- **Vocabulary**: Append `CounterKind::Bore` and `CounterKind::Dread` in `managym/state/src/permanent.rs` (plus `CounterKind::name` / `ALL` / `ability_description` / `record_vocabulary` if exhaustive); add `token.merfolk_1_1_u_hexproof` in `managym/cards/data/tokens.json`.
- **Cards**:
  - In `managym/cards/data/lci.json` (`managym/cards/tests/cards/lci.rs`, `--test h_l`):
    1. `lci.brasss_tunnel_grinder` — Brass's Tunnel-Grinder // Tecutlan, the Searing Rift
    2. `lci.deeproot_pilgrimage` — Deeproot Pilgrimage
    3. `lci.fungal_fortitude` — Fungal Fortitude
    4. `lci.grasping_shadows` — Grasping Shadows // Shadows' Lair
    5. `lci.might_of_the_ancestors` — Might of the Ancestors
    6. `lci.petrify` — Petrify
    7. `lci.poetic_ingenuity` — Poetic Ingenuity
    8. `lci.song_of_stupefaction` — Song of Stupefaction
    9. `lci.spelunking` — Spelunking
    10. `lci.tarrians_soulcleaver` — Tarrian's Soulcleaver
    11. `lci.the_belligerent` — The Belligerent
    12. `lci.the_everflowing_well` — The Everflowing Well // The Myriad Pools
  - In `managym/cards/data/xln.json` (`managym/cards/tests/cards/xln.rs`, `--test s_z`):
    13. `xln.growing_rites_of_itlimoc` — Growing Rites of Itlimoc // Itlimoc, Cradle of the Sun
- **Notable Forge/XMage & rules scenarios to reproduce**:
  - **Brass's Tunnel-Grinder // Tecutlan**: choose 0 cards to discard and draw 1; discard N under a replacement effect (e.g. Rest in Peace) still draws N+1 (`Objects(CardsThisWay)`); descended earlier in turn before Grinder entered still triggers at end step; tokens dying do not count as descending; Tecutlan triggers on permanent spell cast with Tecutlan's mana (`intervening_if: TriggeringSpellManaFrom { source_relation: This }`), resolves before the spell, uses announced X in mana value (`Property(Triggering, ManaValue)`), triggers once even if two Tecutlan mana were spent.
  - **Deeproot Pilgrimage** (XMage `DeeprootPilgrimageTest`): batch tap of 4 nontoken Merfolk (e.g., Convoke / Sleep / Crew) creates exactly 1 hexproof Merfolk token; attacking triggers; Merfolk tokens, non-Merfolk, and opponent's Merfolk do not trigger.
  - **Grasping Shadows // Shadows' Lair**: attacking with 2 creatures and removing 1 from combat is not "attacks alone"; creature entering attacking after trigger doesn't cancel it; dread counters remain across transform for Shadows' Lair's draw ability.
  - **Growing Rites of Itlimoc** (`xln`): intervening-if checks 4+ creatures at end-step trigger and resolution; temporary end-of-turn control/animation still counts through end step; orderable ahead of "sacrifice at beginning of end step" trigger; Itlimoc's `{T}: Add {G} for each creature you control` is a mana ability.
  - **Petrify**: shuts off mana abilities AND keyword activated abilities (e.g., Equip / Crew) as well as attack/block.
  - **Poetic Ingenuity**: batch Dinosaur attack creates that many Treasures; artifact cast trigger resolves before spell (still creates 3/1 Dinosaur if countered) and triggers once per turn.
  - **Song of Stupefaction**: enchants creature or Vehicle; CR 701.13b — cannot choose to mill 2 when library has 0 or 1 cards (`If(CardsInLibrary >= 2, [May([MillCards(2)])])`); `-X/-0` updates dynamically as permanent cards enter/leave graveyard.
  - **Spelunking**: land put from hand onto battlefield checks `Matching(Moved, Cave, Battlefield)` for +4 life; land with its own enters-tapped replacement gives player CR 616.1 choice (tapped or untapped), whereas effect putting land onto battlefield tapped always enters untapped; simultaneous entry with Spelunking does not apply Spelunking's replacement (CR 614.12).
  - **The Belligerent**: temporary `LookAtLibraryTop` + `PlayPermission(LibraryTop, play_lands: true)` until end of turn; top card hidden while casting a spell from top of library until cast finishes; Adventure on top is castable; obeys normal costs/timing; viewer privacy hides top card from opponent.
  - **The Everflowing Well // The Myriad Pools** (XMage `TheMyriadPoolsTest`): Descend 8 intervening-if checked at trigger and resolution; Myriad Pools trigger resolves before the spell, copies permanent spell's printed values + cast choices (X=0 on battlefield), keeps non-copy effects/+1/+1 counters on the target permanent, does not trigger ETB abilities of the copied spell, and works with LKI if the spell leaves the stack before trigger resolution.
- **Test roots & focused commands**:
  ```sh
  (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test catalog --test observability --test h_l --test s_z lci:: xln:: -- --test-threads 2)
  ```
- **Deleted symbols**: None.

### Slice 3 — `slice-3-permanent-types-graveyard-cast-batch-death` (3 cards + 3 local primitives)

**Passes 3–4 done:** `PermanentTypes`, DeathBatch departed-LKI binding, `token.fungus_dinosaur_0_0_g`, per-grant play-permission slots (statics.rs, 255 counting down per (player, source)), 3 cards in lci.json, 3 witnesses in lci.rs `graveyard_doors_and_nexus` (pass). Open: stack-spell `AddSubtypes` (spell is a Vampire only on the battlefield, not on the stack; no Edgar Markov-style cast-trigger witness yet), The Core mana test, Journal front-face tests, Skullspore cost-reduction/doubling tests, rulings witnesses → fold into slice 5.

- **Primitives** (Shared mechanisms #1, #2, #3):
  1. `ObjectProperty::PermanentTypes` (`managym/state/src/ability.rs`, `managym/src/flow/resolution.rs`, `ability_description.rs`, `observability.rs`).
  2. `DeathBatch` departed-LKI binding for `ObjectSelector::Remembered` (`managym/src/flow/triggers.rs`, `resolution.rs`) + `token.fungus_dinosaur_0_0_g` in `tokens.json`.
  3. Per-grant slot assignment for `granted_play_statics` + stack-spell `AddSubtypes` reading from `Affected::Object` continuous effects (`managym/src/flow/statics.rs`).
- **Cards** (in `managym/cards/data/lci.json`, tests in `managym/cards/tests/cards/lci.rs`):
  1. `lci.matzalantli_the_great_door` — Matzalantli, the Great Door // The Core
  2. `lci.tarrians_journal` — Tarrian's Journal // The Tomb of Aclazotz
  3. `lci.the_skullspore_nexus` — The Skullspore Nexus
- **Test roots & focused commands**:
  ```sh
  (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test catalog --test observability --test h_l lci:: -- --test-threads 2)
  (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym --test rules_tests -- --test-threads 2)
  ```
- **Deleted symbols**: None.

### Slice 4 — `slice-4-explore-replacement-untap-batch` (2 cards + 2 local primitives)

**Pass 5 done (commits 5c74508cdb + next):** `ProposedEvent::Explore`/`EventBinding::Explore`/`ReplacementEffect::ExploreInstead` (policy `EventWord::Explore`, field EXPLORE/EXPLORING_CREATURE), `BecomesUntapped.per`, `Condition::DuringUntapStep`, untap-step events processed inside the Untap step (`tick.rs`) so `While{YourTurn,DuringUntapStep}` reads it. Cards: Twists and Turns // Mycoid Maze, The Millennium Calendar; witnesses `explore_replacement` (5) and `millennium_calendar` (5) in lci.rs. Lib 1809 + catalog/observability/h_l lci pass; rules_tests only fails the oracle-rulings audit (slice 5). Open for slice 5: Twists ETB-explore + landfall-while-6 lands, untap outside untap step =0 witness, trigger orderable vs upkeep trigger, stack-spell AddSubtypes, Slice 3 extra witnesses, rulings, printings refresh, judge_qa_census, Python checks.

- **Primitives** (Shared mechanisms #4, #5):
  1. `ProposedEvent::Explore` + `ReplacementEffect::ExploreInstead` (`managym/state/src/card.rs`, `managym/src/flow/proposed_event.rs`, `resolution.rs`, `functioning_abilities.rs`, `mana/profile.rs`, `ability_description.rs`, `record_vocabulary.rs`, `observability.rs`).
  2. Simultaneous untap-step `GameEvent::Simultaneous` wrapping `untap_all_permanents` + `TriggerCondition::BecomesUntapped.per` + `Condition::DuringUntapStep` (`managym/state/src/ability.rs`, `managym/src/flow/zones.rs`, `triggers.rs`, `statics.rs`, `tick.rs`, `ability_description.rs`, `observability.rs`).
- **Cards** (in `managym/cards/data/lci.json`, tests in `managym/cards/tests/cards/lci.rs`):
  1. `lci.the_millennium_calendar` — The Millennium Calendar
  2. `lci.twists_and_turns` — Twists and Turns // Mycoid Maze
- **Test roots & focused commands**:
  ```sh
  (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test catalog --test observability --test h_l lci:: -- --test-threads 2)
  (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym --test rules_tests -- --test-threads 2)
  ```
- **Deleted symbols**: None.

### Slice 5 — `slice-5-craft-locus-handoff` (1 card + Craft/Locus primitives + Card-Batch Handoff Checks)

- **Primitives** (Shared mechanism #6):
  1. `CardPredicate.has_activated_ability: bool` (`managym/state/src/predicate.rs`, `predicate/wire.rs`, `managym/src/flow/statics.rs`, `layers.rs`).
  2. `PaymentCost::Craft { predicate, min, max }` + `Toward::Craft` + craft exile-link handoff on transformed return (`managym/state/src/ability.rs`, `payment.rs`, `managym/src/flow/payment.rs`, `play.rs`, `resolution.rs`, `action.rs`, `decision.rs`, `continuation.rs`, `ability_description.rs`, `record_vocabulary.rs`, `policy_input/`, `observability.rs`).
  3. `StaticAbility::HasActivatedAbilitiesOf.once_each_turn: bool` (`managym/state/src/card.rs`, `managym/src/flow/layers.rs`, `ability_description/`).
  4. `TriggerCondition::ActivatesAbility.any_zone: bool` (`managym/state/src/ability.rs`, `managym/src/flow/triggers.rs`, `ability_description.rs`).
- **Card** (in `managym/cards/data/lci.json`, tests in `managym/cards/tests/cards/lci.rs`):
  1. `lci.the_enigma_jewel` — The Enigma Jewel // Locus of Enlightenment
- **Focused Rust tests**:
  ```sh
  (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test catalog --test observability --test h_l lci:: -- --test-threads 2)
  (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym-engine --lib record_vocabulary effect_execution -- --test-threads 2)
  ```
- **Deleted symbols**: None.
- **Card-batch handoff checks** (`docs/development.md#card-batch-handoff-checks`, run under `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2` for all native steps):
  1. Rebuild native extension & refresh printings/Scryfall snapshot using local bulk file:
     ```sh
     /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 uv run python scripts/build_managym_extension.py
     uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
     uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
     ```
  2. Author Oracle rulings for all 33 cards in `managym/tests/fixtures/oracle_rulings/lci.jsonl` / `lci.none.txt` and `xln.jsonl` (see Authoritative rulings plan below), run `rulings_census.py --set lci --set xln --dump-missing`, and link any newly in-scope judge Q&A rows via `judge_qa_census.py check`.
  3. Rust handoff suite (foreground, under shared native lock, `CARGO_BUILD_JOBS=2`):
     ```sh
     (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo fmt --all -- --check)
     (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo clippy --workspace --all-targets --all-features)
     (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym --test conformance_tests -- --test-threads 2)
     (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym-cards --lib printings:: -- --test-threads 2)
     (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test catalog -- --test-threads 2)
     (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test observability -- --test-threads 2)
     (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym --test rules_tests oracle_rulings -- --test-threads 2)
     (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym --test rules_tests mechanic_rulings -- --nocapture --test-threads 2)
     (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym --test rules_tests cr_citations -- --test-threads 2)
     (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym-engine --lib state_edit -- --test-threads 2)
     (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test h_l lci:: -- --test-threads 2)
     (cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test s_z xln:: -- --test-threads 2)
     ```
  4. Python handoff suite (from repo root):
     ```sh
     uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q
     uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv
     uv run --no-project python scripts/rulings_census.py --set lci --set xln
     uv run --no-project python scripts/judge_qa_census.py check
     uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q
     uv run --extra dev pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q
     ```
  5. Verify both policy-input layouts, legal offers & order under `skip_trivial`, viewer privacy (`The Belligerent` library-top, `ExileUntil` face-up visibility, `Quintorius` / `Growing Rites` look-at), sampled worlds, forks, and replay across new mechanics. Record results and tested commit in this plan.

---

## Authoritative rulings plan

All 178 WotC Scryfall rulings across the 33 cards were fetched and archived in `.lf/scratch/lci2_rulings.json` (94 unique texts; 7 cards have zero rulings and go into `managym/tests/fixtures/oracle_rulings/lci.none.txt`: `Captivating Cave`, `Cavernous Maw`, `Forgotten Monument`, `Fungal Fortitude`, `Might of the Ancestors`, `Promising Vein`, `Tarrian's Soulcleaver`). After refreshing printings, run `uv run --no-project python scripts/rulings_census.py --set lci --set xln --dump-missing` and classify every row in `lci.jsonl` / `xln.jsonl` using CR-verified expected behavior (never external-engine behavior as authority):

- **Shared Discover boilerplate (9 rulings × 10 cards = 90 rows)**: `Brass's Tunnel-Grinder`, `Chimil`, `Etali's Favor`, `Hidden Cataract`, `Hidden Courtyard`, `Hidden Necropolis`, `Hidden Nursery`, `Hidden Volcano`, `Quintorius Kand`, `Zoetic Glyph`. Reuse existing verified LCI Discover witnesses (e.g., `lci::trumpeting_carnosaur_*`) where the ruling is card-agnostic, and write card-specific witnesses where targeting/triggering applies (`Etali's Favor` Aura fizzle, `Zoetic Glyph` stack-vs-battlefield graveyard trigger, `Tecutlan` X-spell mana value).
- **Shared Descend / Fathomless Descent boilerplate (5 rows)**: `Matzalantli`, `Song of Stupefaction`, `The Everflowing Well` (intervening-if at trigger & resolution; fathomless descent counts permanent cards in graveyard).
- **Card-specific rulings (83 rows)** — every in-scope ruling gets a dedicated Rust `#[test]` witness in `lci.rs` (or `xln.rs` for `Growing Rites of Itlimoc`):
  - `Brass's Tunnel-Grinder // Tecutlan` (9 specific): discard 0 → draw 1; X-spell MV on Tecutlan; Tecutlan resolves before spell; descend-this-turn counting, tokens excluded, cards leaving GY still count, Grinder entering after descend still triggers, end-step intervening-if.
  - `Chimil, the Inner Sun` (2 specific): counterspell still targets uncounterable spell & executes secondary effects; Chimil itself is counterable on stack.
  - `Deeproot Pilgrimage` (1): simultaneous tap of multiple nontoken Merfolk triggers once.
  - `Grasping Shadows // Shadows' Lair` (3): attacking alone vs partner removed from combat; entering attacking after trigger; dread counters retained on transform.
  - `Growing Rites of Itlimoc` (`xln.rs`, 3): end-step 4-creature intervening-if; orderable before end-step departure trigger; temporary end-of-turn control/animation persists through end step.
  - `Matzalantli // The Core` (2 specific): transform stays tapped / same object; The Core's ability is a mana ability (no stack).
  - `Petrify` (1): blocks keyword activated abilities (with colons) as well as printed activated/mana abilities.
  - `Poetic Ingenuity` (1): cast trigger resolves before artifact spell (token created even if countered).
  - `Quintorius Kand` (1 specific): `-6` exiled cards obey normal timing and cost rules.
  - `Song of Stupefaction` (2 specific): cannot choose to mill 2 with <2 cards in library (CR 701.13b); `-X/-0` updates dynamically with graveyard permanent count.
  - `Spelunking` (2): CR 616.1 player choice vs land's enters-tapped replacement vs forced tapped entry always untapped; simultaneous entry with Spelunking still enters tapped (CR 614.12).
  - `Tarrian's Journal // The Tomb of Aclazotz` (9): empty-hand discard transforms; Tomb grants later-in-turn permission obeying timing; cast creature is a Vampire on stack and battlefield; multiple activations stack independently; finality counters work on any permanent, redundant in multiples, ignore non-graveyard departures, and persist through ability loss.
  - `The Belligerent` (4): look at top any time until EOT; hidden during cast/play/activation until complete; Adventure castable from top; normal costs and timing.
  - `The Enigma Jewel // Locus of Enlightenment` (17): Jewel mana pays Craft; activated-ability definition; Locus inherits only activated abilities (not static/triggered/non-activated keywords); name self-reference; per-ability once-each-turn even for duplicate exiled cards; mana abilities not copied (even mana-costing ones); copy resolves first, doesn't re-trigger, preserves mode/X/division, makes resolution choices separately, may change any subset of targets; craft links persist across control/copy changes; mixed battlefield+GY materials; tokens can pay craft but don't link; non-TDFC clone stays in exile (CR 712.14a).
  - `The Everflowing Well // The Myriad Pools` (6 specific): resolves before spell; copies printed + cast choices; X=0 on battlefield; target keeps counters/non-copy effects; no ETB abilities trigger; descend 8 threshold.
  - `The Millennium Calendar` (2): untap-step trigger waits until upkeep and stacks alongside upkeep triggers; countered 1,000+ state trigger immediately re-triggers.
  - `The Skullspore Nexus` (4): spell moves to stack before cost reduction is calculated (hand-size CDA updates); power changes during mana abilities don't alter locked cost; token uses LKI battlefield power of dying nontoken creatures; doubling power gives `+X/+0`.
  - `Twists and Turns // Mycoid Maze` (7): 2+ copies stack scry 1 + scry 1 + explore; full explore sequence; no priority mid-explore; empty library grants +1/+1 counter; departed creature still explores (no counter, optional GY); repeated explore with nonland left on top; noncreature permanent exploring.
  - `Volatile Fault` (2): illegal target fizzles Treasure; indestructible nonbasic still lets opponent search and creates Treasure.
  - `Zoetic Glyph` (5 specific): retains types/subtypes/supertypes & unattaches animated Equipment; layer 7b timestamp ordering vs other base-P/T setters; keeps +X/+Y, counters, and P/T switch; summoning sickness tracks battlefield duration; illegal Aura target dies from stack without discovering.

---

## Stress shapes

For `card-perf` evaluation:

1. **Craft unbounded material selection (`The Enigma Jewel`)**
   - **Cards**: `The Enigma Jewel` + 12 nonland permanents with activated abilities on battlefield + 12 nonland cards with activated abilities in graveyard.
   - **Step**: Main-phase craft activation payment (`PaymentCost::Craft { min: 4, max: None }`).
   - **Growth axis**: Number of eligible craft materials `N` (offer count per selection step is `O(N)` and multi-step depth is up to `N`, bounded only by stopping choice once `>= 4` are chosen; ensure candidate scanning and payment-preview feasibility check stay linear without exponential subset enumeration!).
2. **Inherited activated abilities & copy triggers (`Locus of Enlightenment`)**
   - **Cards**: `Locus of Enlightenment` crafted with 8–12 cards each having 2–3 activated abilities (including mana abilities and targeted abilities).
   - **Step**: Layer 6 evaluation (`InheritedActivated`), priority action enumeration, and activation-copy stack retargeting.
   - **Growth axis**: Number of exiled craft materials × abilities per card (grows Locus's effective `activated_abilities` list, `once_each_turn` lookup set, and mana-source preview table if any donated ability is a mana ability).
3. **Simultaneous untap-step batching (`The Millennium Calendar`)**
   - **Cards**: `The Millennium Calendar` + 20–40 tapped permanents (mix of lands, creatures, stun-countered permanents).
   - **Step**: Untap step (`untap_all_permanents` emitting `Simultaneous` batch) and upkeep trigger stacking.
   - **Growth axis**: Number of permanents untapping simultaneously (verify single batched trigger evaluation, zero per-permanent layer rebuilds during untap loop).
4. **Stacked Explore replacements (`Twists and Turns`)**
   - **Cards**: 3–4 copies of `Twists and Turns` + creature exploring repeatedly.
   - **Step**: Resolution of `Effect::Explore` through `ProposedEvent::Explore` replacement choice & CR 616.1 ordering.
   - **Growth axis**: Number of `Twists and Turns` copies `K` (replacement choice fan-out at each step of `K!` orderings if distinct, collapsed when identical copies share equivalent replacement effects; verify identical copies don't explode choices unnecessarily while preserving distinct replacement choices).
5. **Mana-source producer tracking (`Tecutlan, the Searing Rift` & `The Myriad Pools`)**
   - **Cards**: `Tecutlan` / `The Myriad Pools` alongside 10+ mana-producing lands/Treasures in pool and on battlefield.
   - **Step**: Casting a permanent spell (`mana_sources_in_use()` + `same_mana_producer` / `ManaSpendChoice` expansion).
   - **Growth axis**: Distinct mana producers in pool (verify `HistoryMask::MANA_SOURCES` stays gated to boards that actually read mana sources so ordinary boards pay zero extra spend offers).
6. **Multi-activation graveyard casting & top-of-library permissions (`The Tomb of Aclazotz` & `The Belligerent`)**
   - **Cards**: `The Tomb of Aclazotz` activated 2–3 times in one turn with 15+ creature cards in graveyard; `The Belligerent` attacking with `PlayPermission(LibraryTop)`.
   - **Step**: Priority cast-offer enumeration (`priority_cast_choices` + `StaticPlaySource` slot deduplication).
   - **Growth axis**: Active granted `PlayPermission` records × graveyard creature count (ensure identical unused `Tomb` permissions don't multiply duplicate cast offers per creature while still permitting sequential casts up to the number of activations).


## Slice 5 progress (pass 6)
- Done in 91577d5a49 + follow-ups: `CardPredicate.has_activated_ability`, `HasActivatedAbilitiesOf.once_each_turn`, `ActivatesAbility.any_zone` (primitives only; no witnesses yet).
- Remaining for pass 7: `PaymentCost::Craft` + `Toward::Craft` (model on Forage / ExileFromGraveyardCardTypes sites: flow/payment.rs, play.rs, action.rs, decision.rs, decision_context.rs, policy_input/choices.rs, record_vocabulary, ability_description, observation, event.rs, interchangeable.rs, mana*.rs), craft exile-link on transformed return, the Enigma Jewel card JSON + witnesses, then the open witnesses and handoff checks from the slice-4 feedback.

## Slice 5 pass 7 findings (no code committed; design for pass 8)
Pass 7 only read the Craft sites and reverted a half-wired attempt (adding `PaymentCost::Craft`/`Toward::Craft` is compile-driven: state/ability.rs has 3 exhaustive `PaymentCost` matches; engine adds ability_description x3, effect_execution.rs:2046, record_vocabulary.rs (Toward list + PaymentCost witness + CostComponent witness), flow/payment.rs `from_cost`). Reuse, don't invent:
- **Reservation**: choose each material like `ExileFromGraveyardCardTypes` (`CostComponent::Craft { predicate, min, max, chosen }`, `chosen_after_mana`, finish via `check_graveyard_threshold` → `chosen >= min`; `max` auto-finishes) but candidates are *both* other battlefield permanents (layered predicate) and graveyard cards. Contribute `(object, How::Exiled, Toward::Craft)`.
- **Exile batch**: `chosen_card_events` (flow/payment.rs ~5050) already moves battlefield `How::Exiled` contributions for `Toward::Printed|LinkedExile` — add `Craft`. `reserved_graveyard_exiles` (~5956) must include `Craft` so graveyard cards are excluded from re-choice and exiled by `reserved_exile_proposals`; filter out battlefield objects there (they go through `chosen_card_events`). `graveyard_exile_objects`/`pending_graveyard_matches` are graveyard-only: Craft needs its own candidate fn (battlefield ∪ graveyard, excluding source and reserved).
- **Sites per ExileFromGraveyardCardTypes**: flow/action.rs (834, 940, 1004, 3109), decision.rs (4274, 4290, 5505, 5739), decision_context.rs:996, policy_input/choices.rs (181, 814, 873, 2727), interchangeable.rs:1572, play.rs:2791 (graveyard-need: Craft must NOT register as GraveyardExile need), mana/help.rs.
- **Source**: `PaymentCost::Object { what: This, how: Exiled }` already exiles the source (Toward::Printed). Resolution: `Effect::Move { what: This (or Paid(How::Exiled) filtered), to: Battlefield, transformed: true }` — verify `This` follows the exiled source and that a non-TDFC stays in exile (CR 712.14a, existing `transformed` doc: "a card without one stays where it is").
- **Link**: existing `linked` machinery links moved objects → ability source; Craft needs the reverse (materials → returned permanent). Plan: new `Effect::LinkExiled { what: ObjectSelector, to: ObjectSelector }` (CR 607.2a/702.167b) run after the Move with `what: PaidToward(Toward::Craft)` filtered to cards still in exile (tokens already ceased) and `to: Moved`; calls `Game::link_exile(new_perm, printed_ability_set, exiled, ExileReturn::Never)` (flow/game.rs:2366). Add to effect_execution note, ability_description, record_vocabulary, heuristic knowledge.rs:501, coverage.rs:1148, action.rs:3646, ability.rs:9094 sites (see `Effect::Prepare`).
- Then: card JSON, 17 witnesses (plan §6) + slice-4 open witnesses, handoff checks.

## Slice 5 pass 9 (done; commits ff3b45cbdc..HEAD)
Built `CostComponent::Craft`/`PaymentCost::Craft`/`Toward::Craft` (flow/payment.rs, action.rs, policy_input, decision_context), `Effect::LinkExiled`, `lci.the_enigma_jewel` card, 6 witnesses in lci.rs `mod the_enigma_jewel` (battlefield, graveyard, <4, lands/vanilla excluded, Locus inherits, nonmana copy), refreshed printings + Scryfall fixture, catalog/observability/h_l green, `coverage.py report --batch` clean, judge_qa census clean.
Remaining for next pass: (1) Oracle rulings ledger — `rules_tests oracle_rulings` fails: 33 catalog cards "not yet audited" (all LCI batch + xln.growing_rites); classify via `--dump-missing`, batch witnesses per set. (2) Extra Craft witnesses: token material (ceases, no link), once-each-turn per donor (needs a non-{T} donor ability), non-TDFC clone stays in exile, Jewel mana pays Craft but not spells, links survive control change. (3) seven open Slice 4 witnesses. (4) `cargo test -p managym-engine --lib state_edit`, `mechanic_rulings`, record_vocabulary/policy-input readings, rebuild extension again if engine changes.

## Slice 5 pass 10 (done; commit "Audit nine LCI rulings...")
Appended 9 truthful rows to `managym/tests/fixtures/oracle_rulings/lci.jsonl` (5 tested via existing witnesses, 4 informational) and 7 zero-ruling cards to `lci.none.txt`. `rulings_census.py --set lci --dump-missing` now reports 169 missing (stubs in 26 cards, prefilled `tested` ones from shared hashes still need appending; ~55 have no status). Note: stubs carry an `existing_tests` key — drop it, and shared-hash rows must copy the existing summary verbatim.
Next pass: (1) write a new `mod ruling_witnesses` in lci.rs (and xln.rs for Growing Rites) for rulings without coverage: Craft (token material, non-TDFC clone stays in exile, once-each-turn per donor, control change, Jewel mana), Chimil spell is counterable, Deeproot triggers once for simultaneous taps, Grasping Shadows keeps counters / lone attacker, Spelunking tapped-ETB, Volatile Fault indestructible/illegal target, Zoetic Glyph P/T layering and illegal target, Growing Rites end step. (2) Then append all remaining rows with `--dump-missing`, one `cargo test -p managym-cards --test h_l` build. (3) Slice 4 witnesses; state_edit/mechanic_rulings/cr_citations; rebuild extension if engine changes.

## Slice 5 pass 11 (done; commit "Add Deeproot simultaneous-tap witness...")
Added Deeproot two-merfolk witness (passes) and appended 115 prefilled rows (96 tested, 18 out-of-scope, +Deeproot) to lci.jsonl. 54 rulings remain without status (list: `rulings_census.py --set lci --dump-missing`): Craft (Jewel, 16), Zoetic Glyph (4), Everflowing Well (7), Chimil (2), Tarrian's Journal (4), Skullspore (3), Twists (3), Spelunking (2), Volatile Fault (2), Grasping (3 minus lone-attacker), Growing Rites (3), Matzalantli (2), Belligerent, Millennium Calendar, Poetic Ingenuity, Song, Brass's. Each needs a witness, an existing-test link, or informational classification. Not yet run: rules_tests oracle_rulings, state_edit, mechanic_rulings, cr_citations.

## Slice 5 pass 12 (done)
Added Chimil counterable witness + ledger row (53 rulings left unclassified). Still to do: Craft (16), Everflowing Well (7), Zoetic Glyph (4), Tarrian's Journal (4), Skullspore (3), Twists (3 — existing tests listed in dump), Grasping (2), Growing Rites (3, xln.rs), Spelunking (2), Volatile Fault (2), Matzalantli (2), Chimil #2, singles. Reuse the `existing_tests` from `--dump-missing` for Twists. Checks (rules_tests oracle_rulings, state_edit, mechanic_rulings, cr_citations) not yet run.

## Slice 5 pass 13 (done)
Appended Twists (3 tested via sentinel_and_map existing tests) and Everflowing descend (informational) rows; ~49 rulings left. Remaining witnesses to write (lci.rs `mod ruling_witnesses`, Growing Rites in xln.rs): Craft (16, helpers in `mod the_enigma_jewel`: craftable/craft/locus), Zoetic Glyph (4), Tarrian's Journal (4), Skullspore (3), Everflowing (5), Grasping (2), Growing Rites (3), Spelunking (2), Volatile Fault (2), Matzalantli (2), singles. Checks (oracle_rulings, state_edit, mechanic_rulings, cr_citations) still not run.

## Slice 5 pass 14 (done)
Mapped 2 Craft rulings (c39fcd8dc230, 3165504a7b23) to existing the_enigma_jewel tests; ~47 left. Still no new witnesses; need real `mod ruling_witnesses` tests (Craft copy/X/targets, Zoetic Glyph, Tarrian's Journal, Skullspore, Everflowing, Spelunking, Volatile Fault, Matzalantli, Growing Rites in xln.rs), then `cargo test -p managym-cards --test h_l` and the four checks.

## Slice 5 pass 17 (done)
Added Grasping Shadows keeps-dread-counters witness (43 LCI rulings left; fmt clean after `cargo fmt --all`). Remaining targets as in pass 16 minus Grasping (1 left: attacks-alone removal).

## Slice 5 pass 16 (done)
Added Song (library<2) and Zoetic Glyph (already-creature 5/4) witnesses in `ruling_witnesses`; mapped Matzalantli transform-keeps-tapped. 44 LCI rulings left. Tip: `put_onto_battlefield` of 0/0 Walking Ballista dies; use Juggernaut. Remaining: Craft copy/X/target (Enigma Jewel), Zoetic fizzle/retain types, Tarrian's Journal (4), Skullspore (3), Everflowing (5), Spelunking (2), Volatile Fault (2), Core mana ability, Belligerent, Calendar, Poetic, Brass (2), Grasping (2), Chimil, Growing Rites (3, xln.rs). Then oracle_rulings/state_edit/mechanic_rulings/cr_citations checks.

## Slice 5 pass 18
Added poetic_ingenuity_resolves_before_the_spell_that_caused_it; mapped Brass's discard-zero to existing enchantments_and_flips test. Census 41 missing. Next: Volatile Fault, Calendar, Skullspore, Tarrian's Journal, Everflowing Well, Spelunking, Enigma Jewel, Zoetic Glyph, Growing Rites (xln.rs). Full h_l/oracle_rulings/state_edit/mechanic_rulings/cr_citations checks still not run.

## Slice 5 pass 19
Added zoetic_glyph_fizzles_when_its_artifact_is_destroyed_in_response (respond with Disenchant via `cast_card` as same player; Target::Permanent) + ledger row. Only 1 witness this pass; ~40 rulings left. Same response pattern fits Volatile Fault fizzle, Calendar countered trigger. Checks (h_l full, oracle_rulings, state_edit, mechanic_rulings, cr_citations) still not run.

## Slice 5 pass 20
Added volatile_fault_makes_no_treasure_when_its_target_is_destroyed_in_response (activate fault, target, pay_rest, then activate Strip Mine in response) + ledger row. Indestructible-land ruling needs opponent priority (Heroic Intervention by seat 1) — not done. ~39 rulings left; full h_l/oracle_rulings/state_edit/mechanic_rulings/cr_citations not run.

### Slice 5 pass 21
No commit. Tried The Core mana-ability witness via `activate(door, 0)`: mana abilities are not offered at priority (`missing action ... PassPriority only`), so the witness must be payment-driven (cast a spell funded only by The Core; assert no stack object for the ability) or use a Whir-of-Invention-style pattern (`cards::aer::whir_of_invention_mana_ability_taps_artifact_before_improvise`). Remaining unwritten: Millennium Calendar countered trigger, Skullspore Nexus (3), Tarrian's Journal (4), Everflowing Well (5), Spelunking (2), Enigma Jewel (13 copy rulings; consider batching by shared witness), Belligerent, Grasping Shadows attack-alone (2; two-attacker no-trigger is simplest), Growing Rites (3 in xln.rs), Brass's Tunnel-Grinder X (1), Chimil uncounterable (1), Zoetic Glyph (2), Volatile Fault indestructible (1). Census: 39 missing, 0 stale.

### Slice 5 pass 22
Commit 124e51e20e: witnesses for Chimil (uncounterable), Grasping Shadows two attackers, Zoetic Glyph counters + Equipment unattach. Also widened `FastFlag` packing in `managym/state/src/predicate.rs` to u64: merged base had 33 flags in a u32 (build failed with shift overflow). Census: 35 missing, 0 stale. Remaining: Skullspore Nexus (3), Spelunking (2), Tarrian's Journal (4), Enigma Jewel (13), Everflowing Well (5), Belligerent, Millennium Calendar, The Core mana ability, Brass's X, Volatile Fault indestructible, Grasping Shadows entering-attacking, Growing Rites (3, xln.rs). Next: Skullspore +X/+0, Spelunking, Volatile Fault indestructible, then Tarrian's Journal. Handoff checks (oracle_rulings, state_edit, mechanic_rulings, cr_citations) still not run.

### Slice 5 pass 23
Witnesses + ledger rows for Volatile Fault indestructible, Skullspore +X/+0 doubling, Tarrian's Journal empty-hand discard (16 ruling_witnesses pass). Remaining: Spelunking (2), Journal (3 more), Skullspore (2 cost-timing), Enigma Jewel (13), Everflowing Well (5), Belligerent, Millennium Calendar, The Core mana ability, Grasping Shadows entering-attacking, Growing Rites (3, xln.rs). Handoff checks still deferred.

### Slice 5 pass 24
Tomb of Aclazotz timing witness + 3 Tarrian's Journal ledger rows (Vampire/no-choice reuse graveyard_doors_and_nexus test). Remaining: Spelunking (2), Skullspore cost-timing (2), Enigma Jewel (13), Everflowing Well (5), Belligerent, Millennium Calendar, The Core, Grasping Shadows entering-attacking, Growing Rites (3, xln.rs). Handoff checks deferred.

### Slice 5 pass 25
Spelunking order-choice (engine offers Modal ChooseMode 0/1 on PlayLand) + already-tapped witnesses and 2 ledger rows; 0 stale. Remaining: Skullspore cost-timing (2), Everflowing Well (5), Belligerent, Millennium Calendar, The Core (payment-driven), Grasping Shadows entering-attacking, Growing Rites (3, xln.rs), Enigma Jewel (13). Note: move_card of a tapland under Spelunking leaves it in hand (pending order choice); use PlayLand + ChooseMode. Handoff checks deferred.

### Slice 5 pass 26
Added `the_skullspore_nexus_costs_less_by_the_greatest_power_you_control` (passes; general reduction, no ledger rows: the two timing rulings need a power-changing mana source and are still open). Remaining: Skullspore cost-timing (2), Everflowing Well (5), Belligerent, Millennium Calendar countered-retrigger, The Core, Grasping Shadows entering-attacking, Growing Rites (3, xln.rs), Enigma Jewel (13). Handoff checks deferred.

### Slice 5 pass 27
Added Myriad Pools copy witnesses (enters-trigger not gained, counters kept) + 2 ledger rows. Remaining Everflowing Well (3: 4238ff384c21 trigger-before-spell, d04e239c0cd2 casting choices, ffcfa791c0fd X=0), Skullspore timing (2), Belligerent, Millennium Calendar, The Core, Grasping Shadows, Growing Rites (3, xln.rs), Enigma Jewel (13). Handoff checks deferred.

### Slice 5 pass 28
Added Myriad Pools trigger-before-spell and printed-card witnesses + 2 ledger rows (4238ff384c21, d04e239c0cd2). Left: ffcfa791c0fd (X=0; needs X-spell fixture, e.g. Stonecoil Serpent; X-choice helper not found), Enigma Jewel (13), Skullspore (2), Belligerent, Millennium Calendar, The Core, Grasping Shadows, Growing Rites (3, xln.rs). Handoff checks deferred.

### Slice 5 pass 29
Linked e925d2cfa297 (copy not activated) to `activating_a_nonmana_ability_is_copied` (best==2 shows no re-trigger). A Treasure-token-as-material witness failed: no token-spawn helper in `managym/tests/support` (`force_permanent_on_battlefield` needs a card). Left: ffcfa791c0fd (X=0, needs X-choice helper), Enigma Jewel 10 more (tokens-as-materials 99fb3f6e8d0c needs a token helper; others: modal/X/targets copy, once-per-turn duplicates, name substitution, copy-of-craft, used-to-craft), Skullspore (2), Belligerent, Millennium Calendar, The Core, Grasping Shadows, Growing Rites (3, xln.rs). Next pass should first add a `support::game` token-spawn + X-choice helper, which unblocks 3 rulings. Handoff checks deferred.

### Slice 5 pass 30
Token-as-material witness works via `s.game_mut().create_token("token.treasure", PlayerId(0))` (no new helper needed; `choose_entry_value` exists for choices). Linked 99fb3f6e8d0c. Left: ffcfa791c0fd (X=0), eb8289fc26c3 (copy w/ X), Enigma Jewel modal/target/once-per-turn/name/copy-of-craft/used-to-craft, Skullspore (2), Belligerent, Millennium Calendar, The Core, Grasping Shadows, Growing Rites (3, xln.rs). Handoff checks deferred.

### Slice 5 pass 31
Added `bombardment_locus()` fixture (Locus with 2 Goblin Bombardment) in `mod the_enigma_jewel`; witnesses for once-per-turn duplicates (67a2ab83662c) and same-target copy (6a615e10128a). Census: 19 missing. Left: Jewel modal/X/choices/name-substitution/copy-of-craft/used-to-craft/mana-for-craft/copy-order (need cards with those abilities), ffcfa791c0fd, Skullspore (2), Belligerent, Millennium Calendar, The Core, Grasping Shadows, Growing Rites (3, xln.rs), Brass's Tunnel-Grinder X. Handoff checks deferred.

### Slice 5 pass 32
Found a real bug: The Core's mana ability had `chosen_color: true` (reads an as-it-entered color), so it produced no mana; removed it (any one color). Witness `the_core_mana_ability_adds_mana_without_using_the_stack` + ledger row 6122a670d955. Census: 18 missing. Left: Enigma Jewel 9 (modal/X/choices/name/copy-of-craft/used-to-craft/mana-for-craft/copy-order), ffcfa791c0fd, Brass's X, Skullspore (2), Belligerent, Millennium Calendar, Grasping Shadows entering-attacking, Growing Rites (3, xln.rs). Handoff checks deferred; printings/fixtures refresh needed since lci.json changed (card data).

### Slice 5 pass 33
Growing Rites witnesses (no trigger below 4 creatures; trigger on stack then creature dies -> no transform) + ledger row 93369f04ceea; 3 tests pass in `--test s_z growing_rites`. Census: lci 18 missing, xln 2 (2e5820db38ee needs a noncreature-becomes-creature-until-EOT fixture; c2ad7ae7e331 needs a delayed next-end-step removal fixture). Left: Enigma Jewel 9, ffcfa791c0fd, Brass's X, Skullspore (2), Belligerent, Millennium Calendar, Grasping Shadows entering-attacking, 2 Rites. Handoff checks deferred; printings/fixtures refresh required (lci.json changed in pass 32).

### Slice 5 pass 35 (handoff run)
Rebuilt extension; printings/fixture refresh produced no diff. Passing: coverage report --batch (0 problems), printings::, catalog, observability, oracle_rulings, mechanic_rulings, cr_citations (fixed stale cites 712.18->701.28a, 701.13b->701.17b), state_edit, full h_l (1025) and s_z (2801), judge_qa_census, test_check_scryfall + coverage_audit + input_readings, text_observation. Fixed: Locus of Enlightenment back `color_override: Blue`; Scryfall exception for token.fungus_dinosaur_0_0_g `*/*`.
OPEN: rulings census still 19 missing (lci 17, xln 2): Brass's X (b7272774b4ec), Grasping Shadows entering-attacking (6962e3a1aeb7), Belligerent (d0f3b4228c63), Enigma Jewel x8, Everflowing Well X=0 (ffcfa791c0fd), Millennium Calendar (998997080ce4), Skullspore x2 (87f9eccee797, c927793a8263), Growing Rites (2e5820db38ee, c2ad7ae7e331). Each needs a new fixture card; not out-of-scope. Route to card-review/follow-up.

Pass 38: Millennium Calendar retrigger witness (Stifle on the 1,000-counter trigger, then sacrificed) + ledger row 998997080ce4; census 12 missing, 0 stale. Item 7 list: drop 04b382eff452 and 998997080ce4. Remaining 12: Jewel 21e14e6da2fb 4b27adc23c1e eb8289fc26c3 828672f78036 afdca6868772; Brass b7272774b4ec; Grasping 6962e3a1aeb7; Well ffcfa791c0fd; Skullspore 87f9eccee797 c927793a8263; Growing Rites 2e5820db38ee c2ad7ae7e331. Stifle pattern: tests/cards/m11.rs phylactery_lich_state_trigger_retriggers_when_countered. Next: Skullspore cost timing, Grasping Shadows, then reclassify 7 out-of-scope rows.

Pass 39: Skullspore stack-move cost witness (Maro as hand-size power; castable_with_pool 5GG ok, 4GG not) + ledger row 87f9eccee797, commit 20bc64868d. Census: 11 missing. Remaining: Skullspore c927793a8263 (cost locked while mana abilities change power; needs a power-changing mana source), Grasping 6962e3a1aeb7, Brass b7272774b4ec, Well ffcfa791c0fd, Jewel x5, Growing Rites x2; then reclassify 7 out-of-scope rows, items 5b/6b/8/9, handoff checks.
Pass 40: Grasping Shadows entering-attacking witness (Kari Zev's Ragavan) + ledger 6962e3a1aeb7. Remaining 10: Skullspore c927793a8263, Brass b7272774b4ec, Well ffcfa791c0fd, Jewel x5, Growing Rites x2; then reclassify 7 out-of-scope.
Pass 41: Well X=0 witness (Stonecoil via Pools, counter on Ogre keeps copy alive) + ledger ffcfa791c0fd. Remaining 9: Skullspore c927793a8263, Brass b7272774b4ec, Jewel x5, Growing Rites x2 (all need fixtures); then reclassify 7 out-of-scope.
Pass 44: Jewel modal-copy witness (Breya's Apprentice mode 1 via Locus, treasure sacrificed; Cratermaker unusable: sacrificing Locus as cost kills the copy trigger) + ledger 4b27adc23c1e. Remaining 5: Jewel 21e14e6da2fb (resolution choices), eb8289fc26c3 (X copy), 828672f78036 (Metamorph copy of Jewel craft stays exiled; nph Phyrexian Metamorph in pool), afdca6868772 (used-to-craft), Skullspore c927793a8263; then reclassify 7 out-of-scope. Helper: locus_from(materials, extra) in mod the_enigma_jewel; Locus inherited ability index is 0.

Pass 45: Metamorph-copies-Jewel witness (legend rule keeps the copy; craft exiles Metamorph, no Locus) + ledger 828672f78036. Remaining 4: Jewel 21e14e6da2fb (resolution choices), eb8289fc26c3 (X copy), afdca6868772 (used-to-craft after copy), Skullspore c927793a8263; then reclassify 7 out-of-scope.

Pass 46: Skullspore cost-fixed witness (Juggernaut + Krark-Clan Ironworks sacrificing it mid-payment) + ledger c927793a8263. Remaining 3 Jewel: 21e14e6da2fb (resolution choices), eb8289fc26c3 (X copy), afdca6868772 (used-to-craft after copy); then reclassify 7 out-of-scope. Handoff checks deferred.
Pass 47: Jewel resolution-choice (Strix Lookout loot x2) + X copy (Berta Fractals) witnesses, ledger 21e14e6da2fb eb8289fc26c3; afdca6868772 classified out-of-scope (no LCI card reads 'used to craft'). Remaining: reclassify 7 out-of-scope rows, then final handoff checks (printings/fixtures refresh, extension rebuild, python checks).
Pass 48: reclassified 6 of 7 out-of-scope rows to tested (Glyph, Well, Tecutlan order, Belligerent, Quintorius, Petrify equip/crew); 29fd34317fdf (Jewel keyword-activated material) stays out-of-scope: informational. Census 0 missing; 328 tested, 25 out-of-scope. Remaining: final handoff checks (python handoff, extension rebuild, printings refresh).

Pass 49: added cycling_from_hand_is_copied (any_zone; passes). Remaining: mana-ability-not-copied and changed-copy-target witnesses (item 1), Skullspore graveyard LKI (item 2), item 3 reclassify/witnesses (afdca6868772, bc3fa4f7ab17 already tested?, 29fd34317fdf), item 4 Calendar/Twists, rebuild .so + full handoff.

Pass 50: rebuilt extension; coverage report 0 problems; clippy ok (warnings only in preexisting test m); pinned pilot passes. Optional extra witnesses (mana-ability/changed-target, Skullspore graveyard LKI, 29fd34317fdf, Twists) not built: census is 0 missing; left as follow-ups.
Pass 4: closed 3 blockers (commits 52b4fff1b6 + next): Locus mana/retarget/control-change, keyword craft, Etali fizzle, Skullspore exile LKI, Calendar x2, Twists x2. fmt/h_l lci 246/rules_tests oracle+cr/census 0 missing pass. No engine change.
