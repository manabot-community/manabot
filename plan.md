# Plan: Buyback (CR 702.27) and Ordered Graveyard Return (CR 404.2–3) for Corpse Dance & Shallow Grave

Task: `0e4841` · Branch: `jack-heart/0e4841-add-buyback-and` · Base: `main` (`e8c8f24f1`)

Reconciled against fresh `main` (`e8c8f24f1`), Staples 13 (`a26fa5`), and Staples 16 (`d8b414`): neither card exists in `managym/cards/data/{tmp,mir}.json`, `AdditionalCost` / `AnnouncedPrintedCost` / `CandidateEffect` have no Buyback variant, `ObjectSelector` has no top-matching graveyard selector, and `HistoryReads` / `Decision` have no graveyard-order support.

Assigned Paper Oracle IDs:
- **Corpse Dance** — `59b02ca7-e7bd-4820-ac32-87ea1a8c64c0` (`tmp.corpse_dance`, `tmp` #116, Scryfall `76ae81ea-13e3-4ab8-b956-4c7b139a5e9c`, `{2}{B}`, Instant, `Buyback {2}`)
- **Shallow Grave** — `9843d8a6-bcbf-40c2-8c41-316e97db9c62` (`mir.shallow_grave`, `mir` #141, Scryfall `d5c782cc-c951-4c6f-a93f-774ae6c1c214`, `{1}{B}`, Instant)

---

## Outcome & demo

Both **Corpse Dance** and **Shallow Grave** are playable, Paper-verified, and tested end-to-end across Rust rules, Python/text/PolicyInput (both `card_frames` layouts), snapshots/replay, Academy projection, and both mana payment modes:
- **Buyback (CR 702.27)** composes with existing announced optional additional costs (`AdditionalCost::Buyback(PaymentCost)` + `AnnouncedPrintedCost::Buyback`) and stack-exit replacements (`CandidateEffect::BuybackHand`), distinct from `kicked` and other casts across snapshots, replay, `Observation`, `PolicyInput`, `text_observation`, and Academy.
- **Ordered graveyard return (CR 404.2–3)** uses the existing ordered `ZoneManager.graveyard[player]` store via `ObjectSelector::GraveyardTopMatching { owner, predicate }`, `HistoryReads::GRAVEYARD_ORDER`, and `Decision::OrderGraveyard` for simultaneous order-relevant graveyard arrivals when graveyard order can determine a result, while leaving **open-decklist** matches without graveyard-order readers completely unchanged. Closed-decklist matches read `HistoryReads::ALL` (the `MANA_SOURCES` precedent in `flow/mana.rs:4287`), so they gain the prompt, the rank write, and unfolded graveyard duplicates; that cost is measured in Pass 2 and is question 5 in `questions.md`.

**Headless acceptance demo** (after Pass 3 extension rebuild, using mini-heart's shared native locks):
```bash
# 1. Targeted Rust rules & card suite (Buyback, Corpse Dance, Shallow Grave, CR 404.3, PolicyInput, snapshots)
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 \
  cargo test --manifest-path managym/Cargo.toml -p managym-cards --test s_z --test m --no-run
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 \
  perl -e 'alarm 290; exec @ARGV' -- cargo test --manifest-path managym/Cargo.toml -p managym-cards --test s_z corpse_dance -- --nocapture
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 \
  perl -e 'alarm 290; exec @ARGV' -- cargo test --manifest-path managym/Cargo.toml -p managym-cards --test m shallow_grave -- --nocapture

# 2. Coverage & rulings gate on the two assigned Oracle IDs + Judge Q&A census
uv run --no-sync python scripts/cards/coverage.py report \
  --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz" \
  --batch .lf/scratch/batch.tsv
uv run --no-sync python scripts/judge_qa_census.py check
```

---

## Source of truth & affected surfaces

### 1. Buyback (CR 702.27, CR 601.2b, CR 616.1, CR 702.34a, CR 707.10, CR 704.5e)
- **AST & Stack State (`managym/state/src/`)**:
  - `card.rs`: `AdditionalCost::Buyback(PaymentCost)` (with `#[serde(serialize_with = "serialize_mana_bare")]`, `tail_choice_rank() => Some(10)`, `marks_kicked() => false`, `kicked_words() => None`, `may_spend_mana()` delegates to `cost`). Accepts `PaymentCost` so non-mana Buyback costs (e.g. Constant Mists, Forbid) compose without a second type.
  - `stack_object.rs`: `AnnouncedPrintedCost::Buyback`, `AnnouncedCosts::was_buyback_paid()`. `has_optional_additional_cost()` stays `false` so `kicked` is never set. `AnnouncedCosts::for_copy()` automatically preserves `AnnouncedCost::Printed` on spell copies (CR 707.10). `AnnouncedCosts::NONE` stays 8 bytes / zero-allocation for ordinary spells.
- **Casting & Replacement (`managym/src/flow/`)**:
  - `play.rs` / `action.rs` / `decision_context.rs`: automatically offered via `is_cast_choice()` in both `ManaPayment::Auto` and `ManaPayment::Manual`, composes with alternative costs (`CastAlternative::Free`, CR 118.9d). Action label: `"Buyback <cost>"`; prompt explains returning to owner's hand as it resolves.
  - `proposed_event.rs`: `CandidateEffect::BuybackHand` (serializes as `ReplacementEffect::BuybackHand`, identity offset `text.len() + 4` — `+3` is already `MadnessExile`'s slot at `proposed_event.rs:5066`, `+2` is `ReboundExile`, `+0/+1` are `rule(..)`; variant shape matches `AdventureExile` / `ReboundExile` / `MadnessExile`). Offered under `from == Some(ZoneType::Stack)` when `graveyard && entry.resolved_spell && spell.is_some_and(|s| s.announced_costs.was_buyback_paid())`. Applying sets `*to = ZoneType::Hand; *entry = entry.for_zone(*to);`.
  - Interactions guaranteed by construction:
    - Countered / fizzled spells have `resolved_spell == false` -> never offered -> graveyard.
    - Spell copy (`ObjectKind::Copy`) keeps `Buyback` via `for_copy()`, resolves to `Hand`, then SBA (`sba.rs:558`, CR 704.5e) ceases it immediately (`zones.rs:1902` checks `is_card()`, so `known_hand` is untouched).
    - Competing graveyard replacements (`Rest in Peace`, `Yawgmoth's Will`): both apply to `Stack -> Graveyard` -> affected player gets `Decision::OrderReplacement` (CR 616.1). `usg.yawgmoths_will` ruling `12f1a95cd986` is already `tested` and names buyback; point it at the real Corpse Dance witness.
    - `Flashback` (`LeaveStack::Exile`, CR 702.34a): does not require `graveyard`, so even if Buyback redirects to `Hand`, Flashback still applies and exiles the card.
- **Snapshots, Replay & Projections**:
  - `GameState` / `state_digest`: `AnnouncedCosts::serialize_choices` emits `"announced_costs": [{"Printed": {..., "kind": "Buyback"}}]` when paid vs `"kicked": false` when unpaid — distinct from `kicked` and zero byte change on ordinary casts.
  - `observation.rs` / `observation_json.rs` / `experience.rs` / `experience.py` / `experience_projection.py` / `python/bindings.rs` / `__init__.pyi`: add `buyback: bool` on `StackObjectData` (omit when `false` in JSON, `#[serde(default)]` on read, 0.4.x patch-clean).
  - `policy_input/mod.rs` + `policy_input/coverage.rs`: emit `fact(TextTerm::CastWith, program(&AnnouncedPrintedCost::Buyback)?)` on stack spells when `was_buyback_paid()`, register in `coverage.rs` (`buyback => Term(TextTerm::CastWith)`), `record_vocabulary.rs`, and `cards/tests/cards/observability.rs`.
  - `agent/effect_execution/execution_note.rs`, `manabot/semantic/text_observation.py`, `academy/ui/src/lib/{types.ts,view.ts,view.test.ts}`: render `"buyback paid"` on stacked spells distinctly from kicked/flashback.

### 2. Top-Matching Graveyard Selector & CR 404.3 Ordering
- **AST & Resolution**:
  - `managym/state/src/ability.rs`: `ObjectSelector::GraveyardTopMatching { owner: PlayerSelector, predicate: Box<CardPredicate> }` (with `Walk`, `Authoring`, `CatalogBin`, `Serialize`/`Deserialize`).
  - `managym/src/flow/resolution.rs`: `Game::select` resolves `owner` via `resolve_players`, scans `self.state.zones.zone_objects(ZoneType::Graveyard, seat).iter().rev()`, and returns the first object matching `predicate` (using `self.card_matches_predicate` / graveyard card matching — never targeting, skipping nonmatching cards, empty `Vec` if none).
  - `managym/src/agent/ability_description.rs`, `record_vocabulary.rs`, `cards/tests/cards/observability.rs`: describe as `"the top <predicate> card of <owner>'s graveyard"` and register vocabulary witnesses.
- **History Gate & CR 404.3 Simultaneous Arrivals**:
  - `managym/src/flow/history_reads.rs`: add `HistoryReads::GRAVEYARD_ORDER` bit to `OBJECT_FACTS`, set when `Reader` visits `ObjectSelector::GraveyardTopMatching`, plus `HistoryReads::graveyard_order_predicates() -> &'static [CardPredicate]` (cached `LazyLock` from `default_content_pack()`, matching `mana_source_predicates()`).
    - Under `DecklistDisclosure::Open`: `reads(GRAVEYARD_ORDER)` is `true` iff a card in the match contains `GraveyardTopMatching` -> **zero prompts and zero digest/replay/budget changes on ordinary matches**.
    - Under `DecklistDisclosure::Closed`: `reads(GRAVEYARD_ORDER)` is `true` via `HistoryReads::ALL` -> **no hidden-decklist side-channel leak**.
  - `managym/src/flow/decision.rs`: add `Decision::OrderGraveyard { player: PlayerId, #[serde(rename = "cards")] object_ids: Vec<ObjectId>, next: usize, #[serde(default, skip_serializing_if = "Option::is_none")] rest: Option<(PlayerId, Vec<ObjectId>)> }`.
    - Triggered in `run_payment_frame` right after `BatchProgress::Complete { results, followups }` (alongside `reorder_library_cards`, composed via `run_before_decision` if both library and graveyard ordering occur on the same batch).
    - Filters `results` to real cards (`is_card()`) currently in `ZoneType::Graveyard` that match any predicate in `graveyard_order_predicates()`, grouped by owner in APNAP order (`active_player`, then non-active).
    - Skips an owner if `< 2` matching cards arrived, or all matching cards came from a single already-ordered melded pair (`OrderMeldedCards`), or all matching cards share one `CardDefId` (indistinguishable copies).
    - Same prefix protocol as `Decision::OrderLibrary` (`decision.rs:5535`): each `Action::SelectCard` rotates the chosen card into `object_ids[..next]`, and the order commits when `*next == object_ids.len()` — no bespoke "auto-place the last card" rule; whatever single-offer handling `OrderLibrary` gets, `OrderGraveyard` gets. Share the `OrderLibrary | OrderSpellCopies` action-space arm (`decision.rs:4038`) and factor the prefix-rotation step so the two apply arms differ only in their commit. Commit via `zones.reposition(ZoneType::Graveyard, player, object, usize::MAX)` in reverse (`object_ids.iter().rev()`, leaving `object_ids[0]` on top; no new appearance, CR 400.7 does not apply to a reorder), then transition to `rest` if present or resume `frame`.
    - The hook site is the only one needed: SBA deaths build an `EffectFrame` with `EventBinding::Deaths` and call `run_frame` (`sba.rs`, `perform_state_based_batch`), so combat and lethal-damage deaths reach the same `BatchProgress::Complete` arm as Wrath, mill and discard. `complete_immediate_batch` / `apply_immediate_event` callers move one object each; Pass 2 confirms no caller passes two graveyard-bound cards and adds a `debug_assert!` there.
    - `GRAVEYARD_ORDER` is read only by an effect selector at resolution, never by a static or layer, so it needs no `HistoryWrite` / `log_history` call.
  - `managym/src/flow/interchangeable.rs`: mark `OrderGraveyard` objects in liveness, disable `fold_candidate` for `OrderGraveyard`, and return `None` from `zone_card_key` when `zone == ZoneType::Graveyard && self.history_reads().reads(HistoryReads::GRAVEYARD_ORDER)` so duplicate cards at different graveyard depths never fold.
  - **Consumer Surfaces for `OrderGraveyard` & Graveyard Order**:
    - `continuation.rs`: append `pub const ORDER_GRAVEYARD: u8 = 49;` and bump `MAX_DECISION_CODE = obligation::ORDER_GRAVEYARD`.
    - `decision_context.rs`, `flow/action.rs`, `agent/effect_execution.rs`, `agent/heuristic/{mod.rs,prompt.rs,choices.rs}`: clear labels (`"Put <card> next on top of your graveyard"`), stage `"order_graveyard"`, and heuristic fallback so seeded QA plays cleanly.
    - `policy_input/objects.rs`: when `self.reads.reads(HistoryReads::GRAVEYARD_ORDER)`, populate existing `ObjectNode.rank = position as i32 + 1` from top of graveyard (1 = top, matching `library_from_top`) for both `card_frames` settings — zero new columns, zero schema/fingerprint drift.
    - `policy_input/choices.rs` & `policy_input/coverage.rs`: project `Decision::OrderGraveyard` (mirroring `OrderSpellCopies`) and cover `HistoryReads::GRAVEYARD_ORDER` in `coverage.rs`.
    - `manabot/semantic/text_observation.py` & `managym/academy/recording.py`: append `"order_graveyard"` to `_OBLIGATIONS` / `_STAGES` / recording stages.

### 3. Card Definitions & Rulings
- `managym/cards/data/tmp.json`: `tmp.corpse_dance` (`additional_costs: [{"Buyback": {"Mana": "{2}"}}]`, `spell_effects`: `Move(GraveyardTopMatching(You, Creature) -> Battlefield)` + `If(Moved, [ApplyContinuous(Moved, AddKeywords([Haste]), EndOfTurn), CreateDelayedTrigger(BeginningOf(End), Once, Never, remember: Moved, [Move(Remembered -> Exile)])])`).
- `managym/cards/data/mir.json`: `mir.shallow_grave` (same shared `spell_effects`, no Buyback, `{1}{B}`).
- Rulings ledgers:
  - `managym/tests/fixtures/oracle_rulings/tmp.jsonl`: Corpse Dance rulings (haste expires at end of turn even if it survives past end step; exile delayed trigger only exiles if still on battlefield at end step).
  - `managym/tests/fixtures/oracle_rulings/mir.jsonl`: Shallow Grave rulings (verify exact Scryfall rulings during Pass 3).
  - `managym/tests/fixtures/oracle_rulings/lea.jsonl`: upgrade `lea.fork` ruling `c52fd2362b08` (`needs: ["buyback"]` -> `tested` via Fork + Buyback Corpse Dance witness).
  - `managym/tests/fixtures/oracle_rulings/ody.jsonl`: upgrade `ody.traumatize` ruling `30539729a6bc` (`out-of-scope: unmodeled graveyard order` -> `tested` via Traumatize + graveyard-order witness).

---

## Boundaries & security

- **Performance & hot-path cost**:
  - `AnnouncedCosts` remains `size_of == 8` with zero heap allocation on ordinary spells.
  - `HistoryReads::GRAVEYARD_ORDER` is a single bit test; ordinary decks without Corpse Dance / Shallow Grave execute zero graveyard scans, zero `OrderGraveyard` decisions, and zero extra `PolicyInput` rank writes.
  - `GraveyardTopMatching` is a reverse linear scan of one graveyard ($O(1)$ typical, $O(G)$ worst-case, zero allocation).
- **Host safety (mini-heart, 16 GiB RAM, macOS without GNU `timeout`)**:
  - Every native build, clippy, test, measurement, and extension rebuild MUST run in the foreground under:
    `/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1`
  - Release both locks between commands; use `sccache`; bound test runs with `perl -e 'alarm 290; exec @ARGV' --` placed *after* the two `lockf` commands and `env CARGO_BUILD_JOBS=1` (compile first with `--no-run` under locks if needed).
  - Keep fixtures bounded; no artificial load or training runs; check free disk/RAM before heavy steps.
- **Compatibility & invariants**:
  - Patch-clean `0.4.x` (`buyback` wire field omit-when-false / `#[serde(default)]`; `ORDER_GRAVEYARD` appended at code 49; no new `PolicyInput` columns).
  - Unaffected state digests, conformance receipts, Academy fixtures, and tactics admissions must remain untouched.
  - No auth, secrets, outbound untrusted data, or external trust boundaries touched — `lf security-review` is not required.

---

## What goes

- Delete nothing from production code; replace stale `needs: ["buyback"]` on `lea.fork` (`c52fd2362b08`) and `out-of-scope` (`unmodeled graveyard order`) on `ody.traumatize` (`30539729a6bc`) with `tested` links.
- **Exclusions**:
  - Do not add other Buyback cards (e.g. Whispers of the Muse, Capsize, Constant Mists) or other graveyard-order cards (e.g. Volrath's Shapeshifter, Nether Shadow) — only the two assigned Oracle IDs (`Corpse Dance` and `Shallow Grave`).
  - Do not add a new `DecisionGroup` multi-step UI panel for `OrderGraveyard` (it uses the standard single-step `SelectCard` flow like `OrderSpellCopies`).
  - Do not touch `external_position.rs` (`deny_unknown_fields` Arena import) or other Staples 13 / 16 cards.

---

## Passes

All native commands in every pass use the mini-heart lock prefix:
`LOCK="/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1"` and `perl -e 'alarm 290; exec @ARGV' --` around test execution.

Pass 1 done in 56e152137. Buyback and public projections passed six focused managym-engine lib tests, Python feature check, Ruff and 22 Academy tests. Run engine unit tests with -p managym-engine --lib.

Pass 2 done in 65c996b4a. Top matching, owner ordering and viewer projections passed six focused Rust tests plus both current-catalog closed replays and a bounded game. See closed-cost.md. The forced-predicate trial demonstrates a future action-82 divergence requiring the next slice before card authoring.

### Next slice — replay compatibility before activating the catalog reader

Steers 478fc1a9 and 66f255d3 supersede question 5 and the unconditional closed ALL assumption. No gating on private rosters. The public catalog gate in HistoryReads::closed() is deck-independent but cannot alone distinguish a recording predating the first reader. No existing public rules version in GameSetup/FormatRules. Preserve Buyback and both exact assignments in this Run.

- Prefer one public game setting for graveyard ordering, legacy false omitted on recorded inputs and absence decoded as false, enabled on fresh closed games independent of hidden cards. Keep ordinary open games pool-gated and unchanged. Reuse the cached pool_history_reads mask for runtime, clones and live snapshots, with no separate live flag. Keep all other closed history bits conservative. Check other GameSetup producers and struct literals.
- Native path: managym/src/state/player.rs GameSetup -> flow/setup.rs -> flow/interchangeable.rs history_reads. agent/env/provenance.rs seats already carries the game-wide minimum_deck_size with defaults and disagreement checks. GameProvenance::replay_prefix resets from that setup. agent/env/snapshot/replay.rs rejoins format/sealed_packs before replay_prefix, so a setting retained by seats needs no extra snapshot copy. Verify legacy deserialize/serialize, reset, digest and new round trip.
- Python indexed recordings bypass replay_prefix. Carry the same omit-default setting through managym/recording.py PlayerSetup.retain, _retain_players, GameInputs.setup and native src/python/bindings.rs setup extraction. Preserve it on setup copies and Academy recordings, without a new published parameter. Check benchmark setup paths. Never rewrite frozen receipts.
- Verify old and current public settings on identical closed rosters, hidden-reader invariance, owner decisions and both layouts. After adding actual cards rerun both fixtures via tests/verify/test_shared_effect_transport.py -k exile_cast_replays on rebuilt extension. The scratch probe must explicitly select legacy for historical games after this change. Recheck with real reader on both disclosures. Maintain engine.md and managym/README.md.
- Pass 3 must exercise actual catalog predicate collection and batch routing. Current owner test supplies the predicate to the shared helper directly. Avoid asserting on complete_immediate_batch in test fixtures synthesizing simultaneous arrivals.

### Pass 3 — Author Corpse Dance & Shallow Grave, directed card/interaction tests, printings, rulings & QA
- Add AdditionalCost::Buyback to cost_witnesses() in managym/cards/tests/cards/observability.rs alongside the card and test named corpse_dance_buyback_returns_the_resolving_spell. Run both static/cost observability gates.
- Author `tmp.corpse_dance` in `managym/cards/data/tmp.json` and `mir.shallow_grave` in `managym/cards/data/mir.json`; format via `MANAGYM_CARDS_FORMAT=write cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog` (under locks).
- Add comprehensive directed Rust tests in `managym/cards/tests/cards/tmp.rs` and `managym/cards/tests/cards/mir.rs`:
  - **Buyback**: paid resolves to hand (Auto & Manual payment), declined/insufficient mana goes to graveyard, countered with Buyback goes to graveyard, fizzled with Buyback goes to graveyard, Fork copy with Buyback ceases to exist at SBA (CR 707.10, 704.5e; `lea.fork` ruling), free cast + paid Buyback returns to hand (CR 118.9d), Rest in Peace / Yawgmoth's Will competing replacement choice (CR 616.1), Snapcaster/Flashback + paid Buyback exiles regardless of order (CR 702.34a), snapshot/replay & projection distinctness (`buyback == true`, `kicked == false`, distinct `state_digest`, `PolicyInput` both `card_frames` settings).
  - **Graveyard return & CR 404.3**: empty / noncreature-only / opponent-only graveyard, two sequential creature arrivals with noncreature on top (returns top creature, second cast returns second creature), haste expires at end of turn even if creature survives past end step, delayed exile at beginning of next end step, leave-and-return before end step avoids exile (CR 400.7), simultaneous arrivals via combat/lethal-damage SBA deaths (two distinct creatures of one owner, the common case) / board wipe / mill (including Traumatize for `ody.traumatize` ruling) / discard prompting owner in APNAP order and returning owner's chosen top creature, noncreature-only simultaneous arrivals skipping prompt, ordinary deck without graveyard-order cards never prompting, and `PolicyInput` rank distinguishing graveyard creature order in both `card_frames` settings.
- Rebuild extension (`uv run python scripts/build_managym_extension.py` under locks), create `.lf/scratch/batch.tsv` for the 2 Oracle IDs, refresh printings from `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"` (`scripts/cards/refresh_printings.py`), run `scripts/refresh_card_fixture.py`, update ruling ledgers (`tmp.jsonl`, `mir.jsonl`, `lea.jsonl`, `ody.jsonl`), and run `scripts/judge_qa_census.py check` and `scripts/cards/coverage.py report --batch`.

### Pass 4 — Full quality gates, Python/TS parity, bounded seeded QA & formatting/clippy
- Run targeted Python pytest (`tests/semantic/test_text_observation.py`, `tests/test_experience.py`, `tests/test_policy_input*.py`, `tests/test_public_api.py` or equivalent) and Academy UI test (`view.test.ts`).
- Run bounded seeded QA in foreground under locks (a few seeds per payment mode `auto` / `manual` exercising Corpse Dance & Shallow Grave decks, plus directed scenarios).
- Run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` and CI `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets` under locks so all integration tests compile cleanly after enum/struct additions.
- Verify no unaffected conformance receipts, Academy fixtures, or digests moved; verify hot-path struct sizes / zero regressions on ordinary paths.

---

## Concept review (plan pass, 2026-12-19)

Checked against `main` at `e8c8f24f1`; no code on the branch yet. Applied above:
- `BuybackHand` identity offset `+3` collided with `MadnessExile`; now `+4`.
- `OrderGraveyard` follows `OrderLibrary`'s prefix protocol and shares its arms instead of a second "last card" rule.
- The single hook site is confirmed to cover SBA deaths; an SBA witness joins the Pass 3 tests.
- "Ordinary matches unchanged" holds for open decklists only; the closed-decklist cost is measured in Pass 2 and held as question 5.

## Deferred findings

- `StackObjectData` grows a sixth cast flag (`kicked`, `flashback`, `from_prepared`, `flash_cleanup_sacrifice`, `gift_recipient`, now `buyback`), while a paid Offspring is on no observation at all. One omit-empty `announced_costs` list would carry all of them. Separate outcome: it adds a wire field every consumer must read and leaves the old booleans in place until `0.5.0`.
- `Decision::OrderGraveyard.rest` holds exactly one further owner; fine for two seats, a list if seats ever exceed two.
- Two same-`CardDefId` arrivals are skipped as indistinguishable; they can differ in `GRAVEYARD_ARRIVAL` / `DISCARDED` facts, which no current top-of-graveyard reader asks about. Note only.
- Flashback + paid Buyback asks `OrderReplacement` although both orders exile. Note only.

## Docs

Updated in place before implementation:
- `docs/engine.md` (`### Graveyard order and top-matching selectors`, `### Spell costs` / `#### Buyback`, and `### Runtime facts, history gating and coverage`)
- `managym/README.md` (`#indistinguishable-objects`: graveyard-order history gating and `OrderGraveyard` non-folding)
- `docs/academy.md` (stack `buyback paid` badge and `OrderGraveyard` sequential decision table entry)

Open question from doc review:
- Closed-decklist CR 404.3 gating (already tracked as question 5 in `.lf/scratch/questions.md`): `docs/engine.md` currently documents the standing `HistoryReads::ALL` behavior for closed decklists; if Pass 2's measurement changes that gate to `pool_history_reads`, update `docs/engine.md` and `managym/README.md` alongside the code.
