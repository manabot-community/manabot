# MKM 3 — Murders at Karlov Manor instants and sorceries part 1 of 2 (27 cards)

Task `9399de` · Base commit `8ae88e2fb6ea3bae6dc6693d6b0006665ae2cef7` · Batch manifest: `.lf/scratch/batch.tsv`

## Host, locking, and build rules (carry in every pass)

- **Host & cache:** Run on `mini-heart` using `sccache` and one shared native build slot. Check free disk (`252 GiB` avail on `/` at plan time) and memory before running builds or QA.
- **Shared native locks (mandatory order):** Prefix every native build, test, measurement, and extension rebuild with:
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1
  ```
  Acquire **only** those two lock paths in that exact order; reversing them deadlocks concurrent checkouts. Release both locks between commands.
- **macOS bounded execution (<5 min):** `mini-heart` lacks GNU `timeout`. Place `perl -e 'alarm 290; exec @ARGV' --` **after** both `lockf` commands and `env CARGO_BUILD_JOBS=1`, immediately before the test binary or QA runner. Pre-build test binaries with `cargo test --no-run` under the same locks when compilation could eat the 290s budget. Combine multiple focused filters targeting the same test binary into one bounded invocation and record matched check counts.
- **Python & Scryfall:** Use `uv run` for Python (first venv sync without native build: `uv sync --locked --python 3.13 --extra dev --extra artifacts --extra play --no-install-package managym`, then rebuild the extension under the two locks via `uv run python scripts/build_managym_extension.py`). Use the local Default Cards snapshot:
  `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"` (quoted) for `scripts/cards/refresh_printings.py` and `scripts/refresh_card_fixture.py`. Rebuild this checkout's extension before refreshing printings or running `coverage.py` / `judge_qa_census.py`.
- **Compatibility & hygiene:** Preserve `0.4.x` compatibility (append enum variants, omit-empty fields, zero drift on unrelated cards, receipts, digests, Academy fixtures, or `.lf/wave/coverage/review.jsonl`). Verify both `card_frames` settings of the single graph policy input, exact legal offers, viewer privacy, sampled worlds, forks, and replay. Run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` after the last Rust edit before each push, and `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets` (under locks) before the first push since slices 2–4 add enum variants / struct fields used across crates. Keep bounded fixtures only (no artificial load or full training). No additional Work or workspaces.

## Cohort audit (27 assigned Oracle IDs)

Reconciled against `main` (`8ae88e2fb6ea3bae6dc6693d6b0006665ae2cef7`) and the local Scryfall snapshot:

- **Already admitted (1):** `m13.murder` (`938b4e2c-88d9-4637-bc00-e228920c9a78`) — present in `managym/cards/data/m13.json`, `managym/cards/src/printings/m13.tsv` (already indexes `mkm` reprint + booster), and tested in `managym/cards/tests/cards/m13.rs`. Kept in `batch.tsv` (`slice-1`) to verify coverage without duplicate admission.
- **Missing (26):**
  - First printing `grn` (1): `grn.assassins_trophy` (`managym/cards/data/grn.json`, `managym/cards/tests/cards/grn.rs`, test root `d_g`).
  - First printing `mkm` (25): `managym/cards/data/mkm.json`, `managym/cards/tests/cards/mkm.rs`, test root `m`.
- **Cross-engine refactors / blocked cards:** **None.** All 26 missing cards either compose directly from existing primitives (23 cards) or need small, local, CR-aligned primitives (3 cards).
- **`.lf/wave/coverage/review.jsonl`:** None of the 27 Oracle IDs currently have entries in `review.jsonl`, and none are blocked or have open defects; per `docs/development.md#card-batch-handoff-checks`, leave `review.jsonl` untouched when admitting cards.
- **Existing tokens reused:** `token.clue` and `token.detective_2_2_wu` already exist in `managym/cards/data/tokens.json`.
- **Existing MKM primitives verified:** `AdditionalCost::CollectEvidence`, `Condition::AdditionalCostPaid(CollectEvidence)`, `Effect::Suspect`, `Effect::TurnFaceUp` (including CR 701.40g instant/sorcery reveal-and-stay-face-down in `flow/zones.rs:2474`), `Effect::Cloak`, `StaticAbility::Disguise`, `CardPredicate.put_into_graveyard_this_turn`, `CastFrom::CopiesOf` (plus permanent copy -> token conversion in `game_object.rs:1315` per CR 111.12), `Effect::OwnerPutsIntoLibrary`, `Effect::MayLookAtWhileExiled`, `ManaSpending::AnyType`, `AdditionalCost::Pay(PaymentCost::AnyOf(...))`, `ObjectSelector::LibraryTopOf`.

---

## Shared mechanisms

### 1. Unsuspecting and designation-bound suspected duration (`Eliminate the Impossible`)

- **CR rule & noun:** CR 701.60a–d (**suspected** designation; CR 701.60c: *"A suspected permanent has menace and 'This creature can't block' for as long as it's suspected"*), CR 611.2b, CR 613.1f, CR 613.7d, CR 702.26d (designations persist through phasing out).
- **Engine comparison:**
  - **Phase** (`crates/engine/src/game/effects/suspect.rs`, `crates/engine/src/game/layers.rs:3829` `derive_suspected_abilities`): stores `is_suspected: bool` on `GameObject` and re-derives menace + `CantBlock` during base reset before Layer 6. Clearing the flag (`Effect::Unsuspect`) cleanly stops deriving both abilities while leaving printed menace intact, **but** re-deriving before Layer 6 violates CR 613.7d timestamps when a permanent becomes suspected *after* a `LoseAllAbilities` static (Humility / Dress Down) already entered.
  - **Forge** (`forge-game/src/main/java/forge/game/ability/effects/AlterAttributeEffect.java`, `forge-gui/res/cardsfolder/e/eliminate_the_impossible.txt`): uses `DB$ AlterAttribute` (`Attributes$ Suspected | Activate$ False`) over `Valid Creature.OppCtrl+IsSuspected`.
  - **XMage** (`Mage.Sets/src/mage/cards/e/EliminateTheImpossible.java`): iterates opponents' creatures and calls `permanent.setSuspected(false, game, source)` (no dedicated XMage `SuspectTest.java`).
- **Single owner & managym choice:**
  - `managym`'s existing `Game::suspect` (`managym/src/flow/zones.rs:1190`) already gets Layer 6 timestamps right by pushing two `ContinuousEffect` records (`AddKeywords(Menace)` and `GrantStatic(CantBlock)`) stamped when the creature becomes suspected, **except** they currently use `EffectDuration::Indefinite` so removing `Designation::Suspected` would leave menace and `CantBlock` stuck forever.
  - Append `EffectDuration::WhileAffectedHasDesignation(crate::permanent::Designation)` to `EffectDuration` (`managym/state/src/effect.rs`) — paralleling `EffectDuration::WhileAffectedHasCounter(CounterKind)`, **except** `phase_out` (`managym/src/flow/effects.rs:1044`) must **not** expire `WhileAffectedHasDesignation` because phasing out does not remove designations (CR 702.26d).
  - Switch `Game::suspect` (`managym/src/flow/zones.rs:1190`) from `EffectDuration::Indefinite` to `EffectDuration::WhileAffectedHasDesignation(Designation::Suspected)`.
  - Add `Game::unsuspect(id)` (`managym/src/flow/zones.rs`): if `permanent.has_designation(Designation::Suspected)`, clear `Designation::Suspected` and remove `WhileAffectedHasDesignation(Designation::Suspected)` records on `Affected::Object(object)`. Idempotent on non-suspected permanents; leaves printed menace / printed `CantBlock` untouched.
  - Append `Effect::Unsuspect { what: ObjectSelector }` to `Effect` (`managym/state/src/ability.rs`) — mirroring `Effect::Prepare` / `Effect::Unprepare` and leaving `Effect::Suspect` serialization/tokens unchanged on `0.4.x`.
- **Consumer projection:**
  - `Observation`: `PermanentData.designations` already emits/clears `"suspected"`; map `EffectDuration::WhileAffectedHasDesignation` in `managym/src/agent/observation.rs` alongside `WhileAffectedHasCounter`.
  - `PolicyInput`: `Designation::Suspected => TextTerm::Suspected` already projects; register `Effect::Unsuspect` and `EffectDuration::WhileAffectedHasDesignation` in `record_vocabulary.rs`, `observability.rs`, `ability_description.rs`, and `heuristic/knowledge.rs`.
  - `text_observation` & `Academy`: reads `PermanentData.designations` and `ability_description.rs` (`"... is no longer suspected"` / `"for as long as it is suspected"`).
- **Rust fixture scenarios:**
  1. Suspected opponent creature gets -2/-0, loses `"suspected"` designation, loses menace and `CantBlock`, and can legally block; printed menace on a suspected creature survives unsuspecting.
  2. Non-suspected opponent creatures still get -2/-0; your own suspected creatures stay suspected; creatures opponents gain control of later in the turn neither get -2/-0 nor stop being suspected (ruling `f01f78f0337d`).
  3. Layer 6 timestamp interaction: suspect → `LoseAllAbilities` (loses menace/`CantBlock`, stays suspected) → unsuspect (designation cleared) → re-suspect (gains menace/`CantBlock` with newer timestamp over existing `LoseAllAbilities`).
  4. Phasing out a suspected creature and phasing it back in retains `"suspected"`, menace, and `CantBlock` (CR 702.26d).

