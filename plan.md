# Plan — Cube staples 15 (artifacts and artifact creatures, part 1 of 3)

Task `ce9b28`: implement all 20 assigned paper Oracle IDs in `.lf/scratch/batch.tsv` (zero blocked; `Tangle Wire` is owned by Fading Work `8b0608`). Reconciled against `origin/main` at `6a4aeaa14`: none of the 20 identities are admitted on `main` or on open cube-staples branches (`5cbec2`, `a26fa5`, `0e4841`).

All 19 first-printing set files already exist except `frc` (Reality Fracture Commander), which is created in slice `monarch-condition` (`managym/cards/data/frc.json`, `managym/cards/tests/cards/frc.rs`, mounted in `managym/cards/tests/d_g.rs`). Every required subtype (`Artificer`, `Construct`, `Food`, `Golem`, `Knight`, `Myr`, `Noble`, `Robot`, `Samurai`, `Soldier`, `Thopter`, `Toy`, `Vehicle`, `Wizard`) already exists in `managym/state/src/subtype.rs`.

## Host safety, build locks, and verification commands (carry on every pass)

- Run on `mini-heart` with `sccache` and one shared native build slot.
- Prefix EVERY native build, measurement, test, and extension rebuild with:
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1
  ```
  Acquire ONLY those two lock paths, in that exact order, and release both between commands.
- Keep each test execution under 5 minutes. On macOS (no GNU `timeout`), pre-build targeted test binaries with `cargo test --no-run` under the locks, then bound test execution after the locks and `env CARGO_BUILD_JOBS=1` with:
  ```sh
  perl -e 'alarm 290; exec @ARGV' -- <test command>
  ```
  When one test binary serves multiple focused filters, run them together in one bounded command and record the matched checks.
- Use `uv run` for Python. For Scryfall lookups and `refresh_printings.py`, pass the verified local snapshot (quoted):
  `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`.
  Rebuild this checkout's extension (`uv run python scripts/build_managym_extension.py`) under the locks before refreshing printings or running `coverage.py` / `judge_qa_census.py`.
- Preserve 0.4.x patch compatibility (append enum variants, omit-empty serialized fields, no breaking public API or frozen-input changes), both `card_frames` layouts of the single graph policy input, exact legal offers, hidden information, replay, and unaffected digests.
- After the last Rust edit before each push:
  - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
  - When adding any variant/field to a cross-crate Rust enum/struct (`managym-state` or `managym-engine`), compile all targets via `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features` under the locks.
- Run `uv run --no-sync python scripts/judge_qa_census.py check` with the rebuilt extension before publishing. Before marking any Oracle ruling `out-of-scope`, check the catalog for another card exercising the same condition and reuse a witness only when it verifies the ruling's actual behavior.

## Shared mechanisms

### 1. Repeatable cast additional costs (`Multikicker`, `Squad`, `Replicate` -> `PendingChoice::CastCostCount`)

- **CR rule and noun:** CR 601.2b / 601.2f (optional additional costs announced as a spell is cast, paid any number of times); CR 702.33c–e (*multikicker* — a variant of kicker; a multikicker cost is a kicker cost); CR 702.157a–b (*squad* — static additional cost + linked ETB triggered ability with intervening-if); CR 702.56a–b (*replicate* — static additional cost + linked cast trigger).
- **Precedents:**
  - **Phase:** `crates/engine/src/game/casting_costs.rs` queues non-kicker additional-cost instances (`build_effective_additional_cost_queue`, lines 13650–13660, 17084–17370: Casualty/Offspring/Squad/Replicate/Bargain/Teamwork) while keeping Kicker/Multikicker on `kickers_paid`. Engine tests (`everflowing_chalice_scenario` / `multikicker_paid_twice_enters_with_two_charge_counters`, line 36695; `squad_paid_twice_creates_two_copy_tokens`, line 37159; `replicate_paid_twice_creates_two_copies`, line 37433) specifically guard against laundering Multikicker re-prompts into generic `Optional` and verify round-tripping `times_kicked` into `EntersWithCounters`.
  - **Forge:** `forge-game/src/main/java/forge/game/keyword/Keyword.java` (`MULTIKICKER`, `REPLICATE`, `SQUAD`) and `SpellAbility.java` (`getOptionalKeywordAmount(Keyword)`) unify all repeatable optional keyword counts in one keyword-keyed count map; `AbilityUtils.java` reads `Count$TimesKicked` for `everflowing_chalice.txt`.
  - **XMage:** `MultikickerAbility.java` (subclass of `KickerAbility`), `SquadAbility.java`, and `ReplicateAbility.java` all share `OptionalAdditionalCost.setRepeatable(true)` with per-cast activation count keys. `SquadTest.java` and `KickerTest.java` exercise 0/1/2 payments, blink/reanimate ZCC reset (CR 400.7), stack spell copy retaining payment count (CR 707.10), Clone NOT copying payment count (CR 707.2), Panharmonicon doubling Squad ETB, and free cast (`WithoutPayingManaCost`) still permitting repeatable additional costs (CR 118.9d).
- **Single owner and unification:**
  - Today `managym` already stores repeatable counts compactly in `AnnouncedCost::Printed { slot, kind: AnnouncedPrintedCost, count: u8 }` inside `AnnouncedCosts(Option<Arc<Vec<AnnouncedCost>>>)` (zero allocation for ordinary spells). However, `play.rs` hijacks `PendingChoice::AnnounceX` for `AdditionalCost::Replicate` (`cast_needs_x_before_costs`, `announced`, `has_announced_x`, `decision_context.rs`), conflating CR 107.3 (`X`) with CR 601.2b repeatable additional costs. That breaks spells with both `{X}` and Multikicker/Squad/Replicate and mishandles free casts (`WithoutPayingManaCost` fixes `X = 0` per CR 107.3b while still permitting additional costs per CR 118.9d).
  - **Data model (`managym/state/`):**
    - Append `AdditionalCost::Multikicker(PaymentCost)` and `AdditionalCost::Squad(PaymentCost)` (both `#[serde(serialize_with = "serialize_mana_bare")]`, returning `Some(cost)` from `AdditionalCost::payment()`, so `AnnouncedCosts::printed_payments` repeats them `count` times automatically for mana, non-mana, cost reduction/increase, convoke/improvise/delve, and coupled mana payment). Keep `AdditionalCost::Replicate(ManaCost)` wire format intact so existing `mh2`/`mh3`/`gpt` JSONs do not churn; give `AdditionalCost` a shared `is_repeatable(&self) -> bool` helper covering `Replicate | Multikicker | Squad`.
    - Append `AnnouncedPrintedCost::Squad`. Map `AdditionalCost::Multikicker(_)` to `AnnouncedPrintedCost::Kicker` (CR 702.33c: a multikicker cost IS a kicker cost, so `kicker_count()`, `was_kicked()`, `Condition::Kicked`, and `EffectValue::TimesKicked` all work automatically). Add `AnnouncedCosts::squad_count(&self) -> u8`. Keep `has_optional_additional_cost()` excluding `Squad` (Squad is never kicker).
    - Append `EffectValue::TimesSquadPaid` (CR 702.157a). Give both `EffectValue::TimesKicked` and `EffectValue::TimesSquadPaid` `ValueNeeds::SOURCE` (not `Needs::FRAME`), and evaluate both in `resolution.rs` (`effect_value`, reading `frame.announced_costs` with fallback to `spell_entry`) AND in `statics.rs` (`bound_value`, reading `spell_on_stack(source)` or `state.spell_entry(source)`). That lets `intervening_if: Compare(TimesSquadPaid, Gt, 0)` run at both trigger-check time and resolution time (using `occurrence.announced_costs` LKI if the creature leaves before its Squad trigger resolves) without needing a redundant `Condition::SquadPaid` variant.
    - Author Squad's ETB trigger explicitly in each card's `abilities` (matching `Offspring` on `blb.darkstar_augur`): `When this creature enters, intervening_if: TimesSquadPaid > 0, CreateTokenCopy { count: TimesSquadPaid, of: This }`. Because it is an explicit triggered ability on the permanent, layer-6 ability loss (`Dress Down` / `Humility`) suppresses it per CR 702.157a and Securitron/Infiltrator rulings.
  - **Cast pipeline (`managym/src/flow/play.rs`, `game.rs`, `action.rs`):**
    - Add `PendingChoice::CastCostCount { player: PlayerId, object: ObjectId, cast: CastChoices, step: CastChoiceStep }` (identical field layout to `CastCostChoice` -> zero `size_of` growth on `PendingChoice` or `GameState`).
    - Include repeatable `AdditionalCost`s in `choice_additional_costs` (`is_cast_choice()`). In `settle_additional`, when the current step is repeatable, compute `legal_additional_cost_counts(player, object, &cast, index, slot, cost)`: count `0` is legal iff `cast_tail_cost_from(..., index + 1).is_some()`, and `n >= 1` is probed monotonically (respecting `reach` for restricted-spend mana values, with fast exit once unpayable; cap at `u8::MAX`). If only one count is legal (`skip_trivial`), fix it automatically and advance to `index + 1`; otherwise emit `PendingChoice::CastCostCount` with `ActionSpaceKind::Modal` and `Action::ChooseMode { player, mode: n }` offers (reusing `x_action_space` — no new `Action` or `ActionSpaceKind`).
    - **Delete the `Replicate` hack** from `AnnounceX`: remove `card.replicate().is_some()` from `cast_needs_x_before_costs`, `has_announced_x`, `announced`, and `decision_context.rs`'s `AnnounceX` match arm. Keep `AnnounceX` strictly for CR 107.3 (`X`).
    - Add `Game::announce_cost_count_action(player, count)` validating `count` against `legal_additional_cost_counts`, recording `(slot, cost, count)`, and advancing to `CastChoiceStep::Additional(index + 1)`. Update `mh3::consign_to_memory_rechecks_the_chosen_replicate_payment` for the new error message if changed, and verify existing `gpt`/`mh2`/`mh3` Replicate tests + `observability.rs`.
