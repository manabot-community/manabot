# Plan: Catalog Oracle-text vs AST phrasing lints in `definitions.rs` (Ring 3)

## Outcome & demo

CI (`managym-cards --test catalog`, `definitions::*`) cross-checks every authored printed face (front faces, back faces, split halves, Adventure/Omen/Prepare insets, printed tokens, and meld results) against authoritative Scryfall `oracle_text` in `managym/tests/fixtures/scryfall_cards/*.jsonl` for four high-signal MTG phrasing-vs-AST classes:

1. **CR 615.12 damage prevention (`ModifyDamage`):** `"prevent that damage"` + side effect without `"prevented this way"` requires `applies_when_unpreventable() == true`; `"prevented this way"` and pure prevention require `applies_when_unpreventable() == false`; non-prevention damage replacements (`"instead"` / `"double all damage"`, without `"prevent"`) require `applies_when_unpreventable() == true`.
2. **Replacement vs trigger (`if ... would ... instead`):** non-prevention `"if ... would ... instead"` clauses map to an AST replacement construct (`ReplacementEffect`, `LeaveStackReplacement` on `CastWindow`/`PlayTerms`, or `Modification::ExileLibraryInsteadOfPayLife`), not solely a `TriggeredAbility`.
3. **Targeting vs non-targeting (`"target"` vs `"choose"`):** faces with targeting `"target"` (outside quoted granted abilities and non-targeting idioms like `"becomes the target"`, `"can't be the target"`, `"that targets"`, `"new targets"`) must carry a `TargetSpec` or `BoundController::TargetPlayer`; faces without `"target"` (and without inherently targeting keywords like Aura/Equip/Bestow/Modular/Backup/Mentor/Earthbend/etc.), including non-targeting `"choose"` faces, must carry neither.
4. **Scope & batch cardinality (`"another"`/`"other"`, `"one or more"`):**
   - Per-trigger `"when/whenever ... another"`, static/entry `"Other <permanents>"`, `"another/other target"`, and `"Sacrifice/Tap/Exile another"` clauses must carry AST self-exclusion or target distinctness (`another: true`, `Except::This`, `SourceRelation::Other`, `EntryScope::Matching`, or `TargetRelation::{DistinctFromEarlier, OtherThanHost, OtherThanTriggering}`).
   - `"Whenever ... one or more ..."` triggers over batchable events (`EntersTheBattlefield`, `Dies`, `LeavesTheBattlefield`, `Sacrificed`, `Attacks`, `AttacksUnblocked`, `Discards`, `BecomesTapped`, `BecomesUntapped`, `PutIntoGraveyard`, `LeavesGraveyard`, `DealsCombatDamage`, `DealsDamage`, `IsDealtDamage`) must use `Per::Batch` (excluding counter-count phrases on `PutsCountersOn`, color/property phrases, and inherently-batch `PutIntoExile`/`PutIntoLibrary`).

Real catalog bugs already uncovered by probing all 7,968 printed faces are fixed in the same change:
- `tmt.paramecia_coloniex` (`managym/cards/data/tmt.json`): `"When you do, put target creature card from your graveyard on top of your library"` was authored as inline non-targeting `SelectObjects` instead of `Effect::WhenYouDo` + `TargetClause`.
- `fra.master_of_barbs` (`managym/cards/data/fra.json`): `"Whenever one or more opponents are dealt noncombat damage"` omitted `per: "Batch"` on `DealsDamage`.
- Four legacy `vow` triggers (`vow.anje_maid_of_dishonor`, `vow.blood_hypnotist`, `vow.crawling_infestation`, `vow.welcoming_vampire` in `managym/cards/data/vow.json`): `"one or more"` triggers wrapped in `OnceEachTurn` omitted `per: "Batch"` (unlike the 18 other `OnceEachTurn` + `"one or more"` cards in the catalog).

**Headless acceptance check (demo):**

```sh
(cd managym && /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 \
  perl -e 'alarm 285; exec @ARGV' -- \
  cargo nextest run --profile ci --ignore-default-filter --test-threads 2 \
  -p managym-cards --test catalog --test tmt --test fra --test vow \
  -E 'binary(=catalog) & test(/^definitions::/) | test(paramecia_coloniex) | test(master_of_barbs) | test(anje_) | test(blood_hypnotist) | test(crawling_infestation) | test(welcoming_vampire)')
```

