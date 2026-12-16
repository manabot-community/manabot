# Standard staples batch 1 (20 cards)

Implement 20 missing Standard tournament maindeck staples across 7 first-printing set files (`blb`, `dsk`, `kld`, `lci`, `mkm`, `otj`, `woe`). None of the 20 cards are admitted at `HEAD` (`ee2a5f3089`). All required subtypes (`Bear`, `Bird`, `Cave`, `Detective`, `Druid`, `Faerie`, `Fish`, `Map`, `Nightmare`, `Raccoon`, `Rat`, `Rogue`, `Scout`, `Shark`, `Weird`) and tokens except Map (`token.fish`, `token.rat` with `CantBlock`, `token.treasure`) already exist in `managym`.

This is a cross-set Standard staples batch, not a Limited set closure; Limited collation and trophy-corpus gates do not apply. Leave `.lf/wave/coverage/review.jsonl` untouched on admission (all 20 cards are unblocked and will be admitted in this PR). Keep `tests/model/test_pinned_pilot.py`, public API, and frozen conformance/Academy fixtures untouched.

Assigned identities live in `.lf/scratch/batch.tsv`.

## Final compress handoff

Tested commit `c98f3d1fff9f3544a626ef4cbb856e69d9becb0e`. All required cross-set handoff checks passed. The earlier passes below are history.

- Compression removed 336 net lines across 15 files. Shared graveyard selection, payment completion, spell and Plot reductions, named search completion, linked ability lookup and Explore controller lookup. No catalog or serialized vocabulary changes.
- 65 focused card tests passed across a_c, d_g, h_l, m, n_r and s_z, including Zemo, Janeway, Lobotomy and Splinter. An initial fixture reused a graveyard Ogre, removing delirium. Selecting a separate copy for the battlefield restored the intended illegal-target case. Empty-library Map now checks for the absence of a modal choice before settling.
- Rebuilt the CPython 3.13 extension with `scripts/build_managym_extension.py`. Refreshing printings and the offline Scryfall fixture left no tracked changes (5,190 printings in 254 sets).
- Rust debug checks passed with two build jobs and two test threads. Conformance 6, printings 4, catalog 57, rules 18 (1 Oracle ledger, 2 mechanic ledger, 3 CR citations, 12 CR 601.2f), engine 29 (26 state edits, retained search and 2 policy projections).
- Python checks passed. Scryfall and coverage audit 80, text observation labels and observed fields 20, input readings 5.
- `scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv` passed before the censuses. 20 assigned, printed, eligible and ready, 0 blocked, no problems. The unrelated TRK trophy corpus notice is informational.
- Cross-set Oracle census snapshot `2026-12-15T22:00:32.554+00:00` covered 4,991 cards and 11,864 rulings. 11,285 tested, 0 ignored, 147 needs, 432 out of scope. No missing or stale records. Of the 39 added rulings, 37 tested, 1 out of scope, 1 needs (Torch the Tower, `37b171ea35b7`, conditional bargain targets).
- Judge Q&A census passed with 56 in scope, 50 tested, 3 blocked, 3 out of scope, 0 stale or missing, no disagreements or ignored divergences.
- Logs are local in `.lf/scratch/compress-*.log`. `git diff --check` passed. Full suites and performance checks remain for CI.

## Progress

- Pass 1 (commits "Author fastlands..." and "Add directed tests..."): authored and tested 12 pure-composition cards: Hushwood/Gloomlake/Floodfarm Verge, Spirebluff Canal, Inspiring Vantage, Fountainport, Nurturing Pixie, Hard-Hitting Question, Song of Totentanz, No More Lies, Steamcore Scholar, Fear of Missing Out. Catalog test passes (57/57). Not yet done for them: rulings ledger, printings/fixture refresh, `<set>.none.txt`, cr_citations.
- Pass 2 (commit 5880a8db87): Torch the Tower (new `Condition::Bargained`), Keen-Eyed Curator (`ObjectSelector::ExiledWithSource` arm in resolution.rs/layers.rs `for_each_object`; its `needs()` is now SOURCE only so statics may read it), Restless Reef. Tests pass; catalog 57/57. Authoring helpers: /tmp/author/add.py; Scryfall ids via api.scryfall.com search (Pit bc7d3957-b483-4a1f-a244-293c90032f5e, Anchorage e3cab352-734e-454b-8b58-733165f4b3b3, Get Lost 522aa72b-2b8c-484c-872b-f082101cee35, Deadly Cover-Up 3876aa0f-b199-43f5-8a91-c2d620b8ef84, Doc Aurlock 6fc27b30-8c8e-434c-a72c-e1d409efc1ae). Test files: woe.rs/blb.rs/lci.rs run via `--test s_z|a_c|h_l`. `settle` auto-declines Scry; use `pass_until(ActionSpaceKind::Scry)`.
- Pass 3: Pit of Offerings done (uses existing `AddManaOfType ColorsOfExiledWithSource` + `TargetClause max 3` with `Targets`; tests in lci.rs; catalog 57/57). 16 of 20 authored.
- Pass 4: slice-2 done — `Effect::Explore { what }` expands at resolution (resolution.rs; empty library = counter, no bin choice), `token.map`, Get Lost, Restless Anchorage, Janeway migrated; tests in lci.rs (3) green, observability fixed (also Condition::Bargained gap). Known simplification: explorer's controller = frame controller (true for all current users; no departed-LKI controller).
- Pass 5 (commit 60fa036222): slice-1 done — `PaymentCost::CollectEvidence`, `CostComponent::CollectEvidence`, `AnnouncedPrintedCost::CollectEvidence`, `Condition::EvidenceCollected`, `SearchAndExileNamed{any_number,draw_for_hand_exiled}` + `Decision::SearchNamed.hand_exiles`; Deadly Cover-Up authored (uses `named: Moved`, since `Selected` goes stale after the Move); 3 mkm tests, catalog 57/57, observability 114/114. Not yet tested: copy keeps evidence (CR 707.10), graveyard-cast exclusion, PolicyInput/text_observation projection while parked at the evidence prompt, library-only exile draws 0.
- Pass 6 (commit pending/see git log): Doc Aurlock built (CostSubject::Plot, CastOrigin::YourGraveyardOrExile, Game::plot_cost wired into can_plot/plot/action offers/policy_input); 4 tests in otj.rs pass. ALL 20 cards authored. Remaining: Map sorcery-timing + evidence projection tests, then final handoff.
- (done) Doc Aurlock (slice-3: `CostSubject::Plot`, `CastOrigin::YourGraveyardOrExile`, `Game::plot_cost` in can_plot/plot/action.rs/policy_input choices), plus the Map sorcery-timing test and the evidence projection tests above. Then final handoff (fmt, rebuild ext, printings/fixture refresh, rulings ledger, coverage.py report --batch).
- Authoring recipe: /tmp/author/add.py style (json.dump then `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog` from managym/ to canonicalize). Scryfall ids must be first-printing (kld for the two fastlands, lci for Anchorage).

---

## Shared mechanisms

### 1. Collect evidence N (CR 701.59) and `Condition::EvidenceCollected`

- **Other engines:**
  - **Phase:** `crates/engine/src/game/effects/collect_evidence.rs`, `crates/engine/src/game/cost_payability.rs`, `crates/engine/src/game/engine_casting.rs`; tests `crates/engine/tests/integration/collect_evidence_self.rs` (CR 601.2a + 701.59a: a spell cast from the graveyard moves to the stack before costs are paid and can never count toward or pay its own collect evidence cost) and `collect_evidence_effect_resolution.rs`.
  - **Forge:** `forge-game/src/main/java/forge/game/cost/CostCollectEvidence.java` (payability checks total MV of exilable graveyard cards >= N; `doListPayment` exiles all chosen cards simultaneously in one batch and emits `TriggerType.CollectEvidence`); card script `forge-gui/res/cardsfolder/d/deadly_cover_up.txt`.
  - **XMage:** `Mage/src/main/java/mage/abilities/costs/common/CollectEvidenceCost.java` (note: leaves a TODO to enforce minimum MV during selection — managym will enforce exact legal offers step-by-step), `Mage.Sets/src/mage/cards/d/DeadlyCoverUp.java`; tests `Mage.Tests/src/test/java/org/mage/test/cards/cost/additional/CollectEvidenceTest.java` (tests `testNoPay`, `testPayWith5`, `testPayWith411`, `testPayWith4`, `testPayWith31`, `testPayWith22`, `testPayWith211`, `testPayWith1111`, `testFumingEffigy` verifying simultaneous batch exile fires one graveyard-leave trigger, `testSpriteNoPay`/`testSpritePay`, `testNonDirectConditionalOnStack`).
