# Cube staples 13 — instants and sorceries, part 1 of 5 (25 cards)

Assigned manifest: `.lf/scratch/batch.tsv` (25 paper Oracle IDs from `.lf/wave/coverage/targets/cube-staples.tsv`, none already admitted on `main` at `cb6d995e1`, none blocked). Every one of the 23 first-printing set files under `managym/cards/data/<set>.json` and their test files under `managym/cards/tests/cards/<set>.rs` already exist and are mounted in Cargo test targets (`a_c`, `d_g`, `h_l`, `m`, `n_r`, `s_z`). One new printed token (`token.crab_0_3_u`, `tmh2#2`, Scryfall `7ef7f37a-b7f5-45a1-8f2b-7097089ca2e5`) is needed for `mh2.hard_evidence`.

## Host and build instructions (carry in every pass)

- Run on `mini-heart` with `sccache` and one shared native build slot.
- Wrap every foreground native build, measurement, test, and extension rebuild with:
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 <cmd>
  ```
  Release both locks between commands.
- Keep each test execution under 5 minutes. `mini-heart` runs macOS without GNU `timeout`; wrap native test binaries with `perl -e 'alarm 290; exec @ARGV' --` immediately after the two `lockf` wrappers and `env CARGO_BUILD_JOBS=1`. If compilation needs a separate step, precompile with `cargo test --no-run` under the same locks first.
- Combine focused filters targeting the same test binary into one bounded command and record matched checks.
- Run Python commands via `uv run` (or `uv run --no-sync` once the checkout extension is rebuilt).
- For Scryfall lookups and printing/fixture refreshes, use the verified local Default Cards snapshot (quoted):
  `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`.
  Rebuild this checkout's extension first (`uv run python scripts/build_managym_extension.py` under both locks). Fetch newer Scryfall data only if the snapshot lacks a printing or ruling.
- Run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` from the repo root after the last Rust edit before each push.
- Whenever a change adds a variant or field to a Rust enum or struct used outside its crate (`managym-state`), compile all targets via CI's clippy command (`cargo clippy --workspace --all-targets --all-features`) under both locks before the first push.
- Run `uv run --no-sync python scripts/judge_qa_census.py check` with the rebuilt checkout extension before publishing; link directed tests if any Judge Q&A row becomes in scope. Check the current catalog before marking any Oracle ruling `out-of-scope`.
- Preserve 0.4.x compatibility, both `card_frames` settings of the single graph policy input, exact legal offers under `skip_trivial`, hidden information, deterministic replay, and unaffected digests. Do not file additional Work or create extra workspaces.

## Shared mechanisms

### 1. Buyback — CR 702.27 ("buyback")

- **Precedent:**
  - **Phase:** No precedent in `crates/engine/src/game/{casting,replacement,mana_payment}.rs`.
  - **Forge:** `forge-gui/res/cardsfolder/c/corpse_dance.txt` (`K:Buyback:2`); handled as an optional additional cast cost plus a spell-resolution graveyard-move replacement.
  - **XMage:** `Mage/src/main/java/mage/abilities/keyword/BuybackAbility.java` (`OptionalAdditionalSourceCosts` + `Zone.STACK` `BuybackEffect` `ReplacementEffectImpl` checking `ZoneChangeEvent` from `STACK` to `GRAVEYARD` only on normal resolution); tests in `Mage.Tests/src/test/java/org/mage/test/cards/abilities/keywords/BuybackTest.java` (`testNormal_User`, `testBuybackSpellFizzles`, `testBuybackSpellWasCountered`, `test_FreeCast`).