Passes with 0 failures, covering both whole-catalog lints (7,968 printed faces, 0 allowlist entries needed) and synthetic negative unit tests for every lint rule, plus `cargo fmt --all -- --check` and `uv run --no-project python scripts/card_tests.py`.

## Noun inventory

| Noun | Disposition | Notes |
|---|---|---|
| `ScryfallPrinting` / `ScryfallFace` (in `definitions.rs`) | **survives** (test-local) | Minimal `#[derive(Deserialize)]` projection (`id`, `layout`, `face`, `card_faces`) loaded once via `LazyLock` from `../tests/fixtures/scryfall_cards/*.jsonl`. Avoids coupling `managym-cards` to `managym/tests/conformance_tests.rs`. |
| `OracleFace<'a>` (in `definitions.rs`) | **survives** (test-local) | Pairs one `(&'a str /* key/label */, &'a PrintedCharacteristics, &'a str /* raw_oracle_text */)` across cards (front/back/split/inset), printed tokens, and meld results. |
| `oracle_lints` inline module in `definitions.rs` | **survives** (test-local) | Houses the pure-Rust text normalizer (`strip_parentheticals`, `strip_quotes`, ASCII word/phrase helpers), the four `Vec<String>` lint functions taking `(&PrintedCharacteristics, &str)`, whole-catalog tests, and synthetic negative tests. Keeps `scripts/card_tests.py` happy (no new `tests/cards/*.rs` file). |
| `ALLOWLIST` (if any entry is needed) | **collapsed / absent** | Probes show 0 entries needed after fixing the 6 catalog cards above. If an unforeseen token/meld/split-half edge case requires an exception during implementation, add a typed `&[(&str, &str)]` table with an explicit staleness assertion so dead entries fail CI. |
| `regex` crate dependency | **deleted / not added** | Pure-Rust ASCII word-boundary and phrase helpers match `conformance_tests.rs`, add zero compile cost, and leave `Cargo.toml`/`Cargo.lock` unchanged. |
| `vow.crawling_infestation` stale `notes` prose | **deleted** | Remove the outdated note explaining `Per::Object` once `per: "Batch"` is set. |

No production AST, wire schema, replay format, or public API types change.

## Source of truth & affected surfaces

- **Canonical Oracle text:** `managym/tests/fixtures/scryfall_cards/*.jsonl` (plus `managym/tests/fixtures/scryfall_exceptions.json` for token face-name mapping), already enforced against `PrintedCharacteristics::text_box` by `managym/tests/conformance_tests.rs`.
- **Canonical ASTs:** `managym_cards::{catalog, token_catalog, managym_card_sets}` compiled from `managym/cards/data/*.json`. Every `PrintedCharacteristics` node is inspected via `managym_state::walk::{Visitor, Walk}` (never `serde_json::to_value`).
- **Absent / error states:**
  - Every `CardDefinition` in `catalog()` and every `MeldResultDefinition` must find its `scryfall_id` in the fixture; missing IDs or empty fixture directories panic loudly so a broken path can never silently pass 0 cards.
  - Tokens with `scryfall_id: None`, emblems, dungeons, and rules fixtures have no Scryfall card printing and are skipped.
  - `InsetSpell::Prototype`, `Cleave`, `Overload`, and `Bestow` share the front face's Oracle text (already checked on the front face) and are not double-walked against a nonexistent second Scryfall face.
- **Affected files:**
  - `managym/cards/tests/cards/definitions.rs` — add Scryfall fixture loader, `OracleFace` iterator, 4 phrasing-vs-AST lint helpers, whole-catalog lint tests, and synthetic negative unit tests.
  - `managym/cards/data/tmt.json` & `managym/cards/tests/cards/tmt.rs` — fix `tmt.paramecia_coloniex` to use `Effect::WhenYouDo` + `TargetClause` and add a directed test exercising its reflexive targeted dies trigger (including target legality/stack response).
  - `managym/cards/data/fra.json` & `managym/cards/tests/cards/fra.rs` — set `per: "Batch"` on `fra.master_of_barbs` and add a directed test verifying simultaneous noncombat damage from two sources triggers it only once.
  - `managym/cards/data/vow.json` — set `per: "Batch"` on `vow.anje_maid_of_dishonor`, `vow.blood_hypnotist`, `vow.crawling_infestation`, and `vow.welcoming_vampire` (and remove the stale `Per::Object` note on `vow.crawling_infestation`).