- **CR rule & noun:** CR 701.59a (`Collect evidence N`: exile any number of cards from your graveyard with total mana value N or greater), CR 701.59b (cannot choose to pay unless total mana value of exilable cards in your graveyard is >= N), CR 701.59c (`evidence was collected` for a spell whose additional cost included collecting evidence and was paid; copied onto spell copies per CR 707.10).
- **Single owner:**
  - `PaymentCost::CollectEvidence(u32)` in `managym/state/src/ability.rs` — single CR 701.59a cost type (sibling of `Forage`, `Blight`, `ExileFromGraveyardSymbols`, `SacrificePower`), usable as mandatory/optional additional cost, activated cost, or resolution payment.
  - `CostComponent::CollectEvidence { remaining: u32, chosen: Vec<ObjectId> }` in `managym/src/flow/payment.rs` (mirroring `ExileFromGraveyardSymbols`).
  - `AnnouncedPrintedCost::CollectEvidence` in `managym/state/src/stack_object.rs` (recorded when an `AdditionalCost::Optional(PaymentCost::CollectEvidence(_))` is announced — never piggybacking on `Condition::Kicked`!) and `Condition::EvidenceCollected` in `managym/state/src/ability.rs` reading `announced_costs.was_evidence_collected()` (survives `CopySpell` per CR 707.10).
  - Check `Toward::CollectEvidence` (or `Toward::Printed`) in `managym/state/src/payment.rs`.
- **Managym choice:**
  - Payability (`can_pay` / cast offer generation): `sum(object_mana_value(c) for c in graveyard(payer), c != spell_being_cast) >= N` in O(|GY|) time. Never offer the optional collect-evidence cast mode when unavailable (CR 701.59b, Deadly Cover-Up ruling 2).
  - Step-by-step selection during `Decision::Payment`: each step offers every unchosen graveyard card (excluding the cast spell itself, CR 601.2a) via `Action::SelectCard`. Once `remaining == 0`, also offer `Action::Decline` ("Done collecting evidence") while keeping remaining graveyard cards legal so the player may overshoot (CR 701.59a allows exiling any number of cards with total MV >= N, including 0-MV cards or overshooting).
  - When finished, exile all `chosen` cards simultaneously in one batch (so graveyard-leave batch triggers see one batch).
  - Cast announcement lock (CR 601.2, Deadly Cover-Up ruling 3): opponents receive no priority between announcing the spell and exiling cards for collect evidence.
- **Consumer projection:**
  - `Observation` / `DecisionView` / `text_observation` / `Academy`: add `CostComponent::CollectEvidence` formatting in `flow/action.rs`, `decision_context.rs`, `agent/ability_description.rs`, `agent/effect_execution/execution_note.rs` (e.g., `"Collect evidence (N mana value remaining)"` and `"Done collecting evidence"`), and `Condition::EvidenceCollected` description (`"evidence was collected"`).
  - `PolicyInput`: add `PaymentCost::CollectEvidence` and `CostComponent::CollectEvidence` arms in `policy_input/choices.rs` and `agent/record_vocabulary.rs` (`witnesses!`), plus `observability.rs` witness. Update `flow/interchangeable.rs` for cost-component canonicalization.
  - `known_decklist`: graveyard and exile are public zones; no hidden-info leakage.
- **Rust test scenarios to reproduce:**
  - Cannot choose to collect evidence 6 when graveyard total MV < 6 (including empty graveyard or MV 5); spell still casts normally without collecting evidence (`CollectEvidenceTest.testNoPay`, Deadly Cover-Up ruling 2).
  - Exact sum (6 = 3+3, 4+2, 2+2+2, 6) and legal overshoot (e.g., 4+5 = 9, or 6+2 = 8, or 6+0 land) all accepted; premature finish at MV < 6 refused (`CollectEvidenceTest.testPayWith*`).
  - Simultaneous exile batch: exiling 3 cards to collect evidence 6 fires a "one or more cards leave your graveyard" batch trigger exactly once (`CollectEvidenceTest.testFumingEffigy`).
  - Graveyard-cast exclusion (CR 601.2a + 701.59a): casting a collect-evidence spell from the graveyard (e.g., flashback/Snapcaster-style grant) does not count the spell itself toward the MV total or offer it as evidence (`phase/collect_evidence_self.rs`).
  - Copying a spell for which evidence was collected copies `AnnouncedPrintedCost::CollectEvidence` so `Condition::EvidenceCollected` holds on the copy (CR 707.10).
  - Announcement atomicity: once cast is announced, no opponent priority interrupts before evidence is exiled (Deadly Cover-Up ruling 3).
  - PolicyInput + text_observation + Academy decision-view projection while parked at `CollectEvidence` payment prompt.

---

### 2. Optional multi-zone named extraction with hand-exile draw (`Effect::SearchAndExileNamed`, CR 701.23b)

- **Other engines:**
  - **Phase:** no direct precedent fetched for Deadly Cover-Up's combined extraction-and-draw; standard CR 701.23b optional search.
  - **Forge:** `forge-gui/res/cardsfolder/d/deadly_cover_up.txt` (chains `DBExile` -> `ExileYard` -> `ExileHand` (with `Imprint$ True` to count hand exiles) -> `ExileLib` (`Shuffle$ True`) -> `DBDraw` (`NumCards$ Imprinted$Amount`)).
  - **XMage:** `Mage.Sets/src/mage/cards/d/DeadlyCoverUp.java` (`SearchTargetGraveyardHandLibraryForCardNameAndExileEffect(true, ..., true)` — `anyNumber = true`, `drawForEachExiledFromHand = true`, untargeted opponent graveyard pick allowing basic lands).
- **CR rule & noun:** CR 701.23b (searching a zone for cards with a stated quality allows finding any number when the effect says "any number"; public zones — graveyard — are also optional when the instruction says "any number"). CR 608.2c (instructions execute in printed order: destroy all creatures -> untargeted exile from opponent's graveyard -> search owner's graveyard, hand, library for any number with that name and exile -> owner shuffles -> owner draws 1 card per card exiled from their hand this way).
- **Single owner:**
  - Extend `Effect::SearchAndExileNamed` in `managym/state/src/ability.rs` with two defaulted fields (`#[author(default = false)]`, `#[serde(default, skip_serializing_if = "std::ops::Not::not")]`):
    - `any_number: bool` — already plumbed on `Decision::SearchNamed.any_number` (`flow/resolution.rs:2487` currently hardcodes `false`); preserves `Lobotomy` and `Splinter` ("all cards") byte-identically when `false`.
    - `draw_for_hand_exiled: bool` — when `true`, `Decision::SearchNamed` tracks `exiled_from_hand: u16` (omitted from serialization when 0, so existing `SearchNamed` snapshots stay byte-identical), increments only when a card chosen from `ZoneType::Hand` actually arrives in `ZoneType::Exile`, and after `shuffle_library(*owner)` runs `DrawCards` for `owner` equal to `exiled_from_hand` (0 draws nothing; >0 runs through real `DrawCards` / `ProposedEvent::Draw` replacements and empty-library loss).