- **Consumer projections:**
  - `Observation` / `DecisionView`: focus `[card_id]`, `ActionSpaceKind::Modal` with `ChooseMode(n)` offers, `announces_x()` returns `true` for `CastCostCount` (so count-mode formatting applies cleanly).
  - `PolicyInput` (both `card_frames` layouts): in `policy_input/choices.rs`, project `PendingChoice::CastCostCount` with `self.announce(*object)?`, `AskTerm::AdditionalCosts`, `ask_text = program(&[cost])?` (distinguishing Multikicker vs Squad vs Replicate), and per-offer `program(mode)?` plus the resulting total mana pips (via `cast_price_after_choices`, mirroring `CastCostChoice` + `ChoosePaymentX`).
  - `text_observation` & `Academy`: `decision_context.rs` emits stage `"additional_cost"` with keyword-specific prompt (`Multikicker`, `Squad`, `Replicate`) and `ability_description.rs` renders `EffectValue::TimesSquadPaid` (`"the number of times its squad cost was paid"`), `execution_note.rs` logs `"squad paid N times"` / `"kicked N times"`.
  - Heuristic (`agent/heuristic/prompt.rs`): map `PendingChoice::CastCostCount` to `Prompt::AnnounceX` (or legal count selection) so random/heuristic/QA play chooses valid counts without panicking.
