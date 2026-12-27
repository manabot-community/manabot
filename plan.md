## EXPLICIT OPERATOR DECISION (Dec 26 — DO NOT ASK AGAIN)

1. **`Squandered Resources` + Blood Moon/Aphemia `CoupledSearch::visit_board` hang:** **APPROVED to remove `Squandered Resources` from this batch** so the other 17 green cards can ship immediately! Revert/remove `Squandered Resources` cleanly from cards JSON, printings TSV, Oracle rulings, tests, and `.lf/scratch/batch.tsv`, and record the Auto seed-5 step-131 `CoupledSearch::visit_board` hang as a single-card follow-up in the PR/handoff.
2. **Ship the 17 green cards:** Rebuild `managym/_managym*.so` under `/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1`, verify `coverage.py`, `rulings_census.py`, `judge_qa_census.py check`, `clippy`/`fmt`, and advance cleanly through `card-review` to `compress` and `land`.

---

# Cube staples 21 — enchantments and continuous effects, part 1 of 2 (18 cards)

Batch manifest: `.lf/scratch/batch.tsv` (18 Oracle IDs, none currently admitted on `main` `ffa8e2e1e`, none in open sibling branches, none in `.lf/wave/coverage/review.jsonl`, 0 blocked).
Fetched Scryfall WotC rulings cache: `.lf/scratch/rulings_18.json` (84 rulings across 16 cards; 0 for Spirited Companion and Bitter Reunion).

## Host & Execution Constraints (carry through every pass)

- **Shared native build slot on mini-heart:** wrap every Cargo build, measurement, native test, and extension rebuild in:
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 <cmd>
  ```
  Acquire only those two lock paths, in that exact order, and release both locks between commands. Use `sccache`.
- **Bounded native test execution on macOS (no GNU `timeout`):** place `perl -e 'alarm 290; exec @ARGV' --` after the two `lockf` commands and `env CARGO_BUILD_JOBS=1`, immediately before the test binary. When compilation may take time, pre-build with `cargo test --no-run` under the same locks first. Group focused filters served by the same test binary into one bounded command and record the matched checks.
- **Python & Scryfall:** run Python via `uv run` (`uv run --no-sync` when the checkout venv is already populated). Use the local verified Default Cards snapshot `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"` (quoted) for `scripts/cards/refresh_printings.py` and `scripts/refresh_card_fixture.py`; fetch live only if a printing or ruling is absent. Rebuild this checkout's extension before refreshing printings or running `scripts/cards/coverage.py` / `scripts/judge_qa_census.py check`.
- **Compatibility & invariants:** preserve 0.4.x compatibility, both `card_frames` settings of the single-graph `PolicyInput`, exact legal offers under `skip_trivial`, hidden-information privacy, deterministic replay/fork identity, and unaffected digests/receipts. Append discriminants and use omit-default fields.
- **Pre-push & sync hygiene:** run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` after the last Rust edit before each push. Whenever a Rust enum or struct used outside its crate gains a variant or field (slices 1–4), run the workspace clippy check (`cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`) before the first push. Before `lf sync --continue`, inspect every resolved conflict path for residual conflict markers and rerun affected tests.
- **No extra Work or Workspaces.** Keep bounded fixtures only (no artificial load or full training); run seeded QA in the foreground with the timeout after lock acquisition, starting with a few seeds per payment mode.

## Shared mechanisms

All four engine extensions append to their exact CR-aligned owners without introducing split vocabularies, one-card verbs, or hot-path state bloat. No existing symbols need deletion.

### 1. Paid-object producible mana types — `ManaTypeSource::PaidCouldProduce(How)` (`slice-1`)

- **CR rule & noun:** CR 106.7 ("mana a permanent could produce" — any type an ability of that permanent would produce if it resolved now, accounting for replacement effects and ignoring costs/restrictions), CR 605.1a / 605.3b (activated mana ability), CR 608.2h (last known information as the paid permanent last existed on the battlefield), CR 106.5 (no producible type adds nothing).
- **Precedents:**
  - **Phase:** `crates/engine/src/game/mana_sources.rs` (L8771–8828, `sizing_resolutions_capture_produceable_types_for_untap_candidates`, `untap_referent_could_produce_and_capacity`) and `crates/engine/src/game/could_produce.rs` capture `snapshot.lki.produceable_mana_types` in the cost-paid LKI snapshot for both per-candidate capacity/supply sizing and resolution.
  - **Forge:** `forge-gui/res/cardsfolder/s/squandered_resources.txt` (`A:AB$ ManaReflected | Cost$ Sac<1/Land> | ColorOrType$ Type | Valid$ Defined.Sacrificed | ReflectProperty$ Produce`) and `forge-game/.../effects/ManaReflectedEffect.java` (`CardUtil.getReflectableManaColors`) reflect types from the sacrificed land's LKI.
  - **XMage:** `Mage.Sets/src/mage/cards/s/SquanderedResources.java` (`SimpleManaAbility` + `SacrificeTargetCost(land)` + `SquanderedResourcesEffect`) unions `getManaTypesFromPermanent` across controlled lands in `getNetMana` during playable-state checks and reads `SacrificeTargetCost.getPermanents().get(0)` at resolution. (Historical XMage bug #6698 showed that failing to probe per-candidate outputs breaks castability checks.)
- **Single owner & compact encoding:** append `ManaTypeSource::PaidCouldProduce(How)` in `managym/state/src/ability.rs` (reuses `How` alongside `ObjectSelector::Paid(How)` and `ManaTypeSource::CouldProduce`). No field added to `Permanent` or `PermanentLki` (avoids bloating every departure): capture `paid_producible_mana: ManaTypeSet` (1 byte, `#[serde(skip_serializing_if = "ManaTypeSet::is_empty")]`) on `PendingManaOutput` (and pass through `EffectFrame` when `complete_mana_output` builds it) right before `costs.batch` sacrifices the chosen permanent in `complete_mana_upfront` (`managym/src/flow/mana.rs`).
- **Managym choice:**
  - Extract `Game::permanent_producible_mana_types(&self, id: PermanentId, view: &Characteristics, allow_could_produce: bool) -> ManaTypeSet` shared by `ManaTypeSource::CouldProduce` (`allow_could_produce = false` to stop Reflecting Pool self-loops) and `ManaTypeSource::PaidCouldProduce` (`allow_could_produce = true`, depth 1, so sacrificing a `Reflecting Pool` beside a `Forest` produces `{G}`).
  - In `mana.rs` supply scan (around line 5341), generalize the `How::Exiled` per-candidate probe so `How::Sacrificed` also probes each candidate land when `output` reads `PaidCouldProduce(How::Sacrificed)`. Keep payment search from treating 0-mana lands (`Mana::default()`) as productive mana while allowing **priority** mana activation to legally sacrifice a 0-mana land (e.g. `Dark Depths` / fetchland) and add nothing (2004-10-04 WotC ruling).
  - Preserve `activation.chosen` into `PendingManaOutput.spent` when `activation.sacrifice.is_some()` and `output` reads `PaidCouldProduce`, and record `reads.fields |= ABILITIES | SUBTYPES | CARD_TYPES` in `layers.rs::effect_reads`.