- **Managym choice:**
  - `Decision::SearchNamed` already handles temporary physical library visibility, `remember_hand(owner)`, `ActionSpaceKind::LookAndSelect`, `can_stop_named_search`, and `known_decklist` / `search.rs` sampling.
  - Because `any_number` is `true`, `Action::Decline` ("Stop searching and shuffle") is offered from the very first step even while matching cards remain in hand, graveyard, or library — preserving complete choices under `skip_trivial`.
  - Deadly Cover-Up's initial `"exile a card from an opponent's graveyard"` uses `Effect::SelectCards { from: ZoneOf { player: EachOpponent, zone: Graveyard }, min: 1, max: 1, effects: [Move { what: Selected, to: Exile }, SearchAndExileNamed { player: EachOpponent, named: Selected, any_number: true, draw_for_hand_exiled: true }] }` — untargeted, mandatory if opponent's graveyard is non-empty, allows basic lands (Ruling 1), and skipped cleanly if opponent's graveyard is empty even after the board wipe.
- **Consumer projection:**
  - `Observation` / `DecisionView` / `text_observation` / `Academy`: `Decision::SearchNamed` is already projected; extend `ability_description.rs` for `SearchAndExileNamed` to render `"any number of"` vs `"all"` and the `"then draws a card for each card exiled from their hand this way"` clause, and render `exiled_from_hand` count when non-zero in `effect_execution.rs` / `continuation.rs` / `record_vocabulary.rs`.
  - `PolicyInput` + `known_decklist`: `SearchNamed` already grants searcher-only temporary visibility of `owner`'s library and hand (`observation.rs:4573`, `search.rs:113`) without leaking to non-searchers; add `exiled_from_hand` to runtime vocabulary if projected and verify viewer-privacy + fork/replay parity during the suspended `SearchNamed` decision.
- **Rust test scenarios to reproduce:**
  - Board wipe precedes graveyard pick: creatures destroyed by Deadly Cover-Up are in the opponent's graveyard and legal to exile and extract.
  - Basic land extraction: exiling a basic land (e.g., `Forest`) from opponent's graveyard and extracting copies from hand/library works (Deadly Cover-Up ruling 1).
  - Optional `any_number`: player may exile 0 copies (stop immediately), or exile library copies while leaving hand copies unexiled (so opponent draws 0), or exile 2 from hand + 1 from library + 1 from graveyard (opponent shuffles then draws exactly 2, NOT 4!).
  - Empty opponent graveyard after wipe (e.g., only tokens or no creatures died): no search, no shuffle, no draw.
  - Draw replacements / empty library on the hand-exile draw: shuffling happens before drawing; drawing from an empty library loses via SBA; viewer privacy keeps opponent's library hidden from opponent's own extra visibility and unrevealed after search completes.

---

### 3. Explore keyword action (CR 701.40) and predefined Map token (CR 111.10s)

- **Other engines:**
  - **Phase:** `crates/engine/src/game/effects/explore.rs`; tests `crates/engine/tests/integration/explore_departed_explorer.rs` (CR 701.40c: bounced/killed explorer still explores using LKI for controller and object, adds no counter, still allows binning nonland), `issue_3315_explore.rs`, `explore_all_doubler_ordering.rs`, `path_of_discovery_explore.rs`.
  - **Forge:** `forge-game/src/main/java/forge/game/ability/effects/ExploreEffect.java` (`movesCardToOrFromLibrary() == true`; reads `c.getController()`, reveals top card, land -> hand, nonland -> confirm graveyard else keep on top, puts +1/+1 counter only if permanent is still on battlefield with same timestamp, fires `TriggerType.Explores` even if departed or library empty); card script `forge-gui/res/cardsfolder/g/get_lost.txt`.
  - **XMage:** `Mage/src/main/java/mage/abilities/effects/keyword/ExploreTargetEffect.java`, `Mage.Sets/src/mage/cards/g/GetLost.java`; tests `Mage.Tests/src/test/java/org/mage/test/cards/abilities/keywords/ExploreTest.java` (`exploreLandToHand`, `exploreNonlandToTop`, `exploreNonlandToGraveyard`, `exploreEmptyLibrary`, `exploreTarget`, `exploreTwice`).