- **Rust fixture scenarios:**
  - Multikicker 0 / 1 / 2 / 3 times on `Everflowing Chalice` -> enters with 0/1/2/3 charge counters; mana value stays 0 on stack; cost reduction applies to total cost; free cast (`WithoutPayingManaCost`) still offers Multikicker; stack copy preserves kick count; Clone/blink enters with 0 counters; activating `{T}: Add {C}` with 0 charge counters is legal and produces 0 mana.
  - Squad 0 / 1 / 3 times on `Securitron Squadron` and `Sicarian Infiltrator` -> 0 puts no Squad trigger on stack; 3 creates 3 simultaneous copies; `Securitron Squadron` 3x Squad gives each token 4 `+1/+1` counters; original removed before Squad trigger resolves still creates copies (LKI); countered spell creates no copies; layer-6 ability loss (`Dress Down` / `Humility` or ability-removal fixture) suppresses Squad ETB; stack copy keeps Squad count; Clone/blink/token copies do NOT trigger Squad; free cast (`Collector's Cage` / `WithoutPayingManaCost`) still offers Squad; spell with both `{X}` and Multikicker announces `X` then Multikicker count independently (rules fixture).
  - `PolicyInput` (both `card_frames` layouts), `text_observation`, and replay/command round-trip witness for `CastCostCount`.

### 2. Linked-exile selector in layers & CDAs (`ObjectSelector::ExiledWithSource` in `LayerValueEnv`)

- **CR rule and noun:** CR 604.3 (characteristic-defining ability applying in all zones, layer 7a) + CR 607.2a (linked abilities referring to cards exiled with this object) + CR 208.2a (undefined `*` defaults to 0 off-battlefield).
- **Precedents:**
  - **Phase:** `crates/engine/src/game/casting.rs` (`linked_exile_cards_for_source`, line 6623) and `triggers.rs` (`linked_exile_lki`) maintain per-source linked exile pools invalidated on exile moves.
  - **Forge:** `forge-gui/res/cardsfolder/u/unlicensed_hearse.txt` uses `S:Mode$ Continuous | CharacteristicDefining$ True | SetPower$ X | SetToughness$ X` with `SVar:X:Count$ValidExile Card.ExiledWithSource`.
  - **XMage:** `UnlicensedHearse.java` uses `CardsExiledWithSourceCount` in a `SetBasePowerToughnessSourceEffect` CDA; `UnlicensedHearseTest.java` tests exiling 1 and 2 cards and checking updated P/T.
- **Single owner and managym choice:**
  - `managym` already has `ObjectSelector::ExiledWithSource`, `EffectValue::Objects { of, in_zone }`, `Game::linked_to_printed`, `GameState::exiled_with`, and layer dependency scanning (`layers.rs:1060` already marks `self.zone(ZoneType::Exile)` -> `state.graveyard.any = true` for `ObjectSelector::ExiledWithSource`).
  - Only two small gaps stop `EffectValue::Objects { of: ObjectSelector::ExiledWithSource }` from evaluating in Layer 7a CDAs:
    1. `managym/state/src/ability.rs:7165`: change `ObjectSelector::ExiledWithSource => Needs::FRAME.union(Needs::SOURCE)` to `Needs::SOURCE` (matching `CardTypesAmongExiledWithSource => Needs::SOURCE` at line 9766), so `LayerValueEnv` (which has `frame: false, source: true`) admits it.
    2. `managym/src/flow/layers.rs` (`LayerValueEnv::for_each_object`, ~line 3086): add `ObjectSelector::ExiledWithSource` arm reading `self.source` -> `game.linked_to_printed(source.object)` -> `game.state.exiled_with(linked)` and calling `visit(object, None)`. When `self.source` is `None` (off-battlefield `card_pt`, line 3971), visit 0 objects -> Hearse is `0/0` in hand/library/graveyard/stack/exile (CR 604.3, 208.2a).
  - Verify exile-zone writes (`zones.rs` moving cards into/out of `ZoneType::Exile`) bump `revisions.graveyard` so the layer board invalidates whenever cards are exiled with Hearse or leave exile (e.g. pulled out of exile by another effect).