- **Consumer projection:** `ability_description.rs` ("Add one mana of any type the sacrificed/exiled permanent could produce"), `cards/tokens.rs` (append discriminant), `PolicyInput` (both `card_frames` layouts via definition tokens), `text_observation`, `Academy` mana-choice labels, `observability.rs`.
- **Rust fixture scenarios:** basic land (`Forest` -> `{G}`), dual/shockland (`Steam Vents` -> choice of `{U}` or `{R}`, tapped or untapped), colorless land (`Wastes` / `Ancient Tomb` -> `{C}`), 5-color land (`Mana Confluence` / `Everywhere` -> WUBRG choice), land under `Blood Moon` (sacrificed `Steam Vents` -> `{R}` only via LKI), `Reflecting Pool` sacrificed beside `Forest` -> `{G}`, 0-mana land (`Dark Depths` / fetchland) legal at priority adding 0 mana and ignored for payment funding, auto and manual payment modes paying a colored spell cost by sacrificing a land, replay/fork determinism.

### 2. Dynamic land-count mana-value bound — `SourceRelation::ManaValueAtMostYourLands` (`slice-2`)

- **CR rule & noun:** CR 118.9 (alternative cost "without paying its mana cost"), CR 202.3e (spell mana value including chosen X on the stack), CR 601.2b (at most one alternative cost), CR 601.3 (casting restrictions: "only during your turn", "no more than two spells each turn").
- **Precedents:**
  - **Phase:** no `Fires of Invention` card precedent; `casting.rs` enforces at-most-one alternative cost and cast prohibitions independently.
  - **Forge:** `forge-gui/res/cardsfolder/f/fires_of_invention.txt` uses two `CantBeCast` statics (`Caster$ You.!Active` and `NumLimitEachTurn$ 2`) plus `S:Mode$ Continuous | Affected$ Card.nonLand+cmcLEX | MayPlay$ True | MayPlayWithoutManaCost$ True | AffectedZone$ Hand,Graveyard,Exile,Command,Library | MayPlayDontGrantZonePermissions$ True` with `SVar:X:Count$Valid Land.YouCtrl`.
  - **XMage:** `Mage.Sets/src/mage/cards/f/FiresOfInvention.java` (`ManaValueLessThanControlledLandCountPredicate`) and `FiresOfInventionTest.java` (tests controlled land count threshold 3 vs 4, opponent's exiled card via Gonti using *your* land count not owner's, choosing to pay normal mana cost despite free eligibility, 2-spell-per-turn cap resetting next turn, and opponent-turn prohibition). (XMage's older `CastFromHandWithoutPayingManaCostEffect` missed non-hand zones; Forge's cross-zone model matches Oracle text.)
- **Single owner & compact encoding:**
  - Timing and spell-count restrictions reuse existing `StaticAbility::PlayerHas` with `Modification::CantCast(Any)` conditioned on `Condition::Not(Condition::YourTurn)` and `Modification::CantCastMoreThan { spells: Any, each_turn: 2 }` — zero new `Modification` variants.
  - Append `SourceRelation::ManaValueAtMostYourLands` in `managym/state/src/predicate.rs` (1-byte `Copy` enum; zero growth on `CardPredicate`, beside `ManaValueAtMostSourcePower` and `ManaValueAtMostManaSpentToCast`). Add lazy `your_lands: Option<u32>` on `PredicateSource`, populated in `statics.rs::predicate_source` only when `predicate.source_relation == Some(SourceRelation::ManaValueAtMostYourLands)`, counting lands controlled by `source.controller` on the current layer board.
- **Managym choice:** `StaticAbility::SpellsHaveAlternative { who: Actor::You, predicate: CardPredicate { source_relation: Some(SourceRelation::ManaValueAtMostYourLands), .. }, cost: AlternativeCost::Pay { cost: Mana("{0}"), .. } }`. Naturally applies to every zone with an ordinary cast permission without granting zone permission (CR 118.9), excludes competing alternative costs (`Flashback`, `Impending`, `Bestow`, `Overload`), forces `X = 0` when chosen, keeps additional costs/taxes payable, and counts the source's controller's lands even when casting an opponent's exiled card. In `layers.rs`, record `CARD_TYPES | CONTROL` for `SourceRelation::ManaValueAtMostYourLands`.
- **Consumer projection:** `ability_description.rs`, `cards/tokens.rs` (append `SourceRelation` token), `PolicyInput` (both `card_frames` layouts), `text_observation`, `Academy`, `observability.rs`.
- **Rust fixture scenarios:** MV <= lands free vs MV > lands denied (and unlocked after playing 4th land); casting opponent's exiled spell uses *your* land count; declining free cast to pay normal mana (and X > 0 normal vs X = 0 free); Adventure / creature cast counts as 2 spells; Fires itself + prior spell caps turn at 2 (countered spell still counts); opponent's turn blocks instant AND resolution-time casts (`CastDuringResolution`); land plays and activated abilities remain unrestricted; mandatory additional costs (`Fling`) and taxes (`Thalia`) still paid on free cast; Flashback / Impending cannot combine with Fires' free cast.

### 3. Enchanted-permanent predicate — `CardPredicate::enchanted` (`slice-3`)