## Boundaries & security

- **Runtime & memory:** Parsing 3.9 MiB (7,680 JSONL rows) once via `LazyLock` plus `Walk` across 7,968 faces runs in < 0.2s in debug mode with < 30 MiB peak RSS; well under the 5-minute per-command limit.
- **Compatibility & budgets:** No `managym-state`, `managym-engine`, replay hash, `card_frames`, or public API changes. None of the 6 edited cards appear in Academy fixtures or replay receipts. Changing the 4 `vow` triggers to `Per::Batch` moves their trigger subscription from `CardMoved`/`PermanentSacrificed` to `Simultaneous`; verify `managym/cards/tests/cards/vow.rs` and `bench_states` (`blood-listeners`, `survey-selection`, `swarm-attack`) remain healthy.
- **Security review:** Not needed (`lf security-review` skipped) — offline test-only lints over checked-in JSON fixtures and static card data; no auth, secrets, network I/O, or untrusted runtime input.

## What goes

- `vow.crawling_infestation`'s outdated `notes` entry in `managym/cards/data/vow.json` (replaced by actual `per: "Batch"`).
- `tmt.paramecia_coloniex`'s non-targeting `SelectObjects` dies branch in `managym/cards/data/tmt.json` (replaced by `Effect::WhenYouDo` + `TargetClause`).
- **Exclusions:**
  - Do not add a `regex` dependency to `managym/cards/Cargo.toml`.
  - Do not touch `managym/tests/conformance_tests.rs` or `managym/state/` or `managym/src/`.
  - Do not add a new `managym/cards/tests/cards/*.rs` file (would violate `scripts/card_tests.py` ownership checks).

## Passes

### Pass 1 — Catalog phrasing lints & synthetic negative tests (proves the plan)

Implement the Scryfall fixture loader, `OracleFace` iterator, pure-Rust phrasing helpers, all four lint checkers (`Walk`/`Visitor`-based), their whole-catalog tests, and synthetic negative unit tests in `managym/cards/tests/cards/definitions.rs`:

1. **Rule 1 (`oracle_damage_prevention_matches_modify_damage`):** Walk `ReplacementEffect::ModifyDamage { transform, .. }`. Classify damage/prevention clauses in stripped Oracle text:
   - `"prevent that damage"` + additional side-effect clause (`"and "` after `"prevent that damage"` in the same sentence, without `"prevented this way"`) -> require `transform.applies_when_unpreventable()`.
   - `"prevented this way"` -> require `!transform.applies_when_unpreventable()`.
   - Pure prevention (`"prevent"` in the damage clause, neither `"and "` side effect nor `"instead"`) -> require `!transform.applies_when_unpreventable()`.
   - Non-prevention damage replacement (`"instead"` or `"double all damage"`, no `"prevent"`) -> require `transform.applies_when_unpreventable()`.
2. **Rule 2 (`oracle_instead_clauses_use_replacements_not_triggers`):** Detect non-prevention `"if ... would ... instead"` clauses in stripped unquoted Oracle text (same sentence/line):
   - Require the face's AST to contain a replacement construct (`ReplacementEffect`, `LeaveStackReplacement` != `None` in `CastWindow`/`PlayTerms`, or `Modification::ExileLibraryInsteadOfPayLife`).
   - When the face has no trigger openers (`when`, `whenever`, `at the beginning`, `at end of`) and no trigger-bearing keywords (`prowess`, `firebending`, `flurry`, `exploit`, `vanishing`, `fading`, `cumulative upkeep`, `echo`, `suspend`, `cascade`, `storm`, `extort`, `evolve`, `mentor`, `training`, `myriad`, `melee`, `dethrone`, `renown`, `afterlife`, `riot`? no, riot is replacement; Saga/Class chapters), require no top-level `TriggeredAbility` standing in for the replacement.