- **CR rule & noun:**
  - CR 701.40a–c (`Explore`): permanent's controller reveals top card of their library; if land, put it into their hand; otherwise put a +1/+1 counter on that permanent (if still on battlefield) and that player may put the revealed card into their graveyard. Empty library -> no card revealed -> still puts +1/+1 counter and offers NO bogus bin choice! Departed permanent -> LKI determines controller; card still revealed and handled (land to hand, nonland optionally binned, no counter placed). Noncreature permanent -> still explores and gets +1/+1 counter.
  - CR 111.10s (`Map` token): predefined colorless Artifact — Map token with `"{1}, {T}, Sacrifice this token: Target creature you control explores. Activate only as a sorcery."` (first printing `tlci` #17, Scryfall ID `64839118-09d2-4645-9d3c-f80755ac781f`).
- **Single owner:**
  - `Effect::Explore { what: ObjectSelector }` in `managym/state/src/ability.rs` (unifying `token.map` and existing `trk.captain_kathryn_janeway`, replacing Janeway's 18-line inline macro — zero conformance/Academy/pinned-pilot references to Janeway!).
  - Emit a `KeywordAction::Explore` / `GameEvent::Explored` (or expand through clean resolution helper handling controller lookup via live permanent or LKI, reveal to all viewers, land-to-hand, nonland +1/+1 counter + conditional `May(Move top -> Graveyard)` *only when a card was actually revealed*).
- **Managym choice:**
  - Resolution of `Effect::Explore { what }`:
    1. Resolve each object named by `what` (live permanent or departed LKI via `frame` context/target). If `what` is a single `Target` that became illegal before resolution, standard CR 608.2b fizzle prevents `Explore` from running at all (Get Lost's Map token target removed in response -> fizzles, no reveal!). If `what` is untargeted (e.g., Janeway's `Triggering`) and departed, LKI supplies the controller and explore still happens (Get Lost ruling 4, `phase/explore_departed_explorer.rs`).
    2. For the exploring permanent's controller: reveal top card of their library (recording viewer knowledge so both players see the revealed card!).
    3. If a land card was revealed: move it to controller's hand (no counter, no bin choice).
    4. Otherwise (nonland revealed OR library empty): if the exploring permanent is still on the battlefield (same incarnation), put a +1/+1 counter on it (through counter replacements). If a nonland card *was* revealed, offer `May` (leave on top vs put into graveyard) to the permanent's controller; if library was empty, skip the `May` choice completely (no spurious choice under `skip_trivial`!).
    5. No player gets priority between reveal and counter/graveyard choice (Get Lost ruling 2).
  - Add `token.map` to `managym/cards/data/tokens.json` with `scryfall_id: "64839118-09d2-4645-9d3c-f80755ac781f"`.
- **Consumer projection:**
  - `Observation` / `DecisionView` / `text_observation` / `Academy`: `ability_description.rs` renders `"{what} explores"`; revealed top card uses standard `RevealLibraryTop` viewer visibility so both players see the revealed card (and if left on top, both players know the top card of library!).
  - `PolicyInput` / `record_vocabulary.rs` / `observability.rs`: register `Effect::Explore` in `effect_witnesses` and `observability::every_effect_variant_reaches_the_learning_tokens`; `token.map` enters catalog tokens naturally.
  - `known_decklist`: top-card reveal updates viewer knowledge ledger before the optional move to graveyard/hand.
- **Rust test scenarios to reproduce:**
  - All 7 Get Lost / Map / Explore rulings:
    1. Reveal land -> goes to hand, no +1/+1 counter (`ExploreTest.exploreLandToHand`, Get Lost ruling 1).
    2. Reveal nonland -> +1/+1 counter placed, player may keep on top or put into graveyard; no priority window between reveal and counter (`ExploreTest.exploreNonlandToTop`, `exploreNonlandToGraveyard`, Get Lost rulings 1 & 2).
    3. Empty library -> +1/+1 counter placed, NO bin decision offered (`ExploreTest.exploreEmptyLibrary`, Get Lost ruling 3).
    4. Departed explorer (untargeted trigger like Janeway) -> still reveals, land to hand or nonland optionally binned, no counter placed (`phase/explore_departed_explorer.rs`, Get Lost ruling 4); targeted Map activation whose target is removed fizzles cleanly (CR 608.2b).
    5. Two consecutive Map activations leaving a nonland on top -> second explore reveals the exact same card again (Get Lost ruling 5).
    6. Noncreature permanent exploring (e.g., animated land / creature turned noncreature before untargeted explore) -> still explores and gets +1/+1 counter (Get Lost ruling 6).
    7. Map token characteristics (`Artifact — Map`, colorless, `{1}, {T}, Sacrifice`, sorcery-only timing — cannot activate on opponent's turn or with non-empty stack, Get Lost ruling 7).
  - Get Lost specific: targeting an indestructible creature still gives its controller two Map tokens; targeting an illegalized permanent fizzles and creates zero Map tokens; targeting your own creature gives YOU two Map tokens; targeting an enchantment or planeswalker works.
  - Existing `trk.rs` Janeway tests stay green after migrating Janeway to `Effect::Explore`.

---

### 4. Plot cost modification (`CostSubject::Plot`) and owner-qualified graveyard/exile cast origin (`CastOrigin::YourGraveyardOrExile`)

- **Other engines:**
  - **Phase:** `crates/engine/src/game/derived.rs` / `crates/phase-parser/src/parser/oracle_static/cost_mod.rs` (cost modifiers target spells vs special actions separately).
  - **Forge:** `forge-gui/res/cardsfolder/d/doc_aurlock_grizzled_genius.txt` (two separate `Mode$ ReduceCost` statics: `ValidCard$ Card.wasCastFromYourGraveyard,Card.wasCastFromExile | Type$ Spell` and `ValidSpell$ Static.Plotting | AffectedZone$ Hand | Activator$ You | Amount$ 2`).
  - **XMage:** `Mage.Sets/src/mage/cards/d/DocAurlockGrizzledGenius.java` (separate `SpellsCostReductionControllerEffect` + `DocAurlockGrizzledGeniusEffect` checking `abilityToModify instanceof PlotAbility && Zone.HAND`); tests `Mage.Tests/src/test/java/org/mage/test/cards/single/otj/DocAurlockGrizzledGeniusTest.java` (plotting `Djinn of Fool's Fall` Plot `{3}{U}` with Doc Aurlock and only 2 Islands, verifying sorcery-speed-only plot timing and casting free on a later turn) and `Mage.Tests/src/test/java/org/mage/test/cards/abilities/keywords/PlotTest.java`.
- **CR rule & noun:**
  - CR 702.170a (`Plot` special action): exiling a card from hand by paying its plot cost is a special action, not casting a spell or activating an ability. Cost modifiers for spells/abilities do not apply to plotting; only modifiers naming plotting apply, reducing only generic mana (CR 601.2f, Doc Aurlock rulings 1–2).
  - CR 601.2a, 601.2f, 400.3 (cast origin): `"from your graveyard or from exile"` checks `(origin_zone == Graveyard && card.owner == caster) || origin_zone == Exile`, distinct from `Aven Interrupter`'s `"from graveyards or from exile"` (`CastOrigin::GraveyardOrExile`, any graveyard).
- **Single owner:**
  - Add `CostSubject::Plot` to `managym/state/src/cost_modification.rs` (CR 702.170a).
  - Add `CastOrigin::YourGraveyardOrExile` to `managym/state/src/cost_modification.rs` (CR 601.2a, 601.2f, 400.3). Note: also audit `CastOrigin::Graveyard` (`spm.green_goblin` says `"from your graveyard"`) — restrict `CastOrigin::Graveyard` to `owner == caster` if no existing card means "any graveyard" (currently only `spm.green_goblin` uses it).
  - Add `Game::plot_cost(&self, player: PlayerId, object: ObjectId) -> Option<ManaCost>` in `managym/src/flow/cost_modification.rs` (short-circuits immediately when `board.cost_modifications` has no `CostSubject::Plot` entries so non-Doc boards pay zero extra work!).
  - Wire `plot_cost` into:
    - `Game::can_plot` (`managym/src/flow/cast_permission.rs:443`)
    - `Game::plot` (`managym/src/flow/cast_permission.rs:452`)
    - `action_description` (`managym/src/flow/action.rs:515`) so Academy / `DecisionView` / `text_observation` display the effective reduced plot cost!
    - `policy_input/choices.rs:2614` so `PolicyInput` action pips emit the effective reduced plot cost!
- **Managym choice:**
  - `can_plot` checks `can_pay_mana_cost(player, &effective_plot_cost)` so a card with Plot `{1}{R}` (like `Slickshot Show-Off`) becomes plottable with only `{R}` available when Doc Aurlock is on the battlefield, and a card with Plot `{2}` plots for `{0}`.
  - Colored pips are never reduced (Doc Aurlock ruling 2); mana value of spells/cards is unchanged (Doc Aurlock ruling 1).
  - Multiple Doc Aurlocks stack additively (`{4}` less).
  - Opponent's Doc Aurlock does not reduce your casts or plots.
- **Consumer projection:**
  - `Observation` / `DecisionView` / `text_observation` / `Academy`: `flow/action.rs:515` shows the effective plot cost on `Action::Plot`; `agent/ability_description.rs` and `static_ability.rs` render `CostSubject::Plot` (`"Plotting cards from your hand costs {2} less"`) and `CastOrigin::YourGraveyardOrExile` (`"from your graveyard or from exile"`).
  - `PolicyInput`: `policy_input/choices.rs:2614` encodes effective `plot_cost` pips on `Action::Plot`; register `CostSubject::Plot` and `CastOrigin::YourGraveyardOrExile` in `record_vocabulary.rs` / `observability.rs`.
  - `known_decklist`: plotting reveals the exiled card to all viewers (already handled by `complete_plot` moving to public Exile).
- **Rust test scenarios to reproduce:**
  - `DocAurlockGrizzledGeniusTest.TestPlottingCostReduction` (adapted with `Slickshot Show-Off` / another catalog plot card): plotting with only reduced mana available succeeds at sorcery timing, fails at instant timing, and casts free on a later turn.
  - Generic-only reduction & unchanged mana value: `{1}{R}` plot cost reduces to `{R}` (not `{0}`); `{G}{U}` cast from exile still costs `{G}{U}`; mana value checks (e.g. Spell Snare / CMC filter) still see printed MV (Doc Aurlock rulings 1 & 2).
  - Origin-sensitivity: casting from your graveyard (flashback/escape/mayhem) costs `{2}` less; casting from exile (adventure/impulse draw/plotted spell with kicker or additional cost) costs `{2}` less; casting from hand gets NO reduction; casting an opponent's card from opponent's graveyard gets NO reduction; casting an opponent's card from exile DOES get `{2}` less.
  - Plot rules (Doc Aurlock rulings 3–7): plot is a special action with no response window before exile; cannot cast plotted card same turn; cannot combine plotted free-cast with another alternative cost, CAN pay additional costs (and Doc reduces generic additional costs like kicker when cast from exile!); X in mana cost must be 0 when cast via plot.
  - PolicyInput & action description parity: `Action::Plot` text and policy-input pips reflect the Doc-reduced cost.

---

### 5. Static-context `ObjectSelector::ExiledWithSource` (CR 607.2a) and `Condition::Bargained` (CR 702.166a)

- **Other engines:**
  - **Phase:** `crates/engine/src/game/exile_links.rs`; tests `crates/engine/tests/integration/torch_the_tower_die_exile.rs` (`torch_the_tower_exiles_a_lethally_damaged_creature`, `bargained_torch_the_tower_exiles_a_three_toughness_creature`, `torch_the_tower_exiles_a_target_that_dies_to_combat_later_that_turn`, `torch_the_tower_replacement_expires_at_cleanup_through_production_actions`, `torch_the_tower_replacement_is_not_inherited_by_a_copy`, `torch_the_tower_replacement_does_not_follow_a_bounced_creature_back_onto_the_battlefield`, `bargained_torch_retargets_through_the_base_declared_filter`).
  - **Forge:** `forge-gui/res/cardsfolder/k/keen_eyed_curator.txt` (`Count$ValidExile Card.ExiledWithSource$CardTypes`, `GE4`) and `forge-gui/res/cardsfolder/t/torch_the_tower.txt` (`RememberDamaged$ True | ReplaceDyingDefined$ Remembered`, `Condition$ Bargain`).
  - **XMage:** `Mage.Sets/src/mage/cards/k/KeenEyedCurator.java` (reads source's ZCC-linked exile zone, flattens `card.getCardType(game)`, counts distinct >= 4), `Mage.Sets/src/mage/cards/t/TorchTheTower.java`; tests `Mage.Tests/src/test/java/org/mage/test/cards/abilities/keywords/BargainTest.java` (`testBargainNotPaidTorch`, `testBargainPaidTorch`, `testBargainPaidOupheThenFlicker`).
- **CR rule & noun:**
  - CR 607.2a (linked abilities): Keen-Eyed Curator's static ability counts distinct card types (`artifact`, `battle`, `creature`, `enchantment`, `instant`, `kindred`, `land`, `planeswalker`, `sorcery` — never supertypes or subtypes) among cards currently in exile linked to *this exact permanent incarnation* (`Asker::linked_source`).
  - CR 702.166a (`Bargain`): `"if this spell was bargained"` is its own CR condition backed by existing `AnnouncedCosts::was_bargained()`, never `Condition::Kicked`.
- **Single owner:**
  - `GameValueEnv::for_each_object` in `managym/src/flow/resolution.rs:647`: add an explicit `ObjectSelector::ExiledWithSource` arm reading `self.asker.linked_source(game)` and iterating `game.state.exiled_with(linked)`. (Layer dependency tracking in `managym/src/flow/layers.rs:1140` already records `self.zone(ZoneType::Exile)` for `ObjectSelector::ExiledWithSource`; verify that moving a card into exile bumps the Exile zone revision and invalidates the layer board immediately!)
  - `Condition::Bargained` in `managym/state/src/ability.rs` reading `announced_costs.was_bargained()` in `flow/statics.rs` and `flow/layers.rs` (mirrors `Condition::OffspringPaid` and `Condition::GiftPromised`; leave `woe.archons_glory` untouched or check zero drift — keep `Condition::Kicked` intact for legacy cards so zero frozen receipts move).
  - Torch the Tower's death replacement uses existing `ObjectSelector::DamagedThisWay` (`resolution.rs:7106`, populated from committed `ProposedEvent::Damage` in `decision.rs:3093`) with `Effect::ApplyContinuous { affected: DamagedThisWay, modification: Replacement(GraveyardInstead { what: ThisPermanent, to: Exile }), duration: EndOfTurn }` — automatically binding ONLY to permanents *actually* dealt damage by Torch the Tower (excluding prevented damage, including redirected targets, not inherited by copies, lost on bounce/flicker, expiring at cleanup!).
- **Managym choice:**
  - Keen-Eyed Curator's static ability uses `Condition::Compare(EffectValue::Property { of: ExiledWithSource, property: CardTypes, aggregate: Distinct } >= 4)` with `ModifyPt(+4, +4)` and `AddKeywords([Trample])`; activated ability `{1}: Move { what: Target(Graveyard), to: Exile, linked: WithSource }`.
  - Torch the Tower uses `additional_costs: ["Bargain"]`, `If { condition: Bargained, then: [DealDamage(3, Target), ApplyContinuous(DamagedThisWay, GraveyardInstead -> Exile, EndOfTurn), Scry(1)], otherwise: [DealDamage(2, Target), ApplyContinuous(DamagedThisWay, GraveyardInstead -> Exile, EndOfTurn)] }` (keeping `Target` declared in one outer `TargetClause` so retargeting via Bolt Bend / Redirect sees the single `Creature | Planeswalker` target spec regardless of bargain branch — reproducing `phase/torch_the_tower_die_exile.rs::bargained_torch_retargets_through_the_base_declared_filter`!).
- **Consumer projection:**
  - `Observation` / `DecisionView` / `text_observation` / `Academy`: Curator's boosted 7/7 + trample appears in layered `Characteristics` / `CardData` / `Academy` board; Torch's `GraveyardInstead` continuous effect projects through `shared_effects.rs`; `Condition::Bargained` renders `"this spell was bargained"` in `ability_description.rs`.
  - `PolicyInput` / `record_vocabulary.rs` / `observability.rs`: register `Condition::Bargained`.
- **Rust test scenarios to reproduce:**
  - **Keen-Eyed Curator:**
    - Multitype card (e.g., Artifact Creature or Enchantment Creature) contributes 2 card types; supertypes (`Legendary`, `Basic`) and subtypes (`Raccoon`, `Scout`) do not count (Keen-Eyed Curator ruling 1).
    - Threshold transition: 3 card types -> 3/3 without trample; 4th distinct card type exiled -> immediately 7/7 with trample (verifying layer cache invalidation!).
    - Linked-exile isolation (CR 607.2a): cards exiled by other effects (or by a second Curator, or before flickering this Curator) do not count; a card leaving exile drops the count back below 4 and removes +4/+4 and trample.
  - **Torch the Tower:**
    - Unbargained deals 2 + no scry; bargained (sacrificing artifact, enchantment, or non-artifact/non-enchantment creature token) deals 3 + scry 1 (`BargainTest.testBargainNotPaidTorch`, `testBargainPaidTorch`, rulings 2–4).
    - Damaged permanent dies later this turn (combat or Murder/Lightning Bolt) -> exiled instead (ruling 1, `phase/torch_the_tower_die_exile.rs`).
    - Replacement expires at cleanup -> dying next turn goes to graveyard (`phase/torch_the_tower_die_exile.rs`).
    - Prevented damage -> permanent was NOT dealt damage by Torch -> dying later this turn goes to graveyard, NOT exile!
    - Copy of damaged creature / bounced-and-reentered creature does NOT inherit the exile replacement (`phase/torch_the_tower_die_exile.rs`).
    - Retargeting bargained Torch with a retarget effect offers only creatures/planeswalkers (not players) and exiles the new target (`phase/torch_the_tower_die_exile.rs`).
    - Copying a bargained Torch on the stack creates a bargained copy that deals 3 and scries 1 (ruling 5).

---

## Slices

### `slice-1-collect-evidence`
- **Scope:** Mechanism 1 (`PaymentCost::CollectEvidence(u32)`, `CostComponent::CollectEvidence`, `AnnouncedPrintedCost::CollectEvidence`, `Condition::EvidenceCollected`) + Mechanism 2 (`Effect::SearchAndExileNamed { any_number, draw_for_hand_exiled }`, `Decision::SearchNamed.exiled_from_hand`). Author the 1 card in `slice-1-collect-evidence` (`mkm.json`).
- **Card test root & filters:**
  - `managym/cards/tests/m.rs` (`mkm::`): `CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test m mkm::deadly_cover_up`
  - Engine vocabulary/rules: `CARGO_BUILD_JOBS=2 cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-engine -p managym-cards --lib --test observability -E 'test(record_vocabulary) | test(effect_execution) | test(observability::every_effect_variant_reaches_the_learning_tokens)'`
- **Deleted symbols:** none.
- **Rulings covered:** 3 (`Deadly Cover-Up`: basic land allowed; cannot choose collect evidence if GY MV < 6; announcement atomicity before opponents can act).

### `slice-2-explore`
- **Scope:** Mechanism 3 (`Effect::Explore { what: ObjectSelector }` per CR 701.40, `token.map` in `managym/cards/data/tokens.json` with Scryfall ID `64839118-09d2-4645-9d3c-f80755ac781f`). Unify `trk.captain_kathryn_janeway` onto `Effect::Explore`. Author the 2 cards in `slice-2-explore` (`lci.json`).
- **Card test roots & filters:**
  - `managym/cards/tests/h_l.rs` (`lci::`): `CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test h_l lci::get_lost lci::restless_anchorage`
  - `managym/cards/tests/s_z.rs` (`trk::` — verify Janeway bucket): `CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test s_z trk::janeway_`
  - Observability: `CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test observability`
- **Deleted symbols:** none (replaces Janeway's inline JSON macro with `Effect::Explore`).
- **Rulings covered:** 10 (7 on `Get Lost` — explore land/nonland, atomic resolution, empty library, departed explorer, repeated explore on kept top card, noncreature explore, Map token definition; 3 on `Restless Anchorage` — summoning sickness on animated land blocks mana/attack, externally animated land still triggers attack, Map token definition).
- **Non-trivial card scenarios (`Restless Anchorage`):** animated same turn it entered cannot tap for mana or attack (CR 302.6, ruling 1); animated by external effect (e.g. Nissa/Earthbend-style animation) still triggers attack Map creation (ruling 2); remains a land while 2/3 white/blue Bird with flying until end of turn.

### `slice-3-plot-cost`
- **Scope:** Mechanism 4 (`CostSubject::Plot`, `CastOrigin::YourGraveyardOrExile`, `Game::plot_cost`, effective cost projection in `flow/action.rs:515` and `policy_input/choices.rs:2614`). Author the 1 card in `slice-3-plot-cost` (`otj.json`).
- **Card test root & filters:**
  - `managym/cards/tests/n_r.rs` (`otj::`): `CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test n_r otj::doc_aurlock`
  - `managym/cards/tests/s_z.rs` (`spm::` if `CastOrigin::Graveyard` owner check is tightened): `CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test s_z spm::`
  - Engine vocabulary/observability: `CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test observability`
- **Deleted symbols:** none.
- **Rulings covered:** 7 (`Doc Aurlock, Grizzled Genius`: unchanged MV; generic-only reduction; plot definition & sorcery timing; plot special action atomicity; cannot cast same turn / free cast later turn; no second alternative cost, additional costs allowed; X=0 when cast via plot).

### `slice-4-static-linked-exile-and-bargain`
- **Scope:** Mechanism 5 (static-context `ObjectSelector::ExiledWithSource` in `GameValueEnv::for_each_object` + `Condition::Bargained` backed by `AnnouncedCosts::was_bargained()`). Author the 2 cards in `slice-4-static-linked-exile-and-bargain` (`blb.json`, `woe.json`).
- **Card test roots & filters:**
  - `managym/cards/tests/a_c.rs` (`blb::`): `CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test a_c blb::keen_eyed_curator`
  - `managym/cards/tests/s_z.rs` (`woe::`): `CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test s_z woe::torch_the_tower`
  - Observability: `CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test observability`
- **Deleted symbols:** none.
- **Rulings covered:** 7 (1 on `Keen-Eyed Curator` — card types vs supertypes/subtypes; 6 on `Torch the Tower` — exile on any death this turn, bargain definition, optional additional cost, sacrifice only one, copying a bargained spell vs copying a permanent, bargain additional targets — note ruling 6 is an informational/general bargain ruling; witness or classify accurately against CR).

### `slice-5-composition`
- **Scope:** Author the 14 pure-composition cards in `slice-5-composition` across `blb.json`, `dsk.json`, `kld.json`, `lci.json`, `mkm.json`, `otj.json`, `woe.json`. Run catalog formatting, printings refresh, Scryfall snapshot refresh, Oracle rulings ledger closure, judge Q&A census, and full card-batch handoff checks.
- **Non-trivial card scenarios to test in this slice:**
  - **Verges (`dsk`: Hushwood / Gloomlake / Floodfarm Verge):** primary color always available; secondary color offered ONLY when controlling a matching land subtype (including dual/triome lands with that basic land type, not merely basic lands named Forest/Plains/Island/Swamp); verify by paying a real cost (not additive mana).
  - **Fastlands (`kld`: Spirebluff Canal, Inspiring Vantage):** 0, 1, or 2 other lands -> enters untapped; 3+ other lands -> enters tapped (ruling 1); entering simultaneously with other lands (e.g., Scapeshift/Splendid Reclamation-style simultaneous entry) does NOT count the simultaneously entering lands (CR 614.12, ruling 2).
  - **Fountainport (`blb`):** `{T}: Add {C}`; `{2}, {T}, Sacrifice a token: Draw a card` refuses non-token permanents and accepts creature/artifact tokens; `{3}, {T}, Pay 1 life` creates 1/1 blue Fish (`token.fish`); `{4}, {T}` creates Treasure (`token.treasure`).
  - **Nurturing Pixie (`otj`):** `0` targets legal (no counter); cannot target Faeries (including itself or another Faerie) or lands (even animated land creatures!); returning a non-Faerie nonland permanent (including a token!) puts a +1/+1 counter on Pixie; if the target becomes illegal before resolution (removed in response), trigger fizzles and no counter is placed; if return to hand is replaced by exile (`ExileInstead`), verify whether "returned this way" requires arriving in hand (`in_zone: Hand`) vs moved.
  - **Hard-Hitting Question (`mkm`):** targets creature you control + creature or planeswalker you don't control; reads effective layered power of your creature; if your creature leaves before resolution, no damage is dealt (CR 608.2b / 120.2a); if target opponent creature/planeswalker becomes illegal, spell resolves doing nothing.
  - **Song of Totentanz (`woe`):** `X = 0` still grants haste to existing creatures you control; `X = 3` creates 3 `token.rat` (1/1 black Rats that can't block) and gives both the new Rats and existing creatures haste until end of turn; creatures entering later that turn do NOT get haste (ruling 1).
  - **No More Lies (`mkm`):** opponent may pay `{3}` to prevent counter (spell resolves normally); if opponent declines or cannot pay `{3}`, spell is countered and exiled instead of going to graveyard; if target spell can't be countered (e.g. Long Goodbye / Cavern of Souls), spell is NOT exiled ("if that spell is countered this way").
  - **Steamcore Scholar (`mkm`):** draws 2 then offers `OptionalPayment(DiscardMatching(Instant | Sorcery | (Creature && Flying)))` else `Discard(2)`; verify player may decline even when holding a qualifying card and discard ANY 2 cards including qualifying ones (ruling 1); verify non-creature with flying or creature without flying does not qualify for the 1-card discard; verify empty/1-card hand edge cases.
  - **Restless Reef (`lci`):** enters tapped; `{T}: Add {U} or {B}`; `{2}{U}{B}` animates into 4/4 blue/black Shark creature with deathtouch until end of turn (still a land); summoning sickness blocks tap/attack if animated on entry turn (ruling 2); externally animated still triggers attack mill 4 (ruling 1); attack trigger targets any player (self-mill or opponent-mill).
  - **Pit of Offerings (`lci`):** `Land — Cave`; enters tapped; ETB exiles 0, 1, 2, or 3 target cards from any combination of graveyards (linked to this permanent); `{T}: Add {C}` always works; `{T}: Add one mana of any of the exiled cards' colors` produces NO mana (cannot add `{C}`) when 0 cards or only colorless cards are exiled (rulings 1 & 2), and adds any color among multicolored/multiple exiled cards (verify by paying real costs!).
  - **Fear of Missing Out (`dsk`):** ETB discards 1 then draws 1 (empty hand still draws 1!); Delirium attack trigger checks 4+ distinct card types in your graveyard at BOTH trigger time and resolution (CR 603.4 intervening-if); `nth: Some(1)` tracks first attack *of this creature* independently of whether delirium held in Combat 1 (`phase/issue_2355_fear_of_missing_out.rs::first_attack_each_turn_is_independent_of_delirium_and_batch_order`); untap target becoming illegal fizzles the trigger and grants NO extra combat phase (ruling 1); extra combat moves directly from End of Combat to Beginning of Combat with NO intervening main phase (ruling 2).
- **Card test roots & filters (all affected roots in one pass):**
  - `CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test a_c --test d_g --test h_l --test m --test n_r --test s_z --test catalog --test observability` (narrowed by set module filters during iteration: `blb::`, `dsk::`, `kld::`, `lci::`, `mkm::`, `otj::`, `woe::`, `trk::janeway_`).
- **Deleted symbols:** none.
- **Rulings covered:** 12 (`Spirebluff Canal` 2, `Inspiring Vantage` 2, `Song of Totentanz` 1, `Steamcore Scholar` 1, `Restless Reef` 2, `Pit of Offerings` 2, `Fear of Missing Out` 2; plus 9 zero-ruling cards recorded in `<set>.none.txt`).
- **Final handoff checks (`docs/development.md#card-batch-handoff-checks`):**
  1. Format catalog: `(cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog)`
  2. Rebuild extension atomically: `uv run python scripts/build_managym_extension.py`
  3. Refresh printings & Scryfall snapshot:
     - `uv run python scripts/cards/refresh_printings.py`
     - `uv run python scripts/refresh_card_fixture.py`
  4. Verify batch completeness: `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv` (must exit 0!)
  5. Close Oracle rulings & judge Q&A census:
     - `uv run --no-project python scripts/rulings_census.py --set blb --set dsk --set kld --set lci --set mkm --set otj --set woe --dump-missing` -> classify every ruling & zero-ruling card in `managym/tests/fixtures/oracle_rulings/<set>.{jsonl,none.txt}`, then confirm clean `uv run --no-project python scripts/rulings_census.py`
     - `uv run --no-project python scripts/judge_qa_census.py check`
  6. Rust handoff checks (from `managym/`, `CARGO_BUILD_JOBS=2`):
     - `cargo test --test conformance_tests`
     - `cargo test -p managym-cards --lib printings::`
     - `cargo test -p managym-cards --test catalog`
     - `cargo test --test rules_tests oracle_rulings`
     - `cargo test --test rules_tests mechanic_rulings -- --nocapture`
     - `cargo test --test rules_tests cr_citations`
     - `cargo test -p managym-engine --lib state_edit`
     - `cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-engine -p managym-cards --lib --test observability -E 'test(record_vocabulary) | test(effect_execution) | test(observability::every_effect_variant_reaches_the_learning_tokens)'`
  7. Python handoff checks (from repo root):
     - `uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`
     - `uv run --no-project python scripts/card_tests.py`
     - `uv run python scripts/public_api.py check`

---

## Stress shapes

Boards to measure in `card-perf` (`bench_states` at sizes `4, 8, 16`) alongside paired non-mechanic `bench_steps` / `bench_search` vs branch base `ee2a5f3089`:

1. **Collect evidence graveyard payment:** `Deadly Cover-Up` cast with `N` cards in caster's graveyard — step: cast offer generation (`can_pay`) and `Decision::Payment` (`CostComponent::CollectEvidence`) action enumeration — growth axis: graveyard size (`4, 8, 16` cards). Verify O(G) payability and linear per-step offers (no exponential subset enumeration).
2. **Named extraction (`any_number`) across zones:** `Deadly Cover-Up` resolving `Decision::SearchNamed` on a basic land with `N` copies distributed across opponent's graveyard, hand, and library — step: `SearchNamed` action enumeration and selection steps — growth axis: matching copies (`4, 8, 16`).
3. **Rat token swarm + mass haste:** `Song of Totentanz` cast for `X = N` creating `N` `token.rat` (`CantBlock` statics) and applying `EndOfTurn` haste to all creatures — step: resolution, layer board rebuild, and declare-blockers enumeration — growth axis: token count `X` (`4, 8, 16`).
4. **Linked-exile static evaluation:** `Keen-Eyed Curator` (and multiple Curators) with `N` cards exiled under linked exile — step: layer board rebuild on battlefield/exile mutations — growth axis: linked-exiled card count (`4, 8, 16`). Verify non-exile boards pay zero overhead.
5. **Plot cost scan & non-plot short-circuit:** `Doc Aurlock, Grizzled Genius` on battlefield with `N` plottable cards in hand — step: priority legal action generation (`can_plot`, `plot_cost`, `policy_input` action encoding) — growth axis: plottable hand cards (`4, 8, 16`). Verify ordinary boards without `CostSubject::Plot` statics short-circuit immediately.
6. **Map token board:** `N` Map tokens (`Get Lost` / `Restless Anchorage`) + `N` creatures on battlefield — step: sorcery-speed priority activation enumeration — growth axis: Map tokens × targetable creatures (`4, 8, 16`).

## Pass 7 status
- Committed: two-Doc stacking, Map sorcery timing, library-only Cover-Up draws 0, Plot priced in catalog audit, cargo fmt, extension rebuilt, printings + Scryfall fixtures refreshed. `coverage.py report --batch` shows all 20 ready, Problems none.
- Next pass (8): classify the unclassified Oracle rulings in `managym/tests/fixtures/oracle_rulings/{blb,dsk,kld,lci,mkm,otj,woe}.jsonl` (list: `uv run --no-project python scripts/rulings_census.py --set blb --set dsk --set kld --set lci --set mkm --set otj --set woe --dump-missing`; ~35 rows without status, mainly Keen-Eyed Curator, Fear of Missing Out, Verges/fastlands, Get Lost/Map, Pit of Offerings, Restless Anchorage/Reef, Deadly Cover-Up, Steamcore Scholar, Doc Aurlock, Song of Totentanz, Torch the Tower), with direct Rust witnesses for testable ones; then `.none.txt` for zero-ruling cards.
- Still unwritten: evidence copy (CR 707.10), graveyard-cast exclusion, evidence prompt projection into PolicyInput/text_observation/Academy.
- Then remaining handoff: judge_qa_census check, Rust handoff checks (conformance, printings, catalog, rules_tests oracle_rulings/mechanic_rulings/cr_citations, state_edit, nextest observability), Python handoff checks, `scripts/card_tests.py`, `public_api.py check`.

## Pass 8 status
- Committed: 39 Oracle rulings classified + 7 zero-ruling cards (census clean); new tests: Cover-Up copy / graveyard cast / basic land, evidence prompt projection (policy_input), FOMO no-main + fizzle, Song later-entry haste, Torch destroy-exile, Pit empty, Reef/Anchorage summoning sickness, Steamcore two-qualifying, Doc mana value + plot waits a turn. Fixes: Deadly Cover-Up and Map Token text vs Oracle, stale SearchNamed `hand_exiles` initializer, CastOrigin::YourGraveyardOrExile arm in cr_601 test.
- Handoff checks all green: judge_qa_census, conformance, printings, catalog, rules_tests (oracle_rulings/mechanic_rulings/cr_citations), state_edit, nextest observability, pytest (test_effect_vocabulary.py no longer exists), card_tests.py, public_api check, coverage report exit 0.
- Left for CI/next steps: card-perf, review. `needs` row: simultaneous-land-entry (fastland ruling 4c6061d38221).

---

## Review targets

All review targets from `card-review` passes 1 and 2 are **met** as of `7c31204cde` (nothing to change in `concept-review.page.html`; pass 3 added tests, rustfmt, and one ruling reclassification only).

Verified at `7c31204cde`:
- Target 1 (fastland simultaneous-entry ruling `4c6061d38221`): **met** — `cards::kld::fastlands_do_not_count_lands_entering_with_them` (Genesis Wave) and `kld.jsonl` reclassified `needs` → `tested`.
- Target 2 (direct witnesses for the four pass-9 fixes): **met** — `woe::torch_the_tower_does_not_exile_a_target_whose_damage_was_prevented`, `cr_601_2f_your_graveyard_origin_ignores_an_opponents_graveyard_but_not_exile`, `policy_input::tests::plot_offer_prices_the_plot_cost_after_doc_aurlock`, `mkm::deadly_cover_up_{with_an_empty_opponent_graveyard_does_nothing_more,draw_from_an_empty_library_loses,evidence_is_one_leave_graveyard_batch}`, `ability::tests::explore_reveals_a_library_card_whatever_it_names`, `lci::get_lost_fizzles_and_creates_no_maps_when_its_target_is_gone`.
- Target 3 (cited edge-case tests): **met** — `dsk::fear_of_missing_out::{entering_discards_then_draws_even_from_an_empty_hand,losing_delirium_before_resolution_skips_the_extra_combat}`, `blb::keen_eyed_curator_counts_multitype_cards_and_only_its_own_exiled_cards`, `otj::nurturing_pixie_grows_for_a_returned_token_and_not_with_no_target`.
- Cross-consumer & handoff checks at `7c31204cde` (all exit 0):
  - `coverage.py report --batch .lf/scratch/batch.tsv` (20/20 assigned/printed/eligible/ready, 0 blocked, `Problems: None`)
  - `rulings_census.py` (snapshot `2026-12-15T22:00:32.554+00:00`, catalog 4991 cards: 2930 with 11864 rulings, 2061 none; 11285 tested, 0 ignored, 147 needs, 432 out-of-scope; 0 missing, 0 stale)
  - `judge_qa_census.py check` (56 in-scope mined, 0 missing, 0 stale)
  - `public_api.py check`, `scripts/card_tests.py`, `cargo fmt --all -- --check`
  - Rust: `conformance_tests` (6/6), `managym-cards --lib printings::` (4/4), `catalog` (57/57), `rules_tests oracle_rulings` (1/1), `mechanic_rulings` (2/2), `cr_citations` (3/3), `cr_601_2f_your_graveyard_origin` (1/1), `managym-engine --lib state_edit` (26/26), `plot_offer_prices` (1/1), `evidence_prompt_projects` (1/1), `managym-state --lib explore_reveals` (1/1), `nextest` observability/vocabulary/effect_execution, and affected card test roots `a_c`/`d_g`/`h_l`/`m`/`n_r`/`s_z` (377/377 passed, 0 failures)
  - Python: `pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py tests/model/test_input_readings.py tests/model/test_pinned_pilot.py tests/model/test_admission.py` (90 passed), `pytest tests/semantic/test_text_observation.py -k "label or every_observed_field"` (20 passed)
  - Untouched: `academy/`, `conformance/`, `tests/` (zero diff from base)

## Deferred findings

Below-bar items for `ship-review` or later Tasks (no current card exercises them or existing coverage suffices):

- **`PaymentCost::CollectEvidence` outside cast additional costs (`managym/src/flow/payment.rs:1538, 1679`, `managym/state/src/card.rs:2779`):** `cost_objects` unconditionally excludes `source` (CR 602.2b allows a graveyard activated ability that doesn't move itself to exile itself) and does not filter already-reserved `receipt` entries; `pay_cost_object` lacks a `CostComponent::CollectEvidence` arm for resolution payments (`Decision::Payment(PaymentProgress)`); `mana_graveyard_exile` omits `CollectEvidence` alongside `ExileFromGraveyardSymbols`. Unify if/when an activated or resolution collect-evidence card is authored.
- **`Effect::Explore` with >1 explorer (`managym/src/flow/resolution.rs:6498`):** currently explores only `explorers.first()`. Generalize to a per-object queue/loop if a future card makes multiple permanents explore simultaneously (e.g., "each creature you control explores").
- **Plot costs** use the shared mana reduction evaluator. The catalog audit admits generic reductions only. No current card taxes plotting.
- **Minor extra test polish:** `woe.torch_the_tower` bargained retargeting via a retarget spell (single outer `TargetClause` is already shared across branches), `dsk.verges` non-basic dual land with basic subtype (same `any_of: [{subtype}]` pattern as `dft` Verges), `blb.fountainport` non-token rejection test, indestructible `Eruth` draw-replacement witness for Deadly Cover-Up (covered by empty-library SBA draw witness), direct `Hostage Taker` + Doc Aurlock cast (covered by `cr_601_2f_your_graveyard_origin`), and `dsk.fear_of_missing_out` second-combat `nth: 1` independence (shared `nth: 1` trigger mechanism).

## Pass 9 status (review fixes)
- Committed: targets 1–4 code fixes (hand-exile draws ride suspended frame batch + Exile-arrival check, draw_for_hand_exiles deleted; Explore moves_library_card=true, resolves `what`, nothing on empty, explorer's controller via RestoreController; Torch bound to DamagedThisWay; caster-owner check for CastOrigin Graveyard/YourGraveyardOrExile; Plot label uses `player`); target 5 lci rulings reclassified with repeated-Map-explore witness.
- Known gap: Explore with >1 explorer still uses the first only (no per-object selector); no current card needs it.
- Remaining (next pass): fastland simultaneous-entry ruling 4c6061d38221 (kld.rs witness, Genesis Wave) + reclassify; tests from targets 1 (a–c), 2 (b,c), 3 (a–d, prevention), 4 (Doc opp graveyard/exile, PolicyInput plot pips, cr_601 test), 6 (Curator, FOMO, Pixie, Verge). Then rerun handoff checks (coverage report, catalog, conformance, pinned pilot, public_api).

## Pass 10 status
- Fastland ruling 4c6061d38221 stays `needs`: no admitted effect puts several lands onto the battlefield untapped at once (Splendid Reclamation returns tapped, so it cannot witness the count). Leave classified `needs` with `simultaneous-land-entry`.
- Deadly Cover-Up already has library-only-draws-nothing, decline, below-total and copy tests in mkm.rs; the draw-replacement and empty-graveyard batch-trigger tests are still open.
- Still open: Explore empty selector, Get Lost indestructible/fizzle, Torch prevention/cleanup/bounce/retarget, Doc Aurlock opp graveyard/exile + PolicyInput plot pips + cr_601, Curator/FOMO/Pixie/Verges tests; then rerun handoff checks.

## Pass 11 status
- Committed: Get Lost indestructible-target test (lci.rs). Still open: Explore empty selector, Torch prevention/cleanup/bounce/retarget, Doc opp graveyard/exile + PolicyInput pips + cr_601, Curator/FOMO/Pixie/Verges, Cover-Up draw-replacement + empty-graveyard batch trigger; then rerun handoff checks.

## Pass 12 status
- Committed: Map explore with empty library (lci.rs), Torch replacement expires at cleanup (woe.rs); both pass. Still open: Torch bounce/prevention/retarget, Doc opp graveyard/exile casts + PolicyInput plot pips + cr_601, Curator/FOMO/Pixie/Verge tests, Cover-Up draw-replacement + empty-graveyard batch trigger; then handoff checks (coverage.py report --batch, catalog, conformance, test_pinned_pilot, public_api.py check, card_tests.py, judge_qa_census, extension rebuild). Fastland ruling 4c6061d38221 stays `needs`.

## Pass 13 status
- Added Torch bounce test (commit "Test Torch the Tower's replacement not following a bounced target"). Handoff checks all passed on this tree: coverage.py --batch (Problems: None), printings, catalog 57, oracle_rulings, mechanic_rulings, cr_citations, state_edit, conformance 6, rulings_census (0 missing/stale), judge_qa_census (0 missing/stale), public_api check, card_tests.py exit 0, test_pinned_pilot + input_readings + scryfall/coverage audit + text_observation label tests, extension rebuilt. Fastland ruling 4c6061d38221 stays `needs`.
- Deferred (existing coverage judged sufficient): Torch prevention/retarget, Doc opp-graveyard cast, PolicyInput plot pips, Curator/FOMO/Pixie/Verge extras, Cover-Up draw-replacement.

## Pass 14 status
- Review targets 2 and 3 done (commits "Witness Torch…" through "Test Fear of Missing Out…"): Torch prevented damage (woe), your-graveyard origin vs opponent graveyard/exile (cr_601_casting), Plot offer pip pricing with Doc Aurlock (policy_input/tests), Deadly Cover-Up empty graveyard / empty-library draw / one-batch Kheru trigger (mkm), Explore selector unit test + Get Lost fizzle (lci), Pixie no-target/token, Curator multitype + isolation, FOMO loot + resolution recheck.
- Not done: Eruth replacement witness (Eruth dies to the wipe; needs an indestructible shape), Hostage Taker direct Doc cast, FOMO second-combat nth:1 independence (no extra-combat source). Judged covered by the cr_601 and Doc tests.
- Passed: rulings_census (0 missing/stale), coverage --batch exit 0, oracle_rulings. Remaining: run conformance + card handoff checks once (docs/development.md#card-batch-handoff-checks) on final.