- **CR rule & noun:** CR 303.4 / 303.4b ("enchanted" — a permanent with at least one Aura attached to it, regardless of who controls the Aura; distinct from CR 700.9 `modified` which counts only Auras the permanent's controller controls).
- **Precedents:**
  - **Phase:** `crates/engine/src/game/casting.rs` (`FilterProp::EnchantedBy`), `crates/engine/src/game/layers.rs` (`StaticCondition::SourceIsEnchanted`).
  - **Forge:** `forge-gui/res/cardsfolder/c/calix_guided_by_fate.txt` (`ValidSource$ Card.Self,Creature.enchanted+YouCtrl`) and `CardPredicates` checking attached Auras.
  - **XMage:** `Mage.Sets/src/mage/cards/c/CalixGuidedByFate.java` uses `EnchantedPredicate.instance` alongside `CalixGuidedByFatePredicate` (`this` or enchanted creature you control).
- **Single owner & compact encoding:** add `#[serde(skip_serializing_if = "std::ops::Not::not")] pub enchanted: bool` on `CardPredicate` in `managym/state/src/predicate.rs`, directly beside `equipped: bool` and `modified: bool` (verify the compile-time `size_of::<CardPredicate>() <= 240` assert; pack bools if alignment would exceed 240).
- **Managym choice:**
  - Evaluate `enchanted` as `self.has_attachments && game.attachments(id).any(|a| self.view(a).subtypes.iter().any(|s| s == "Aura"))` (any controller's Aura, matching CR 303.4) in both `layers.rs` (`LayerPredicate::reads_enchanted`, adding `SUBTYPES` to `ReadSet`) and live predicate views (`statics.rs` / `predicate.rs`). Include `enchanted: false` in `CardPredicate::type_fields_only`.
  - Compose `Calix, Guided by Fate`'s second trigger as `DealsCombatDamage { subject: Matching { whose: You, predicate: AnyOf([This, { card_type: Creature, enchanted: true }]) }, to: Some(AnyPlayer), per: Per::Object }` with `If(Controls(nonlegendary enchantment)) -> MayOnceEachTurn -> CreateTokenCopy { of: Chosen(nonlegendary enchantment you control) }`. (Existing `triggers.rs:1777` suppresses re-triggering once taken, and `CreateTokens` -> `AttachOnEntry` handles copying an Aura without targeting per CR 303.4f/g.)
- **Consumer projection:** `ability_description.rs` ("enchanted"), `cards/tokens.rs` (append predicate field token), `PolicyInput` (both `card_frames` layouts), `text_observation`, `Academy`, `observability.rs`.
- **Rust fixture scenarios:** Calix Constellation triggers on itself entering and on another enchantment entering (not opponent's); combat damage by Calix, by a creature enchanted by your Aura, and by a creature enchanted by an *opponent's* Aura (positive) vs unenchanted or only-equipped creature (negative); non-targeting choice at resolution (no priority between choice and token creation); cannot copy legendary enchantment (including Calix); declining first trigger of simultaneous hits lets second offer, accepting spends the once-per-turn cap so second stack trigger does nothing and double-strike second hit does not re-trigger; copied Aura enters attached via `AttachOnEntry` without targeting (and is suppressed if no legal host); copied enchantment copies copiable values / token / clone / X=0 and fires its own ETB/Constellation triggers.

### 4. Monarch designation condition — `Condition::IsMonarch { who }` (`slice-4`)

- **CR rule & noun:** CR 726.1 ("the monarch" designation).
- **Precedents:**
  - **Phase:** `crates/engine/src/game/layers.rs` (`StaticCondition::IsMonarch { player }`, `eval_is_monarch`, CR 725.5 / 726 vacancy rule).
  - **Forge:** `forge-gui/res/cardsfolder/c/court_of_garenbrig.txt` (`ConditionCheckSVar$ X`, `SVar:X:Count$Monarch.1.0`).
  - **XMage:** `Mage.Sets/src/mage/cards/c/CourtOfGarenbrig.java` (`MonarchIsSourceControllerCondition`) and `CourtOfGarenbrigTest.java` (tests 0 targets while monarch still doubles counters, 1 target gets 2 then doubles, 2 targets get 1 each then doubles, losing monarch skips doubling, illegal target loses its assigned counter while legal target keeps its share).
- **Single owner & compact encoding:** append `Condition::IsMonarch { #[author(default = Actor::You)] #[serde(default, skip_serializing_if = "Actor::is_you")] who: Actor }` in `managym/state/src/ability.rs` beside `HasCitysBlessing` / `CompletedDungeon` / `HasMaxSpeed`, parameterized by `Actor` so it serves both `"if you're the monarch"` and future `"if an opponent is the monarch"` cards in one variant.
- **Managym choice:**
  - Evaluate in `statics.rs::check_condition` as `self.state.monarch.is_some_and(|m| who.includes(controller, m))`.
  - In `game.rs::set_monarch`, bump `self.revisions.speed_and_step += 1` (matching `advance_ring_temptations`) and mark `self.state.speed = true` for `Condition::IsMonarch` in `layers.rs`, ensuring any future static ability conditioned on monarch invalidates caches cleanly.
  - Reuse existing `Effect::BecomeMonarch`, `TargetClause { min: 0, max: 2, division: 2 }` (already guards `count > 0` before `TargetStep::Divide` in `targeting.rs:788`), and `Effect::PutCountersFrom` (existing `otj.bristly_bill_spine_sower` doubling pattern).
- **Consumer projection:** `ability_description.rs` ("you are the monarch" / "an opponent is the monarch" / "a player is the monarch"), `cards/tokens.rs` (append `Condition` discriminant), `PolicyInput` (both `card_frames` layouts), `text_observation`, `Academy`, `observability.rs`. Monarch seat itself already projects via `state.monarch` and `GameEvent::MonarchChanged`.
- **Rust fixture scenarios:** XMage `CourtOfGarenbrigTest` cases (0 targets + monarch doubles existing counters, 1 target gets 2 + doubles, 2 targets get 1/1 + doubles, 1 of 2 targets becomes illegal -> its counter is lost while legal target gets 1 + doubles, not monarch -> no doubling, counter replacement interaction e.g. Caradora/Doubling Season); `Court of Bounty` land-only when not monarch vs creature-or-land when monarch, plus putting a land doesn't consume land play for the turn; `Court of Grace` 1/1 Spirit flying when not monarch vs 4/4 Angel flying when monarch; monarch end-step draw resolves even if monarch changed in response, and combat damage transfers monarch.

## Slices

All slices use `.lf/scratch/batch.tsv` for card membership; slice names below match the `slice` column.

### `slice-1` — `ManaTypeSource::PaidCouldProduce(How)` + 1 card
- **Engine files:** `managym/state/src/ability.rs`, `managym/src/flow/mana.rs`, `managym/src/flow/decision.rs`, `managym/src/flow/layers.rs`, `managym/src/agent/ability_description.rs`, `managym/cards/src/tokens.rs`, `managym/cards/tests/cards/observability.rs` (plus any `policy_input` / `text_observation` match arms).
- **Card data & tests:** `managym/cards/data/vis.json`, `managym/cards/tests/cards/vis.rs` (test root: `s_z`).
- **Focused checks (under locks + `alarm 290`):**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test s_z vis::squandered_resources`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog --test observability`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib mana`
  - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`

### `slice-2` — `SourceRelation::ManaValueAtMostYourLands` + 1 card
- **Engine files:** `managym/state/src/predicate.rs`, `managym/src/flow/statics.rs`, `managym/src/flow/layers.rs`, `managym/src/agent/ability_description.rs`, `managym/cards/src/tokens.rs`, `managym/cards/tests/cards/observability.rs`.
- **Card data & tests:** `managym/cards/data/eld.json`, `managym/cards/tests/cards/eld.rs` (test root: `d_g`).
- **Focused checks (under locks + `alarm 290`):**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test d_g eld::fires_of_invention`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog --test observability`
  - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`

### `slice-3` — `CardPredicate::enchanted` + 1 card
- **Engine files:** `managym/state/src/predicate.rs`, `managym/src/flow/layers.rs`, `managym/src/flow/statics.rs`, `managym/src/agent/ability_description.rs`, `managym/cards/src/tokens.rs`, `managym/cards/tests/cards/observability.rs`.
- **Card data & tests:** `managym/cards/data/mat.json`, `managym/cards/tests/cards/mat.rs` (test root: `m`).
- **Focused checks (under locks + `alarm 290`):**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test m mat::calix_guided_by_fate`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog --test observability`
  - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`

### `slice-4` — `Condition::IsMonarch { who }` + 3 cards (includes new set `woc`)
- **Engine files:** `managym/state/src/ability.rs`, `managym/src/flow/statics.rs`, `managym/src/flow/game.rs`, `managym/src/flow/layers.rs`, `managym/src/agent/ability_description.rs`, `managym/cards/src/tokens.rs`, `managym/cards/tests/cards/observability.rs`.
- **Card data & tests:** new `managym/cards/data/woc.json`, new `managym/cards/tests/cards/woc.rs` mounted in `managym/cards/tests/s_z.rs` (test root: `s_z`), plus `managym/cards/data/cmr.json` and `managym/cards/tests/cards/cmr.rs` (test root: `a_c`). Run `uv run --no-project python scripts/card_tests.py` to verify the new `woc` mount.
- **Focused checks (under locks + `alarm 290`):**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test a_c --test s_z -- court_of_`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog --test observability`
  - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`

### `slice-5` — Continuous-effect & keyword composing cards + `token.everywhere` (7 cards)
- **Token:** add `token.everywhere` (`tdsk #16`, `scryfall_id: "6b76b7a4-f398-4bb4-833e-97ec0d4e581a"`, name `Everywhere`, colorless `Land`, subtypes `Plains/Island/Swamp/Mountain/Forest`, no `Basic` supertype, single `ChooseOne` WUBRG `{T}` mana ability) to `managym/cards/data/tokens.json`. (Verify Scryfall conformance on `tdsk #16` since paper prints the five land types in the text box rather than the type line.)
- **Card data & tests:** `drk.json`/`drk.rs` (`d_g`), `bng.json`/`bng.rs` (`a_c`), `mh3.json`/`mh3.rs` (`m`), `dsk.json`/`dsk.rs` (`d_g`).
- **Non-trivial test scenarios (from Forge/XMage & WotC rulings):**
  - `Blood Moon`: nonbasic lands lose land types, printed abilities, ETB triggers, and enters-tapped / "as this enters" replacements (CR 614.12 — shockland enters untapped without paying 2 life, Cavern of Souls does not ask creature type) and become Mountains with `{T}: Add {R}`; basics untouched; name and legendary supertype preserved (`Dark Depths` stays legendary nonbasic); timestamp order with `Harbinger of the Seas` and `Dryad of the Ilysian Grove`; persists after layer-6 ability loss (`CR 613.1d/f`); turns `Everywhere` token into Mountain-only.
  - `Courser of Kruphix`: both viewers see top library card; playing a land from top counts as turn's land play and obeys main-phase/empty-stack timing; landfall gains 1 life; new top card is NOT revealed while resolving a land's entry replacement choice (e.g. shockland pay-2-life prompt) and reveals each card one at a time on multi-draw.
  - `Glyph Elemental`: cast normally vs Bestow (Aura on stack -> creature if target disappears -> creature again when host dies, staying untapped); landfall puts +1/+1 counter on Glyph Elemental whether creature or Aura; while bestowed, enchanted creature gets +1/+1 per +1/+1 counter on Glyph Elemental (dynamic layer-7c `ModifyPt` reading `This` counters, updating live on landfall); uncast entry enters as creature.
  - `Static Prison`: ETB exiles opponent's nonland permanent until LTB + grants `{E}{E}` (exile skipped if Static Prison leaves before ETB resolves while still gaining `{E}{E}`; illegal target fizzles entire trigger so no `{E}{E}`; Auras go to graveyard, Equipment detaches, tokens cease to exist); first main phase trigger sacrifices unless `{E}` paid (cannot pay with 0 energy; energy persists across steps/turns).
  - `Overlord of the Boilerbilges`, `Overlord of the Floodpits`, `Overlord of the Hauntwoods`: Impending 4 alternative cost (enters with 4 time counters, noncreature enchantment until last removed at controller's end step, still creature spell on stack at sorcery timing and counterable, copy enters as creature without time counters); ETB and attack triggers (Boilerbilges 4 damage any target, Floodpits draw 2 discard 1 + flying, Hauntwoods tapped `Everywhere` token with all 5 basic land types and WUBRG mana choice, nonbasic).
- **Focused checks (under locks + `alarm 290`):**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test a_c --test d_g --test m -- courser_of_kruphix blood_moon overlord_of_the_ glyph_elemental static_prison`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog`

### `slice-6` — Remaining composing enchantments (5 cards) + Card-batch handoff checks
- **Card data & tests:** `tle.json`/`tle.rs` (`tle`), `woe.json`/`woe.rs` (`s_z`), `neo.json`/`neo.rs` (`n_r`), `thb.json`/`thb.rs` (`s_z`), `bro.json`/`bro.rs` (`a_c`).
- **Non-trivial test scenarios:**
  - `Fire Nation Occupation`: ETB creates 2/2 red Soldier with firebending 1 (`token.soldier`); casting spell during opponent's turn creates token, own turn does not; Soldier's firebending triggers on attack (uses stack, mana lasts until end of combat while other combat mana empties between steps).
  - `Up the Beanstalk`: ETB draws a card; casting MV >= 5 spell draws (including X spell reaching MV >= 5 via chosen X, and Impending Overlord whose MV is still printed >= 5); MV <= 4 does not trigger.
  - `Spirited Companion`: ETB draws a card (enchantment creature Dog).
  - `Aphemia, the Cacophony`: end step may exile at most one enchantment card from graveyard -> 2/2 black Zombie (`token.zombie_2_2_b`); declining creates nothing; Aphemia dying before trigger resolves can exile itself from graveyard.
  - `Bitter Reunion`: ETB optional discard -> draw 2 (declining draws 0); `{1}`, sacrifice grants creatures you control haste until end of turn.
- **Card-batch handoff checks (final slice, under mini-heart locks + `alarm 290`):**
  1. Canonicalize JSON: `MANAGYM_CARDS_FORMAT=write cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog`
  2. Rebuild extension atomically: `uv run python scripts/build_managym_extension.py`
  3. Refresh printings & Scryfall fixture using local snapshot:
     - `uv run --no-sync python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
     - `uv run --no-sync python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  4. Record all 84 WotC rulings in `managym/tests/fixtures/oracle_rulings/<set>.jsonl` and verify with `uv run --no-project python scripts/rulings_census.py` (for each touched set: `bng`, `bro`, `cmr`, `drk`, `dsk`, `eld`, `mat`, `mh3`, `neo`, `thb`, `tle`, `vis`, `woc`, `woe`).
  5. Batch coverage & catalog/Q&A guards:
     - `uv run --no-sync python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
     - `uv run --no-project python scripts/card_tests.py`
     - `uv run --no-sync python scripts/judge_qa_census.py check`
  6. Rust handoff suite:
     - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
     - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`
     - `cargo test --manifest-path managym/Cargo.toml -p managym --test conformance_tests`
     - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --lib printings::`
     - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog --test observability`
     - `cargo test --manifest-path managym/Cargo.toml -p managym --test rules_tests -- oracle_rulings mechanic_rulings cr_citations`
     - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib state_edit`
  7. Python projection & card-frame checks (`uv run --no-sync python -m pytest` on policy input both `card_frames` layouts, text observation, and coverage audit tests) + bounded seeded QA in foreground across payment modes.

## Authoritative rulings plan (84 WotC rulings)

- **Squandered Resources (1):** 0-mana land sacrifice legal, adds nothing -> dedicated witness (`cards::vis::...`).
- **Fires of Invention (9):** all 9 in-scope (X=0, opponent-turn/3rd-spell overrides permissions, lands/abilities unaffected, counts prior spells incl. Fires, countered spell counts, normal/other-alt cost still allowed, no stacking alt costs + additional costs required, flashback permission can't combine, Adventure+creature = 2 spells) -> dedicated witnesses in `cards::eld`.
- **Calix, Guided by Fate (8):** all 8 in-scope (self-target Constellation, non-targeting resolution choice, once-taken stops re-triggering & blanks queued triggers, printed values / no counters/Auras/non-copy effects, X=0, token copy, copy of copy, ETB & as-enters of copy) -> dedicated witnesses in `cards::mat`.
- **Court of Garenbrig (8), Court of Bounty (6), Court of Grace (5):** court-specific rulings (distribution on stack min 1/target, illegal target loses share, doubling puts equal counters with replacements, land put != land play) -> dedicated witnesses in `cards::woc` / `cards::cmr`; shared 2-player monarch rulings (start no monarch / single monarch, end-step draw & combat transfer triggers, draw resolves after monarch change) -> verified by dedicated or shared monarch witnesses; multiplayer-only "monarch leaves the game in turn order" / lethal-damage-transfer-in-multiplayer -> `out-of-scope` matching `cn2.jsonl` precedent (duel ends when a player loses).
- **Blood Moon (4):** all 4 in-scope (loses ETB triggers, loses enters-tapped / as-enters replacements, becomes Mountain with `{T}: Add {R}`, keeps name/supertype and stays nonbasic) -> dedicated witnesses in `cards::drk`.
- **Courser of Kruphix (4):** all 4 in-scope (no premature reveal during cast/land-play replacement, multi-draw reveals one-by-one & multi-top reveals only new top, normal land timing, counts as turn's land play) -> dedicated witnesses in `cards::bng`.
- **Glyph Elemental (8):** all 8 in-scope (3 landfall + 5 bestow rulings) -> dedicated witnesses in `cards::mh3` (reusing shared Bestow/Landfall checks only where exact behavior is verified).
- **Static Prison (12):** LTB-before-ETB, Auras/Equipment/counters reset on exile, token ceases to exist, energy counters persist / not mana / can't overpay / single payment choice / illegal target prevents gaining `{E}` -> dedicated witnesses in `cards::mh3` (or verified shared `mh3` energy witnesses); only physical paper/dice tracking note -> `out-of-scope` matching `mh3.jsonl`.
- **Overlords (4 + 4 + 5 = 13):** `Everywhere` token types/mana/nonbasic -> dedicated witness in `cards::dsk`; 4 Impending rulings per Overlord -> dedicated witnesses (or shared `dsk` Overlord witnesses verifying exact behavior).
- **Fire Nation Occupation (5):** all 5 Firebending rulings -> dedicated/verified `tle` witnesses.
- **Up the Beanstalk (1):** X-spell mana value uses chosen X -> dedicated witness in `cards::woe`.
- **Aphemia, the Cacophony (2):** at most one enchantment exiled; self-exile if Aphemia died before resolution -> dedicated witnesses in `cards::thb`.
- **Spirited Companion (0), Bitter Reunion (0):** no WotC rulings.

## Stress shapes (for `card-perf`)

1. **Calix copy + Constellation snowball** (`Calix, Guided by Fate` + nonlegendary enchantment tokens / doublers; combat damage step & trigger resolution): each turn copies a nonlegendary enchantment, growing permanent count, `Chosen` resolution offers (`O(N)` choices), and Constellation triggers (`O(N)` per entry).
2. **Squandered Resources multi-land payment search** (`Squandered Resources` + `K` heterogeneous lands: duals, `Everywhere`, fetchlands; spell-casting mana payment / `ManaModel`): sacrificing subsets of `K` lands multiplies candidate branches in payment search (`ManaPayment::Manual` and `Auto`) and probes per-candidate producible types.
3. **Blood Moon + Everywhere layer-4 fan-out** (`Blood Moon` + `Overlord of the Hauntwoods` + `Harbinger of the Seas` + `Dryad of the Ilysian Grove`; layer evaluation / SBA): growing nonbasic `Everywhere` tokens under multiple competing layer-4 land-type statics exercises layer dependency ordering and `SetsLandType` invalidation.
4. **Fires of Invention wide-hand priority scan** (`Fires of Invention` + large hand + impulse-exile grants; priority offer generation): evaluates `SourceRelation::ManaValueAtMostYourLands` and free-cast alternative branches across every castable spell before the 2-spell cap is hit.
5. **Fire Nation Occupation + Firebending attack burst** (`Fire Nation Occupation` + repeated opponent-turn casts; `DeclareAttackers`): accumulates `N` Soldier tokens with Firebending 1, each queuing a separate triggered ability on attack.
6. **Court of Garenbrig repeated doubling** (`Court of Garenbrig` + `K` creatures across `T` upkeeps; upkeep resolution): +1/+1 counters grow as `2^T` per creature; verify saturating counter arithmetic and bounded per-creature counter updates.

## Pass log
- Pass 1 (slice-4: IsMonarch + 3 Courts) done, committed. Tests: cmr::courts::*, woc::*; catalog+observability green. Deferred to final slice-6 handoff: printings refresh (woc set mount in printings sources.rs), rulings fixtures (woc, cmr), token printing check for Spirit/Angel, clippy workspace. Note: snapshot reads with `gzip -dc` (macOS zcat fails).
- Pass 2 (slice-3: CardPredicate::enchanted + Calix) done, committed 89c58e51a. 4 mat::calix* tests (own/opponent Aura, Calix itself, unenchanted negative); catalog+observability green. Not yet tested: once-per-turn cap, legendary exclusion, Aura-copy attach; clippy deferred. Token vocabulary needed no edit (no cards/src/tokens.rs; predicate fields are serde-walked).
- Pass 3 (slice-2: SourceRelation::ManaValueAtMostYourLands + Fires of Invention) done: lands counted via lazy closure `lands_you_control` on PredicateSource (not Option<u32>; avoids layer-board recursion). 4 eld::fires_of_invention* tests (free, denied, unlocks, 2-spell cap); catalog+observability green. Not yet tested: opponent-turn block, opponent exiled card, X=0, flashback exclusion, Adventure=2 spells. ability_description for the static is unchanged.
- Pass 4 (slice-1: ManaTypeSource::PaidCouldProduce + Squandered Resources) done: types captured in PaymentReceipt.producible_mana before sacrifice (not PendingManaOutput field); supply scan probes each candidate. 1 vis test (basic/dual/colorless/5c/Reflecting Pool nested) ok; catalog+observability green. Not tested: Blood Moon LKI, 0-mana land legality, manual payment, replay. Engine lib mana tests + clippy deferred to slice-6.
- Next: slice-5, slice-6 (rulings, printings, coverage, clippy).
- Pass 5 (slice-5: Blood Moon, Courser, Glyph Elemental, Static Prison, 3 Overlords + token.everywhere) done, data-only (no engine change; SetsLandType already strips). Tests: drk blood_moon, bng courser, mh3 glyph x2 + static_prison, dsk overlord x3; catalog+observability green. Not tested: Courser reveal to opponent / mid-replacement, Static Prison leave-before-ETB/fizzle, Glyph copy, Overlord attack trigger/copy/counter. Next: slice-6 (5 cards + handoff: rulings fixtures, printings, coverage report, clippy, extension rebuild).
- Pass 6 (slice-6: Fire Nation Occupation, Up the Beanstalk, Spirited Companion, Aphemia, Bitter Reunion) done, data-only, committed. 5 tests (tle/woe/neo/thb/bro) pass; catalog 64 + observability 117 green. Not tested: FNO soldier attack burst, Beanstalk X-spell/impending, Aphemia dying before trigger. NEXT PASS = handoff only (plan §slice-6 steps 1-7): canonical format, extension rebuild, printings/fixture refresh, rulings fixtures for 14 sets, coverage report, clippy, python checks. Test tips: choice via select_card/Decline; Moxite pattern (move_card, refresh, pass x3) for ETB optional costs; pool strings like "2R".
- Pass 7 (slice-6 handoff part 1): extension rebuilt, printings+Scryfall fixtures refreshed (fixed eld.fires_of_invention scryfall_id: was Oracle ID, now a12b16b0), catalog canonical, reusable ruling rows + 2 none.txt committed. REMAINING 27 rulings need witnesses (list: `uv run --no-project python scripts/rulings_census.py --dump-missing`): Courser x4 (bng), Court of Bounty land!=land play, Blood Moon x3 (names/supertypes, ETB-tapped replacement, Mountain+{T}:R), Hauntwoods Everywhere types, Fires of Invention x8 (eld), Calix x3 (once-taken, non-targeting choice, self-target), Static Prison LTB-before-ETB, Aphemia x2, Squandered 0-mana land, Court of Garenbrig x3 (no monarch start, illegal target loses share, min 1/target). Then steps 5-7 (coverage report, card_tests, judge_qa, fmt/clippy/conformance/printings/rules_tests/state_edit, pytest projections).
- Pass 8 (handoff part 2): all 27 rulings witnessed (rulings_census: 0 missing); new tests in woc/eld/mat/mh3/thb/vis/bng pass. Engine fix: play.rs alternative costs are not offered when the cast's play permission has its own non-Normal cost (flashback under Fires). Oracle text_box fixed for Fires of Invention and Squandered Resources; tle CLOSED_SETS 276->281. Green: fmt, workspace clippy, catalog 64, observability 117, printings, conformance 6, rules_tests (oracle_rulings/mechanic_rulings/cr_citations), state_edit 29, coverage report, judge_qa. REMAINING: rebuild extension (`uv run python scripts/build_managym_extension.py`, text_box + play.rs changed), Python projection pytest, `scripts/card_tests.py` (needs cargo-nextest; absent here -> CI), bounded seeded QA.

## Review targets

None — all review targets met as of Pass 4 (commits `7a350927a` and `dd000200b` replaced the duplicate Robber land test with `fires_of_invention_counts_your_lands_for_an_opponents_exiled_card`; post-merge `f25ba6f92` cross-consumer checks green).

## Deferred findings

- **Separate follow-up Task (operator-approved):** `Squandered Resources` (`620d0572-6d22-43e2-83a9-000e605c8a2b`) + `ManaTypeSource::PaidCouldProduce` + `CoupledSearch::visit_board` Blood Moon/Calix/Fires hang (Auto seed 5 step 131).
- `managym/src/flow/layers.rs:3791` (`Eval::predicate_source`) passes `lands_you_control: None` (matching `legendary_name_you_control: None` right above it); wire when a layer-evaluated `Continuous` static ever uses `ManaValueAtMostYourLands`.
- `eld.rs` Fires of Invention X-spell free `X=0` vs. paid `X>0` witness (free-cast `X=0` is already witnessed by `fra::omnipresence_free_cast_fixes_x_at_zero_even_with_mana_available`).
- `dsk.rs` Overlord attack-trigger witnesses (ETB triggers and Impending mechanics are verified; attack triggers use the identical program shape).
- `bng.rs` Courser viewer-privacy / opponent-sees-top-card witness (covered by existing `RevealLibraryTop` witnesses in `dgm`/`afr`).
- `scripts/card_tests.py` requires `cargo-nextest`, which is not installed on `mini-heart` (left to CI).

- Pass 13 (target 6 handoff): GREEN: fmt, catalog canonical+64, card roots a_c/d_g/m/n_r/s_z/tle (batch modules), observability 117, conformance 6, rules_tests 541, coverage report, rulings_census 0, judge_qa, public_api, pytest projections (738 pass), extension rebuilt, workspace clippy (warnings only, pre-existing kinds). FOUND by seeded random QA (`/tmp/cs21qa/qa.py`, Auto seed 5 step 131, random play with Squandered x2 + Blood Moon + Courser etc.): native HANG in `CoupledSearch::visit_board` (castable_mana_value -> payable_cast_cost) when an unpayable spell is evaluated with Squandered Resources on board: every land is a `consumed_by_cost` Mutator so lands are not class-cached, giving factorial search. Fixed the color-shortfall case (coupled.rs `fixed_mana_ability` admits `PaidCouldProduce` + `PaymentCost::Sacrifice`; vis test added) -> repro `/tmp/cs21qa/rep2.py` now 0.04s. STILL HANGS: Auto seed 5 step 131 (board has Blood Moon + Courser/Fires/Calix etc. so `fixed_sources` likely false / shortfall skipped). NEXT: make sacrificed-land candidates interchangeable-class aware in the coupled search (roles loop ~coupled.rs:1318, `cost_consumed`), or have shortfall tolerate Blood Moon/Fires boards; verify with `.venv/bin/python /tmp/cs21qa/four.py` (must finish) then qa.py seeds 1-8 Auto+Manual. Do not run Manual seeds until Auto passes. Still-deferred: Fires X/opponent-exile/CastDuringResolution scenarios; card_tests.py (CI).

## Pass 14 (hang diagnosis, no code kept)
- `/tmp/cs21qa/four.py` (Auto seed 5, step 131) hangs in `priority_actions -> castable_mana_value -> payable_cast_cost -> exact_payable -> CoupledPayment::search -> visit_board -> choose_object (Squandered sacrifice) -> fund_upfront` for Aphemia ({1}{B}, no B source; Blood Moon on board). Hand holds only Aphemia.
- `payment_shortfall` is reached but its `fixed_sources` gate fails: profile has `writes_non_pt` (Blood Moon, type-scoped, `dynamic_writes_non_pt=false`) and a `HistoryReads::TURN` read. Allowing both (new `bounds_tap_supply`, ignoring TURN) rebuilt fine but STILL hung, so another gate or `color_shortfall` itself is false there. Reverted; tree clean at b940633b1.
- Next: print which gate fails (functioning_command_objects, delayed_triggers, per-permanent `allows`, color_shortfall supply) with a temporary eprintln, or skip straight to the real fix: treat interchangeable sacrificed-land candidates (same land types/abilities/untapped) as one class in `choose_object` (coupled.rs ~1318 roles/cost_consumed), which bounds the search on any board.

## Pass 15 (hang diagnosis, nothing kept; tree clean at b940633b1)
Instrumented `payment_shortfall` on auto seed 5 step 131 (four.py). `color_shortfall` is TRUE for Aphemia on the hanging check; `fixed_sources` returns false only via `BoardArithmeticProfile::allows_independent_taps`: `writes_non_pt` (Blood Moon) and `reads.history` TURN. The final (hanging) call additionally has `dynamic_writes_non_pt: true` and `reads.counters: true` (a conditional/counter-reading static, likely Calix/Fires/Courser), so pass 14's loosening of only the type-scoped write and TURN read could not cover it. Shortfall-gate loosening is whack-a-mole. Next: implement the class dedupe in `choose_object`/`cost_consumed` (coupled.rs ~1327) — interchangeable sacrificed-land candidates (same land types, abilities, untapped state) searched once per class — then verify four.py under a 20s kill, rerun qa.py seeds 1-8 Auto then Manual, card roots, `vis` tests, fmt, rebuild extension (each native build in both lockf locks).

## Pass 16 (premise check, nothing kept; tree clean at b940633b1)
Pass 15's proposed fix already exists: `choose_object` (coupled.rs ~1868) filters candidates with `SourceClassCache::first_transition`, which merges sources via `sources_equivalent` + `interchangeable_permanents` + empty printed statics + same entry turn. So the hang is not a missing per-class dedupe; some equivalence check must fail for the sacrificed lands on auto seed 5 step 131 (candidate-set membership, `chosen`, `Game::interchangeable`, or the Blood Moon/Calix/counter-reading static boards), or the blow-up is in a different search (the `cost_consumed` Mutator roles / `spend_inner`). Next: instrument which clause rejects merging (and which search frame dominates, e.g. sample the hung process) before writing code.

## Pass 17 (decision: blocked)
Passes 14-16 made no code progress on the Auto seed 5 step 131 hang (`CoupledSearch::visit_board` with Squandered Resources + Blood Moon/Calix/Fires boards). Needs instrumentation of which `sources_equivalent`/`interchangeable_permanents` clause rejects merging sacrificed lands in `choose_object` (coupled.rs ~1868), or a sample of the hung `four.py` process, before any edit. Tree clean; everything else in handoff is green (see Pass 13).

## Pass 18 (review targets 1-3 done)
Done: scryfall token.everywhere exception, PaidCouldProduce engine code reverted (cargo check workspace green), mh3.static_prison ruling now tested. Remaining: target 4 witnesses (Fires opponent-exile/CastDuringResolution in eld.rs; Calix hexproof host in mat.rs), then target 5 handoff (card roots, catalog, observability, extension rebuild, coverage/census scripts, seeded QA).

## Pass 19
Witnesses added (Fires cascade cap in eld.rs; Calix hexproof host in mat.rs), commit on branch. coverage/rulings_census/judge_qa green. Opponent-exiled-card Fires witness skipped (no helper to exile an opponent's card with play grant). Deferred to CI: extension rebuild, full card roots, seeded Auto/Manual QA.

- Pass 14 (final): cascade cap witness pinned (Gray Ogre, Bloodbraid==1, Gray Ogre==1) + Robber exiled-land witness (eld.rs, commit after 3dfc6a7a5); extension rebuilt 22:02; coverage report/judge_qa/public_api/clippy/fmt green; pytest (scryfall, pinned_pilot, observation, coverage_audit, academy drift, public_api) 168 pass; seeded random QA Auto+Manual seeds 1-12 (/tmp/cs21qa/qa.py) no hang. Deferred to CI: scripts/card_tests.py (cargo-nextest). Follow-up Task: Squandered Resources + CoupledSearch hang.

## Compress a74a4ec4b
Three new Overlords use one AnyOf trigger each. Added Hauntwoods attack coverage, combined redundant Fires tests and shared Calix combat setup. Rebuilt extension under both locks after editing dsk.json. Offline refresh with 2026-12-18 Default Cards produced no batch changes. Restored unrelated Palace Jailer sld membership omitted by that older snapshot.
- Passed 35 focused tests, catalog 66, observability 120, printings 4, state_edit 29, conformance 6, oracle_rulings/mechanic_rulings/cr_citations 6. Package-only rules build first failed on Scenario snapshot/restore in cr_510_combat_damage.rs. Use -p managym --features fixtures,managym-test-support/fixtures for rules and conformance. Changed Rust files rustfmt clean. Full nextest remains CI.
- 88 audit/Scryfall, 20 label, 5 input readings tests passed. Batch 17/17 eligible and ready. Rulings snapshot 2026-12-26T22:00:31.616+00:00, catalog 16022 tested / 1 ignored / 234 needs / 855 out-of-scope, batch additions 80 tested / 5 out-of-scope. No missing or stale rulings or judge rows. Logs in .lf/scratch/compress-*.log.
- Deferred Squandered Resources (620d0572-6d22-43e2-83a9-000e605c8a2b) remains out per decision above. Auto seed 5 step 131 hangs in CoupledSearch::visit_board checking Aphemia with Blood Moon and no black source.

## Card-perf, a74a4ec4b against merge base 4914cc4c6

mini-heart arm64, shared locks in the stated order, CARGO_BUILD_JOBS=2 per card-perf, RAYON_NUM_THREADS=2, sccache. Built both uninstrumented release examples with identical manifest selection, base from git archive. One sequential /usr/bin/time -l sample per binary. Logs in .lf/scratch/{base,head}-{steps,search}.log. Paired Linux timing belongs to CI Engine Budget.

| Workload | Base retired | Head retired | Base / head elapsed inside bench |
|---|---:|---:|---:|
| bench_steps | 25,650,072,353 | 25,643,008,916 | 2.857655 / 2.836927 s |
| bench_search | 287,806,879,935 | 287,741,143,409 | 37.175 / 37.103 s |

512 games, 119452 steps, zero capped, digest 143573614047661880 on both. Search seeds 1–3 matched action counts, full BLAKE3 scores and digests 315857608085864485, 4742163620004439216, 17561986124750677614, no cap hits. No evidence of added general cost (−0.028%, −0.023%). Land counting is lazy, only the new relation calls it. The permission check is behind alternative_open and no route returns immediately. The monarch revision changes on set_monarch only.

Squandered Resources is absent from this branch and no payment-search recipe was run for it. Keep the seed 5 step 131 hang above on that deferred card.

Release bench_states with --features benchmark --sizes 4,8,16 --layers actions,characteristics,step,triggers. Medians in µs from states.jsonl, combined digest 0c7ed5461b506d5d51da65de8dd6f00433b43214069ff84bf96b7fc3b45da67a.

| State and measured operation | 4 | 8 | 16 |
|---|---:|---:|---:|
| calix-copy offer / copy step | 21.83 / 24.42 | 24.21 / 24.67 | 30.21 / 29.63 |
| moon-everywhere cold characteristics | 44.75 | 82.96 | 160.38 |
| fires-hand actions, four tapped lands | 11.46 | 21.46 | 42.92 |
| fires-lands actions, N tapped lands | 10.96 | 21.63 | 44.75 |
| occupation-attack last attack / order step | 12.79 / 9.88 | 16.79 / 11.71 | 26.83 / 16.25 |
| garenbrig-upkeep first / second resolution | 15.42 / 14.88 | 17.38 / 17.50 | 22.42 / 22.63 |

Calix has 2N+1 distinct copy offers with Doubling Season and two trigger sources visited on copy. Occupation visits 4/8/16 sources. Court verifies all N creatures go from 2^29 to 2^30 to i32::MAX on consecutive no-target upkeeps. These operations and the layer fan-out look linear or better. During fixture development identical cards collapsed offers, so the recipes distinguish spells and tokens. A size-32 opening without lands skipped to player 1. Adding Plains to the seeded deck restored player 0 priority and the expected casts.

Route optimize. Scope engine-measure to the Fires of Invention predicate. Reproduce with fires-hand fires-lands --sizes 4,8,16,24,32 --layers actions. Extended run (probe.jsonl) at 16/24/32 took 40.63/61.58/82.63 µs with four lands vs 43.33/67.83/95.58 µs with N lands, same 33/49/65 actions. At 32 the difference is 12.96 µs (+15.7%). Other battlefield work can contribute to the timing difference. The branch-specific O(spells × permanents) component is visible directly in flow/play.rs available_alternative_grants → state/src/predicate.rs ManaValueAtMostYourLands → flow/statics.rs lands_you_control, which counts the controller's entire battlefield per match. Measure reusing a lazy count per controller on the same evaluated board or within the priority scan. Preserve layered land types, control changes, and the source controller for borrowed spells. Keep the CR relation and permission-cost distinction intact. No general hotspot identified. No engine edits in this pass. Workspace cargo fmt check clean.

## Engine measurement at 8497c67f6

Reuse the paired 4914cc4c6 / a74a4ec4b release runs immediately above. Only bench_states fixtures changed since that pair. Rechecked the retired instruction logs and sampled both uninstrumented release executables on mini-heart with sample <pid> 2 1, sequentially under both locks with CARGO_BUILD_JOBS=2 and RAYON_NUM_THREADS=2. The sampled reruns reproduce the step digest and all three search score digests and hit no caps. Keep sampled timing separate from the baseline. See sample-{steps,search}.{txt,jsonl} in scratch. Step leaf samples include Observation::permanent_data (99), memmove (92) and project_full_board (51). Search includes memmove (48), priority_actions (47), advance_event_batch (25) and evaluate_board (24). No demonstrated general regression or specific redundant global work to file. Leave these paths alone.

Reproduced with cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- fires-hand fires-lands --sizes 4,8,16,24,32 --layers actions. In measured.jsonl the four-land medians in µs were 12.04/21.12/43.50/63.29/85.42 and N-land medians 10.96/22.08/45.67/70.83/99.67. Both offered 9/17/33/49/65 actions. Digest 7d5fbab62babf5f73aa143de128d2b99038a7294d640ef047e3c2bf14cb127ef.

For attribution only, scratch fires-profile.sh runs the release benchmark fixture at N=32 with 24,000 enumerations per board, clearing the payment cache each time and asserting 65 actions. sample <pid> 3 1 captured SourceRelation::matches → with_namesakes closure h0638168155f49b1a under available_alternative_grants. Inclusive callback samples were 66/1520 priority_actions samples (4.3%) on fires-hand and 296/1780 (16.6%) on fires-lands. See fires-{hand,lands}.txt. This attributes a meaningful part of the widening gap to the relation. Fractions from these instrumented fixtures are not general throughput estimates.

9711f2f8c — Fires now counts lands lazily per controller and LayerBoard. All 12 eld::fires_of_invention debug tests and fmt passed. At size 32 hand/lands medians changed from 85.42/99.67 to 84.92/83.75 µs with identical ordered actions digest across all ten fixtures. Callback samples fell from 66/1520 and 296/1780 to 20/1588 and 26/1610. Step and search digests, caps, action counts and scores match. Steps first 25,876,263,109 instructions (3.840 s), repeat 25,653,082,870 (2.864 s), search 287,763,524,555. See optimized* logs in scratch. No remaining optimization slice.

## Engine performance review at 9711f2f8c

Verified independently on `mini-heart` (arm64, shared locks, `CARGO_BUILD_JOBS=1`, `RAYON_NUM_THREADS=2`, no code edits):

- **Uninstrumented release `bench_steps` & `bench_search` (honest numbers, matching digests):**
  - `bench_steps` (`.lf/scratch/review-steps.log`): `25,636,845,068` retired instructions (`2.881 s`, 199 involuntary context switches) vs base `4914cc4c6` (`25,650,072,353`, `2.858 s`, −0.052%) and pre-opt `a74a4ec4b` (`25,643,008,916`, `2.837 s`, −0.024%). Identical 512 games, 119,452 steps, 0 capped, digest `143573614047661880`. (Earlier `optimized-steps.log` 25.876B / 3.840 s had 20,474 involuntary context switches from host contention; clean rerun confirms zero general regression.)
  - `bench_search` (`.lf/scratch/optimized-search.log`): `287,763,524,555` retired instructions (`37.121 s`) vs base `287,806,879,935` (`37.175 s`, −0.015%) and pre-opt `287,741,143,409` (`37.103 s`, +0.008%). Exact match across seeds 1–3 on action counts, `cap_hits = 0`, digests, and full BLAKE3 score digests.
- **Large-board `bench_states` scaling & digests:**
  - All 6 `cube_continuous` states (`calix-copy`, `moon-everywhere`, `fires-hand`, `fires-lands`, `occupation-attack`, `garenbrig-upkeep`, sizes `4,8,16`, all 4 layers; `.lf/scratch/review-states.jsonl`): exact combined digest match `0c7ed5461b506d5d51da65de8dd6f00433b43214069ff84bf96b7fc3b45da67a`, all linear or better.
  - Extended `fires-hand` / `fires-lands` probe (sizes `4,8,16,24,32`, all 4 layers; `.lf/scratch/review-probe.jsonl`): exact combined digest match `84dde3c6286ca0eb4acd4ea7d6b00ad78c8ce470baa303aa1169955b38fecc36` (and actions-only `7d5fbab62babf5f73aa143de128d2b99038a7294d640ef047e3c2bf14cb127ef`). At N=32, `fires-lands` `actions` dropped from `95.58 / 99.67 µs` to `85.38 / 83.75 µs` (−10.7% to −16.0%, matching `fires-hand` `85.83 / 84.92 µs`), and `step:cast` dropped from `285.12 µs` to `260.42 µs` (−8.7%, matching `fires-hand` `262.46 µs`). The superlinear `O(spells × lands)` term is gone (`2.57–2.62 µs/N` across N=8..32), matching the drop in `lands_you_control` profile samples (`296/1780` -> `26/1610`).
- **Semantic & debug-invariant audit:**
  - `LayerBoard::land_counts: [OnceLock<u32>; 2]` is purely derived from immutable `LayerBoard` views and phased-in `iter_battlefield_permanents(controller)`. Every battlefield entry/exit/phasing/control change bumps `revisions.characteristics` and drops the cached `LayerBoard`; layer-4 type changes either bump `characteristics` or overlap `board.reads`. `OnceLock` is race-free across parallel search forks sharing `Arc<LayerBoard>`.
  - `validate_derived` recomputes any populated `land_counts` slot on the fresh board before asserting equality; 65/65 debug `managym-engine --lib statics` tests passed alongside the 12 `eld::fires_of_invention` debug tests.
- **Ruled out / no further headroom worth taking:**
  - No superlinear scaling or branch-specific redundant work remains across the 6 `cube_continuous` boards or touched engine paths (`SourceRelation::ManaValueAtMostYourLands`, `play.rs` non-Normal play-permission check, `Condition::Monarch` revision bump).
  - Pre-existing global leaves in `sample-{steps,search}.txt` (`Observation::permanent_data`, `project_full_board`, `memmove`, `priority_actions`, `advance_event_batch`, `evaluate_board`) and `resolve_play_permission` (`Vec<PlayGrant>` scan on synthetic 32-exile-grant `fires-*` boards, still linear 2.61–2.65 µs/N at N=32) are untouched on this branch and show no regression (per task brief, no extra Work filed; paired Linux Engine Budget remains CI).
  - Decision: `advance`.