- **Consumer projections:**
  - No new AST variant or token needed (`ObjectSelector::ExiledWithSource` and `EffectValue::Objects` are already in `managym-state`, `ability_description.rs`, and `PolicyInput`).
  - Layered `Characteristics.pt()` flows directly into `Observation` (`CardData.power`/`toughness`), `PolicyInput` (both `card_frames` layouts), `text_observation`, and `Academy` once crewed (and off-battlefield `object_pt` reports `0/0`).
- **Rust fixture scenarios:**
  - Unlicensed Hearse off-battlefield is `0/0`; on battlefield with 0 exiled cards, crewing kills it via 0/0 SBA unless toughness is boosted (WotC ruling 2022-04-29).
  - Exiling 1 or 2 cards from a single graveyard sets P/T to 1/1 then 2/2; cannot target 1 card from P0's graveyard and 1 card from P1's graveyard (`TargetsTogether::SameGraveyard`); can activate with 0 targets.
  - Card leaving exile (e.g. cast from exile or returned) reduces Hearse's P/T immediately (layer invalidation); flickering Hearse resets P/T to 0/0 (CR 400.7, new incarnation has no linked exiles).
  - Copying Hearse or losing abilities (`Humility` / layer 6) behaves per CR 613.1g (CDA applies in 7a before ability loss in 6? Wait: layer 6 removes the ability before layer 7a, so losing all abilities makes Hearse 0/0 when crewed — verify CR 613.6!).

### 3. Monarch designation condition (`Condition::Monarch(Actor)`)

- **CR rule and noun:** CR 726.1 (*the monarch* — a game-wide unique player designation; at most one player is the monarch at a time).
- **Precedents:**
  - **Phase:** `crates/engine/src/game/layers.rs` (`StaticCondition::IsMonarch { player }`, lines 2290, 2410, 3381) and `casting.rs` (`ParsedCondition::IsMonarch`) take a player scope rather than hardcoding controller-only.
  - **Forge:** `forge-game/src/main/java/forge/game/ability/AbilityUtils.java:2269` (`Count$Monarch`) and `queen_marchesa.txt` (`CheckDefinedPlayer$ Opponent.isMonarch`) / `court_of_grace.txt` (`Count$Monarch.1.0`) both query monarch status per actor (`You` vs `Opponent`).
  - **XMage:** `MonarchIsSourceControllerCondition.java` (and `MonarchIsOpponentCondition` / `MonarchIsNotSetCondition` split across separate classes).
- **Single owner and managym choice:**
  - `managym` already owns the monarch designation (`GameState.monarch: Option<PlayerId>`, `Game::become_monarch`, inherent end-step draw & combat-damage transfer triggers, `Experience`/`Observation.monarch`, `PolicyInput` `TextTerm::Monarch`). Only `Condition` lacks a monarch predicate.
  - Append `Condition::Monarch(Actor)` to `managym/state/src/ability.rs` (one variant covering `"if you're the monarch"` (`Actor::You`), `"if an opponent is the monarch"` (`Actor::Opponent`, e.g. Queen Marchesa), and `"if a player is the monarch"` (`Actor::AnyPlayer`)). `needs()` returns `ValueNeeds::NONE`.
  - Evaluate in `statics.rs` (`condition_holds`) and `layers.rs` (`eval_condition`): `self.state.monarch.is_some_and(|monarch| who.includes(controller, monarch))`.
  - In `managym/src/flow/game.rs` (`set_monarch`, line 1818): call `self.invalidate_all()` so any static ability gated on `Condition::Monarch` invalidates cleanly with zero hot-path cost (monarch changes are rare).
- **Consumer projections:**
  - `ability_description.rs`: `"you are the monarch"` / `"an opponent is the monarch"` / `"a player is the monarch"`.
  - `PolicyInput` / `record_vocabulary.rs` / `observability.rs`: register `Condition::Monarch(Actor::You)` in the exhaustive witness and token/vocabulary tests; `TextTerm::Monarch` already projects runtime monarch state in both `card_frames` layouts.
  - `text_observation` / `Academy`: reads `ability_description` + existing `Observation.monarch` / `PresentationKind::Monarch`.
- **Rust fixture scenarios:**
  - `Ginger, Queen of Sweets` ETB makes controller monarch; upkeep intervening-if triggers on BOTH players' upkeeps while controller is monarch and creates `token.gingerbrute` (verifying mana cost `{1}`, mana value 1, 1/1 Food Golem artifact creature, haste, both activated abilities).
  - If opponent steals the monarch before upkeep, Ginger's upkeep trigger does NOT fire (intervening-if false at trigger time); if monarch is lost while upkeep trigger is on the stack, intervening-if recheck at resolution prevents token creation (CR 603.4).
  - Verify existing monarch witnesses cover or pair with Ginger's 4 in-scope monarch rulings (game starts with no monarch; single monarch; two inherent triggers; draw trigger resolves for original monarch even if crown transfers while on stack).

---

## Ordered slices (refer to `.lf/scratch/batch.tsv` for Oracle IDs & card lists)