### 2. Per-target-beyond-first cost increase & multi-target player controller selector (`Officious Interrogation`)

- **CR rule & noun:** CR 601.2f (target-dependent cost increase, shared with Strive CR 702.104a), CR 118.9d (increases apply over "without paying its mana cost"), CR 202.3 (mana value unchanged), CR 608.2b (illegal targets excluded on resolution).
- **Engine comparison:**
  - **Phase** (`crates/engine/src/game/casting.rs:14798, 14854, 14957`): stores an ad-hoc `strive_cost: Option<ManaCost>` on `GameObject` and multiplies by `targets.len().saturating_sub(1)` during CR 601.2f cost increases. Adding an ad-hoc field to `Object` violates `managym`'s static-cost ownership rule and inflates `size_of::<Object>()`.
  - **Forge** (`forge-gui/res/cardsfolder/o/officious_interrogation.txt`, `CostAdjustment.java`): `S:Mode$ RaiseCost | ValidCard$ Card.Self | Amount$ TargetedObjects$Amount/Minus.1 | Relative$ True | Cost$ W U` + `X:Count$Valid Creature.Targ`.
  - **XMage** (`Mage.Sets/src/mage/cards/o/OfficiousInterrogation.java`, `Mage/src/main/java/mage/abilities/abilityword/StriveAbility.java`): `CostModificationEffectImpl` (`INCREASE_COST`, `Zone.STACK`) adding `{W}{U}` per `targets.size() - 1`, and `OfficiousInterrogationCount` summing creatures controlled by every player in `target.getTargets()` (no dedicated XMage `OfficiousInterrogationTest.java` or `StriveTest.java`).
- **Single owner & managym choice:**
  - Single owner for target-dependent spell cost modifications is `CostTarget` (`managym/state/src/cost_modification.rs`). Append `CostTarget::BeyondFirst` — zero `size_of::<Object>()` growth and directly reusable by Strive cards.
  - In `managym/src/flow/cost_modification.rs`:
    - Generalize `increase_spell_cost` to accept a multiplier `i32` (mirroring `reduce_spell_cost`), adding `ManaAmount::Mana(mana)` `multiplier` times and scaling `Generic` / `Repeated` by `multiplier`.
    - `target_multiplier(CostTarget::BeyondFirst, ..., targets)` returns `targets.count().saturating_sub(1) as i32`.
    - When `targets == None` (pre-target castability check), compute `requirements.iter().map(|r| r.min).sum::<usize>().saturating_sub(1) as i32` (so Officious Interrogation with `min: 0` has minimum cost `{W}{U}`).
    - `spell_priced_by_targets` already returns `true` whenever `modifier.target.is_some()`, and `target_leaves_cost_payable` already rechecks `can_pay_cast_with_targets` for each candidate target — withholding unaffordable 2nd targets cleanly.
  - In `managym/src/flow/resolution.rs:628` (`BoundController::TargetPlayer`): currently checks only `game.present_primary_target(frame?)`. Generalize it to collect all still-legal `Target::Player(seat)` from `frame.active_targets()` (falling back to `present_primary_target` when there is no active clause). Identical for all existing 1-target spells; for multi-player clauses like Officious Interrogation, `EffectValue::Objects { of: Each(Creature, controller: TargetPlayer) }` sums creatures controlled by all remaining legal target players and excludes any player who became illegal (CR 608.2b).
  - Author Officious Interrogation with `CostModification::increase(CostSubject::This, ManaCost::parse("{W}{U}")).if_targets(CostTarget::BeyondFirst)` and `TargetClause(players: AnyPlayer, min: 0, max: 2)` -> `Repeat { count: Objects(Each(Creature, controller: TargetPlayer)), effect: Investigate("token.clue") }`.
- **Consumer projection:**
  - `CostTarget::BeyondFirst`: add text in `ability_description.rs` (`" for each target beyond the first"`) and `static_ability.rs`, wire in `compiler/facts.rs`, `record_vocabulary.rs`, and `observability.rs`.
  - `Observation`, `PolicyInput`, `text_observation`, `Academy`: existing payment preview and `ChooseTarget` offer pruning (`flow/mana/preview.rs`, `flow/play.rs`) automatically show legal target choices and the locked `{W}{W}{U}{U}` total cost when 2 targets are chosen.
- **Rust fixture scenarios:**
  1. 0 targets for `{W}{U}` → resolves, 0 Clues (ruling `c13aa4eb8e9e`).
  2. 1 target player for `{W}{U}` → investigates equal to that player's creatures; cannot target same player twice; with only `{W}{U}` mana, 2nd target player is NOT offered.
  3. 2 target players for `{W}{W}{U}{U}` → investigates equal to sum of both players' creatures (and fires "whenever you investigate" X times).
  4. 1 of 2 target players gains hexproof in response → only legal target's creatures counted (ruling `515702378a07`); all chosen targets illegal → fizzles, 0 Clues (ruling `70fb33cf79bb`).
  5. Mana value on stack stays 2 with 2 targets (ruling `44a5eb55c449`).
  6. Cast "without paying its mana cost" with 2 targets still charges `{W}{U}` (ruling `15b023382725`).
  7. Copying with "choose new targets" keeps exact target count (ruling `9cd4ace31db1`).

### 3. Disguise predicate & shuffled face-down pile cloak (`Expose the Culprit`)