3. **Rule 3 (`oracle_targeting_matches_target_specs`):** Walk `TargetSpec` and `BoundController::TargetPlayer`:
   - If stripped unquoted Oracle text has `"target"` outside non-targeting idioms (`becomes the target`, `become the target`, `can't be the target`, `cannot be the target`, `that targets`, `that target`, `change the target`, `change a target`, `new targets`, `new target`, `only target`, `same target`, `targets only`, `target only`, `single target`, `legal target`, `could target`, `target of`, `targeting`, `was targeted`, `is targeted`, `are targeted`, `spells that target`, `abilities that target`), require at least one `TargetSpec` or `BoundController::TargetPlayer` in the AST.
   - If stripped Oracle text has NO `"target"` word and no inherently targeting subtype/keyword (`Aura`, `Equipment`, `Enchant`, `Equip`, `Bestow`, `Reconfigure`, `Modular`, `Backup`, `Mentor`, `Earthbend`, `Airbend`, `Support`, `Mutate`, `Fortify`, `Soulbond`, `Haunt`, `Reinforce`, `Scavenge`, `Outlast`, `Bolster`, `Partner with`) — covering `"choose"`-without-`"target"` — require ZERO `TargetSpec` and ZERO `BoundController::TargetPlayer` in the AST.
4. **Rule 4 (`oracle_another_and_one_or_more_match_ast_scope`):**
   - Self-exclusion (`"another"`/`"other"`):
     - Per-trigger count: lines matching `when/whenever [... and/or] another` in stripped unquoted text <= count of `TriggeredAbility` conditions containing self-exclusion (`another: true`, `Except::This`, `SourceRelation::Other`).
     - Static/entry `"Other <permanents>"` lines -> AST statics/replacements carry self-exclusion (`StaticScope::Matching { another: true, .. }`, `EntryScope::Matching { .. }`, `Except::This`, `SourceRelation::Other`).
     - `"another [up to N] target"` / `"up to N other target"` -> AST carries self-exclusion or `TargetRelation::{DistinctFromEarlier, OtherThanHost, OtherThanTriggering}`.
     - `"Sacrifice/Tap/Exile another"` -> AST carries self-exclusion (`another: true`, `Except::This`, `SourceRelation::Other`).
   - Batch cardinality (`"one or more"`):
     - Stripped unquoted trigger lines with `whenever [player verb] [... and/or] one or more` (excluding counter-count `"one or more ... counters"` on `PutsCountersOn`, `"one or more colors"`, `"with one or more"`, `"targets one or more"`, and faces whose matching trigger is inherently-batch `PutIntoExile`/`PutIntoLibrary`) require at least one batchable `TriggerCondition` with `per: Per::Batch`.
5. Synthetic negative unit tests for each of the four rules verifying that crafted mismatched `(PrintedCharacteristics, oracle_text)` pairs produce failures.

Run `cargo nextest` on `definitions::` first to confirm the exact 6 expected catalog failures (and verify whether any token/split/back-face edge case surfaces).

### Pass 2 — Fix uncovered catalog bugs & add directed card tests

1. Fix `tmt.paramecia_coloniex` in `managym/cards/data/tmt.json` to wrap the `"When you do, ..."` graveyard-to-top-of-library effect in `Effect::WhenYouDo` with a `TargetClause` targeting a creature card in your graveyard; add a directed test in `managym/cards/tests/cards/tmt.rs` verifying the reflexive trigger goes on the stack, chooses a legal graveyard creature target, and can be responded to.
2. Fix `fra.master_of_barbs` in `managym/cards/data/fra.json` to set `"per": "Batch"` on `DealsDamage`; add a directed test in `managym/cards/tests/cards/fra.rs` verifying simultaneous noncombat damage from two sources triggers `Master of Barbs` only once (+1/+0, not +2/+0).
3. Update `vow.anje_maid_of_dishonor`, `vow.blood_hypnotist`, `vow.crawling_infestation`, and `vow.welcoming_vampire` in `managym/cards/data/vow.json` to set `"per": "Batch"` (and drop the stale `Per::Object` note on `vow.crawling_infestation`).
4. Canonicalize JSON formatting with `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog`.

### Pass 3 — Full validation & hygiene

Run under `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3` (releasing between commands, bounded by `perl -e 'alarm 285; exec @ARGV' --`):
1. `cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-cards --test catalog --test tmt --test fra --test vow`
2. `cargo nextest run --profile ci --ignore-default-filter --test-threads 2 --test conformance_tests` (confirm Oracle text/keywords conformance remains green)
3. `cargo fmt --all -- --check`
4. `uv run --no-project python scripts/card_tests.py`
5. Smoke-check `bench_states` (`--test` on `bench_states`) if `vow.json` changed `Crawling Infestation` / `Blood Hypnotist` / `Welcoming Vampire` subscriptions.