### Slice 1: `repeatable-cast-costs` (3 cards — riskiest primitive & unification)
- **Engine work:** Mechanism 1 above (`AdditionalCost::{Multikicker, Squad}`, `AnnouncedPrintedCost::Squad`, `EffectValue::TimesSquadPaid`, `PendingChoice::CastCostCount`, unified `settle_additional` / `legal_additional_cost_counts`, delete `Replicate` special-case from `AnnounceX`, project across `Observation`, `PolicyInput` both `card_frames` layouts, `text_observation`, `Academy`, heuristic).
- **Deleted symbols / hacks:** Remove `Replicate`-specific branch from `Game::cast_needs_x_before_costs`, `Game::announced`, `AnnouncedCosts::has_announced_x`, and `decision_context.rs`'s `AnnounceX` replicate branch.
- **Card definitions & tests:**
  - `managym/cards/data/wwk.json` (`wwk.everflowing_chalice`) -> `managym/cards/tests/cards/wwk.rs` (root `s_z`)
  - `managym/cards/data/pip.json` (`pip.securitron_squadron`) -> `managym/cards/tests/cards/pip.rs` (root `n_r`)
  - `managym/cards/data/40k.json` (`40k.sicarian_infiltrator`) -> `managym/cards/tests/cards/40k.rs` (root `a_c`, module `_40k`)
  - Update `managym/cards/tests/cards/observability.rs` (witnesses for `AdditionalCost::Multikicker`, `AdditionalCost::Squad`, `EffectValue::TimesSquadPaid`, updated `AdditionalCost::Replicate` description) and `managym/cards/tests/cards/mh3.rs` (replicate error message if updated).
- **Focused checks:**
  - `cargo test -p managym-cards --test a_c --test n_r --test s_z --test m --test d_g --test observability --test catalog -- _40k:: pip:: wwk:: mh3::consign_to_memory gpt::shattering_spree`
  - `cargo test --test rules_tests -- cast_cost_count replicate multikicker squad`
  - `cargo test --lib --features python -- policy_input::tests::` (focused `CastCostCount` test in both `card_frames` layouts)

### Slice 2: `linked-exile-cda` (1 card)
- **Engine work:** Mechanism 2 above (`ObjectSelector::ExiledWithSource` `Needs::SOURCE` in `ability.rs`, `LayerValueEnv::for_each_object` arm in `layers.rs`, verify exile-zone invalidation on linked exiles and removals).
- **Card definitions & tests:**
  - `managym/cards/data/snc.json` (`snc.unlicensed_hearse`) -> `managym/cards/tests/cards/snc.rs` (root `s_z`)
- **Non-trivial scenarios:** XMage `UnlicensedHearseTest` (exile 1 & 2 cards, P/T updates live); WotC ruling (crew at 0 exiled -> 0/0 SBA death unless buffed); `TargetsTogether::SameGraveyard` rejects cross-graveyard pair and allows 0 targets; card leaving exile shrinks Hearse; flicker resets linked cache; off-battlefield P/T is 0/0.
- **Focused checks:**
  - `cargo test -p managym-cards --test s_z --test catalog -- snc::unlicensed_hearse`
  - `cargo test --test rules_tests -- exiled_with`

### Slice 3: `monarch-condition` (2 cards + new set `frc` + `token.gingerbrute`)
- **Engine work:** Mechanism 3 above (`Condition::Monarch(Actor)`, `set_monarch` layer invalidation, `ability_description.rs`, `record_vocabulary.rs`, `observability.rs`).
- **Tokens & new set:**
  - Add `token.gingerbrute` to `managym/cards/data/tokens.json` with `"mana_cost": "{1}"` (precedent: `token.tarmogoyf`), 1/1 colorless Artifact Creature — Food Golem, `haste`, both activated abilities.
  - Create `managym/cards/data/frc.json` and `managym/cards/tests/cards/frc.rs`, mounted in `managym/cards/tests/d_g.rs` (`#[path = "cards/frc.rs"] mod frc;`).
- **Card definitions & tests:**
  - `managym/cards/data/eld.json` (`eld.gingerbrute`) -> `managym/cards/tests/cards/eld.rs` (root `d_g`)
  - `managym/cards/data/frc.json` (`frc.ginger_queen_of_sweets`) -> `managym/cards/tests/cards/frc.rs` (root `d_g`)
- **Non-trivial scenarios:** Gingerbrute `{1}` block restriction (`CantBeBlockedBy(none_of([haste]))`) blocks non-haste blockers, allows haste blockers, and activating after already blocked does NOT unblock (WotC 2019-10-04); Food is an artifact subtype (can sacrifice to Food-sac costs, never a creature type, cannot pay two costs with one sacrifice); Ginger upkeep triggers on both players' upkeeps only while controller is monarch (intervening-if checked at trigger and resolution); Gingerbrute token has mana value 1 and copies Gingerbrute's full rules text.
- **Focused checks:**
  - `cargo test -p managym-cards --test d_g --test observability --test catalog -- eld::gingerbrute frc::`
  - `uv run --no-project python scripts/card_tests.py`