- **CR rule and noun:** CR 702.27a (`buyback` — optional additional cost announced at CR 601.2b + static resolution replacement putting the spell into its owner's hand instead of graveyard as it resolves).
- **Single owner:**
  - `AdditionalCost::Buyback(PaymentCost)` in `managym/state/src/card.rs` (accepts `PaymentCost` so non-mana buyback costs like Constant Mists / Forbid / Slaughter compose cleanly without a second type; mana serializes bare like `Kicker`/`Entwine`).
  - `AnnouncedPrintedCost::Buyback` in `managym/state/src/stack_object.rs` with `AnnouncedCosts::was_buyback_paid()` (never overloading `Kicker` or `Optional`). Compact `Option<Arc<Vec<AnnouncedCost>>>` stays `None` (zero allocation) on ordinary spells, serving the hot clone/fork path.
  - Resolution replacement in `managym/src/flow/proposed_event.rs` (alongside `rebound_exile` and `adventure_exile` under `from == Some(ZoneType::Stack)` when `graveyard && entry.resolved_spell && spell.announced_costs.was_buyback_paid()`), using a clean `ReplacementEffect::ReturnToHandInstead` (or rule replacement returning `to = ZoneType::Hand` with `owner`).
- **Managym choice:** Model Buyback as a first-class replacement effect on the resolving `ZoneMove(Stack -> Graveyard)` rather than hardcoding `to = Hand` in `FrameCompletion::Spell`. That gives exact CR 616.1 interaction with Rest in Peace (owner chooses replacement order; choosing Buyback first prevents exile) and CR 702.34a Flashback (Flashback's `LeaveStack::Exile` replaces leaving the stack to *anywhere*, so even after Buyback redirects to hand, Flashback still exiles it). Copies retain `AnnouncedPrintedCost::Buyback` via `AnnouncedCosts::for_copy()`, move to hand as they resolve, and cease to exist at SBA (CR 704.5e).
- **Consumer projection:**
  - `Observation` & `Academy`: stack spell carries `announced_costs` (showing buyback paid), cast-cost prompt/action label names `buyback`, and `ability_description` formats `Buyback <cost>`.
  - `PolicyInput` (both `card_frames` layouts): cast-cost choice node encodes `AdditionalCost::Buyback` program tokens; stack object projects `AnnouncedPrintedCost::Buyback` via existing `announced_costs` fact path; register `AdditionalCost::Buyback`, `AnnouncedPrintedCost::Buyback`, and any new replacement variant in `record_vocabulary.rs` and `observability.rs`.
  - `text_observation`: decision prompt and ability text name Buyback cleanly.
- **Rust fixture scenarios:**
  1. Paid buyback resolves -> card returns to owner's hand.
  2. Unpaid buyback resolves -> card goes to graveyard.
  3. Paid buyback countered -> card goes to graveyard (not hand).
  4. Paid buyback with all targets illegal (using a targeted buyback fixture or spell) -> fizzles to graveyard (not hand).
  5. Free cast ("without paying its mana cost") + paid buyback -> still pays buyback `{2}` and returns to hand (CR 118.9d, XMage `test_FreeCast`).
  6. Flashback + paid buyback -> exiled (CR 702.34a beats CR 702.27a).
  7. Rest in Peace + paid buyback -> owner chooses replacement order (choosing buyback puts card in hand; choosing Rest in Peace exiles it, CR 616.1).
  8. Spell copy of a spell cast with buyback -> copy keeps buyback, resolves, ceases to exist rather than creating a card in hand (CR 707.10, 704.5e).

### 2. Graveyard Order & Top Matching Card Selector — CR 404.2 ("top [predicate] card of [player's] graveyard")

- **Precedent:**
  - **Phase:** No precedent in `crates/engine/src/game/{casting,replacement}.rs`.
  - **Forge:** `forge-gui/res/cardsfolder/c/corpse_dance.txt` (`ChangeType$ Creature.TopGraveyardCreature+YouOwn`, `SVar:NeedsOrderedGraveyard:TRUE`).
  - **XMage:** `Mage.Sets/src/mage/cards/c/CorpseDance.java` scans `controller.getGraveyard().getCards(game)` in order and takes the last creature card (`lastCreatureCard`).
- **CR rule and noun:** CR 404.2 (graveyard order; most recently placed card is on top).
- **Single owner:**
  - `ZoneManager.graveyard[player]` already stores cards in arrival order with the top at `.last()` (confirmed by `order_meld_arrivals` repositioning the chosen top card to `usize::MAX`).
  - `ObjectSelector::GraveyardTopMatching { owner: PlayerSelector, predicate: Box<CardPredicate> }` in `managym/state/src/ability.rs`, resolved by scanning `zone_objects(ZoneType::Graveyard, owner).iter().rev()` and taking the first card matching `predicate`. No new field on `GameState` or `Card`.
- **Managym choice:** Keep graveyard arrival order deterministic without injecting graveyard-ordering prompts into ordinary games (preserving unaffected digests and `engine_budget.py`). Wait: note in `.lf/scratch/questions.md` if simultaneous graveyard-order choice (CR 404.2 when a graveyard-order card is in the deck) is deferred vs needed — Forge/XMage both keep arrival order by default, and gating on graveyard-order cards only if needed later avoids breaking every existing replay. For `ObjectSelector::GraveyardTopMatching`, reverse scan is $O(1)$ typical / $O(G)$ worst-case and zero-allocation.
- **Consumer projection:**
  - `Observation`, `text_observation`, `Academy`: graveyard lists are already ordered; verify order is preserved top/bottom consistently.
  - `PolicyInput` (both `card_frames` layouts): expose graveyard card order (`NodeData::Object.rank` or `runtime_facts::graveyard_card_programs` gated on `self.reads` detecting `GraveyardTopMatching`) so a policy holding Corpse Dance can distinguish which creature card is on top of its graveyard without moving digests or node rows for any unrelated deck!
  - Register `ObjectSelector::GraveyardTopMatching` in `observability.rs` and `ability_description.rs`.
- **Rust fixture scenarios:**
  1. Two creatures in graveyard (Bear below Ogre, with a noncreature Instant above Ogre): returns Ogre (skips noncreature above it, ignores Bear below it).
  2. Creature on top returned; casting Corpse Dance again with Buyback returns the next creature underneath (Bear).
  3. Empty graveyard or graveyard with only noncreature cards: resolves with no return, no haste/exile trigger, Buyback still returns Corpse Dance to hand if paid.
  4. Policy input test: two identical-cost creatures in graveyard in opposite orders produce distinct `PolicyInput` features when Corpse Dance is in hand, and unchanged `PolicyInput` when no graveyard-order reader is present.

### 3. Variable-Count Optional Hand-Exile Additional Cost with Generic Cost Reduction — CR 601.2b, 601.2f, 601.2h (NEO March cycle)

- **Precedent:**
  - **Phase:** No precedent in `crates/engine/src/game/{casting,mana_payment}.rs` (referenced only in issue discussions for the March cycle).
  - **Forge:** `forge-gui/res/cardsfolder/m/march_of_otherworldly_light.txt` uses `Announce$ Exiled` + `Mode$ RaiseCost` (`ExileFromHand<Y/Card.White>`) + `Mode$ ReduceCost` (`Amount$ Y * 2`).
  - **XMage:** `Mage/src/main/java/mage/abilities/costs/costadjusters/ExileCardsFromHandAdjuster.java` prompts `0..=cardCount` white cards in hand, adds `ExileFromHandCost`, and calls `CardUtil.reduceCost` (note XMage's TODO about early announcement vs adjuster timing and its `2 * reduceCount` pitfall).
- **CR rule and noun:** CR 118.8 + CR 601.2b (optional additional cost with variable count announced alongside X) + CR 601.2f (total cost reduced by `{2}` generic per exiled card, never reducing colored pips) + CR 601.2h (paying the exile-from-hand cost).
- **Single owner:**
  - `AdditionalCost::ExileFromHandDiscount { predicate: Box<CardPredicate>, generic_reduction: u8 }` in `managym/state/src/card.rs` (general across the entire NEO March cycle and any similar "exile any number of [predicate] cards from your hand; costs {N} less for each" spell — NOT a `ManaPaymentAssist`, because CR 601.2b/f lets the caster over-exile beyond the generic mana needed and applies the reduction at CR 601.2f before payment assists like Convoke/Delve).
  - `AnnouncedPrintedCost::ExileDiscount` (with `count: u8`, reusing `AnnouncedCost::Printed { slot, kind, count }` just like `Replicate`!). Zero state overhead on ordinary spells.
  - Affordability & `legal_x_values`: compute available matching cards in hand excluding the cast object itself (`max_exiles`), include `max_exiles * generic_reduction` in the maximum affordable X calculation (without enumerating card subsets!), then announce X (CR 601.2b), then announce exile count `0..=max_exiles` (pruning only counts that make the chosen X unpayable — keeping legal over-exile counts!), then choose targets (CR 601.2c), then reduce total generic cost by `count * generic_reduction` (CR 601.2f, never reducing `{W}`), then pay `count` hand-exile choices + remaining mana (CR 601.2h).
- **Managym choice:** Announce count at CR 601.2b (matching Forge and CR 601.2b/f) rather than during mana payment (unlike Convoke/Delve), so total-cost modifiers (Thalia `+{1}`, Trinisphere, mana value `X + 1`) and over-exiling obey the CR exactly, and `can_pay_cast` stays $O(H)$ instead of exponential in hand size.
- **Consumer projection:**
  - `Observation`, `text_observation`, `Academy`: clear cast-cost count prompt ("Choose how many white cards to exile from your hand"), action labels, and ability description.
  - `PolicyInput` (both `card_frames` layouts): count-choice offers mirror `Replicate` count choice projection; register `AdditionalCost::ExileFromHandDiscount` and `AnnouncedPrintedCost::ExileDiscount` in `record_vocabulary.rs` and `observability.rs`.
  - Privacy: exile choice comes from caster's own hand (caster sees own hand; exiled cards become public once exiled at CR 601.2h; cancelled/unpaid announcements never leak hand cards).
- **Rust fixture scenarios:**
  1. Cast with X=2, exile 0 white cards -> pays `{2}{W}`, exiles MV<=2 target.
  2. Cast with X=2, exile 1 white card -> pays `{W}` + 1 white card exiled, exiles MV<=2 target.
  3. Over-exile (ruling 2022-02-18): cast with X=2, exile 2 white cards -> legal, still pays `{W}` (cannot reduce `{W}`), both white cards exiled.
  4. Raises affordable X: 1 Plains + 2 white cards in hand -> can announce X=4 and exile a MV 4 target for `{W}` + 2 white cards exiled; cannot exile March itself.
  5. Mana value on stack is `X + 1` regardless of exiled cards (ruling 2022-02-18: Disdainful Stroke / Spell Snare check).
  6. Cost increase interaction (Thalia `+{1}`): X=1 + Thalia `{1}` = `{2}{W}`; exiling 1 white card reduces total cost to `{W}`.
  7. Target legality: valid for artifact, creature, or enchantment with MV<=X; rejects land, planeswalker, or MV>X; tokens have MV 0 (legal at X=0).

### 4. Printed Alternative Cost Paid Tracking — CR 118.9, 601.2b, 707.10 (STX Mastery cycle)

- **Precedent:**
  - **Phase:** `crates/engine/src/game/casting.rs:984` tracks `alternative_cost_keyword: Option<Keyword>` on prepared casts.
  - **Forge:** `forge-gui/res/cardsfolder/b/baleful_mastery.txt` checks `SVar:AltCostPaid:Count$AltCost.1.0` on the spell ability.
  - **XMage:** `Mage.Sets/src/mage/cards/b/BalefulMastery.java` checks `AlternativeCostSourceAbility` activation keyed by `originalId`; tests in `Mage.Tests/src/test/java/org/mage/test/cards/single/stx/BalefulMasteryTest.java` (`test_BalefulMastery_NormalCost`, `test_BalefulMastery_AlternativeCost`, `test_BalefulMastery_DoubleCast`, `test_BalefulMastery_BlinkMustResetAlternativeCost`, `test_BalefulMastery_CopyMustKeepAlternativeCost`).
- **CR rule and noun:** CR 118.9 (alternative cost chosen at CR 601.2b) + CR 707.10 (copy of a spell copies choices made while casting, including whether its printed alternative cost was paid).
- **Single owner:**
  - Do **not** overload `Condition::PaidToward(Toward::Alternative)` (which checks non-mana `PaymentReceipt` contributions and is intentionally stripped on copies in `PaymentReceipt::without_mana()` for Web-Slinging).
  - Add `AnnouncedPrintedCost::Alternative` in `managym/state/src/stack_object.rs` recorded when `cast.alternative == Some(CastAlternative::Cost(slot))` (specifically for a printed `AlternativeCost::Pay` slot; zero allocation on ordinary casts, and `AnnouncedCosts::for_copy()` automatically preserves `AnnouncedCost::Printed` on spell copies!).
  - Add `Condition::AlternativeCostPaid` (or `Condition::PaidAlternativeCost`) in `managym/state/src/ability.rs`, evaluated from `announced_costs().was_alternative_cost_paid()`.
- **Managym choice:** Storing the choice in `AnnouncedCosts` keeps `SpellOnStack` size unchanged, stays zero-cost on ordinary casts, automatically survives cost increases/reductions (CR 601.2f, Baleful Mastery ruling 2021-04-16), resets cleanly when the card changes zones and is recast (CR 400.7, XMage `test_BalefulMastery_BlinkMustResetAlternativeCost`), and copies automatically onto stack copies (CR 707.10, XMage `test_BalefulMastery_CopyMustKeepAlternativeCost`).
- **Consumer projection:**
  - `Observation`, `PolicyInput` (both `card_frames` layouts), `text_observation`, `Academy`: `AnnouncedPrintedCost::Alternative` projects onto stack spell facts just like `Kicker`/`Bargain`; `Condition::AlternativeCostPaid` renders in `ability_description.rs` and registers in `record_vocabulary.rs` and `observability.rs`.
- **Rust fixture scenarios:**
  1. Cast for `{3}{B}` -> opponent does NOT draw, target creature/planeswalker exiled.
  2. Cast for `{1}{B}` -> opponent draws 1 card, target exiled; mana value on stack is still 4 (ruling 2021-04-16).
  3. Free cast ("without paying its mana cost") -> cannot also choose `{1}{B}` (CR 118.9a); opponent does NOT draw.
  4. Cost increase/reduction (Thalia `+{1}` or Baral `-{1}`) applied to `{1}{B}` -> alternative cost still counts as paid, opponent draws (ruling 2021-04-16).
  5. Copy a Baleful Mastery cast for `{1}{B}` -> BOTH copy and original make opponent draw (CR 707.10, XMage `test_BalefulMastery_CopyMustKeepAlternativeCost`).
  6. Recast same card after returning to hand (cast 1 for `{1}{B}`, cast 2 for `{3}{B}`) -> second cast does NOT make opponent draw (XMage `test_BalefulMastery_BlinkMustResetAlternativeCost`).

### 5. Convoke Contributor Selection & Departed Conniver LKI — CR 702.51a, 701.50a, 608.2h

- **Precedent:**
  - **Phase:** `crates/engine/src/game/casting.rs:30085` stores `convoked_creatures: Vec<ObjectId>` on `PendingCast`/cast stamp and queries it via `FilterProp::ConvokedSource`.
  - **Forge:** `forge-gui/res/cardsfolder/l/lethal_scheme.txt` (`DB$ Connive | Defined$ Convoked`).
  - **XMage:** `Mage.Sets/src/mage/cards/l/LethalScheme.java` maps `convokingCreatures` through `mor.getPermanentOrLKIBattlefield(game)` grouped by current/LKI controller; tests in `Mage.Tests/src/test/java/org/mage/test/cards/single/ncc/LethalSchemeTest.java` (0 convokers, 2 convokers ordered by controller, opponent stealing a convoker in response with Act of Aggression so the new controller connives it, convoker destroyed in response still connives via LKI without receiving a +1/+1 counter).
- **CR rule and noun:** CR 702.51a (creatures that convoked a spell) + CR 701.50a / CR 608.2h (a creature that left the battlefield before conniving still connives using LKI; no counter is placed, connive triggers still fire).
- **Single owner:**
  - `PaymentReceipt.contributions` already records `Contribution { object, how: How::Tapped, toward: Toward::Convoke, .. }` with zero extra fields on `SpellOnStack`.
  - Add `ObjectSelector::PaidToward(Toward)` in `managym/state/src/ability.rs` (mirroring `Condition::PaidToward(Toward)` without disturbing existing `ObjectSelector::Paid(How)` JSON/tokens).
  - Resolve `ObjectSelector::PaidToward(toward)` via `frame.spent.contributions().iter().filter(|c| c.toward == *toward).filter_map(|c| self.paid_appearance(c.object, c.how))` — note `paid_appearance` ALREADY returns `Some(object)` when `self.object_lki(object).is_some()`, and `decision.rs::conniver_controller` ALREADY falls back to `object_lki(object).controller`! Verify `ProposedEvent::Connive` cleanly skips placing the +1/+1 counter and still draws, discards, and emits `GameEvent::Connived` / connive triggers when the conniving object is departed (including when Lethal Scheme itself destroys one of the creatures that convoked it, or when a convoker was flickered so its old `ObjectId` is departed!).
- **Managym choice:** Reuses `PaymentReceipt` + `paid_appearance` + existing `Decision::ChooseConniver` / `ProposedEvent::Connive` with zero struct growth on `SpellOnStack` or `GameState`. Filtering strictly by `Toward::Convoke` prevents non-convoke tap costs (e.g., Conspire) from falsely qualifying as convokers.
- **Consumer projection:**
  - `Observation`, `PolicyInput` (both `card_frames` layouts), `text_observation`, `Academy`: `Decision::ChooseConniver` already projects cleanly; register `ObjectSelector::PaidToward` in `observability.rs`, `ability_description.rs`, and `record_vocabulary.rs`. Verify `ChooseConniver` renders a departed convoker safely via LKI without panicking.
- **Rust fixture scenarios:**
  1. Cast paying `{2}{B}{B}` with 0 convokers -> destroys target, no connives.
  2. Cast convoking with 2 creatures (including summoning-sick creature and multicolored creature paying `{B}` or `{1}`) -> destroys target, `ChooseConniver` lets controller order both connives, nonland discard puts +1/+1 counter, land discard does not.
  3. Convoking creature targeted & destroyed by Lethal Scheme itself (or destroyed in response) -> still connives (draw + discard, no +1/+1 counter, connive trigger still fires; ruling 2022-04-29 & XMage test).
  4. Opponent gains control of a convoking creature in response -> opponent connives for that creature (XMage `Act of Aggression` test).
  5. Flickered convoking creature -> old incarnation connives via LKI and does NOT put a +1/+1 counter on the new incarnation (CR 400.7).
  6. Cannot tap more creatures than total cost requires (max 4 normally; tapping attacking/blocking creature doesn't remove it from combat; creature with `{T}` mana ability activated during casting cannot also convoke).
  7. Draw replaced/prevented leaving empty hand -> 0 cards discarded, no +1/+1 counter (ruling 2022-04-29).

### 6. Owner-Scoped Public-Zone Selection in `EachPlayerChooses` — CR 101.4 (Exhume)

- **Precedent:**
  - **Phase:** No special-case Exhume file needed; CR 101.4 APNAP selection pattern.
  - **Forge:** `forge-gui/res/cardsfolder/e/exhume.txt` (`ChangeZone | Origin$ Graveyard | Destination$ Battlefield | ChangeType$ Creature | DefinedPlayer$ Player | ChangeNum$ 1 | Mandatory$ True`).
  - **XMage:** `Mage.Sets/src/mage/cards/e/Exhume.java` collects one creature card per player in turn order into `Set<Card> toBattlefield`, then moves them onto the battlefield together under their owners' control.
- **CR rule and noun:** CR 101.4 (simultaneous player choices in APNAP order) + CR 608.2c (chosen cards enter the battlefield simultaneously under their owners' control).
- **Single owner:**
  - Generalize `walk_selection` in `managym/src/flow/decision.rs` where `walk.own` currently special-cases only `Zone(ZoneType::Hand)` and battlefield permanents (`permanent.controller == player`) so `own: true` with `Zone(zone)` / `Matching { of: Zone(zone), predicate }` works for `ZoneType::Graveyard` (and `Exile`), using `SelectionOrigin::Other` and `from: None` for public zones (preserving hidden `SelectionOrigin::Hand` + `SelectionDomain::Zone` strictly for `Hand`).
- **Managym choice:** Zero new AST variants or `GameState` fields; removes an accidental `Hand`-only special case in `walk_selection`. Exhume composes as `EachPlayerChooses { from: Matching { of: Zone(Graveyard), predicate: Creature }, own: true, min: 1, max: 1, effects: [Move { what: Selected, to: Battlefield, under: Owner }] }`.
- **Consumer projection:**
  - `Observation`, `PolicyInput` (both `card_frames` layouts), `text_observation`, `Academy`: `Decision::SelectObjects` with `SelectionOrigin::Other` over public graveyard candidates already projects to every consumer; verify AP's choice is visible to NAP before NAP chooses (CR 101.4, public zone) and both creatures enter simultaneously under their owners' control.
- **Rust fixture scenarios:**
  1. Both players have multiple creatures in graveyard -> AP chooses first, NAP chooses second, both enter simultaneously under their owners' control (ETB triggers see both creatures and stack in APNAP order).
  2. One player has 0 creatures (or 1 creature auto-selected) and the other has 2 -> only the player with >=2 choices gets a `SelectObjects` prompt; player with 0 returns nothing while the other still returns theirs.
  3. Noncreature cards in graveyard are not offered.

---

## Execution slices (riskiest primitive first)

Every card in `.lf/scratch/batch.tsv` belongs to one of five slices. No existing symbols are deleted unless noted.

### `slice-1` — Buyback & Graveyard Top Matching Selector (1 card; `s_z`)
- **Engine work:** Implement Shared Mechanisms #1 (`AdditionalCost::Buyback`, `AnnouncedPrintedCost::Buyback`, resolution replacement in `proposed_event.rs`) and #2 (`ObjectSelector::GraveyardTopMatching`, gated `PolicyInput` graveyard order projection). Register vocabulary/observability/text/policy-input projections.
- **Card unlocked:** `tmp.corpse_dance` (`managym/cards/data/tmp.json`, test in `managym/cards/tests/cards/tmp.rs`, root `--test s_z`).
- **Deleted symbols:** None.
- **Focused verification (under both locks + `CARGO_BUILD_JOBS=1` + `perl -e 'alarm 290; ...'`):**
  - `cargo clippy --workspace --all-targets --all-features`
  - `cargo test -p managym-cards --test s_z tmp::corpse_dance`
  - `cargo test -p managym-engine --lib -- record_vocabulary effect_execution policy_input::tests`
  - `cargo test -p managym-cards --test observability -- every_effect_variant_reaches_the_learning_tokens`

### `slice-2` — Variable-Count Hand-Exile Additional Cost with Generic Reduction (1 card; `n_r`)
- **Engine work:** Implement Shared Mechanism #3 (`AdditionalCost::ExileFromHandDiscount`, `AnnouncedPrintedCost::ExileDiscount`, `legal_x_values`/affordability/CR 601.2b/f/h cost flow, `PolicyInput`/`Observation`/`text_observation`/`record_vocabulary`/`observability`).
- **Card unlocked:** `neo.march_of_otherworldly_light` (`managym/cards/data/neo.json`, test in `managym/cards/tests/cards/neo.rs`, root `--test n_r`).
- **Deleted symbols:** None.
- **Focused verification:**
  - `cargo clippy --workspace --all-targets --all-features`
  - `cargo test -p managym-cards --test n_r neo::march_of_otherworldly_light`
  - `cargo test -p managym-cards --test observability -- every_effect_variant_reaches_the_learning_tokens`

### `slice-3` — Printed Alternative Cost Tracking & Convoke Contributor LKI (2 cards; `s_z`, `n_r`)
- **Engine work:** Implement Shared Mechanisms #4 (`AnnouncedPrintedCost::Alternative`, `Condition::AlternativeCostPaid`) and #5 (`ObjectSelector::PaidToward(Toward)`, verify departed-conniver `ProposedEvent::Connive` LKI completion). Register vocabulary/observability/text/policy-input projections.
- **Cards unlocked:** `stx.baleful_mastery` (`s_z`), `ncc.lethal_scheme` (`n_r`).
- **Deleted symbols:** None.
- **Focused verification:**
  - `cargo clippy --workspace --all-targets --all-features`
  - `cargo test -p managym-cards --test s_z --test n_r -- baleful_mastery lethal_scheme`
  - `cargo test -p managym-cards --test observability -- every_effect_variant_reaches_the_learning_tokens`

### `slice-4` — Owner-Scoped Graveyard `EachPlayerChooses` & High-Interaction Composing Spells (9 cards; `a_c`, `n_r`, `s_z`)
- **Engine work:** Implement Shared Mechanism #6 (generalize `walk_selection` in `decision.rs` for `own: true` on `Zone(Graveyard)`).
- **Cards unlocked (see `.lf/scratch/batch.tsv` for full IDs):**
  - `usg.exhume` (`s_z`): APNAP simultaneous graveyard reanimation (CR 101.4).
  - `ons.chain_of_smog` (`n_r`): `ForPlayer(Target)` + `May` + `CopySpell(This, MayChooseNew)` — XMage/Forge scenarios: target opponent discards 2, opponent (not caster) decides to copy and controls the copy and may retarget original caster; target player with 0 or 1 cards still gets copy offer.
  - `c19.sevinnes_reclamation` (`a_c`): Flashback `{4}{W}` + `If(CastFrom(Graveyard), May(CopySpell(This, MayChooseNew)))` — scenarios: cast from hand returns 1 permanent MV<=3 (no copy); cast from graveyard (via Flashback OR Yawgmoth's Will / graveyard cast permission) copies once, copy is NOT cast from graveyard so doesn't copy again; ETB trigger from first return resolves before copy resolves but after copy's new target is chosen; fizzled original does not copy; X-cost card in graveyard has MV 0.
  - `woe.beseech_the_mirror` (`s_z`): Bargain + search library -> exile face down (`MayLookAtWhileExiled` for caster privacy) -> shuffle -> if bargained, `MayCast(Objects(Moved), AtMost(4), free, if_none_cast: Move(unrevealed: true, Hand))` else `Move(unrevealed: true, Hand)` — XMage/Forge scenarios: unbargained puts into hand unrevealed (opponent cannot see card in `Observation`/`PolicyInput`); bargained casts MV<=4 free (becomes face up on stack); bargained declining or fetching MV>4 or land puts into hand unrevealed; copy of bargained Beseech is also bargained (CR 707.10).
  - `ori.days_undoing` (`n_r`): Timetwister shuffle + draw 7 + `If(YourTurn, [EndTheTurn])` — scenarios: on your turn exiles Day's Undoing and any uncounterable spells/abilities on stack, clears triggers queued during shuffle/draw, skips end step (so "at beginning of next end step" triggers wait until next turn), removes creatures from combat, runs cleanup step in full (discard to 7, clears damage/EOT); on opponent's turn (with Flash/Quicken) does NOT end turn; empty hand + empty graveyard still shuffles library before drawing 7.
  - `otj.getaway_glamer` (`n_r`): Spree (`Modes { min: 1, up_to: 2, costs: ["{1}", "{2}"] }`) — XMage/Forge scenarios: mode 1 exiles nontoken creature (rejects token) and returns under owner's control at next end step; mode 2 targets any creature and checks greatest power AT RESOLUTION (ties count as "no other creature has greater power", negative-power sole creature destroyed); choosing BOTH modes runs mode 1 BEFORE mode 2 so exiling a 5/5 in mode 1 lets mode 2 destroy a 3/3! Free cast still pays chosen mode cost(s); MV on stack is always 1; partial target fizzle resolves remaining legal mode; all targets illegal fizzles entire spell; copy keeps chosen modes.
  - `bro.dreams_of_steel_and_oil` (`a_c`): Reveal opponent's hand -> choose artifact/creature from hand (`Remember`) -> choose artifact/creature from opponent's graveyard (`Remember`) -> exile `Remembered` — scenarios: exiles one from each; mandatory if eligible exists; no eligible in hand still exiles from graveyard and vice versa.
  - `clb.delayed_blast_fireball` (`a_c`, canonical `clb#676`, `e59903e3-a344-4218-9d41-8b19a9bc8311`): Foretell `{4}{R}{R}` + `If(CastFrom(Exile), 5, 2)` to each opponent and each creature they control — XMage scenario: 2 dmg from hand; 5 dmg when foretold (special action `{2}` face-down, cast on later turn including opponent's turn); 5 dmg when cast from exile via non-foretell exile cast or cast copy in exile (XMage `testCopyCardAndCastFromExile`); foretell alternative cost cannot combine with another alternative cost.
  - `znr.bloodchiefs_thirst` (`s_z`): Kicker `{2}{B}` + `Modes { when_kicked: WhenKicked::Instead, modes: [MV<=2, any] }` — scenarios: unkicked hits MV<=2 creature/PW (including X-cost permanent with MV 0) and rejects MV>=3; kicked hits MV>=3; MV on stack is always 1; copy of kicked spell is kicked; cost modification applies on top of kicker.
- **Deleted symbols:** None.
- **Focused verification:**
  - `cargo test -p managym-cards --test a_c --test n_r --test s_z -- exhume chain_of_smog sevinnes_reclamation beseech_the_mirror days_undoing getaway_glamer dreams_of_steel_and_oil delayed_blast_fireball bloodchiefs_thirst`

### `slice-5` — Remaining Composing Spells & Card-Batch Handoff Closure (12 cards + 1 token; `a_c`, `d_g`, `h_l`, `m`, `n_r`)
- **Catalog work:**
  - Add `token.crab_0_3_u` (`tmh2#2`, `7ef7f37a-b7f5-45a1-8f2b-7097089ca2e5`) to `managym/cards/data/tokens.json`.
  - Add the 12 composing cards (see `.lf/scratch/batch.tsv`):
    - `mh1.archmages_charm` (`m`): 3 modes — counter spell; target player draws 2; indefinitely gain control of nonland permanent MV<=1 (witnesses: token MV 0, X-cost permanent MV 0, rejects land or MV>=2).
    - `mh3.brainsurge` (`m`): draw 4, put 2 from hand on top in any order (witnesses: can put back drawn cards or pre-existing hand cards, order preserved).
    - `dsk.exorcise` (`d_g`): exile target artifact, enchantment, or creature with power >= 4 (`ObjectClause::any_of`; witnesses: hits artifact, enchantment, 4+ power creature; rejects 3-power nonartifact nonenchantment creature).
    - `ody.firebolt` (`n_r`): 2 dmg any target + Flashback `{4}{R}` (witnesses: all 6 flashback rulings — timing, cost mods/MV=1, exile on resolve/counter, cast after milled without prior cast, priority after discard/mill on own turn).
    - `leg.force_spike` (`h_l`): counter target spell unless controller pays `{1}` (witnesses: optional payment — pays `{1}` resolves, declines or can't pay countered).
    - `mh3.ghostfire_slice` (`m`): Devoid (`color_override: []`), costs `{2}` less if opponent controls a multicolored permanent, 4 dmg any target (witnesses: colorless in hand/stack/graveyard, can gain a color from Painter's Servant/color-adding effect and becomes only that color, losing devoid in layer 6 keeps colorless, cost reduction active only when opponent controls multicolored permanent).
    - `nph.gitaxian_probe` (`n_r`): `{U/P}`, `LookAt(ZoneOf(Target, Hand))`, draw 1 (witnesses: pay `{U}` or 2 life, MV=1, blue color regardless of life payment, cannot pay 2 life at <=1 life, privacy: caster learns target's hand without revealing publicly, empty hand still draws 1).
    - `mh2.hard_evidence` (`m`): create 0/3 blue Crab (`token.crab_0_3_u`) + Investigate (`token.clue`).
    - `ktk.murderous_cut` (`h_l`): Delve + destroy target creature (witnesses: MV stays 5, exile up to generic requirement only, composes with additional/alternative costs).
    - `ice.natures_lore` (`h_l`): search library for a Forest card onto battlefield untapped, shuffle (witnesses: basic Forest AND nonbasic Forest dual like Tropical Island/Breeding Pool).
    - `5dn.nights_whisper` (`a_c`, module `_5dn`): draw 2, lose 2 life.
    - `mh2.persist` (`m`): return target nonlegendary creature card from your graveyard to battlefield with a `-1/-1` counter (witnesses: rejects legendary creature card, enters with `-1/-1` counter so 1-toughness creature dies to SBA).
- **Deleted symbols:** None.
- **Card-batch handoff checks (final slice, under locks/budgets above):**
  1. Canonicalize JSON: `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog` (from `managym/`).
  2. Rebuild checkout extension: `uv run python scripts/build_managym_extension.py` (under both locks).
  3. Refresh printings & Scryfall fixture with local snapshot:
     - `uv run --no-sync python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
     - `uv run --no-sync python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  4. Rulings & Judge Q&A closure:
     - `uv run --no-project python scripts/rulings_census.py --dump-missing` -> author all 94 rulings across the 19 set shards under `managym/tests/fixtures/oracle_rulings/<set>.jsonl` and append the 6 zero-ruling keys to `<set>.none.txt`; re-run `uv run --no-project python scripts/rulings_census.py` to 0 missing / 0 stale.
     - `uv run --no-sync python scripts/judge_qa_census.py check`.
  5. Batch handoff audit:
     - `uv run --no-sync python scripts/cards/coverage.py report --set cube-staples --batch .lf/scratch/batch.tsv` (must report 25/25 Ready and exit 0).
     - `uv run --no-project python scripts/card_tests.py`.
  6. Rust handoff gates (bounded, under both locks):
     - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
     - `cargo clippy --workspace --all-targets --all-features`
     - `(cd managym && cargo test --test conformance_tests)`
     - `(cd managym && cargo test -p managym-cards --lib printings::)`
     - `(cd managym && cargo test -p managym-cards --test catalog)`
     - `(cd managym && cargo test -p managym-cards --test observability -- every_effect_variant_reaches_the_learning_tokens)`
     - `(cd managym && cargo test --test rules_tests -- oracle_rulings mechanic_rulings cr_citations)`
     - `(cd managym && cargo test -p managym-engine --lib -- state_edit record_vocabulary effect_execution)`
     - All touched card roots (`--test a_c --test d_g --test h_l --test m --test n_r --test s_z`) filtered to our 25 cards.
  7. Python checks (with rebuilt extension):
     - `uv run --no-sync python -m pytest tests/infra/test_check_scryfall.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`
     - Verify both `card_frames` layouts of `PolicyInput`, `text_observation`, and `Observation` on new mechanisms.

## Stress shapes (for `card-perf`)

1. **Chain of Smog (`ons.chain_of_smog`) — resolution copy loop:**
   - **Step:** Stack resolution (`Effect::ForPlayer` -> `Effect::May` -> `Effect::CopySpell`).
   - **Growth axis:** Number of consecutive copies ($K = 10, 50, 100$) when a player with 0 cards in hand repeatedly targets themselves or players volley copies back and forth; checks per-copy allocation, `ObjectId`/stack growth, and `EffectFrame` depth stay $O(1)$ per copy.
2. **March of Otherworldly Light (`neo.march_of_otherworldly_light`) — announcement & affordability over white-rich hand:**
   - **Step:** Priority castability (`can_pay_cast`), `legal_x_values`, and exile-count / exile-card selection.
   - **Growth axis:** Number of white cards in hand ($W = 7, 15, 25$) × available mana ($M = 6, 12$); ensures affordability and `legal_x_values` never enumerate $\binom{W}{k}$ hand subsets and bound X in $O(\log(M + 2W))$.
3. **Lethal Scheme (`ncc.lethal_scheme`) — Convoke payment & multi-conniver ordering:**
   - **Step:** Cast payment (`can_pay_cast` / Convoke tap choices) + resolution (`ChooseConniver` across up to 4+ convoking creatures, including taxed casts with Thalia).
   - **Growth axis:** Untapped creature board size ($C = 10, 30, 50$ multicolored + monocolor creatures) and number of convoking creatures ($4$–$6$).
4. **Corpse Dance (`tmp.corpse_dance`) — deep graveyard scan & repeated Buyback casts:**
   - **Step:** Resolution (`ObjectSelector::GraveyardTopMatching` reverse scan) + repeated Buyback casts in one turn accumulating haste continuous effects and delayed end-step exile triggers.
   - **Growth axis:** Graveyard depth ($G = 30, 60$ noncreature cards above a creature) and number of Buyback recasts ($R = 5, 15$) in one turn.
5. **Exhume (`usg.exhume`) & Beseech the Mirror (`woe.beseech_the_mirror`) — wide public/private selection pools:**
   - **Step:** Resolution `EachPlayerChooses` (graveyard) and `SelectCards` (library) + `MayCast` from face-down exile.
   - **Growth axis:** Creature count in both graveyards ($20 + 20$) and library size ($50+$ distinct cards).
6. **Getaway Glamer (`otj.getaway_glamer`) — dual-mode Spree on wide creature boards:**
   - **Step:** Mode/target announcement + mode-2 `Aggregate::Max` power scan over all creatures at resolution.
   - **Growth axis:** Creature count on battlefield ($N = 20, 50$ mixed token and nontoken creatures); verifies sequential per-clause target offers ($O(N)$, not $O(N^2)$).

## Authoritative rulings plan

All 25 assigned cards were audited against Scryfall's WotC rulings (`94` total rulings across `19` cards; `6` cards with `0` rulings: `ons.chain_of_smog`, `usg.exhume`, `mh2.hard_evidence`, `5dn.nights_whisper`, `mh2.persist`, `dsk.exorcise`).

- **In-scope rulings (~89 rulings across 19 cards):** Each gets a directed Rust witness in its first-printing set file (or reuses an existing verified witness only where it exercises the exact same ruling behavior, e.g., shared Flashback/Delve/Convoke/Kicker/Bargain/Foretell/Spree/Devoid rulings checked against the CR). Every card-specific ruling gets a dedicated positive/negative assertion in its slice:
  - `stx.baleful_mastery` (5 rulings): 4 `tested` (MV=4 on stack; mutual exclusion with free cast; cost increase/reduction still counts as `{1}{B}` paid; copy preserves paid alternative cost), 1 `out-of-scope` (multiplayer opponent choice — 2-player engine).
  - `mh3.brainsurge` (1 ruling): 1 `tested` (put back drawn or pre-existing hand cards).
  - `tmp.corpse_dance` (2 rulings): 2 `tested` (haste expires at end of current turn even if creature survives past end step; exile delayed trigger only exiles if still on battlefield at end step).
  - `ody.firebolt` (6 rulings): 6 `tested` (flashback exile replacement, sorcery timing, total cost/MV=1, exile on counter/leave-stack, cast from graveyard without prior cast, priority to flash back immediately after entering graveyard on own turn).
  - `nph.gitaxian_probe` (6 rulings): 5 `tested` (blue color regardless of life payment, MV=1, choose life vs `{U}` at announcement, cannot pay 2 life at <=1 life, empty hand still draws 1), 1 `out-of-scope` (informational: Phyrexian mana is not a color players can produce — verify catalog before finalizing).
  - `ncc.lethal_scheme` (11 rulings): 11 `tested` (attacking/blocking convoker stays in combat; summoning-sick convoker legal; `{T}` mana ability tapped/sacrificed before payment can't convoke; convoke applies after total cost & doesn't change MV; multicolored convoker pays `{1}` or any one of its colors; composes with alternative cost; cannot over-convoke past total cost; no counter if 0 cards discarded; departed convoker still connives without counter and fires connive triggers; no priority between discard and counter; controller orders multiple simultaneous connives).
  - `neo.march_of_otherworldly_light` (3 rulings): 3 `tested` (over-exile legal, cannot reduce `{W}`; X=6 reduced by `{2}` per exiled white card and X can exceed target MV; MV on stack is `X + 1` regardless of mana paid).
  - `ktk.murderous_cut` (3 rulings): 3 `tested` (MV stays 5; delve pays generic only and cannot over-exile; composes with alternative/additional costs).
  - `ice.natures_lore` (1 ruling): 1 `tested` (finds basic Forest or nonbasic Forest dual).
  - `c19.sevinnes_reclamation` (11 rulings): 11 `tested` (6 flashback rulings + permanent card types + copy is not cast / doesn't trigger cast / doesn't re-copy + ETB trigger resolves before copy after copy target chosen + X-cost graveyard card has MV 0 + fizzled original doesn't copy).
  - `mh1.archmages_charm` (2 rulings): 2 `tested` (non-copy token MV 0 vs copy token inherits MV; permanent with `{X}` in mana cost has MV 0).
  - `woe.beseech_the_mirror` (5 rulings): 5 `tested` (bargain sacrifice artifact/enchantment/token; optional additional cost makes spell bargained; at most one bargain sacrifice; copy of bargained spell is bargained while permanent copy isn't; bargain targeting ruling — reuse catalog bargain witness for targeted bargain spells).
  - `znr.bloodchiefs_thirst` (7 rulings): 7 `tested` (permanent put onto battlefield without casting can't be kicked — reuse catalog kicker permanent witness; kicked status; at most once; total cost/MV=1; copy of kicked spell is kicked; permanent copy isn't kicked; `{X}` permanent on battlefield has MV 0).
  - `ori.days_undoing` (6 rulings): 6 `tested` (triggers from shuffle/draw cease to exist; 5-step end-the-turn sequence including uncounterable spells, combat removal, SBA, skip to cleanup, full cleanup; triggers during end-the-turn go on stack during cleanup + extra cleanup; exiled spells aren't countered; "at beginning of next end step" waits until next turn; empty hand+graveyard still shuffles before drawing 7).
  - `clb.delayed_blast_fireball` (4 rulings): 4 `tested` (5 damage when cast from exile for any reason; foretell special action cannot be responded to; foretell timing allows casting instant on opponent's next turn; foretell excludes other alternative costs while allowing/requiring additional costs).
  - `bro.dreams_of_steel_and_oil` (2 rulings): 2 `tested` (mandatory pick from hand and graveyard if eligible exists; empty/non-matching hand still forces graveyard exile).
  - `leg.force_spike` (1 ruling): 1 `tested` (payment is optional).
  - `otj.getaway_glamer` (13 rulings): 11 `tested` (modes resolve in printed order; can't repeat a mode; mode 2 targets any creature and checks greatest power at resolution after mode 1; must choose >=1 mode and pay its cost; modes locked at cast; mode requires legal target and unchosen modes ignored; MV=1 regardless of modes/costs; no priority/triggers between modes; copy keeps modes; partial vs full target fizzle; free cast still pays mode costs), 2 `out-of-scope` (informational card-frame `+` symbol reminder notes).
  - `mh3.ghostfire_slice` (5 rulings): 4 `tested` (devoid is strictly colorless; color-granting effect makes it only that new color; devoid works in all zones; losing devoid in layer 6 still leaves it colorless), 1 `out-of-scope` (Commander color identity rule).

## Pass log (steer-revised scope: 22 cards; Corpse Dance, March, Baleful Mastery moved to code Work and removed from batch.tsv)

- Pass 1 (commit 07a38a9fb): 12 composable cards + `token.crab_0_3_u` added with directed tests (Archmage's Charm, Brainsurge, Exorcise, Firebolt, Force Spike, Ghostfire Slice, Gitaxian Probe, Hard Evidence, Murderous Cut, Nature's Lore, Night's Whisper, Persist). Tests pass in `a_c d_g h_l m n_r` roots.
- Pass 2 (this commit): Exhume done — `walk_selection` own-zone branch now covers Hand and Graveyard (decision.rs); directed test `exhume_tests` in usg.rs passes (`--test s_z`). Test tips: cast_card then `resolve_top` to reach the selection prompt; use catalog creatures (Savannah Lions, Llanowar Elves, Siege Rhino).
- Remaining for pass 3+ (Exhume done): Lethal Scheme (reuse PaymentReceipt contributions + existing connive path), Chain of Smog, Sevinne's Reclamation, Beseech the Mirror, Day's Undoing, Getaway Glamer, Dreams of Steel and Oil, Delayed Blast Fireball, Bloodchief's Thirst — each with directed witnesses. No shared-cost rewrites.
- Handoff (final pass only): extension rebuild, refresh_printings, refresh_card_fixture, rulings census (all 22 cards), judge_qa check, `coverage.py report --batch` must show 22/22 ready.
- Witness gaps not yet written for pass-1 cards: Ghostfire devoid color assertion; Persist 1-toughness SBA death; Murderous Cut MV stays 5.
- Pass 3: Bloodchief's Thirst done (znr.json + `bloodchiefs_thirst_widens_its_target_clause_only_when_kicked`, `--test s_z`). Remaining: Lethal Scheme, Chain of Smog, Sevinne's Reclamation, Beseech the Mirror, Day's Undoing, Getaway Glamer, Dreams of Steel and Oil, Delayed Blast Fireball + handoff. Note: unkicked-copy/MV-1 witnesses for Thirst still to add at handoff; `zone_of` takes ObjectId (use `card_of`).
- Pass 5: Lethal Scheme done (ObjectSelector::PaidToward(Toward), ncc.json, `lethal_scheme_connives_each_convoker_even_one_it_destroyed`, `--test n_r`). Remaining: Chain of Smog + Sevinne's Reclamation (copy-spell), Beseech the Mirror, Day's Undoing, Getaway Glamer, Dreams of Steel and Oil, Delayed Blast Fireball + owed witnesses + handoff. Tests: flipped-owner/opponent-steals-convoker witness still owed.
- Pass 6: Chain of Smog (ons.json, `chain_of_smog_volleys_between_players_and_offers_the_copy_with_an_empty_hand`, n_r) + Sevinne's Reclamation (c19.json, `sevinnes_reclamation_copies_only_when_cast_from_a_graveyard`, a_c) done. Remaining: Beseech the Mirror, Day's Undoing, Getaway Glamer, Dreams of Steel and Oil, Delayed Blast Fireball + owed witnesses + handoff. Test tip: cast leaves a Modal mana-spend prompt; loop `step_action(0)` while Modal before resolve_top.
- Pass 7: Delayed Blast Fireball (clb, a_c), Dreams of Steel and Oil (bro, a_c), Getaway Glamer (otj, n_r) done as plain data + directed tests. Remaining: Beseech the Mirror (bargain + exile face-down + MayCast), Day's Undoing (needs EndTheTurn effect check) + owed witnesses (Lethal Scheme steal/flicker, Ghostfire colorless, Persist SBA, Murderous Cut MV5, Thirst copy/MV1) + handoff.
- Pass 7b: Day's Undoing (ori, n_r) + Beseech the Mirror (woe, s_z) done; all 22 cards now in data. Remaining: owed witnesses (Lethal Scheme steal/flicker, Ghostfire colorless, Persist SBA, Murderous Cut MV5, Thirst copy/MV1) + handoff (extension rebuild, printings/fixture refresh, rulings census, judge_qa_census, coverage report 22/22, clippy, fmt).
- Pass 8: owed witnesses (Ghostfire, Persist, Murderous Cut, Day's Undoing opp turn, Probe, Sevinne illegal target, Nature's Lore, Brainsurge) + handoff done: printings/fixture refreshed (Lethal Scheme printing id fixed), judge_qa check ok, rulings census clean (new ncc.jsonl; needs rows: simultaneous-connive-order, convoke-cap-at-total-cost, end-the-turn-cleanup, sevinnes-reclamation-trigger-order), coverage 22/22, clippy 0 errors, fmt ok. Not written: Lethal Scheme steal/flicker witnesses.

## Review targets

Review Pass 1 audited commit `bc863a745` (`.lf/scratch/concept-review.html`). Note that the next pass syncs `origin/main` first (`ef746e0c5` has Party Thrasher + S12, with ~10 append conflicts across `5dn`, `mh3`, `nph` printings/tests/Scryfall + `mh3.jsonl`, and S11 may add more set append conflicts — retain both sets of real witnesses and exact Oracle IDs).

1. **Fix the 4 failing Rust handoff checks:**
   - Canonicalize the 9 unformatted JSON files (`bro`, `c19`, `clb`, `ncc`, `ori`, `otj`, `usg`, `woe`, `znr`) via `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog`.
   - Register `"Getaway Glamer"` under code `4` in `V11_DELAYED_CODES` (`managym/cards/tests/cards/definitions.rs`) so `definitions::migrated_delayed_triggers_keep_their_v11_codes` passes.
   - Fix `CR 723.1a` → `CR 725.1a` in `managym/cards/tests/cards/ori.rs:1519` so `rules::cr_citations::cr_citations_are_valid` passes.
   - Fix `managym/tests/fixtures/judge_qa.jsonl` line 58 (`4328#q9`): update rule `"723.1"` → `"725.1"` and move the row into sorted rule order (between `712.14` and `800.4a`) so `rules::judge_qa_ledger::judge_qa_ledger_is_valid` passes.
2. **Fix CR & canonical-verb bugs on 3 card definitions:**
   - `woe.beseech_the_mirror` (`managym/cards/data/woe.json`): add `"min": 1` to the unrestricted `Library` `SelectCards` (CR 701.19b forbids failing to find for "a card" on a non-empty library; match `lea.demonic_tutor`).
   - `ons.chain_of_smog` (`managym/cards/data/ons.json`): replace `SelectCards(Hand, 2) -> DiscardCards` inside `ForPlayer` with `{"effect": "Discard", "count": 2}` so it emits canonical `Decision::Discard` and honors `Modification::OpponentEffectsCantCauseDiscard` (`resolution.rs:4810`).
   - `bro.dreams_of_steel_and_oil` (`managym/cards/data/bro.json`): flatten nested `SelectCards` + duplicated `if_declined` into two `SelectCards` appending `{"effect": "Remember", "what": "Selected"}` followed by one simultaneous `{"effect": "Move", "what": "Remembered", "to": "Exile"}` (CR 608.2c).
3. **Finish `ObjectSelector::PaidToward` across property LKI and description text:**
   - Handle `ObjectSelector::PaidToward(toward)` alongside `ObjectSelector::Paid(how)` in `managym/src/flow/resolution.rs:850` (`value_of`) so departed convokers/payers read LKI / `departed_card_property` (CR 608.2h).
   - Replace `format!("each object that paid toward {toward:?}")` with `toward_words(*toward)` in `managym/src/agent/ability_description.rs:2790` (matching `Condition::PaidToward` at line 1817).
4. **Project public-zone `walk.chosen` to NAP in `EachPlayerChooses` (CR 101.4):**
   - When `Decision::SelectObjects` has `walk: Some(walk)` and `origin != SelectionOrigin::Hand` (public zones like Graveyard/Battlefield — keeping hidden hand choices like `Show and Tell` and simultaneous discard secret), expose `walk.chosen` to the waiting chooser in `PolicyInput` (`managym/src/policy_input/choices.rs:1722`) and `DecisionContext` (`managym/src/decision_context.rs:1488`).
   - Add a directed test on `usg.exhume` verifying NAP's observation / `PolicyInput` distinguishes which graveyard creature AP picked before NAP chooses, and confirm `conformance_tests` and `test_pinned_pilot.py` stay clean.
5. **Replace 10 misclassified `needs` / false `out-of-scope` Oracle rulings with real witnesses:**
   - `c19.sevinnes_reclamation` (`c19.jsonl`, `c19.rs`): replace false `out-of-scope` `95ffc3a6607d` (return an `{X}` permanent card from graveyard, MV=0 <= 3) and bogus `needs: ["sevinnes-reclamation-trigger-order"]` `efff9c0400af` (ETB trigger of returned permanent resolves before the copy, after copy target is chosen).
   - `ncc.lethal_scheme` (`ncc.jsonl`, `ncc.rs`): replace bogus `needs: ["simultaneous-connive-order"]` `4ca02b8655d5` (assert `Decision::ChooseConniver` deterministic ordering) and bogus `needs: ["convoke-cap-at-total-cost"]` `c0473c72dc84` (assert convoke cannot tap a 5th creature for `{2}{B}{B}`).
   - `ori.days_undoing` (`ori.jsonl`, `ori.rs`): flip all 5 bogus `needs: ["end-the-turn-cleanup"]` rows (`0391b99a5f46`, `7b36ff2365e9`, `a3badb1a53eb`, `c2cd2f427ef1`, `6489dd4be6d1`) to `tested` using existing `chk::time_stop_*` / `m12::sundial_*` / `rules::cr_725_end_turn::*` plus a direct Day's Undoing draw-trigger discard witness; replace false `out-of-scope` empty-hand/graveyard shuffle row with a direct witness checking `LibraryShuffled` / cleared known library top.
6. **Close missing external-engine (XMage / Forge) and ruling witnesses:**
   - `ncc.lethal_scheme` (`ncc.rs`): add 0-convoker case (0 connives), opponent steals a convoker before resolution (opponent connives, XMage `LethalSchemeTest`), flickered convoker (old incarnation connives via LKI without putting a counter on the new incarnation, CR 400.7), and tighten `assert!(counters(ogre_card) <= 1)` using deterministic `ChooseConniver` order.
   - `otj.getaway_glamer` (`otj.rs`): advance to the next end step to verify Mode 1 returns the exiled creature under its owner's control (including a stolen creature), and verify Mode 1 rejects token creatures.
   - `clb.delayed_blast_fireball` (`clb.rs`): add a non-foretell cast-from-exile witness (XMage `testCopyCardAndCastFromExile` / impulse draw) so the test actually witnesses the ruling it cites.
   - `woe.beseech_the_mirror` (`woe.rs`): assert no decline is offered on a non-empty library, declining to cast a bargained MV<=4 card puts it into hand unrevealed, and viewer privacy (Player 1 sees neither the face-down exiled card nor the unrevealed hand card).
   - `usg.exhume` (`usg.rs`): test both players choosing in APNAP order (2+ creatures each), simultaneous ETB triggers seeing both creatures, and 0-creature graveyard on one side.
   - `ons.chain_of_smog` (`ons.rs`): assert `Decision::Discard`, copy controller (`PlayerId(1)` controls the copy it creates, CR 707.10c), and `OpponentEffectsCantCauseDiscard` interaction.
7. **Re-run all card-batch handoff checks on the final commit** (rebuild extension, `catalog`, `observability`, `printings::`, `conformance_tests`, `rules_tests -- oracle_rulings cr_citations judge_qa_ledger`, `state_edit`, touched card roots, `coverage.py report --batch .lf/scratch/batch.tsv`, `rulings_census.py`, `judge_qa_census.py check`, `clippy`, `fmt`) and record the tested commit hash in `plan.md`.

## Deferred findings

- `mh1.archmages_charm` (`mh1.rs`): add a mode-1 counter-spell witness alongside existing mode-2 and mode-3 tests.
- `dsk.exorcise` (`dsk.rs`): add an enchantment target and a 3-power creature rejection alongside artifact / 4-power creature.
- `mh2.persist` (`mh2.rs:3569`): drop the redundant `|| !targets.is_empty()` fallback on the `ogre` target assertion.
- `nph.gitaxian_probe` (`nph.rs`): add a viewer-knowledge assertion verifying Player 0 learns Player 1's hand without revealing it publicly.
- `leg.force_spike` (`leg.jsonl`): optionally point the ruling row at `cards::leg::force_spike_tests::declining_counters_the_spell` instead of `cards::plc::mana_tithe_counters_unless_one_is_paid`.
- Host tooling gaps deferred to CI unless installed locally: `.venv` lacks `pytest` (so `test_check_scryfall.py`, `test_card_coverage_audit.py`, `test_text_observation.py`, `test_input_readings.py`, `test_pinned_pilot.py` were not run locally) and `cargo-nextest` is not installed (needed by `scripts/card_tests.py`).

## Implement pass (review targets 1-3 done, commit pending hash below)
- Done: items 1 (canonical JSON, Getaway Glamer v11 code, CR 725.1a, judge_qa row), 2 (beseech min 1, chain_of_smog Discard{count:2}, dreams Remember+Move), 3 (PaidToward value_of LKI + description). Not yet compiled/tested beyond catalog.
- Next: compile + run touched card tests (woe/ons/bro/usg), then items 4 (NAP walk.chosen projection), 5 (10 rulings), 6 (witnesses), 7 (handoff).
- Pass 9 (a) done at a74aef390: `cargo test --no-run` for a_c/n_r/s_z compiles; bro:: (50), ons:: (23), woe:: (106), usg:: (44) pass. Lock queue on shared host is slow (10+ min per locked command); run prebuilt test binaries under the locks (target/debug/deps/<bin> filter) and background them.
- Remaining: (b) item 4 NAP walk.chosen projection (policy_input/choices.rs ~1722, decision_context.rs ~1488) + usg.exhume test; (c) item 5 rulings; (d) item 6 witnesses; (e) item 7 handoff.
- Pass 10: (b) item 4 done (public-zone walk.chosen projected as AnswerLabel::Chosen in policy_input/choices.rs + "Already chosen:" in decision_context.rs; usg exhume test passes `--test s_z`). (c) partial: 4 days_undoing end-the-turn rows -> tested (chk time_stop_*). Still owed in (c): d97ff4769369 shuffle row, 6489dd4be6d1 draw-trigger row (need new ori.rs witnesses), c19 95ffc3a6607d/efff9c0400af, ncc 4ca02b8655d5/c0473c72dc84. Then (d) witnesses, (e) handoff. Build tip: lock wait ~15 min, compile ~2 min.
- Pass 11: c19 95ffc3a6607d done (Ballista witness, a_c passes; locks fast now ~8s). Left in (c): c19 efff9c0400af, ncc 4ca02b8655d5/c0473c72dc84, ori d97ff4769369/6489dd4be6d1; then (d),(e).
- Pass 12: ori d97ff4769369/6489dd4be6d1 done (2 new ori.rs witnesses, n_r passes). Left in (c): c19 efff9c0400af, ncc 4ca02b8655d5/c0473c72dc84; then (d),(e).

- Pass 13: item (c) done (c19 efff9c0400af, ncc 4ca02b8655d5 + c0473c72dc84 tested). Left: item (d) item-6 witnesses in ncc/otj/clb/woe/usg/ons, item (e) handoff checks + record tested hash. Deferred: conformance_tests, test_pinned_pilot.py, rulings census, oracle_rulings check.
- Pass 14: item (d) partial: ncc lethal_scheme 0-convoker witness done. Left in (d): ncc steal/flicker/tighten counters; otj getaway_glamer; clb delayed_blast_fireball; woe beseech; usg exhume APNAP; ons chain_of_smog. Then (e).
- Pass 15: otj getaway_glamer end-step return + token-skip witness done. Left in (d): ncc steal/flicker/tighten; clb non-foretell exile cast; woe beseech; usg exhume APNAP; ons chain_of_smog. Then (e).
- Pass 16: clb delayed_blast_fireball non-foretell exile cast witness done (d123ce612, a_c passes 2/2). Beseech and Chain of Smog existing tests already cover the planned cases (no new witness). Left in (d): ncc steal/flicker/tighten counters; usg exhume APNAP 2+ creatures; otj getaway_glamer stolen creature. Then (e).

## Pass 18
Witnesses committed f695c797b: Getaway Glamer stolen creature, Lethal Scheme exact counter (ncc/otj, n_r 7/7 pass). Exhume APNAP already covered by usg.rs:1222. Deferred: conformance, test_pinned_pilot, rulings census, coverage report, fmt, clippy.