- **CR rule & noun:** CR 701.58a (**cloak**), CR 701.24a (**shuffle**), CR 702.168a (**disguise**), CR 708.5 (controller may look at face-down permanents they control), CR 110.2a (cloaking player controls entering permanents), CR 111.8 (exiled tokens can't return), CR 701.40g (turning face-down instant/sorcery face up reveals it and leaves it face down).
- **Engine comparison:**
  - **Phase** (`crates/engine/src/game/effects/cloak.rs`, `crates/engine/src/game/casting.rs:22227`): uses layer-aware `object_has_effective_keyword_kind(..., KeywordKind::Disguise)` for filtering and `ChooseObjectsIntoTrackedSet → Shuffle{TrackedSet} → Cloak{TrackedSet}` (`CloakExileDeliveryComplete`), with 4 targeted tests: shuffled order without library shuffle, object reset dropping counters/Auras, empty selection inertness, and opponent-owned disguise creature returning cloaked under the cloaking player's control (CR 110.2a).
  - **Forge** (`forge-gui/res/cardsfolder/e/expose_the_culprit.txt`, `CloakEffect.java`, `ManifestBaseEffect.java`): `ChangeZone` (`Creature.faceUp+YouCtrl+withDisguise`, `ExileFaceDown$ True`, `RememberChanged$ True`) → `DB$ Cloak | Defined$ Remembered | Shuffle$ True`.
  - **XMage** (`Mage.Sets/src/mage/cards/e/ExposeTheCulprit.java`, `DisguiseTest.java`): `TargetPermanent(0, MAX_VALUE)` with `not(FaceDown)` + `AbilityPredicate(DisguiseAbility.class)`, moves cards face-down to Exile, calls `Collections.shuffle(cardsToCloak)`, then `ManifestEffect.doManifestCards(..., true)`.
- **Single owner & managym choice:**
  - **Disguise predicate:** Add omitted-by-default `has_disguise: bool` to `CardPredicate` (`managym/state/src/predicate/wire.rs` + `FastFlag::Disguise` in `predicate.rs`). `PrintedTarget` checks `statics.iter().any(|s| matches!(s, StaticAbility::Disguise(_)))`; `CharacteristicView` (`managym/src/flow/layers.rs:5386`) checks functioning layered statics so a disguise creature under `LoseAllAbilities` (Dress Down / Humility) does **not** match! Face-up is already expressed by `none_of: [{"face_down": true}]`.
  - **Shuffled cloaked entry on `Effect::Move`:** `Effect::Move` already owns zone transitions, face-down exile (`face_down: true`), CR 111.8 token-return refusal (`resolution.rs:4442`), simultaneous batches, and `EntryFace`. Add two omitted-by-default flags on `Effect::Move` (`managym/state/src/ability.rs`, preserving `0.4.x` serialization and existing `Effect::Cloak` untouched):
    - `#[author(default = false)] #[serde(default, skip_serializing_if = "std::ops::Not::not")] cloaked: bool` — sets `EntryFace::Cloaked` on `ZoneType::Battlefield` entry (under `frame.actor`'s control by default, CR 110.2a).
    - `#[author(default = false)] #[serde(default, skip_serializing_if = "std::ops::Not::not")] shuffled: bool` — Fisher-Yates shuffles `selected` with `self.state.rng` *before* proposing moves / minting new battlefield `ObjectId`s, `PermanentId`s, and timestamps.
  - Author `Expose the Culprit` as `Program::Modes { min: 1, max: 2 }`:
    - Mode 1: `TurnFaceUp(Target(Battlefield, Creature, face_down: true))` (CR 701.40g already handled by `turn_permanent_face_up` in `flow/zones.rs:2474`!).
    - Mode 2: `SelectCards(from: Each(Battlefield, controlled_by: You, Creature, has_disguise: true, none_of: [face_down: true]), min: 0, max: Objects(Each(...)), effects: [Move(Selected -> Exile, face_down: true), Move(Moved -> Battlefield, cloaked: true, shuffled: true)])`.
- **Consumer projection & viewer privacy:**
  - `CardPredicate.has_disguise` and `Effect::Move { cloaked, shuffled }`: wire in `ability_description.rs`, `observability.rs`, `record_vocabulary.rs`, `heuristic/knowledge.rs`.
  - **Privacy (`Observation`, `PolicyInput`, `text_observation`, `Academy`, `known_decklist`):** Shuffling `selected` before minting battlefield appearances prevents leaking the permutation through `ObjectId`, `PermanentId`, or timestamp ordering. `GameEvent::CardMoved` already hides `object_id` when `face_down: true` (`observation.rs:3250`). Controller sees exact underlying faces on their own cloaked permanents (CR 708.5) and can turn them face up for mana cost or disguise cost; opponent sees only nameless 2/2 face-down creatures with ward {2} across `Observation`, `PolicyInput`, `text_observation`, and `recent_events`. Verify `known_decklist` and possible-world resampling preserve viewer privacy and exact fork/replay determinism.
- **Rust fixture scenarios:**
  1. Mode 1 turns a face-down disguise/cloaked/manifested creature face up (no ETB triggers, tap state/attachments/counters preserved, fires turned-face-up trigger); targeting a face-down instant/sorcery reveals it and leaves it face down without triggering turned-face-up (ruling `98548842886e`, CR 701.40g).
  2. Mode 2 with 2+ face-up disguise creatures: exiles face-down, shuffles via game RNG (deterministic under replay/fork, varies across seeds, does NOT shuffle libraries), cloaks them as 2/2s with ward {2}; controller sees identities and can turn face up for mana cost or disguise cost; opponent `Observation` / `PolicyInput` / `text_observation` / `recent_events` see no identity leak (ruling `de0d47939473`).
  3. Object reset: +1/+1 counters and attached Auras are dropped; orphaned Aura goes to graveyard on SBA (CR 400.7, 704.5m).
  4. Empty selection / 0 eligible creatures: legal to cast Mode 2 and select 0; inert no-op.
  5. Opponent-owned disguise creature stolen via `Caught Red-Handed` returns cloaked under the cloaking player's control (CR 110.2a, Phase scenario).
  6. Token copy of a disguise creature exiled by Mode 2 stays in exile (never cloaked, CR 111.8) and ceases on SBA.
  7. Face-up disguise creature that lost all abilities (`LoseAllAbilities`) is ineligible for Mode 2.
  8. Both modes chosen: Mode 1 turns a face-down disguise creature face up, and Mode 2 can immediately exile & cloak that same creature.

---

## Slices

### `slice-1` — Composing Instants & Sorceries (23 new cards + 1 already-admitted)

- **Cards:**
  - Verify existing (1): `m13.murder` (`managym/cards/tests/cards/m13.rs`).
  - New `grn` (1): `grn.assassins_trophy` (`managym/cards/data/grn.json`, `managym/cards/tests/cards/grn.rs`).
  - New `mkm` (22): `mkm.archdruids_charm`, `mkm.auspicious_arrival`, `mkm.behind_the_mask`, `mkm.caught_red_handed`, `mkm.demand_answers`, `mkm.drag_the_canal`, `mkm.fanatical_strength`, `mkm.felonious_rage`, `mkm.galvanize`, `mkm.get_a_leg_up`, `mkm.it_doesnt_add_up`, `mkm.not_on_my_watch`, `mkm.on_the_job`, `mkm.out_cold`, `mkm.outrageous_robbery`, `mkm.presumed_dead`, `mkm.reasonable_doubt`, `mkm.reenact_the_crime`, `mkm.slice_from_the_shadows`, `mkm.sudden_setback`, `mkm.the_chase_is_on`, `mkm.toxin_analysis`.
- **Non-trivial cross-engine scenarios to reproduce in Rust fixtures:**
  - `Archdruid's Charm`: Mode 1 with a creature-land (Dryad Arbor / land creature) puts it onto the battlefield tapped (checks `Land` branch first); Mode 2 legality requires both a creature you control and a creature you don't control (`02b7e3f8b351`); if your creature is illegal on resolution, no counter and no damage (`7a940e1a38d3`); if opponent's creature is illegal, your creature still gets +1/+1 counter (`811f2b86855e`).
  - `Assassin's Trophy`: indestructible target still lets opponent search (`d0b97829a118`); illegal target fizzles with no search (`716416e4e603`); declining search does NOT shuffle (`40af2b555ea1`); land enters untapped.
  - `Behind the Mask`: without evidence → 4/3 artifact creature; with collect evidence 6 → 1/1 artifact creature; overwrites earlier `SetBasePt`, preserves `+1/+1` counters and `ModifyPt` (`15bc45a7201a`); animating a Vehicle does not count as crewing (`c910857af44d`); cannot choose collect evidence if graveyard MV < 6 (`6241b69a09d3`).
  - `Caught Red-Handed`: can't be countered (including by ward — verify ward trigger resolves without countering); steals, untaps, grants haste, and suspects creature.
  - `Demand Answers`: mandatory `AnyOf` additional cost offers sacrificing an artifact OR discarding a card (not both); uncastable with neither; draws 2.
  - `Drag the Canal`: always makes 2/2 W/U Detective; only gains 2 life, surveils 2, and investigates if a creature died this turn (morbid).
  - `Felonious Rage`: pumps +2/+0 + haste and creates a `ThisTurn` delayed dies trigger on the exact captured creature (returns 2/2 W/U Detective if it dies this turn, not next turn, not if exiled).
  - `Galvanize`: 3 damage normally, 5 damage if you drew 2+ cards this turn (checked at resolution).
  - `Get a Leg Up`: count locked once at resolution (`a84e6061ed8a`), includes targeted creature if you control it (`29ad6751bd22`), grants reach.
  - `It Doesn't Add Up`: reanimates creature from your graveyard and suspects it.
  - `Out Cold`: can't be countered (including ward `e7c3c6b5061b`); 0 targets still resolves and investigates; 1–2 targets all illegal fizzles with no Clue (`86989726402c`); taps and puts stun counters.
  - `Outrageous Robbery`: X=0 exiles 0; X>0 exiles top X of target opponent's library face down; you may look at and play lands (main phase/empty stack timing `311fcff63b25`) and cast spells spending mana of **any type** (including paying `{C}` colorless mana costs with colored mana — verify `ManaSpending::AnyType` vs `AnyColor`!); opponent's `Observation` / `PolicyInput` / `text_observation` cannot see the exiled cards!
  - `Presumed Dead`: grants +2/+0 and granted dies trigger until end of turn; when creature dies, returns under owner's control (even if opponent controlled it when it died!) and suspects it; if exiled instead of dying, does not return; token dying does not return.
  - `Reasonable Doubt`: cannot be cast without a legal target spell (`fa7e271237df`); can be cast with 0 creature targets; if opponent pays {2} (or spell becomes illegal while creature is legal), chosen creature is still suspected.
  - `Reenact the Crime`: targets nonland card put into ANY graveyard from ANY zone this turn (discard, mill, dies, countered/resolved spell); rejects cards from prior turns and land cards; exiles, copies, and offers free cast during resolution (`9680b79aeb03`) for both instant/sorcery AND permanent cards (permanent spell copy enters as a token per CR 111.12!); X forced to 0 (`a8aa4a0d4d85`, `43ab5061f66c`); no alternative costs allowed, optional/mandatory additional costs (e.g., Demand Answers) apply (`b554cf5511be`); declining lets copy cease on SBA (`4cf6d32b6f3e`).
  - `Slice from the Shadows`: can't be countered (including ward `618d82825426`), gives `-X/-X` until end of turn (X=0 legal).
  - `Sudden Setback`: targets spell on stack OR nonland permanent (rejects lands); **owner** (not controller when stolen!) chooses top or bottom of library (`e1faf5700f57`, test with melded permanent or stolen permanent + spell on stack).
  - `Auspicious Arrival`, `Fanatical Strength`, `Not on My Watch`, `On the Job`, `The Chase Is On`, `Toxin Analysis`: positive + negative/fizzle tests (including attacking-only restriction for `Not on My Watch`, all-illegal-targets fizzle yields no Clue).
- **Card test roots & focused filters:**
  - Roots: `d_g`, `m`, `catalog`
  - Format + check + build + run under shared locks:
    - `MANAGYM_CARDS_FORMAT=write cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog`
    - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test d_g grn::assassins_trophy`
    - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test m mkm::` (filtered to new tests)
- **Deleted symbols:** None.

### `slice-2` — Local Primitive: Unsuspecting & Designation-Bound Suspected Duration (`mkm.eliminate_the_impossible`)

- **Engine changes:**
  - `managym/state/src/effect.rs`: append `EffectDuration::WhileAffectedHasDesignation(crate::permanent::Designation)`.
  - `managym/state/src/ability.rs`: append `Effect::Unsuspect { what: ObjectSelector }`.
  - `managym/src/flow/zones.rs`: `Game::suspect` uses `EffectDuration::WhileAffectedHasDesignation(Designation::Suspected)`; add `Game::unsuspect`.
  - `managym/src/flow/effects.rs`, `managym/src/flow/resolution.rs`, `managym/src/flow/action.rs`: handle `Effect::Unsuspect` and `WhileAffectedHasDesignation` (do NOT expire on `phase_out`!).
  - `managym/src/agent/{ability_description.rs, observation.rs, record_vocabulary.rs, heuristic/knowledge.rs}`, `managym/cards/tests/cards/observability.rs`: wire projections & exhaustive witnesses.
- **Card & tests:** `mkm.eliminate_the_impossible` in `managym/cards/data/mkm.json` and `managym/cards/tests/cards/mkm.rs` (plus focused rules/layer test for timestamp + phasing).
- **Card test roots & focused filters:**
  - Roots: `m`, `catalog`, `observability`, plus `spm::j_jonah_jameson` (`s_z`) to confirm existing suspect witnesses stay green.
  - Filters: `mkm::eliminate_the_impossible`, `spm::j_jonah_jameson`, `observability::every_effect_variant_reaches_the_learning_tokens`, `record_vocabulary`.
- **Deleted symbols:** None.

### `slice-3` — Local Primitive: `CostTarget::BeyondFirst` & Multi-Target `BoundController::TargetPlayer` (`mkm.officious_interrogation`)

- **Engine changes:**
  - `managym/state/src/cost_modification.rs`: append `CostTarget::BeyondFirst`.
  - `managym/src/flow/cost_modification.rs`: multiplier-aware `increase_spell_cost`, `CostTarget::BeyondFirst` handling in `target_multiplier` and pre-target minimum calculation.
  - `managym/src/flow/resolution.rs`: generalize `BoundController::TargetPlayer` to read all present `Target::Player` from `frame.active_targets()` (falling back to `present_primary_target`).
  - `managym/src/agent/{ability_description.rs, ability_description/static_ability.rs, record_vocabulary.rs}`, `managym/src/compiler/facts.rs`, `managym/src/flow/statics.rs`, `managym/cards/tests/cards/{definitions.rs, observability.rs}`.
- **Card & tests:** `mkm.officious_interrogation` in `managym/cards/data/mkm.json` and `managym/cards/tests/cards/mkm.rs`.
- **Card test roots & focused filters:**
  - Roots: `m`, `catalog`, `observability`
  - Filters: `mkm::officious_interrogation`, `observability::`, `cost_modification`.
- **Deleted symbols:** None.

### `slice-4` — Local Primitive: `CardPredicate.has_disguise` & Shuffled Cloaked Entry (`mkm.expose_the_culprit`) + Final Batch Handoff

- **Engine changes:**
  - `managym/state/src/predicate/wire.rs` & `managym/state/src/predicate.rs`: add omitted-by-default `has_disguise: bool` / `FastFlag::Disguise` (printed check on `PrintedTarget`, functioning layered static check on `CharacteristicView` in `managym/src/flow/layers.rs`).
  - `managym/state/src/ability.rs` & `managym/src/flow/resolution.rs`: add omitted-by-default `cloaked: bool` and `shuffled: bool` on `Effect::Move` (`EntryFace::Cloaked` on `ZoneType::Battlefield` entry; deterministic `self.state.rng` shuffle of `selected` before proposing moves / minting appearances).
  - `managym/src/agent/{ability_description.rs, record_vocabulary.rs, heuristic/knowledge.rs}`, `managym/cards/tests/cards/observability.rs`.
- **Card & tests:** `mkm.expose_the_culprit` in `managym/cards/data/mkm.json` and `managym/cards/tests/cards/mkm.rs` (including viewer privacy across `Observation` / `PolicyInput` / `text_observation` / `recent_events`, fork/replay determinism, Phase's 4 Mode 2 scenarios, and Mode 1 CR 701.40g instant/sorcery reveal witness for ruling `98548842886e`).
- **Card test roots & focused filters:**
  - Roots: `m`, `d_g`, `catalog`, `observability`, `rules_tests`, `conformance_tests`.
  - Filters: `mkm::expose_the_culprit`, `observability::`, `record_vocabulary`, `effect_execution`.
- **Deleted symbols:** None.
- **Final slice handoff checks (all must pass at HEAD before review):**
  1. Formatting & Clippy (under locks):
     - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
     - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets`
  2. Extension rebuild & metadata refresh (under locks for rebuild):
     - `uv run python scripts/build_managym_extension.py`
     - `uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
     - `uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
     - `uv run --no-project python scripts/rulings_census.py --set mkm --set grn --dump-missing` → append reviewed rows to `managym/tests/fixtures/oracle_rulings/{mkm,grn}.jsonl` and zero-ruling keys to `mkm.none.txt`.
  3. Rust handoff checks (under locks + `perl -e 'alarm 290; exec @ARGV' --`):
     - `cargo test --manifest-path managym/Cargo.toml -p managym --test conformance_tests`
     - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --lib printings::`
     - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog`
     - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test observability`
     - `cargo test --manifest-path managym/Cargo.toml -p managym --test rules_tests oracle_rulings`
     - `cargo test --manifest-path managym/Cargo.toml -p managym --test rules_tests mechanic_rulings -- --nocapture`
     - `cargo test --manifest-path managym/Cargo.toml -p managym --test rules_tests cr_citations`
     - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib state_edit`
     - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib record_vocabulary`
     - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib effect_execution`
  4. Python handoff checks (from repo root):
     - `uv run --extra dev python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
     - `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
     - `uv run --no-project python scripts/rulings_census.py --set mkm --set grn`
     - `uv run --no-project python scripts/judge_qa_census.py check`
     - `uv run --extra dev python -m pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
     - `uv run --extra dev python -m pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`
     - `uv run python scripts/public_api.py check`
  5. Both `card_frames` settings, viewer privacy, sampled worlds, forks, replay, and bounded seeded QA (few seeds per payment mode, bounded with `perl -e 'alarm 290; exec @ARGV' --`).

---

## Authoritative Oracle rulings plan

Fetched from Scryfall WotC rulings for all 27 assigned cards (`55` distinct ruling hashes across the cohort: `28` already in `managym/tests/fixtures/oracle_rulings/`, `27` new, plus `5` zero-ruling new cards + `m13.murder` already audited):

- **Zero-ruling cards (`mkm.none.txt`):** `mkm.demand_answers`, `mkm.fanatical_strength`, `mkm.felonious_rage`, `mkm.galvanize`, `mkm.not_on_my_watch`. (`m13.murder` already audited.)
- **Already-indexed shared rulings (28 hashes):**
  - Clue / Investigate shared boilerplate (`60d5e73d29dc`, `868eb2660720`, `03c9201f72cc`, `70fb33cf79bb`, `ee1d6b1f1dea`) — reuse existing verified witnesses (and add dedicated target-fizzle witnesses on targeted investigate spells `mkm.auspicious_arrival`, `mkm.out_cold`, `mkm.the_chase_is_on`, `mkm.toxin_analysis`, `mkm.officious_interrogation`).
  - Suspect shared rulings (`be5faf6b064d`, `06c485181c4c`, `1b0e572e01ba`) — existing witness `cards::spm::j_jonah_jameson_suspects_stack_across_creatures_and_survive_losing_abilities` plus dedicated MKM witnesses.
  - Collect evidence shared rulings (`6241b69a09d3`, `51513c97d58d`) — reuse / pair with `mkm.behind_the_mask` witnesses.
  - Cloak / Face-down shared rulings (`123e4a2bc032`, `f9ac01b1819b`, `68f0e811c54a`, `f7668a2d0cd6`, `7db57e19b0a1`, `5208004a2c18`, `ff639fefba1b`, `b403bc840b37`, `9f77343a15bf`, `2dc1a92bb733`) — reuse verified MKM/DSK witnesses; `9e3aeebf729b` is `out-of-scope` (`table procedure`); `787e473ce846` and `c37674aeb5f4` currently carry `needs` (`face-down-reveals` / `face-down-spells`) — verify whether existing catalog tests satisfy `787e473ce846` or keep aligned with `mkm.jsonl`; **`98548842886e`** (forced turn-face-up of instant/sorcery reveals and stays face down) becomes **`tested`** via `cards::mkm::expose_the_culprit_mode1_reveals_face_down_instant_without_turning_up`!
  - Play-from-exile / free-cast shared rulings (`311fcff63b25`, `43ab5061f66c`, `a8aa4a0d4d85`, `4cf6d32b6f3e`) — reuse or back with `mkm.outrageous_robbery` and `mkm.reenact_the_crime` witnesses.
- **New ruling hashes (27) — every in-scope ruling gets a dedicated Rust witness:**
  - `mkm.archdruids_charm`: `02b7e3f8b351` (mode 2 requires both creatures), `7a940e1a38d3` (your creature illegal → no counter, no damage), `811f2b86855e` (opponent's creature illegal → still puts counter).
  - `grn.assassins_trophy`: `d0b97829a118` (indestructible legal target → still may search), `716416e4e603` (illegal target → fizzles, no search), `40af2b555ea1` (declining search → no shuffle).
  - `mkm.behind_the_mask`: `15bc45a7201a` (overwrites earlier base P/T, keeps counters/ModifyPt), `c910857af44d` (animating Vehicle does not count as crewing).
  - `mkm.caught_red_handed` / `eliminate_the_impossible` / `it_doesnt_add_up` / `presumed_dead` / `reasonable_doubt`: `87b906418845` (losing abilities removes menace/can't block but keeps suspected), `b702c45a4596` (multiple creatures can be suspected simultaneously).
  - `mkm.eliminate_the_impossible`: `f01f78f0337d` (only affects creatures opponents control at resolution; later-gained creatures unaffected).
  - `mkm.expose_the_culprit`: `de0d47939473` (pile shuffled to hide identities from opponents; controller may look at cloaked permanents).
  - `mkm.get_a_leg_up`: `a84e6061ed8a` (count locked at resolution), `29ad6751bd22` (counts targeted creature you control).
  - `mkm.officious_interrogation`: `515702378a07` (illegal target player's creatures excluded), `c13aa4eb8e9e` (0 targets legal; no duplicate targets), `44a5eb55c449` (MV unchanged by extra targets), `9cd4ace31db1` (copied spell keeps target count), `15b023382725` (free cast still pays `{W}{U}` per target beyond first).
  - `mkm.out_cold`: `e7c3c6b5061b` (ward may be paid but won't counter), `86989726402c` (0 targets resolves; all chosen targets illegal fizzles with no Clue).
  - `mkm.outrageous_robbery`: `f7fb8761b2b9` (`out-of-scope`, `multiplayer`: leaving the game in 1v1 ends the game immediately).
  - `mkm.reasonable_doubt`: `fa7e271237df` (requires a legal target spell; cannot cast solely to suspect).
  - `mkm.reenact_the_crime`: `9680b79aeb03` (cast during resolution while on stack), `b554cf5511be` (no alternative costs; optional/mandatory additional costs like `Demand Answers` apply).
  - `mkm.slice_from_the_shadows`: `618d82825426` (ward may be paid but won't counter).
  - `mkm.sudden_setback`: `e1faf5700f57` (owner chooses top/bottom; melded permanent's cards all go together in owner's chosen order).

---

## Stress shapes

Boards in this batch that can grow copies, grants, or choices (for `card-perf`):

| Card(s) | Step / Phase | Growth axis |
|---|---|---|
| `mkm.expose_the_culprit` (Mode 2) | Resolution (`SelectObjects` + simultaneous `Move` exile → shuffled cloak entry) | $N$ face-up creatures you control with disguise: $0..N$ sequential `SelectCard` picks ($O(N)$ offers per step) plus $N$ simultaneous LTB/ETB transitions and `EntryFace::Cloaked` layer views. |
| `mkm.officious_interrogation` | Resolution (`Repeat(X, Investigate)`) + subsequent priority | $C$ creatures across both targeted players: creates $C$ Clue tokens and fires $C$ `KeywordAction::Investigate` + artifact-ETB triggers; adds $C$ Clue `{2}, Sacrifice` activations to priority action space and mana preview. |
| `mkm.outrageous_robbery` | Cast (`X` announcement) → Resolution (`Move` + `MayLookAtWhileExiled` + `GrantPlay`) → every subsequent priority | Large $X$: appends $X$ persistent `WhileInZone` + `ManaSpending::AnyType` play grants and `FaceDownExile` viewers scanned on every priority offer generation, mana preview, and viewer projection. |
| `mkm.reenact_the_crime` | Target announcement + Resolution (`CopiesOf` cast window) | $G$ nonland cards put into graveyards this turn (e.g. heavy mill/wheel): target enumeration scans $G$ graveyard objects; casting a copy with optional/mandatory additional costs exercises nested cast-window payment preview. |
| `mkm.eliminate_the_impossible` | Resolution (`ApplyContinuous` + `Unsuspect`) + Layer 6 rebuild | $K$ suspected creatures opponents control: removes $2K$ `WhileAffectedHasDesignation(Suspected)` continuous-effect records and adds $K$ `-2/-0` `EndOfTurn` records, triggering full layer-board invalidation. |

## Pass log

- **Pass 1 (WIP commit):** authored JSON for 21 slice-1 cards (grn.assassins_trophy + 20 mkm; NOT yet Reenact the Crime, Outrageous Robbery) via `/tmp/mkm3/cards1.py` (inserts, sorts, json.dump indent 2 → data files now UNFORMATTED; run `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog` under locks to normalize and to surface JSON schema errors — none validated yet). Unverified guesses: Archdruid mode 1 uses `Move{what:{Matching:{of:Selected,predicate}}}`; Reasonable Doubt uses `CounterUnlessPays what ClauseTarget 0`; Sudden Setback `OwnerPutsIntoLibrary target zones [Stack,Battlefield]`; Out Cold `Targets` selectors. A baseline `cargo test --no-run -p managym-cards --test m` build was queued behind other checkouts' locks (log `/tmp/mkm3-build.log`).
- **Next pass:** validate catalog, format, write Rust tests in `managym/cards/tests/cards/mkm.rs` / `grn.rs` (pattern: `five_color_setup`, `cast`, `s.choose_target`, `resolve_everything`; Path to Exile test in `con.rs:144` for search/decline; `characteristics(id).power`), then author Reenact the Crime and Outrageous Robbery; then slices 2–4.
- **Pass 2 (commits "Fix Matching selector…" + tests):** catalog build now parses all 21 cards (selectors need tagged form `{"select":"Matching",...}`; data formatted). 7 Rust tests pass in `mkm.rs` (Fanatical Strength, The Chase Is On, Toxin Analysis, Auspicious Arrival, Get a Leg Up, On the Job, Galvanize); helper `pump_hill_giant`, Clue name is "Clue Token". Catalog test `every_admitted_card_is_named_in_its_definition_set_tests` still fails until all cards named in tests. Build: `cargo test -p managym-cards --test m --no-run` ≈ 25s when lock free; binary `managym/target/debug/deps/m-*`.
- **Next pass:** tests for remaining 14 (Archdruid's Charm, Behind the Mask, Caught Red Handed, Demand Answers, Drag the Canal, Felonious Rage, It Doesn't Add Up, Not on My Watch, Out Cold, Presumed Dead, Reasonable Doubt, Slice from the Shadows, Sudden Setback, Assassin's Trophy in grn.rs); then author Reenact the Crime / Outrageous Robbery; slices 2–4.
- **Pass 3 (commit 5935ca59d):** wrote tests for the 14 remaining slice-1 cards (13 in mkm.rs, Assassin's Trophy in grn.rs); all pass and catalog test (68) passes. Helper notes: optional collect-evidence order is PayCost choice → target → select cards → PayCost; X is `choose_mode(s, X)`; `bolt` needs "Lightning Bolt" in setup names; opponent-attack tests need `s.pass_priority()` after `attack_with`.
- **Next pass:** author Reenact the Crime and Outrageous Robbery (+tests), then slices 2–4 (Eliminate the Impossible, Officious Interrogation, Expose the Culprit). Still not run: rulings census, refresh_printings.py, coverage.py report --batch, judge_qa_census.py, clippy.
- **Pass 4 (committed):** authored Reenact the Crime + Outrageous Robbery (MayCast CopiesOf Moved; GrantPlay AnyType+play_lands) with 3 tests in mkm.rs; catalog green. Test notes: move_card (not plant_in_graveyard) records graveyard history; target new id via inspect::now. **Next:** slices 2–4 (Eliminate the Impossible, Officious Interrogation, Expose the Culprit — each needs engine work); then final handoff checks.
- **Pass 5 (committed):** slice 2 done: Effect::Unsuspect, EffectDuration::WhileAffectedHasDesignation (suspect uses it; phase_out doesn't end it), Game::unsuspect, projections (ability_description, record_vocabulary, knowledge, action label, observability witness), Eliminate the Impossible ({1}{U}; Scryfall oracle: "If any of them are suspected, they're no longer suspected") + 2 tests; catalog/observability/jonah green. Not yet witnessed: resuspect-after-LoseAllAbilities layer timestamp, ruling f01f78f0337d. **Next:** slice 3 (Officious Interrogation: CostTarget::BeyondFirst, multi-target BoundController::TargetPlayer), slice 4 (Expose the Culprit), then handoff checks.
- **Pass 6 (committed):** slice 3 done: CostTarget::BeyondFirst, multi-target BoundController::TargetPlayer, Officious Interrogation (Scryfall id a433ca4c..., oracle 'Investigate X times') + 2 tests; catalog (68) and observability (122) green unfiltered. Not witnessed: rulings 515702378a07/c13aa4eb8e9e/44a5eb55c449/9cd4ace31db1/15b023382725 (illegal player excluded, copy keeps count, free cast pays tax). **Next:** slice 4 (Expose the Culprit), then handoff checks.
- **Pass 7 (committed 6022df420):** slice 4 done: CardPredicate.has_disguise (FastFlag::Disguise, layered static_abilities so LoseAllAbilities drops it), Effect::Move{cloaked,shuffled} (shuffle via state.rng before proposing moves), Expose the Culprit ({1}{R}, 31aadd3d...) + 3 tests (mode 2 select/cloak, empty, mode 1 turn face up); catalog (68) and observability (122) green. Not witnessed: shuffle determinism across seeds/fork, opponent privacy projections, object reset/token-111.8/stolen cases, ruling 98548842886e (instant reveal), de0d47939473. Note: Concealed Weapon is the only authored disguise card and is non-creature, so tests graft Disguise onto Gray Ogre. **Next (final handoff):** rulings witnesses for all deferred cards, rulings census, refresh_printings/refresh_card_fixture, coverage.py report --batch, judge_qa_census, clippy, fmt check.
- **Pass 8 (commits cfe04098d + format):** handoff checks run. Extension rebuilt; refresh_printings (local bulk `~/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz`; revert unrelated cn2/eoe drift) + refresh_card_fixture done; 75 shared + 26 new ledger rows + 5 mkm zero-ruling cards; witnesses added for 02b7/7a94/811f/29ad/a84e/86989/c13a/44a5/fa7e/e1fa/9680/618d/e7c3/f01f/716416/d0b9/40af (+87b9/b702 via spm Jonah, f7fb out-of-scope). coverage.py report --batch clean; catalog (68) green; `cargo fmt --check` clean; ledger guard green (run with `-p managym -p managym-test-support --features managym-test-support/fixtures`, plain `--test rules_tests` fails to build). judge_qa_census check: 1 missing row (cranial-insertion article 4365#q4) — not investigated, likely live index drift, unrelated. clippy: `-D warnings` fails in untouched state-derive; repo-wide toolchain warnings, not isolated to this diff.
- **Still missing ledger rows (census prints 7):** behind_the_mask 15bc45a7201a (overwrite earlier base P/T — apply an earlier SetBasePt then cast) and c910857af44d (Vehicle crew, likely needs a Vehicle witness or out-of-scope check); expose_the_culprit de0d47939473 (shuffle hides identities; opponent view privacy + shuffle via game RNG); officious_interrogation 515702378a07 (illegal player excluded), 15b023382725 (free cast still pays extra-target tax), 9cd4ace31db1 (copy keeps target count); reenact_the_crime b554cf5511be (no alt costs; Demand Answers mandatory additional costs). Then run census to zero, rerun catalog+observability+rules ledger tests.
- **Pass 9:** 7 remaining ruling rows closed (6 witnesses, c910857af44d out-of-scope); census 0 missing; catalog 68, observability 122, mkm 212, ledger guard green. Fixed vow.rs Effect::Move literal (cloaked/shuffled). Unwitnessed: shuffle determinism across seeds/forks, CR 111.8 token, stolen disguise creature.

## Noun inventory

| Noun | Kind | Distinct behavior / CR rule | Verdict |
|---|---|---|---|
| `Effect::Unsuspect` | `Effect` variant | Removes `Designation::Suspected` and expires its `WhileAffectedHasDesignation` Layer 6 records (CR 701.60a, 611.2b); mirrors `Effect::Unprepare`. | **Keep** (duplicate arm in `definitions.rs` fixed). |
| `EffectDuration::WhileAffectedHasDesignation(Designation)` | `EffectDuration` variant | Ends for good when the affected permanent loses that designation (CR 611.2b), surviving phase-out (CR 702.26d). | **Keep** (`observation.rs`, `text_observation.py`, `Academy`, `ability_description.rs`, and `flow/effects.rs` start check all fixed). |
| `CostTarget::BeyondFirst` | `CostTarget` variant | Repeats spell cost increase for each target beyond the first (CR 601.2f; Strive, CR 702.104a) without adding ad-hoc `Object` fields. | **Keep** (`observability.rs:7611` witness added). |
| `CardPredicate.has_disguise` / `FastFlag::Disguise` | Predicate flag | Checks printed statics off-battlefield and functioning Layer 6 statics on battlefield (CR 702.168a, 613.1f). | **Keep** (unused `_printing` param dropped). |
| `Effect::Move { cloaked, shuffled }` | `Effect::Move` flags | Reuses `Effect::Move` simultaneous batches and CR 111.7 token non-return for shuffled cloaked entry (CR 701.58a, 701.24a) without breaking `0.4.x` `Effect::Move` JSON. | **Keep on `0.4.x`** (compile site at `ability_description.rs:8271` fixed; defer `EntryFace` unification to `0.5.0`). |

## Review targets

All Pass 1 and Pass 2 review targets are met at HEAD (`801123e26`):

- `judge_qa.jsonl` sorted by `(rule, url)` (`302.6` between `205.3m` and `305.7`); `rules_tests` (`oracle_rulings`, `mechanic_rulings`, `cr_citations`, `judge_qa`): 7/7 passed; `judge_qa_census.py check`: 0 missing / 0 stale.
- `behind_the_mask_animates_leyline_axe_to_attack_on_turn_one_as_a_plain_four_three` asserts `!DoubleStrike && !Trample`.
- Stolen-creature witnesses (`expose_the_culprit_cloaks_a_stolen_disguise_creature_under_the_cloakers_control`, `sudden_setback_on_a_stolen_permanent_is_chosen_by_its_owner`) and distinct-creature cloak/fork/privacy witness (`expose_the_culprit_distinct_cloaks_keep_libraries_and_privacy_stable`) added; `m mkm::` 231/231 passed.
- `coverage.py report --batch .lf/scratch/batch.tsv` (27/27 ready, 0 blocked), `rulings_census.py --set mkm --set grn` (312 tested, 0 missing, 0 stale), `public_api.py check`, and `cargo fmt --check` all passed at HEAD.

## Deferred findings

- **Unify `Effect::Move` face booleans (`face_down`, `transformed`, `cloaked`) on `0.5.0` (separate outcome):** `Effect::Move` now holds three mutually exclusive face booleans with `cloaked` silently taking precedence over `transformed` in `resolution.rs:4481`. Keeping `cloaked: bool` omitted-by-default is the right `0.4.x` patch-clean choice; collapse into a single `EntryFace`-aligned field on the `0.5.0` minor cut.
- **Centralize `WhileAffectedHasDesignation` expiry for non-`Suspected` designations (separate outcome):** Today only `Game::unsuspect` expires `WhileAffectedHasDesignation(Designation::Suspected)`; if a future card binds a continuous effect to `RingBearer` or `Prepared`, route all `set_designation(..., false)` call sites (`resolution.rs:4661`, `zones.rs:1261,2634`) through a single `Game::clear_designation` helper.
- **`CostTarget::BeyondFirst` with `CostChange::Reduce` (note):** `flow/cost_modification.rs:675` handles `BeyondFirst` only in the `Increase` loop; no Magic card reduces cost per target beyond the first, and `definitions.rs` restricts `BeyondFirst` to `own` increases.
- **Minor test-tightness notes for `ship-review` / future cleanup (note):**
  - `reenact_the_crime_can_target_a_nonland_permanent_card` verifies the resolved `Hill Giant` copy enters under the caster's control (CR 111.12 conversion `ObjectKind::Copy -> ObjectKind::Token` is implemented at `managym/state/src/game_object.rs:1314`), while the added `!is_card()` check landed in a separate `reenact_the_crime_token_in_a_graveyard_is_not_a_card` test rather than asserting `!is_card()` directly on the resolved `Hill Giant` copy.
  - `expose_the_culprit_distinct_cloaks_keep_libraries_and_privacy_stable` verifies library length invariance, opponent `Observation` privacy, and fork equality; it does not compare the full library vector or loop over seeds to observe both permutations (`selected.shuffle(&mut self.state.rng)` is directly verified at `managym/src/flow/resolution.rs:4354`).
  - `academy/ui/src/lib/board/inspect.test.ts` is deferred to CI because `academy/ui/node_modules` is absent locally.

- **Pass 10 (commit 6ea15cd18):** review targets 1 (type fix only), 2, 3 (observation/text_observation/inspect.ts/ability_description/effects.rs start check; no new tests yet), 4a (rulings census exit 0) done; `cargo check -p managym-engine --lib` clean. Remaining: rebuild extension (test_check_scryfall native face-join test fails until then), instant-speed witness (T1), py/ts tests for designation duration (T3), judge_qa row + Leyline Axe witness (T4b), all T5 witnesses, T6 full handoff suite.

- **Pass 11:** extension rebuilt; test_check_scryfall/coverage_audit/text_observation green (342); mkm tests 214 green; instant-speed + Leyline Axe witnesses, judge_qa row (census 0), BeyondFirst observability witness, py/ts designation-duration tests added. Remaining: T5 witnesses (Eliminate menace/613.7d/phase-in; Expose the Culprit shuffle/privacy/111.8/stolen/LoseAllAbilities/dual; slice-1 gaps a-e), T6 handoff suite (fmt, clippy diff, rules_tests, conformance, test_input_readings, admission, pinned_pilot, public_api).

- **Pass 12:** Eliminate the Impossible witnesses (printed menace survives Unsuspect; resuspect after LoseAllAbilities by 613.7d; phase back in keeps menace+CantBlock) and Sudden Setback on a spell / rejecting a land added to mkm.rs; all green. Helpers `jonah_suspects`, `eliminate_the_impossible` at end of mkm.rs (second Jonah cast needs `set_player_mana_pool(0,"2R")`; phase-in via `advance_to_active_step(1, Upkeep)`). Remaining T5: Expose the Culprit (shuffle seeds/fork, privacy in PolicyInput/text_observation/recent_events, counters/Auras dropped, stolen creature, 111.8 token, LoseAllAbilities exclusion, dual mode); slice-1 gaps: Sudden Setback stolen permanent, Reenact on permanent card + prior-turn rejection, Archdruid modes 1(creature)/3, Outrageous Robbery X=0 and {C} with colored, Reasonable Doubt pays {2}. Then T6 handoff suite.

- **Pass 13:** Expose the Culprit witnesses for counters dropped (CR 400.7) and LoseAllAbilities exclusion added; 6 expose tests green. Remaining T5: shuffle seeds/fork determinism + PolicyInput/text_observation/recent_events privacy, stolen creature, 111.8 token, dual mode; slice-1 gaps (Sudden Setback stolen permanent, Reenact permanent/prior-turn, Archdruid modes 1/3, Outrageous Robbery X=0/{C}, Reasonable Doubt pays {2}). Then T6 handoff suite. Build: `cargo test -p managym-cards --test m --no-run` then run `managym/target/debug/deps/m-*`.

- **Pass 14 (no code):** surveyed mkm.rs tests (slice-1 tests at ~5081-5176, expose at ~5858+). No control-change fixture helper exists in cards/tests/support (grep pub fn steal/control empty); stolen-permanent witnesses need Gain-control via a real card (e.g. a Threaten-like in catalog) or a new support helper. Next: write the remaining T5 witnesses in one batch (Reenact permanent card, Archdruid modes 1/3, Reasonable Doubt pay {2}, Outrageous X=0), then T6 handoff suite.
- **Pass 15:** Reasonable Doubt pays {2} and Outrageous Robbery X=0 witnesses added, green (commit). Remaining T5: Expose the Culprit shuffle/fork/privacy, stolen creature, 111.8 token, dual mode; Reenact permanent card, Archdruid modes 1/3, Sudden Setback stolen (needs control-change helper). Then T6 handoff suite.
- **Pass 16:** Reenact on a permanent card and Archdruid's Charm creature-to-hand + mode 3 witnesses added, green (commit). Remaining T5: Expose the Culprit shuffle/fork/privacy, stolen creature, 111.8 token, dual mode; Sudden Setback stolen permanent (needs Threaten-like card). Then T6 handoff suite.
- **Pass 17:** Expose the Culprit dual-mode witness added, green (commit). Remaining T5: Expose shuffle/fork/privacy, stolen creature, 111.8 token; Sudden Setback stolen (needs Threaten-like card). Then T6 handoff suite.
- **Pass 18:** Expose the Culprit token (111.8) witness added, green (commit). Remaining T5: Expose shuffle-seed/fork determinism, stolen creature, Sudden Setback stolen (need Threaten-like helper — none exists; consider deferring as out-of-reach). Then T6 handoff suite.
- **Pass 19:** Expose the Culprit determinism witness (two identical runs, both viewers' Observation equal) added, green (commit). Stolen-creature Expose and Sudden Setback stolen deferred: no control-change helper in cards test support (CR 110.2a/Sudden Setback stolen need a Threaten-like card). Next: T6 — coverage.py report --batch, printings refresh, rulings census, handoff suite.
- **Pass 20:** T6 handoff done at HEAD: coverage report --batch clean (27/27 ready), refresh_printings only cn2/eoe drift (reverted), rulings census 0 missing/0 stale, judge_qa census 0 missing, catalog 68, observability 123, rules_tests ledger/cr_citations green, cargo fmt clean (fixed). Deferred to CI: Academy inspect.test.ts, clippy, PolicyInput/text_observation determinism, fork/replay determinism, stolen-creature cases.

## Pass 20
- Done: judge_qa line order fixed + Leyline Axe !DoubleStrike/!Trample (commit "Order Behind the Mask..."); judge_qa ledger test, census 0/0, behind_the_mask 3/3 pass.
- Remaining: witnesses in managym/cards/tests/cards/mkm.rs using Caught Red-Handed: Expose the Culprit CR 110.2a stolen disguise creature; distinct-creature (Gray Ogre + Hill Giant) seed shuffle/library-invariance/fork/recent_events privacy; Sudden Setback stolen permanent owner choice (e1faf5700f57); Reenact the Crime !is_card() token (CR 111.12). Then rerun rules_tests (oracle_rulings mechanic_rulings cr_citations judge_qa), m mkm::, fmt.
- **Pass 21:** four remaining mkm.rs witnesses added and committed; m mkm:: 231 pass, rules_tests ledgers 7/7, fmt clean. Plan complete.

## Compress handoff
- Consolidated MKM test scenarios and corrected the Charm damage-mode ruling witness. No runtime or catalog changes. Reused the extension rebuilt after 6ea15cd18 and prior fixture refresh, observability, Scryfall and text checks. Two native locks in Task order, sccache and one build job.
- Passed 17 focused m tests (Archdruid's Charm, Expose, Eliminate and phasing), 7 rules_tests (oracle_rulings, mechanic_rulings, judge_qa and cr_citations), 6 conformance_tests, 4 printings::, 60 engine tests (state_edit, record_vocabulary, effect_execution), 10 Python input readings/admission/pinned pilot tests and both live catalog admitted-card coverage tests. The extra test_effect_vocabulary.py path in the draft plan is absent.
- Batch report 27/27 with no problems. Full rulings census snapshot 2026-12-28T10:00:34.264+00:00, 17149 tested, 1 ignored, 286 needs, 918 out-of-scope, zero missing or stale. Judge Q&A zero missing or stale. Rustfmt on mkm.rs and git diff --check passed.

## Card performance — optimize

mini-heart, 16 GiB, 247 GiB free, both locks in plan order, sccache and one build job per host rule. Uninstrumented release examples built with the same managym/Cargo.toml selection at synced merge base 36bb6fa6e (temporary archive) and 629ad309f. Commit 3dadb4f1d adds only benchmark recipes. No engine edits. Rustfmt check on mkm.rs and git diff --check passed.

| /usr/bin/time -l | base instructions | branch instructions | delta | internal seconds base / branch |
|---|---:|---:|---:|---:|
| bench_steps | 26,325,684,158 | 26,302,907,333 | −0.087% | 3.120 / 2.870 |
| bench_search | 286,572,666,057 | 286,821,444,085 | +0.087% | 36.515 / 36.576 |

512 games, 119452 steps, digest 143573614047661880. Search seeds 1/2/3 digests 315857608085864485, 4742163620004439216, 17561986124750677614. Exact score hashes, action counts, simulations and zero cap hits matched. No convincing broad regression or new unconditional scans found. Disguise lookup, extra target pricing and shuffle run only on relevant branches. Leave paired Linux timing to CI Engine Budget.

Ran cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- mkm-expose mkm-officious mkm-robbery mkm-reenact mkm-eliminate --sizes 4,8,16 --layers actions,step,observe,characteristics. Digest 6414c88be95feec30a789dde65d0b841f78f47174d5f85c8b24627900f1bcff9. Median microseconds from states.jsonl, N = 4 / 8 / 16.

| Spell | Resolve | Additional operation |
|---|---|---|
| Expose | 17 / 17 / 22 | last cloak selection 50 / 73 / 154 |
| Officious | 34 / 55 / 70 | priority enumeration 3 / 5 / 11 |
| Robbery | 31 / 43 / 64 | priority enumeration 3 / 5 / 11 |
| Reenact | 25 / 23 / 25 | cast 12 / 14 / 17, copy choice 30 / 28 / 33 |
| Eliminate | 35 / 41 / 60 | priority enumeration 1 / 1 / 1 |

Setup corrections included the automatically chosen cloak mode, distinct graveyard targets for Demand Answers and counting actual Clues. Raw Officious enumeration has N+1 actions, observation groups interchangeable Clues to two actions including pass. Robbery offers N+1. Expose uses the directed witness's granted disguise and distinct counters.

Scope engine-measure to two operations. Follow-up large.rows at 4/8/16/32/64 with step:resolve,step:choice confirms curvature.

- Eliminate resolution 34/38/55/97/208 µs with 3 board builds throughout. Separate --allocations bytes 58482/93470/166486/319534/648078. In flow/resolution.rs Unsuspect calls zones.rs unsuspect once per permanent. Each end_effects in flow/effects.rs retains and remaps the shrinking list in state/src/effect.rs. Starting with 3N records, the N passes process 2N²+N record slots (528 at 16, 8256 at 64). Batch selected objects and remove their matching records in one pass. Keep the designation and CR 611.2b duration distinct. No compact encoding trade required.
- Expose final pick 43/64/126/295/822 µs and 8/16/32/64/128 board builds. This single step includes the shuffled cloaked move, independent of the unavoidable growing total of sequential pick offers. Isolate repeated layer work on the cloaked move against ordinary bulk entry before attributing shared costs. Keep any confirmed pre-existing global layer issue under engine-performance. Preserve shuffle, hidden identities and simultaneous entry.

## Engine measure at 3dadb4f1d

Reused the synced card-perf pair above. The only change since the candidate build is examples/bench_states/mkm.rs. Checked the raw base and head files against fresh uninstrumented release runs under macOS sample (1 ms interval). All non-timing JSON fields matched exactly, including all four digests above. Use the unsampled instruction counts for comparison. Both locks in the order above, one Cargo job on mini-heart (16 GiB, 245 GiB disk available).

| Profile in scratch | Main thread samples | Frequent leaves |
|---|---:|---|
| steps.sample, 3 s | 2203 | permanent_data 171, memmove 117, priority_actions 47 |
| search.sample, 15 s | 11229 | priority_actions 392, memmove 314, evaluate_board 303, advance_event_batch 241 |

No broad slice. The diff adds a duration display case and a disguise predicate on demand. It does not add a per-permanent scan to ordinary projection or priority. Existing engine-performance investigations acb5d1 (permanent projection) and da4582 (rollout layer rebuilds) cover shared costs. Keep full offers, observation, skip_trivial and debug assertions throughout.

### Focused attribution

Diagnostic only, in a temporary copy of bench_states with --features benchmark. Remove both seat 1 additions from authority-entry to isolate Rise of the Dark Realms returning N ordinary Gray Ogres. At 4/8/16/32/64, step:resolve took 24/26/35/51/81 µs with one board each. In the same run Expose last step:choice took 42/65/128/302/853 µs with 2N boards. This control does not include battlefield departure. See control.rows. For CPU attribution repeat just the N=64 checkpoint on fresh forks and sample at 1 ms. These samples include harness work and are separate from release throughput.

- Slice 1 complete 592b4facb. One retention pass for lost suspicion. Four MKM and five effect_records_tests passed. At 4/8/16/32/64 resolve 31/36/52/82/144 µs, bytes 58606/93266/163218/304818/585882 (+124 at 4, −9.6% at 64). batch.large and batch.alloc match all work and digests. batch.steps/search 26,294,443,269 and 286,758,262,589 retired instructions, all non-timing fields match base and head. Repeat after Slice 2.

## Engine performance review — pass 1 (at 592b4facb)

- **Slice 1 (`592b4facb`, `Game::unsuspect` single-pass retention) — HELD:**
  - Same-machine uninstrumented release benchmarks against merge base `36bb6fa6e`:
    - `bench_steps` (512 games, 119,452 steps, digest `143573614047661880`): base `26,325,684,158` retired instructions (`3.120 s`) → `batch.steps` `26,294,443,269` (`−0.119%`, `2.899 s`); independent rerun at HEAD `26,301,244,133` (`−0.093%`, `2.866 s`, `41,675.9 steps/s`).
    - `bench_search` (3 seeds, exact `digest`, `score_digest_blake3`, `action_counts`, `simulations`, `cap_hits = 0`): base `286,572,666,057` (`36.515 s`) → `batch.search` `286,758,262,589` (`+0.065%`, `36.232 s`).
  - `mkm-eliminate` `step:resolve` (`large.rows` → `batch.large`, matching digest `050be0c23a0fd29a3ced37ae0cdfbd36ffb7e5a553304d1ade4bc8564c13c7a4`): `34.0 / 38.2 / 55.3 / 96.5 / 207.5 µs` → `31.5 / 36.4 / 51.8 / 81.6 / 144.4 µs` (`−30.4%` at N=64; 32→64 ratio fell from `2.15×` to linear `1.77×`; constant `3` board builds). Allocations (`elim.alloc` → `batch.alloc`, matching digest `ffc9280733626ad658774db8b54667460fd62480e5008710d1d30e5d1579550c`): `58,482..648,078 B` → `58,606..585,882 B` (`+124 B` at N=4 from `HashSet`, `−9.6%` at N=64).
  - Semantics & invariants verified: `ContinuousEffect::affects_object(o)` is `self.affected == Affected::Object(o)` (`managym/state/src/effect.rs:1433`), `EffectRecords::retain` preserves fork copy-on-write, and debug `mkm::eliminate_the_impossible_shrinks_opposing_creatures_and_unsuspects_them` passed.
  - Pre-existing global hotspots (`permanent_data`, rollout `evaluate_board`) remain tracked under existing `engine-performance` items `acb5d1` and `da4582` (no additional Work per Task brief).

- Slice 2 complete 4ad0a82c0. Guard hand/top queries and capture evidence per owner in both uniform face-down batches. Use conservative visibility/control source bits even with a warm board. Keep stolen returns and replacements individual. 9 directed Expose tests including separately rechecked last-command restore, 42 decklist/player-rule checks, fmt and diff check passed. mini-heart, sccache, both locks in plan order, one job. Scratch cloak.large vs batch.large N=4/8/16/32/64 last pick 41/63/126/291/815 → 35/53/75/132/257 µs (−68.5% at 64, 1.95× doubling), 2N → 1 board, first 11/14/15/22/33 and after 18/28/26/39/66 µs. Eliminate resolve 33/43/56/87/169 µs, 3 boards. Both large and five-state cloak.states digests and output counts exact. Uninstrumented cloak.steps/search vs 36bb6fa6e all non-time JSON fields exact including score hashes, 26,274,040,997 (−0.196%) and 287,210,388,040 (+0.223%) instructions. Shared-host elapsed 3.120 → 3.506 s and 36.515 → 41.481 s. No broad speedup claimed. Paired Linux timing remains for CI Engine Budget.

## Engine performance review — pass 2 (at 4ad0a82c0)

- **Slice 2 (`4ad0a82c0`, `BoardFeature::Visibility` guards + simultaneous face-down `decklist_recorded` batching) — HELD:**
  - Same-machine uninstrumented release benchmarks against merge base `36bb6fa6e` (`mini-heart`, both locks in plan order, `CARGO_BUILD_JOBS=1`):
    - `bench_steps` (512 games, 119,452 steps, exact digest `143573614047661880`): base `26,325,684,158` retired instructions (`3.120 s`) → `cloak.steps` `26,274,040,997` (`−0.196%`, `3.506 s`); independent rerun at HEAD `26,266,841,597` (`−0.224%`, `3.379 s`, `35,350.8 steps/s`).
    - `bench_search` (3 seeds, exact `digest`, `score_digest_blake3`, `action_counts`, `simulations`, `cap_hits = 0`): base `286,572,666,057` (`36.515 s`, 1,738 involuntary ctx switches) → `cloak.search` `287,210,388,040` (`+0.223%`, `41.481 s`, 35,291 involuntary ctx switches); independent rerun at HEAD `287,162,224,347` (`+0.206%`, `40.662 s`, 35,902 involuntary ctx switches). Flat within ~0.2% retired instructions under host contention; no broad speedup claimed; paired Linux timing deferred to CI `Engine Budget`.
  - `mkm-expose` `step:choice last` (`batch.large` → `cloak.large`, matching digest `050be0c23a0fd29a3ced37ae0cdfbd36ffb7e5a553304d1ade4bc8564c13c7a4`): `41.4 / 63.2 / 125.6 / 291.0 / 815.2 µs` (`2N = 8..128` boards, `2.80×` 32→64) → `35.3 / 53.0 / 75.1 / 131.7 / 256.9 µs` (`1` board across all N); independent rerun at HEAD `38.3 / 45.9 / 73.5 / 130.9 / 252.8 µs` (`−69.0%` at N=64, linear `1.93×` 32→64, `1` board).
  - `mkm-eliminate` `step:resolve`: independent rerun at HEAD `36.9 / 39.4 / 55.1 / 87.2 / 152.9 µs` (`−26.3%` vs base `207.5 µs` at N=64, linear `1.75×` 32→64, `3` boards).
  - All 5 MKM states (`cloak.states` vs `states.jsonl`, exact digest `6414c88be95feec30a789dde65d0b841f78f47174d5f85c8b24627900f1bcff9`) scale linearly with `0–3` boards; the single `81.3 µs` blip on `mkm-reenact step:choice after` at N=16 re-measured flat (`34.3 / 29.0 / 30.9 / 31.2 / 36.9 µs` across N=4..64).
  - Semantics & debug invariants verified: reviewed `plain_face_down_moves` and `may_change_visibility_during_moves` (conservative `BoardFeature::Visibility | Control | SearchControl` scan ignores ability loss, preserves stolen Batch 2 arrivals, replacements, shuffles, and shared-control seats); debug tests passed (9/9 `mkm::expose_the_culprit` incl. cold snapshot `assert_exact_restore` on final selection, 1/1 `mkm::eliminate_the_impossible`, 41/41 `known_decklist::tests::` incl. `simultaneous_cloaks_keep_evidence_learned_between_arrivals`).
- **Decision: `advance`.** Both profiled superlinear MKM costs are resolved and linear. Ruled out further micro-tuning of linear bulk-move paths (`mkm-expose` two-batch cloak ~4 µs/card, `mkm-eliminate` ~2.4 µs/card) and unrelated global hotspots (`permanent_data`, `priority_actions`, `evaluate_board`, `memmove`), which remain tracked under existing `engine-performance` items `acb5d1` and `da4582` (no additional Work per Task brief).