### Slice 4: `exile-engines-and-hideaway` (4 cards — pure composition + privacy verification)
- **Card definitions & tests:**
  - `managym/cards/data/kld.json` (`kld.bomat_courier`) -> `managym/cards/tests/cards/kld.rs` (root `h_l`)
  - `managym/cards/data/big.json` (`big.collectors_cage`) -> `managym/cards/tests/cards/big.rs` (root `a_c`)
  - `managym/cards/data/mh2.json` (`mh2.breyas_apprentice`) -> `managym/cards/tests/cards/mh2.rs` (root `m`) — reuses `token.thopter_1_1_c_flying`
  - `managym/cards/data/neo.json` (`neo.experimental_synthesizer`) -> `managym/cards/tests/cards/neo.rs` (root `n_r`) — reuses `token.samurai_2_2_w_vigilance`
- **Non-trivial XMage/Forge/ruling scenarios:**
  - **Bomat Courier:** Face-down exile has `FaceDownViewer == None` (verify BOTH owner and opponent see it hidden in `Observation`, `PolicyInput` both layouts, `text_observation`, and `known_decklist`!); activating `{R}, Discard your hand, Sacrifice this creature` with an empty hand is legal (WotC 2016-09-20); returns only THIS Courier's exiled cards (two Couriers keep separate caches); flickering Courier breaks the link and leaves old cards exiled face down permanently; after control change exiling both players' library tops, sacrifice returns each card to its *owner's* hand (CR 400.3) and clears `FaceDownExile`.
  - **Collector's Cage (XMage `HideawayTest` + WotC 2024-04-12 rulings):** Enters untapped, Hideaway 5 exiles 1 face down (`MayLookAtWhileExiled { viewer: SourceController }`) and puts rest on bottom in random order (also test library with <5 and 0 cards); any player who has controlled Cage since exile may look at the exiled card (control-change two-viewer test); `+1/+1` counter can itself create the 3rd distinct power checked at resolution; 3 creatures with only 2 distinct powers does NOT unlock play; if target creature becomes illegal before resolution, entire ability fizzles and does NOT unlock play; free-playing a sorcery on opponent's turn works, free-playing a land on opponent's turn is forbidden (CR 305.3), free-playing a land after using land play is forbidden (CR 305.2), free-casting an `{X}` spell forces `X = 0`, free-casting a Multikicker/Squad spell (`Everflowing Chalice` / `Sicarian Infiltrator`) STILL allows paying optional additional costs (CR 118.9d), mandatory additional costs must be paid, alternative costs are forbidden; removing Cage in response to its activation still lets you play the exiled card (LKI linked source).
  - **Breya's Apprentice:** Can sacrifice any artifact (not just Thopter); mode 1 exiles face up and lasts until end of *your next turn* (playable on opponent's turn and your next turn, expires after your next turn, obeys normal costs & timing); mode 2 targets a creature for `+2/+0` UOT.
  - **Experimental Synthesizer:** Both ETB and LTB trigger impulse exile until end of turn (including sacrificing it to its own sorcery-only `{2}{R}` ability -> LTB trigger resolves before Samurai token or vice versa in stack order!); sorcery timing restriction rejects instant-speed activation.
- **Focused checks:**
  - `cargo test -p managym-cards --test a_c --test h_l --test m --test n_r --test catalog -- big::collectors_cage kld::bomat_courier mh2::breyas_apprentice neo::experimental_synthesizer`
  - Verify `known_decklist` & `policy_input` two-viewer tests for `Bomat Courier` (`viewer: None` face-down exile).

### Slice 5: `mana-graveyard-and-material-artifacts` (10 cards + tokens + handoff closure)
- **New tokens in `managym/cards/data/tokens.json`:**
  - `token.thopter_1_1_u_flying` (1/1 blue Thopter artifact creature token with flying, `Thopter Foundry`)
  - `token.golem_3_3_flying`, `token.golem_3_3_vigilance`, `token.golem_3_3_trample` (three distinct 3/3 colorless Golem artifact creature tokens, `Triplicate Titan`)
  - Reuse existing `token.myr_1_1` (`Memnarch, the Warden`).
- **Card definitions & tests:**
  - `managym/cards/data/5dn.json` (`5dn.crucible_of_worlds`) -> `tests/cards/5dn.rs` (root `a_c`, `_5dn`)
  - `managym/cards/data/arb.json` (`arb.thopter_foundry`) -> `tests/cards/arb.rs` (root `a_c`)
  - `managym/cards/data/c21.json` (`c21.triplicate_titan`) -> `tests/cards/c21.rs` (root `a_c`)
  - `managym/cards/data/drk.json` (`drk.tormods_crypt`) -> `tests/cards/drk.rs` (root `d_g`)
  - `managym/cards/data/dsk.json` (`dsk.splitskin_doll`) -> `tests/cards/dsk.rs` (root `d_g`)
  - `managym/cards/data/frc.json` (`frc.memnarch_the_warden`) -> `tests/cards/frc.rs` (root `d_g`)
  - `managym/cards/data/mh1.json` (`mh1.talisman_of_curiosity`) -> `tests/cards/mh1.rs` (root `m`)
  - `managym/cards/data/mrd.json` (`mrd.talisman_of_indulgence`) -> `tests/cards/mrd.rs` (root `m`)
  - `managym/cards/data/woe.json` (`woe.syr_ginger_the_meal_ender`) -> `tests/cards/woe.rs` (root `s_z`)
  - `managym/cards/data/wth.json` (`wth.mind_stone`) -> `tests/cards/wth.rs` (root `s_z`)
