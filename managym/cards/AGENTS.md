# Card definitions agent guide

## Authoring and catalog hygiene

- Author cards in `data/<set>.json` (first printing, sorted by `key`; basics `lea.*`), tokens in `data/tokens.json` (omit unprinted `scryfall_id`), emblems in `data/emblems.json`, melds in `data/meld_results.json`, and dungeons in `data/dungeons.json` ([JSON shape](../../docs/engine.md#cards-as-programs)); format via `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog` from `managym/`.
- Put static abilities and spell costs in `StaticAbility`/`AlternativeCost`/`AdditionalCost`/`ManaPaymentAssist` (`StaticAbility::SpellsHave{Alternative, Assist}`), never ad-hoc fields; check cast keywords with `Condition::CastWithKeyword`, not `Condition::Kicked` ([spell costs](../../docs/engine.md#spell-costs)).
- Unrelated cards must not change receipts, public output, digests, Academy fixtures, or tactics admissions (use omitted-by-default opt-in markers on shared variants); run `scripts/refresh_academy_fixtures.py` or `./scripts/record-conformance` (in place) only when `MATCH_STATE_HASH_VERSION`, rules, or a referenced card changes.
- After adding cards/melds/tokens, rebuild and run `scripts/cards/refresh_printings.py`, `scripts/refresh_card_fixture.py`, and `scripts/judge_qa_census.py check` (link newly in-scope Q&A); use `scryfall_exceptions.json` (`reason`) only when Scryfall errs ([Scryfall check](tests/cards/README.md#scryfall-printing-check)). Before marking an Oracle ruling `out-of-scope`, check the catalog for a card exercising it; reuse a witness only if it tests that ruling.
- Keep printing metadata out of definitions; collations own booster membership for collated sets (`SHEETS` in `scripts/cards/limited_sheets.py` is uncollated-only).
- Keep `managym/state/src/subtype.rs` aligned with CR 205.3m (not Scryfall); check creature types via `is_creature_type`.
- Test keyword-storage changes across word boundaries without widening frozen observations; non-evergreen keywords use fact rows.
- Support is definition (`DefinitionKind::Card`). Restrict sets via `world::set_cards`/`managym.set_cards`, never allowlists; test status/bugs never change eligibility (file bug Tasks).
- Test CR examples with the catalog cards they name (define missing cards alongside, or log missing mechanics in the CR ledger).

## Effects, triggers, and mana

- `Effect` is a verb over `ObjectSelector`/`EffectValue` — never `<Verb><Object>`, `<Verb>All`, or `<Verb>Value`. Share `ObjectClause` across `TargetSpec.objects`, battlefield-only `Chosen`, battlefield/public-zone `Each` (optional `BoundController`), and `EntryCopyScope::This`; keep `players`, `abilities`, `single_target` and targeting restrictions (hexproof/shroud/protection/ward, CR 608.2b) on targeting alone. Use `If` + `Condition::Moved` for "if you do"; flicker is two `Move`s over `Moved`; library `Move` with `library_end` reorders; `ShuffleAndPlace` shuffles and places (CR 701.24b). `Counter` reads exact spell/ability targets; multi-object `Destroy` is one batch with pre-batch triggers.
- `TriggerCondition` is an event over `Actor`/`TriggerSubject` — never `<Actor><Event>` variants; counts, predicates, recipients, and batching are fields. `Whose` supplies owner/controller restrictions for object clauses, trigger subjects, static/entry scopes, [attachment and target conditions](../../docs/engine.md#conditions), and damage, graveyard, and connive replacements. A gated ability ("as long as ..., has 'Whenever...'") is a `StaticAbility::Continuous` `GrantTriggered`; an event-time condition ("attacks while saddled") is `TriggerCondition::While`. CR 700.2 modes: `Program::Modes`; optional: `Effect::May`; multi-branch resolution picks: `Effect::ChooseOne`.
- Use `PlayTerms`+`PlayScope` for static play permissions, `PlayDuration` for object grants, `StaticAbility::PlayPermission` with `keyword` + graveyard `terms` ([play permissions](../../docs/engine.md#play-permissions)) for printed flashback/disturb/mayhem, and `Effect::MayCast(CastWindow)` for resolution casts.
- Build price adjustments with `CostModification`/`CostSubject` and spending limits with `ManaRestriction` (`subtype` predicate field); keep attack taxes and `StaticAbility::SpellsHave{Assist, Alternative}` outside `CostModification`. [Mana restrictions](../../docs/engine.md#mana-spending-restrictions)
- Wrap temporary restrictions/replacements in `Modification::Restriction` / `Modification::Replacement`; use `StaticAbility::PlayerHas` for player statics and nonempty predicates on filtered block restrictions ([continuous rules](../../docs/engine.md#continuous-restrictions-replacements-and-player-statics)).
- Fixed mana abilities on one card are **additive** (multiple produce all listed colors); a choice/dual land needs one `Effect::ChooseOne` mana ability (verify by paying a real cost). Mana abilities with extra instructions list output first; untargeted rest (`mana_suffix`) runs once off the stack before output choice (CR 605.3b).

## Testing traps

- Constructed-position helpers clear viewer-knowledge facts invalidated by direct injections (library reorders, hand removals).
- `five_color_setup` has 4 copies/card; a 5th `force_permanent_on_battlefield` returns an existing copy. It skips entry triggers/counters (planeswalkers start at 0 loyalty and die to SBAs — use `planeswalker_with_loyalty`/`set_counters` or `enter_and_settle`) and leaves creatures summoning-sick (`clear_summoning_sickness`/`ready=true`).
- With exact untapped lands, manual payment auto-finishes after its last choice; calling `pay_rest` then overruns into next priority.
- Finish native spending decisions in funded fixtures before passing priority or inspecting cast spells; call `spend_colorless` to preserve colors in `five_color_setup`.
- Drive a resolving spell/ability to test zone moves with mandatory choices (e.g., meld pair ordering); the resolution frame retains the move until committed.