- **Non-trivial scenarios:**
  - **Crucible of Worlds:** Play land from graveyard during main phase; still limited to 1 land/turn and own main phase with empty stack; cannot cycle a cycling land in graveyard (WotC 2018-07-13).
  - **Splitskin Doll:** Draws then skips discard when controlling *another* creature with power <= 2 (does NOT count itself); discards when controlling no other creature <= 2 power; atomic draw+check (WotC 2024-09-20).
  - **Syr Ginger, the Meal Ender:** Gains trample/hexproof/haste iff an opponent controls a planeswalker (not your own planeswalker; loses them immediately when opponent's planeswalker leaves); triggers on *another* artifact you control going to graveyard from battlefield (including artifact tokens, not itself, not opponent's artifacts); `{2}, {T}, Sacrifice`: uses LKI power including pumps/+1/+1 counters, and <= 0 power gains 0 life (WotC 2023-09-01).
  - **Thopter Foundry:** Hybrid `{W/B}{U}` payment; can sacrifice itself (WotC 2020-08-07); CANNOT sacrifice an artifact token (e.g. its own Thopter token or a Food/Treasure token).
  - **Talismans (`Curiosity`, `Indulgence`):** Tap for `{C}` (0 damage) vs `{G}/{U}` or `{B}/{R}` (deals 1 damage to you; exercises mana payment + damage triggers/replacements).
  - **Tormod's Crypt:** Exiles target player's entire graveyard (can target self or opponent; fizzles if target player has hexproof).
  - **Mind Stone:** `{T}: Add {C}` and `{1}, {T}, Sacrifice: Draw 1`.
  - **Memnarch, the Warden:** Indestructible; ETB creates two `token.myr_1_1`; attack trigger draws cards equal to artifacts you control (counting Memnarch and the Myrs).
  - **Triplicate Titan:** Flying/vigilance/trample; dies trigger creates all three distinct 3/3 Golem tokens with flying, vigilance, and trample respectively.
- **Final-slice card-batch handoff checks (all must pass before handoff):**
  1. Format catalog JSON & Rust:
     - `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog` (under locks)
     - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
     - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features` (under locks)
  2. Rebuild extension atomically (under locks):
     - `uv run python scripts/build_managym_extension.py`
  3. Refresh printings & Scryfall fixture (using local snapshot):
     - `uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
     - `uv run python scripts/refresh_card_fixture.py`
  4. Populate Oracle rulings ledger shards (`5dn`, `arb`, `big`, `c21`, `drk`, `dsk`, `eld`, `frc`, `kld`, `mh1`, `mh2`, `mrd`, `neo`, `pip`, `snc`, `woe`, `wth`, `wwk`, `40k`) and zero-ruling `.none.txt` files; verify with:
     - `cargo nextest run --profile ci --ignore-default-filter --manifest-path managym/Cargo.toml --test rules_tests -E 'test(oracle_rulings)' --test-threads 2` (under locks + `alarm 290`)
     - `uv run --no-project python scripts/rulings_census.py`
  5. Run full card-batch handoff checks from repo root:
     - `uv run --no-project python scripts/card_tests.py`
     - `uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
     - `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
     - `uv run --no-project python scripts/judge_qa_census.py check`
     - `uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
     - `uv run --extra dev pytest tests/model/test_input_readings.py -q`
     - Focused `cargo test` across all touched card test roots (`a_c`, `d_g`, `h_l`, `m`, `n_r`, `s_z`, `catalog`, `observability`) + `rules_tests` (under locks + `alarm 290`).

## Authoritative rulings plan (51 WotC rulings across 13 cards; 7 zero-ruling cards)

All 20 cards were queried against Scryfall's WotC rulings API on 2026-12-19:

- **Zero-ruling cards (7)** — add to `<set>.none.txt`: `frc.memnarch_the_warden`, `wth.mind_stone`, `mh1.talisman_of_curiosity`, `c21.triplicate_titan`, `neo.experimental_synthesizer`, `mrd.talisman_of_indulgence`, `drk.tormods_crypt`.
- **Tested rulings (47):**
  - `5dn.crucible_of_worlds` (2): land-play timing/limit; cannot cycle graveyard lands.
  - `pip.securitron_squadron` (7): leaves BF before squad trigger (LKI); tokens not cast; loses squad ability on BF; simultaneous creature-token entry & self-token trigger; 3x squad gives each copy 4 `+1/+1` counters; N squad copies enter simultaneously; countered spell does not trigger squad.
  - `40k.sicarian_infiltrator` (4): N squad copies; countered spell; tokens not cast; loses squad ability on BF.
  - `wwk.everflowing_chalice` (7): Clone isn't kicked; put onto BF without casting isn't kicked; total cost + cost reduction + mana value 0; stack copy keeps kick count & entering token gets counters; generic kicker once-only rule (reuse verified catalog kicker witness `cards::zen::burst_lightning_deals_four_only_when_kicked` per ledger precedent `b44a1a964282`); paid kicker makes spell kicked; cast with 0 kicks enters with 0 charge counters and mana activation produces 0 mana.
  - `dsk.splitskin_doll` (1): atomic draw-then-discard-check with no intervening priority window.
  - `woe.syr_ginger_the_meal_ender` (1): sacrifice uses LKI power, <= 0 gains 0 life.
  - `arb.thopter_foundry` (1): may sacrifice itself to pay its own activation cost.
  - `kld.bomat_courier` (3): separate cache per Courier; leaving BF/returning breaks link and keeps cards face down; discard-hand cost payable with 0 cards in hand.
  - `mh2.breyas_apprentice` (3): may sacrifice any artifact; mode 1 obeys normal costs & timing; exiled card is face up.
  - `big.collectors_cage` (6 tested): any player who has controlled Cage since exile may look; rest go to bottom in random order; 3+ different powers checked at resolution; play during resolution ignoring card-type timing but never lands on opponent's turn; free cast forbids alternative costs, allows optional additional costs, requires mandatory additional costs; free cast forces `{X} = 0`.
  - `frc.ginger_queen_of_sweets` (4 tested): two inherent monarch triggers; creates token copy of Gingerbrute (`{1}`, 1/1 Food Golem, haste, both abilities); monarch draw trigger on stack still draws for original monarch after crown transfer; game starts with no monarch and has exactly one monarch afterward.
  - `eld.gingerbrute` (4 tested): Food means any Food artifact; Food is an artifact type, never creature type; cannot sacrifice one Food for two costs; activating evasion after already blocked does not unblock.
  - `snc.unlicensed_hearse` (1): crewing with 0 exiled cards makes it 0/0 and SBA sends it to graveyard unless toughness is boosted.
- **Out-of-scope rulings (4):**
  - `big.collectors_cage` (1): `2024-04-12` historical errata note ("Previously, permanents with hideaway entered the battlefield tapped...") — informational errata history (Collector's Cage itself is still tested entering untapped).
  - `frc.ginger_queen_of_sweets` (2): `2026-08-21` multiplayer monarch-leaves-game turn-order transfer & multiplayer lethal-combat-damage transfer — duel ends on player loss (`cn2.jsonl` precedent: `"A duel ends on player loss and has only one opponent."`).
  - `eld.gingerbrute` (1): `2024-11-08` `"Whatever you do, don't eat the delicious cards."` — joke/flavor ruling, no game rules effect.

## Stress shapes (for `card-perf`)

1. **Securitron Squadron (`pip.securitron_squadron`)** — *Step:* Squad ETB resolution (`CreateTokenCopy` simultaneous batch) + `OrderTriggers` placement. *Growth axis:* Paying Squad `N` times with `K` existing Securitron Squadrons produces `(N + K) * N` simultaneous creature-token-ETB triggers in one batch (`O(N^2)` triggers & trigger-order offers).
2. **Everflowing Chalice (`wwk.everflowing_chalice`) & Sicarian Infiltrator (`40k.sicarian_infiltrator`)** — *Step:* Cast announcement (`CastCostCount` / `legal_additional_cost_counts`) probing mana solver per candidate count. *Growth axis:* Large mana pool / many mana sources (`M` available mana -> `O(M/2)` probes of `can_pay_cast` during announcement; watch for quadratic solver cost when combined with multi-color/restricted-spend sources).
3. **Thopter Foundry (`arb.thopter_foundry`)** — *Step:* Priority legal-action enumeration and activation sacrifice selection (`PaymentCost::Sacrifice` nontoken artifact). *Growth axis:* `A` nontoken artifacts + accumulating `T` flying Thopter tokens (`O(A)` sacrifice candidates per activation, `O(T)` permanents on board).
4. **Unlicensed Hearse (`snc.unlicensed_hearse`)** — *Step:* Target enumeration (`TargetsTogether::SameGraveyard`, `0..=2` targets) + Layer 7a CDA recalculation on exile moves. *Growth axis:* `G` graveyard cards split across both graveyards + repeated activations growing linked-exile lists and invalidating `layer_board` on each exile write.
5. **Ginger, Queen of Sweets (`frc.ginger_queen_of_sweets`) & Gingerbrute (`eld.gingerbrute`)** — *Step:* Declare blockers (`BlockRestriction::CantBeBlockedBy(none_of([haste]))`) and priority action enumeration. *Growth axis:* Accumulating Gingerbrute tokens across upkeeps while monarch, each carrying two activated abilities and adding temporary continuous block-restriction records.
6. **Bomat Courier (`kld.bomat_courier`)** — *Step:* Face-down exile tracking (`CastPermissions.face_down` with `viewer: None`), `known_decklist` hidden-slot classification, and simultaneous linked return to owners' hands. *Growth axis:* `K` face-down exiled cards across multiple attacks under one or more Couriers.

## Handoff verification record

*(To be filled in by `card-implement` with tested commit SHA and exact pass/fail results for every handoff check.)*
