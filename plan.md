# DSK 6b — Duskmourn remaining 5 engine-primitive creatures (5 cards)

Task `17b17c` (`jack-heart/17b17c-dsk-6b-duskmourn`, base `fc923a8e8`).
Completing these 5 creatures finishes all 271/271 Duskmourn (`dsk`) booster non-basics.
(Note: `dsk` is not currently a `targets.tsv` / `CLOSED_LIMITED_SETS` target and has no checked-in collation or mechanic-rulings ledger; Limited closure is outside this 5-card Task's scope.)

Assigned cohort (recorded once each in `.lf/scratch/batch.tsv`; canonical main-set DSK printings from local Scryfall snapshot):
- `22f0dbbb-9d8d-42bc-8903-fc0b65e00952` — **Marvin, Murderous Mimic** (`dsk.marvin_murderous_mimic`, DSK #253, `66898970-b99b-48f2-9240-68c301c95500`)
- `f153e369-1d5b-4d8b-a2f6-d93b849cabb5` — **Niko, Light of Hope** (`dsk.niko_light_of_hope`, DSK #224, `91ad013f-de8d-4980-b4b6-c7f91ff495b1`) + predefined `token.shard` (TDSK #2, `6a198942-049c-4537-b5b1-d35df32d45d5`)
- `300fd0a2-23e6-4da9-bfaa-ad626097d5b5` — **Oblivious Bookworm** (`dsk.oblivious_bookworm`, DSK #225, `c7b4c50b-fe76-430d-8f96-208f15ca4cd7`)
- `8cbe71d3-b77b-49a7-9c51-ed308011b8b0` — **Paranormal Analyst** (`dsk.paranormal_analyst`, DSK #69, `60cf954a-5503-460c-8720-8960842eea47`)
- `c027f369-e445-46a8-94ad-93396321295a` — **Rip, Spawn Hunter** (`dsk.rip_spawn_hunter`, DSK #228, `5f12e3b3-a260-4913-b13a-7fbb753dd702`)

No cross-engine refactors (solver, turn scheduler, replay format, or observation schema breaks) are required. Every primitive is a focused, CR-faithful extension of an existing single owner that preserves `0.4.x` compatibility, both `card_frames` settings of the single graph policy input, exact legal offers, hidden-information privacy, replay, and unaffected state digests.

## Host, lock, and verification rules (carry across every pass)

- Use `mini-heart`, `sccache`, and one shared native build slot.
- For every native build, measurement, test, and extension rebuild, wrap the foreground command with:
  ```bash
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 ...
  ```
  Acquire only those two lock paths, **in that exact order**. Release both locks between commands.
- Bound native tests and seeded QA on macOS with `perl -e 'alarm 290; exec @ARGV' --` placed **after** both `lockf` commands and `env CARGO_BUILD_JOBS=1`, immediately before the test binary. If compilation needs a separate call, build first with `cargo test --no-run` under the same locks. Keep every execution under 5 minutes; a timeout is incomplete verification.
- When one test binary serves several focused filters, run them together in one bounded command and record the matched checks.
- Use `uv run` for Python. Use the local Scryfall snapshot `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"` (quoted) for `scripts/cards/refresh_printings.py` and `scripts/refresh_card_fixture.py --bulk ...`; rebuild this checkout's extension (`uv run python scripts/build_managym_extension.py`) before refreshing printings and running coverage / rulings / judge Q&A checks.
- Run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` after the last Rust edit before each push.
- Because slices add enum variants / struct fields to `managym-state` used across crates, run `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features` under the locks before the first push.
- Preserve `0.4.x` compatibility (`#[serde(default, skip_serializing_if = ...)]`, appended enum variants, zero digest drift on unaffected games) and never touch `.lf/wave/coverage/review.jsonl` when admitting cards.

---

## Shared mechanisms

### 1. Battlefield activated-ability sharing (`InheritedAbilitySource::Battlefield`) — Marvin, Murderous Mimic

- **Precedents:**
  - **Phase:** `crates/engine/src/game/layers.rs` (`expand_granted_activated_abilities` L9578–9655) evaluates battlefield providers in Layer 6, memoizing matching providers per controller and stamping each donated ability with `granting_object: Some(ObjectIncarnationRef)` so duplicate donors grant independent instances. Tests at `layers.rs` L24400 (`marvin_...`, `marvin_two_identical_donors_grant_two_independent_abilities`) verify controlled differently-named donors, same-name exclusion (`Not{SameName}`), opponent exclusion, and two identical donors granting two independent instances.
  - **Forge:** `forge-gui/res/cardsfolder/m/marvin_murderous_mimic.txt` uses `S:Mode$ Continuous | AffectedDefined$ Self | EffectZone$ Battlefield | GainsAbilitiesOf$ Creature.YouCtrl+!sharesNameWith Self`; `forge-game/src/main/java/forge/game/staticability/StaticAbilityContinuous.java` (`GainsAbilitiesOf`) copies each donor's activated `SpellAbility` onto the affected permanent in Layer 6 and binds `originalAbility` for per-turn limits.
  - **XMage:** `Mage.Sets/src/mage/cards/m/MarvinMurderousMimic.java` (`MarvinMurderousMimicEffect`, `Layer.AbilityAddingRemovingEffects_6`) scans active controlled creatures where `!CardUtil.haveSameNames(p, permanent)`, extracts `Ability::isActivatedAbility`, and adds each to `permanent`. (No dedicated `MarvinMurderousMimicTest.java` in XMage's DSK test directory.)
- **CR rule & noun:** CR 613.1f (Layer 6 ability-adding continuous effect), CR 613.8 (dependency in Layer 6), CR 201.2a (same name; an object with no name never has the same name as any object), CR 201.5b (text referencing the source by name refers to the permanent that has the ability), CR 113.2c / 607.5 (separate instances per donor), CR 113.6 (only battlefield-functioning activated abilities).
- **Single owner:** `InheritedAbilitySource` in `managym/state/src/card.rs` (owned by `StaticAbility::HasActivatedAbilitiesOf { source, predicate, scope }`). Append variant:
  ```rust
  Battlefield {
      #[author(default = Actor::You)]
      #[serde(default = "Actor::you", skip_serializing_if = "Actor::is_you")]
      who: Actor,
      #[author(default = false)]
      #[serde(default, skip_serializing_if = "std::ops::Not::not")]
      different_name: bool,
  }
  ```
  Do not create a separate Marvin-only static variant; `HasActivatedAbilitiesOf` already owns activated-ability inheritance for `ExiledWithSource` (Territory Forge, Hazel's Brewmaster) and `Graveyard(Actor)`.
- **Managym choice & hot-path design:**
  - In `managym/src/flow/layers.rs`:
    1. When `source` is `InheritedAbilitySource::Battlefield { who, different_name }`, iterate `self.live` phased-in permanents whose `self.controller(donor)` matches `who.includes(controller, donor_controller)`, matching `predicate` via `self.matches(donor, predicate, Some(ctx.source))` (reads Layer 4 creature type, Layer 2 control, etc.), and when `different_name` is true, exclude donors sharing `self.view(id).name` (CR 201.2a: if either `view(donor).name.is_empty()` or `view(id).name.is_empty()`, they do NOT have the same name!).
    2. Read the donor's **layered** Layer 6 abilities — `self.view(donor).activated_abilities` (filter `zone == ActivationZone::Battlefield`) PLUS `fixed_activation(&self.view(donor).mana_abilities, ...)` (so mana abilities like Llanowar Elves are inherited AND `LoseAllAbilities` strips them cleanly).
    3. Assign sequential unique slots `(0..)` under `AbilityGrant { key: key.donated_by(donor), attachment: None }` so a donor's printed slot 0 and a donor's granted slot 0 never collide on `AbilityKey` (`once_each_turn` / `exhaust` / action identity).
    4. In `StateReads::inherited_abilities` (`managym/src/compiler/facts.rs` and `managym/src/flow/mana/profile.rs`): pass `source: InheritedAbilitySource`. For `Battlefield { .. }`, include `ABILITIES | CONTROL | NAME` (when `different_name`) plus `predicate` fields — NOT `FactMask::GRAVEYARD`.
    5. **CR 613.8 Layer 6 dependency detection:** Add `ResolvedValue::InheritedFingerprint(u64)` (a compact deterministic hash over the donated `(ObjectId, EffectiveActivation)` list) in `layers.rs::instruction_range` for `Battlefield` `InheritedActivated`. Then `layers.rs`'s existing `next_effects` dependency probe detects when `LoseAllAbilities` (Unable to Scream / Dress Down), `GrantActivated` (Equipment/Aura), or another `HasActivatedAbilitiesOf` changes what Marvin inherits, ordering prerequisites first and resolving dependency loops in timestamp order (CR 613.8b) with **zero** extra work on boards without `HasActivatedAbilitiesOf(Battlefield)`.
    6. Self-reference (CR 201.5b): `ObjectSelector::This` and `PaymentCost::source(...)` already bind to the activating permanent (Marvin), and stacked activations capture their `BoundProgram`, so donor departure leaves Marvin's stacked ability resolving cleanly (Ruling #3).
- **Consumer projection:**
  - `Observation` (`PermanentData.activated_abilities`) & `Academy`: Marvin's effective abilities come straight from `Game::characteristics(id).activated_abilities` (via `cards::tokens::public_activation`), so both viewers see Marvin's inherited activations and legal activation offers automatically.
  - `PolicyInput` (both `card_frames=False` and `card_frames=True`): projects effective activations on Marvin's node and activation offers via existing `public_activation` / `AbilityOffer` paths; register `InheritedAbilitySource::Battlefield` in `record_vocabulary.rs` and `ability_description/static_ability.rs` (`"creatures you control that don't have the same name as it"`).
  - `text_observation`: describes Marvin's static ability and lists Marvin's inherited activated abilities with Marvin as source.
  - `known_decklist` / privacy: if a face-down creature you control has a granted activated ability, Marvin gains it while keeping the face-down permanent's hidden printing concealed from the opponent.
- **Test scenarios:**
  1. Controlled creature's activated ability + fixed mana ability (e.g. Llanowar Elves) inherited; triggered and static abilities NOT inherited (Ruling #1); opponent's creatures NOT inherited.
  2. Self-reference substitution: Marvin + Floodpits Drowner shuffles Marvin (not Drowner) and the target (Ruling #2).
  3. Donor leaves battlefield while Marvin's inherited activation is on the stack — ability still resolves (Ruling #3).
  4. Same-name exclusion vs nameless face-down creature (CR 201.2a): another creature named "Marvin, Murderous Mimic" (via Mirror Box / Sakashima-less clone) does not donate; a face-down creature with a granted activated ability DOES donate.
  5. Two identical donors with a once-each-turn activated ability grant Marvin two independent instances (CR 113.2c); activating donor does not exhaust Marvin's copy.
  6. Layer 6 dependencies (CR 613.8): Unable to Scream on donor removes its abilities before Marvin inherits; Equipment/Aura granting an activated ability to a creature you control is inherited by Marvin regardless of timestamp; animated noncreature permanent (Layer 4) donates its activated abilities to Marvin; Dress Down / Unable to Scream on Marvin removes Marvin's static ability.
  7. Hand/graveyard-only activated abilities (e.g. cycling/unearth on a creature) are NOT inherited on the battlefield (CR 113.6).

---

### 2. Temporary copy duration `EffectDuration::UntilNextEndStep`, `Target` LKI in `BecomeCopy`, and predefined `token.shard` — Niko, Light of Hope

- **Precedents:**
  - **Phase:** `crates/engine/src/game/effects/become_copy.rs` reads copy sources through `copy_source()` (using LKI once a permanent has left, CR 608.2h + CR 707.2) and installs a Layer-1 copy effect with a `Duration`.
  - **Forge:** `forge-gui/res/cardsfolder/n/niko_light_of_hope.txt` uses `AB$ ChangeZone` (Exile, `Imprint$ True`) -> `DB$ Clone | Defined$ Targeted | CloneTarget$ Valid Shard.YouCtrl | Duration$ UntilNextEndStep` -> `DB$ DelayedTrigger | Mode$ Phase | Phase$ End of Turn | RememberObjects$ ImprintedLKI`; `forge-gui/res/tokenscripts/c_e_shard_draw.txt` defines the colorless Enchantment — Shard token.
  - **XMage:** `Mage.Sets/src/mage/cards/n/NikoLightOfHope.java` moves target to exile, calls `game.copyPermanent(Duration.UntilNextEndStep, permanent, copyTo.getId(), source, new EmptyCopyApplier())` on controlled `SubType.SHARD` permanents, and registers `AtTheBeginOfNextEndStepDelayedTriggeredAbility` returning the exiled card under owner's control.
- **CR rule & noun:** CR 611.2a & CR 513.1a / 513.2 ("until the next end step" expires as the next end step begins, before "at the beginning of [the] end step" triggers check, and survives Cleanup if created during an end step); CR 608.2h & CR 707.2 (copiable values read from LKI of the permanent as it last existed on the battlefield, including copy layers and X = 0); CR 111.10g (predefined Shard token).
- **Single owner:**
  - `EffectDuration::UntilNextEndStep` appended to `EffectDuration` in `managym/state/src/effect.rs` (same owner as `EndOfTurn`, `EndOfCombat`, `UntilYourNextTurn`).
  - `Game::select_one_or_lki` in `managym/src/flow/resolution.rs` extended for `ObjectSelector::Target(_)` (unifying with `CreateTokenCopy` at `resolution.rs:6489`, returning `permanent_object(id).or_else(|| departed_permanent_lki(id).map(|lki| lki.object))` so `BecomeCopy { of: Target }` reads battlefield LKI after `Move { what: Target, to: Exile }`).
  - Predefined `token.shard` in `managym/cards/data/tokens.json` (`Subtype::Shard` already exists in `managym/state/src/subtype.rs:398`).
- **Managym choice & hot-path design:**
  - In `managym/src/flow/effects.rs`, add `end_next_end_step_effects(&mut self)` expiring `EffectDuration::UntilNextEndStep` and calling `refresh_control_with(Some(true), None)` only when at least one record ended (zero cost when no `UntilNextEndStep` effect is active).
  - Call `self.end_next_end_step_effects()` in `managym/src/flow/tick.rs` inside `StepKind::End` **before** `self.emit(GameEvent::StepStarted { step })` (right beside `expire_end_step_cast_grants`). Thus:
    1. Shards revert to Shards before end-step triggers check (Cranial Insertion `4298#q3`: Shards copying Oblivious Bookworm do NOT trigger at the beginning of your end step!).
    2. When activated *during* an end step, `UntilNextEndStep` does NOT expire in Cleanup (`end_turn_effects` leaves it untouched) and lasts until the beginning of the *next* turn's end step (matching Niko's delayed return trigger).
  - Verify `Effect::Move { what: Target, to: Exile }` followed by `Effect::BecomeCopy { what: Each(Shards you control), of: Target, duration: Some(EffectDuration::UntilNextEndStep) }` followed by `Effect::If { condition: Moved, then: [CreateDelayedTrigger { event: Whenever(BeginningOf(End, AnyPlayer)), frequency: Once, expiry: Never, remember: Moved, program: [Move { what: Remembered, to: Battlefield, owner_control: true }] }] }`:
    - Check whether `Move` to Battlefield returns under **owner's control** (CR 400.7; verify `Move` controller field — e.g. if you gained control of an opponent's creature via Threaten and exiled it with Niko, it must return under its **owner's** control!).
- **Consumer projection:**
  - `Observation` (`ContinuousEffectData.duration` uses `IntoStaticStr` -> `"UntilNextEndStep"`), `ability_description.rs` (`" until the next end step"`), `record_vocabulary.rs` (`EffectDuration::UntilNextEndStep`), `PolicyInput` (both `card_frames` settings project `Modification::Copy` + duration tokens on shared continuous effects and Shard permanent characteristics via `Game::characteristics`), `text_observation`, and `Academy` (continuous-effect badges + Shard card face).
- **Test scenarios:**
  1. Niko ETB creates two colorless Enchantment — Shard tokens; activating a Shard's `{2}, Sacrifice: Scry 1, then draw a card` scries then draws.
  2. Niko activated ability exiles target nonlegendary creature you control, turns Shards you control into copies of it until the next end step, and returns it under its owner's control at the beginning of the next end step (including returning an opponent-owned stolen creature to its owner!).
  3. Illegal target on resolution: ability fizzles, Shards do NOT become copies (Ruling #1).
  4. Copiable values LKI only: counters, tapped state, Auras/Equipment, and non-copy pump effects are NOT copied by Shards (Ruling #2).
  5. Copying a Clone/copy creature: Shards copy the exiled creature's copiable values as it last existed on the battlefield (what the Clone was copying, with `{X}` = 0), NOT the printed Clone card in exile (Ruling #3).
  6. **Cranial Insertion `4298#q3`:** Niko exiles Oblivious Bookworm; Shards become copies of Oblivious Bookworm until the next end step; when your end step begins, Shards revert to Shards BEFORE end-step triggers check, so zero Bookworm triggers fire (and the exiled Bookworm returns via delayed trigger, also without triggering).
  7. Activating Niko *during* an end step: Shards remain copies through Cleanup and revert at the beginning of the *next* turn's end step when the creature returns.
  8. Exiling a creature token with Niko: Shards still copy the token's LKI until next end step; the token ceases to exist in exile and does not return.

---

### 3. Face-down entry & turn-face-up turn history (`TurnCount::FaceDownPermanentsEntered`, `TurnCount::PermanentsTurnedFaceUp`) — Oblivious Bookworm

- **Precedents:**
  - **Phase:** `crates/engine/src/game/triggers.rs` has `GameEvent::TurnedFaceUp` and `TriggerCause::TurnedFaceUp`, but no precedent for per-turn player-history counters for face-down entry / turned-face-up.
  - **Forge:** `forge-gui/res/cardsfolder/o/oblivious_bookworm.txt` uses `Count$ThisTurnEntered_Battlefield_Permanent.YouCtrl+faceDown` plus a static bookkeeping trigger on `Mode$ TurnFaceUp` cleared at upkeep (`SVar:Condition:Count$ImprintedSize/Plus.Y`).
  - **XMage:** `Mage.Sets/src/mage/cards/o/ObliviousBookworm.java` installs `ObliviousBookwormWatcher` (`WatcherScope.GAME`), recording `controllerId` on `EntersTheBattlefieldEvent` when `target.isFaceDown()` and on `TURNED_FACE_UP` events, reset each turn.
- **CR rule & noun:** CR 708.2 (permanent entering the battlefield face down under a player's control) and CR 708.8 (a player turning a permanent face up — via special action or effect; CR 701.40g instant/sorcery reveal stays face down and is NOT turning face up).
- **Single owner:** `TurnCount` in `managym/state/src/ability.rs` + `PlayerTurnHistory` in `managym/src/flow/turn.rs` + `PlayerHistoryFact` in `managym/src/flow/history_reads.rs`:
  - Append `TurnCount::FaceDownPermanentsEntered` and `TurnCount::PermanentsTurnedFaceUp` (never crammed into `KeywordAction`, since neither is a CR 701 keyword action).
  - Add `#[serde(default, skip_serializing_if = "crate::state::is_zero")] #[schemars(with = "u32")] pub face_down_permanents_entered: u16` and `permanents_turned_face_up: u16` to `PlayerTurnHistory`.
  - Add matching `PlayerHistoryFact` bits so `HistoryMask` gates both cache invalidation and `PolicyInput` runtime-fact emission.
- **Managym choice & hot-path design:**
  - Increment `face_down_permanents_entered` in `managym/src/flow/zones.rs` (right beside `land_entered`) whenever `permanent.entered_face_down` is true on battlefield entry (credited to `holder`, covering manifest, manifest dread, cloak, morph/disguise cast face down, etc.; survives even if that permanent later turns face up, changes control, or leaves the battlefield!).
  - Increment `permanents_turned_face_up` in `managym/src/flow/zones.rs::turn_permanent_face_up` right beside `GameEvent::PermanentTurnedFaceUp { permanent: id, by }` (credited to `by`; never incremented when CR 701.40g reveals an instant/sorcery or when `Restriction::CantTurnFaceUp` blocks it).
  - Update `conformance/differential.rs`, `record_vocabulary.rs`, `policy_input/runtime_facts.rs`, `ability_description.rs`, and `turn.rs::count`.
  - Zero digest drift on games with no face-down entries or face-up turns (`skip_serializing_if = "is_zero"`).
  - Oblivious Bookworm composes with zero new `Condition` variants: `Effect::May([DrawCards(1), If(AllOf([CardsDrawnThisWay >= 1, Not(AnyOf([TurnHistory(FaceDownPermanentsEntered) >= 1, TurnHistory(PermanentsTurnedFaceUp) >= 1]))]), [Discard])])`.
- **Consumer projection:**
  - `Observation` (`PlayerData.turn_history` carries both fields, omitted when zero in JSON; check `export_experience_protocol` if `PlayerTurnHistory` appears in `protocol/*.schema.json`!).
  - `PolicyInput` (both `card_frames` settings emit `TurnCount::FaceDownPermanentsEntered` / `TurnCount::PermanentsTurnedFaceUp` runtime facts in `policy_input/runtime_facts.rs` whenever the pool reads those `PlayerHistoryFact` bits).
  - `text_observation` & `ability_description.rs`: renders both `TurnCount` descriptions and `PlayerTurnHistory` fields cleanly (check `tests/semantic/test_text_observation.py -k "label or every_observed_field"`!).
  - `Academy`: receives `turn_history` via `Observation`.
- **Test scenarios:**
  1. End step with neither condition met: declining `May` draws 0 and discards 0; accepting `May` draws 1 then forces discard 1 with no priority window in between (Ruling #1).
  2. A permanent entered face down under your control this turn (via Manifest Dread): accepting `May` draws 1 and skips discard — even if the face-down permanent died before the end step.
  3. You turned a permanent face up this turn (having manifested it on an earlier turn): accepting `May` draws 1 and skips discard.
  4. Negative: opponent manifested dread or turned a permanent face up on your turn — you STILL must discard.
  5. Negative (CR 701.40g): attempting to turn a manifested instant/sorcery face up reveals it without turning it face up — does NOT satisfy Bookworm.
  6. Draw replacement / empty-draw edge: if you accept `May` and draw is replaced (0 cards drawn), `CardsDrawnThisWay == 0` so you do not discard.

---

### 4. Manifest dread keyword-action trigger & graveyard-card capture (`KeywordAction::ManifestDread` + `GameEvent::ManifestedDread`) — Paranormal Analyst

- **Precedents:**
  - **Phase:** `crates/engine/src/game/effects/manifest_dread.rs` resolves CR 701.62a and emits `EffectResolved` (no dedicated `ManifestedDread` trigger event with graveyard cards yet).
  - **Forge:** `forge-game/src/main/java/forge/game/ability/effects/ManifestDreadEffect.java` collects `toGrave` (actual graveyard arrivals) and fires `TriggerType.ManifestDread` with `AbilityKey.Player` + `AbilityKey.Cards` even when the library is empty; `TriggerManifestDread.java` binds `TriggeredCards` for `paranormal_analyst.txt`.
  - **XMage:** `Mage.Sets/src/mage/cards/p/ParanormalAnalyst.java` listens to `GameEvent.EventType.MANIFESTED_DREAD` (`ManifestedDreadEvent::getGraveyardCards`), binds `FixedTargets(graveyardCards)`, retains only those still in `Zone.GRAVEYARD` on resolution, and moves one to hand (prompting only if >1).
- **CR rule & noun:** CR 701.62 (Manifest Dread — keyword action; CR 701.62b triggers fire whenever instructed to manifest dread even with 0 or 1 card in library), CR 400.7 (if the card left the graveyard before resolution, it cannot be put into hand).
- **Single owner:**
  - Append `KeywordAction::ManifestDread` in `managym/state/src/ability.rs` (same owner as `Scry`, `Surveil`, `Connive`, `Investigate`, `Forage`, `Proliferate`).
  - Append `GameEvent::ManifestedDread { player: PlayerId, #[serde(default, skip_serializing_if = "Vec::is_empty")] graveyard_cards: Vec<ObjectId> }` and `EventKind::ManifestedDread` in `managym/src/flow/event.rs`.
  - Add `ReturnAction::ManifestDread { player: PlayerId, bind_moved: bool }` (or extend `ReturnAction::Manifested`) in `managym/src/flow/decision.rs` so `Effect::ManifestDread` emits `GameEvent::ManifestedDread` AFTER both the face-down entry batch and the graveyard move batch complete, capturing ONLY the `ObjectId`s whose committed `EventResult::Moved` actually arrived in `ZoneType::Graveyard` (and emitting with `graveyard_cards: Vec::new()` on 0-card and 1-card libraries!).
- **Managym choice & hot-path design:**
  - Exact execution order for `Effect::ManifestDread` (`resolution.rs:7658` and `decision.rs:5905`):
    - 0-card library: clear `moved` if `bind`, emit `GameEvent::ManifestedDread { player, graveyard_cards: Vec::new() }`, process game events.
    - 1-card library: push a child frame with `face_down_batch` returning via `ReturnAction::ManifestDread { player, bind_moved }` -> parent receives `moved`, emits `GameEvent::ManifestedDread { player, graveyard_cards: Vec::new() }`, processes game events.
    - 2-card library: `Decision::ManifestDread` lets player pick which card to manifest -> child frame runs `face_down_batch` (`ReturnAction::Manifested`) -> parent frame runs graveyard batch with `EventBinding::ThisWay` (recording only actual `ZoneType::Graveyard` arrivals, NOT exiled cards under Leyline of the Void!) -> wrapper/completion emits `GameEvent::ManifestedDread { player, graveyard_cards }` and propagates `moved` back to caller (keeping `Dissection Tools` and `Threats Around Every Corner` byte-identical in behavior!).
  - In `managym/src/flow/triggers.rs`:
    - `keyword_action_event(KeywordAction::ManifestDread) => EventKind::ManifestedDread`
    - `performed_action(GameEvent::ManifestedDread { player, .. }) => Some((*player, KeywordAction::ManifestDread))`
    - `member_remembered`: for `TriggerMember::Event` + `GameEvent::ManifestedDread { graveyard_cards, .. }`, return `graveyard_cards.clone()` (so `ObjectSelector::Remembered` on Paranormal Analyst gets exact graveyard `ObjectId`s!).
  - Paranormal Analyst composes purely from `TriggerCondition::Performs { who: You, any_of: [ManifestDread] }` + `SelectCards { from: Matching(Remembered, in_zone: Graveyard, owned_by: You), min: 1, max: 1, effects: [Move(Selected, Hand)] }`.
- **Consumer projection:**
  - `Observation` (`recent_events`, `TriggerOccurrence` with `remembered` graveyard card), `PolicyInput` (`policy_input/execution.rs` for `GameEvent::ManifestedDread`, `record_vocabulary.rs` witness, `public_facts.rs`, `effect_execution.rs`, `presentation_lines.rs`), `text_observation` (`ability_description.rs` `"manifest dread"` / `"manifests dread"` / `"manifested dread"`), `Academy`, and `known_decklist` (the graveyard card is already public once put into the graveyard; the manifested card stays private!).
- **Test scenarios:**
  1. Normal 2-card manifest dread with Paranormal Analyst on battlefield: manifested card enters face down, other card hits graveyard, Paranormal Analyst triggers and puts that exact card into hand.
  2. 1-card library and 0-card library: Paranormal Analyst STILL triggers (goes on stack), resolves and puts nothing into hand (Rulings #3, #4).
  3. Replacement effect (Leyline of the Void / Rest in Peace): the other card is exiled instead of entering the graveyard -> Paranormal Analyst still triggers, puts nothing into hand (Ruling #12a).
  4. Graveyard card leaves graveyard in response (e.g. instant-speed exile from graveyard, or two Paranormal Analysts resolving in sequence): trigger resolves and puts nothing into hand (Ruling #12b, CR 400.7).
  5. Existing manifest-dread callers (`Dissection Tools` attaching to `Moved`) remain intact after wrapping completion with `GameEvent::ManifestedDread`.
  6. Reuse verified shared manifest-dread witnesses from `dsk.manifest_dread` for Analyst's 15 shared generic manifest-dread rulings (checking each one against the catalog, see Oracle rulings table below).

---

### 5. Distinct-power selection (`distinct_powers` on `SelectObjects`) — Rip, Spawn Hunter

- **Precedents:**
  - **Phase:** No precedent for `WithDifferentPowers` in `crates/engine/src/game/effects/reveal_top.rs` or `types/ability.rs`.
  - **Forge:** `forge-gui/res/cardsfolder/r/rip_spawn_hunter.txt` uses `DB$ Dig | DigNum$ X | ChangeNum$ Any | WithDifferentPowers$ True | ChangeValid$ Creature,Vehicle | RestRandomOrder$ True | ForceRevealToController$ True`; `DigEffect.java` iteratively prompts `chooseSingleEntityForEffect`, filtering remaining candidates by `Card.powerNE<choice.getNetPower()>`.
  - **XMage:** `Mage.Sets/src/mage/cards/r/RipSpawnHunter.java` uses `RipSpawnHunterTarget` (`min = 0, max = MAX_VALUE`, `Creature || Vehicle`), whose `canTarget` rejects any candidate whose `card.getPower().getValue()` equals an already-chosen card's power; remaining revealed cards go to bottom of library in random order.
- **CR rule & noun:** CR 208.3 (power of creature and Vehicle cards in zones other than the battlefield), CR 604.3 (characteristic-defining abilities define power in all zones), CR 608.2c & CR 701.20a (reveal top X cards, choose any number of matching cards with different powers, put the rest on the bottom in a random order), CR 603.4 & CR 608.2h (Survival intervening-if and LKI power when Rip leaves before resolution).
- **Single owner:** `Effect::SelectObjects` (`managym/state/src/ability.rs`) and `Decision::SelectObjects` (`managym/src/flow/decision.rs`), alongside `distinct_names: bool`:
  - Add `#[serde(default, skip_serializing_if = "std::ops::Not::not")] pub distinct_powers: bool` (keeping `distinct_names` unchanged on `0.4.x` so every existing card's JSON, tokens, and digests are untouched).
- **Managym choice & hot-path design:**
  - **CRITICAL:** Compute candidate power using `Game::object_pt(object).0` (`managym/src/flow/statics.rs:2175`), NOT `selection_power` (`decision.rs:2574`, which returns `0` for all off-battlefield cards!). `Game::object_pt` handles printed power on Creature cards, printed power on Vehicle cards (CR 301.7b), negative/zero powers, and `*/*` CDAs (CR 604.3).
  - In `managym/src/flow/resolution.rs` (`Effect::SelectObjects`): when `distinct_powers` is true, compute `available` as the count of distinct `self.object_pt(object).0` values among `candidates` (just like `distinct_names` counts distinct names).
  - In `managym/src/flow/decision.rs` (`available_selections`): when `distinct_powers` is true, collect chosen powers into a small `Vec<i32>` / `HashSet<i32>` and filter out any candidate whose `self.object_pt(object).0` is already chosen. Once `available_selections` is empty, `SelectObjects` finishes automatically (no trivial Finish prompt).
  - Verify `Effect::SelectObjects` with `from: CardsThisWay` after `Effect::Reveal { what: LibraryTop(X) }`: `library_look` already returns `Some(LibraryLook::Revealed)` so both players see the revealed cards; verify `origin` when `look.is_some()` is `SelectionOrigin::Library` (or keep `Milled` only when not in library) so `decision_context` / `text_observation` labels the prompt accurately as revealed library cards rather than milled cards.
  - Rip composes directly as:
    - `condition`: `{"when": "BeginningOf", "step": "SecondMain", "whose": "You"}`
    - `intervening_if`: `"SourceTapped"`
    - `program`:
      1. `{"effect": "Reveal", "what": {"LibraryTop": {"value": "Property", "of": "This", "property": "Power"}}}`
      2. `{"effect": "SelectCards", "from": "CardsThisWay", "predicate": {"any_of": [{"card_type": "Creature"}, {"subtype": "Vehicle"}]}, "min": 0, "max": {"value": "Objects", "of": "CardsThisWay"}, "distinct_powers": true, "effects": [{"effect": "Move", "what": "Selected", "to": "Hand"}, {"effect": "Move", "library_end": "BottomRandom", "what": "Unselected", "to": "Library"}], "if_declined": [{"effect": "Move", "library_end": "BottomRandom", "what": "Unselected", "to": "Library"}]}`
  - Verify `EffectValue::Property { of: This, property: Power }` reads Rip's LKI power when Rip leaves the battlefield (tapped) before its trigger resolves (Ruling #2).
- **Consumer projection:**
  - `Observation` (`DecisionContext` shows revealed library pool and remaining eligible offers), `PolicyInput` (add `AskTerm::DistinctPowers => field("distinct_powers")` in `policy_input/words.rs` and `policy_input/choices.rs` for both `card_frames` settings), `text_observation` (`ability_description.rs` `" with different powers"`), `record_vocabulary.rs` witness, `observability.rs`, `Academy`, and `known_library` (revealed cards are publicly known before selection; cards put on bottom in random order clear public offset knowledge when >1 card moves).
- **Test scenarios:**
  1. Tapped Rip (power 4) at second main phase reveals top 4: picking a 2-power creature excludes a 2-power Vehicle from subsequent offers while still offering a 3-power Vehicle and Finish; chosen cards go to hand, rest go to bottom in random order.
  2. Declining (choosing 0 cards) still reveals the top X cards and puts all X on the bottom of the library in random order; X = 0 (shrunk Rip) reveals 0 cards cleanly.
  3. Dynamic X determined once on resolution: pumping Rip before resolution increases X (Ruling #1).
  4. Rip leaves battlefield while tapped before resolution: trigger still resolves using Rip's last-known power on the battlefield (Rulings #2, #6).
  5. Rip untapped at start of second main phase -> does not trigger (Ruling #4); Rip tapped at start then untapped in response -> intervening-if fails, does nothing (Ruling #5).
  6. Additional main phase (3rd main phase via extra combat + main) -> Survival does NOT trigger a second time (Ruling #3).
  7. Off-battlefield CDA power (e.g., `*/*` creature card in library): power is evaluated dynamically via `object_pt`, colliding with a same-power creature/Vehicle and distinct from a different-power one.

---

## Slices

All 5 cards live in `managym/cards/data/dsk.json` (plus `token.shard` in `managym/cards/data/tokens.json`) and their card tests live in `managym/cards/tests/cards/dsk.rs` (mounted by test root `--test d_g`, filter `dsk::`).
No symbols are deleted in any slice (`Deleted symbols: None`).

### `slice-1` — Marvin, Murderous Mimic (`InheritedAbilitySource::Battlefield`)
**DONE (pass 1, commit follows in git log: "Add Marvin, Murderous Mimic").** `InheritedAbilitySource::Battlefield{who,different_name}` + layered-view donor scan in `layers.rs` + `StateReads::inherited_abilities(source,..)` reads ABILITIES|CONTROL|NAME (CR 613.8 ordering via existing read/write masks; no `InheritedFingerprint` needed so far). Tests `dsk::marvin_*` (2) pass. Still owed in later passes: Layer-6 dependency tests (Unable to Scream / Equipment grant), same-name/face-down, two-donors-independent, hand/graveyard-only exclusion, self-reference (Floodpits Drowner), `record_vocabulary`/observability witness, catalog format (`MANAGYM_CARDS_FORMAT=write`), printings/rulings. Next: slice-2 (Niko).
- **Engine edits:** `managym/state/src/card.rs` (`InheritedAbilitySource::Battlefield`), `managym/src/compiler/facts.rs` (`StateReads::inherited_abilities`), `managym/src/flow/mana/profile.rs`, `managym/src/flow/layers.rs` (`Operation::InheritedActivated` battlefield donors + sequential donor slots + `ResolvedValue::InheritedFingerprint` for CR 613.8 dependency detection), `managym/src/agent/ability_description/static_ability.rs`, `managym/src/agent/record_vocabulary.rs`.
- **Card edit:** Add `dsk.marvin_murderous_mimic` to `managym/cards/data/dsk.json`; format via `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog`.
- **Tests:**
  - Engine unit tests in `managym-engine` (`layers::` tests for Layer 6 dependency ordering with `LoseAllAbilities` / `GrantActivated` / mutual Marvin-copy loop + zero-overhead non-Marvin board check).
  - Card tests in `managym/cards/tests/cards/dsk.rs` (root `--test d_g`, filter `dsk::marvin_`) covering all 3 Marvin Oracle rulings + Scenarios 1–7 above.
- **Focused verification (under locks + `perl -e 'alarm 290; exec @ARGV' --`):**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib layers::`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test d_g dsk::marvin_`
- **Deleted symbols:** None.

### `slice-2` — Niko, Light of Hope (`EffectDuration::UntilNextEndStep`, `Target` LKI in `BecomeCopy`, `token.shard`)
**DONE (pass 2, commit follows in git log).** 4 tests `dsk::niko_*` pass (scry/draw Shard, copy+revert before end-step triggers+return, fizzle, end-step activation survives cleanup); catalog passes (added Niko to `definitions.rs` delayed-trigger v11 list). Still owed: stolen-creature returns to owner, creature-token exile, Clone-LKI ruling, counters-not-copied; observability witness for UntilNextEndStep; Cranial `4298#q3` test goes in slice-3 with Bookworm.
- **Engine edits:** `managym/state/src/effect.rs` (`EffectDuration::UntilNextEndStep`), `managym/src/flow/effects.rs` (`end_next_end_step_effects`), `managym/src/flow/tick.rs` (expire `UntilNextEndStep` at start of `StepKind::End` before `StepStarted`), `managym/src/flow/resolution.rs` (`select_one_or_lki` handles `ObjectSelector::Target(_)` via `departed_permanent_lki`), `managym/src/agent/ability_description.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/src/agent/observation.rs` (verify `IntoStaticStr` projection).
- **Card edits:** Add `token.shard` to `managym/cards/data/tokens.json` (verify exact `text_box` vs Scryfall `tdsk #2`) and `dsk.niko_light_of_hope` to `managym/cards/data/dsk.json`.
- **Tests:**
  - Engine tests in `managym-engine` (`resolution_tests::` for `UntilNextEndStep` expiry ordering before `StepStarted(End)` and survival through Cleanup when created during End step).
  - Card tests in `managym/cards/tests/cards/dsk.rs` (root `--test d_g`, filter `dsk::niko_`) covering all 3 Niko Oracle rulings + Shard activation + stolen creature returning under owner's control + token exile + end-step activation.
- **Focused verification:**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test d_g dsk::niko_`
- **Deleted symbols:** None.

### `slice-3` — Oblivious Bookworm (`TurnCount::FaceDownPermanentsEntered` & `PermanentsTurnedFaceUp`)
**DONE (pass 3, commit 640c1dc59 + public_api follow-up).** 6 `dsk::oblivious_bookworm_*` + `niko_exiling_oblivious_bookworm_does_not_trigger_shards_at_end_step` pass; catalog 68/68 (after `MANAGYM_CARDS_FORMAT=write`); protocol schema regenerated; `public_api.json` hand-edited (uv env unsynced here — run `public_api.py check` at handoff); `judge_qa.jsonl` 4298#q3 row added but `judge_qa_census.py check` reports it stale until printings/fixtures refresh (handoff). Owed: Bookworm Ruling #1 witness `oblivious_bookworm_draw_and_discard_resolve_without_priority_window`, CR 701.40g instant/sorcery negative, `text_observation` pytest, policy-input runtime fact test, differential history test.
- **Engine edits:** `managym/state/src/ability.rs` (`TurnCount::FaceDownPermanentsEntered`, `TurnCount::PermanentsTurnedFaceUp`), `managym/src/flow/turn.rs` (`PlayerTurnHistory` fields with `skip_serializing_if = "is_zero"` + `count`), `managym/src/flow/history_reads.rs` (`PlayerHistoryFact` bits + `count_reads`), `managym/src/flow/zones.rs` (record on face-down entry and on successful `turn_permanent_face_up`), `managym/src/policy_input/runtime_facts.rs`, `managym/src/agent/ability_description.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/src/conformance/differential.rs`, and `protocol/` schema export check if `PlayerTurnHistory` is embedded in experience schemas.
- **Card edit:** Add `dsk.oblivious_bookworm` to `managym/cards/data/dsk.json`.
- **Tests:**
  - Card tests in `managym/cards/tests/cards/dsk.rs` (root `--test d_g`, filter `dsk::oblivious_bookworm_`) covering Bookworm's Oracle ruling #1, face-down entry (including after departure), turned face up, opponent negative, CR 701.40g instant/sorcery negative, AND **Cranial Insertion Q&A `4298#q3`** (`niko_exiling_oblivious_bookworm_does_not_trigger_shards_at_end_step` — linked in `managym/tests/fixtures/judge_qa.jsonl`!).
- **Focused verification:**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test d_g dsk::oblivious_bookworm_ -- dsk::niko_`
- **Deleted symbols:** None.

### `slice-4` — Paranormal Analyst (`KeywordAction::ManifestDread` & `GameEvent::ManifestedDread`)
**DONE (pass 4, commit follows).** Implemented via `complete_with_event(ManifestedDread)` pushed at the start of `Effect::ManifestDread` (no new ReturnAction); milled batch now `EventBinding::ThisWay`, graveyard cards filtered by actual zone at pop, `moved` copied back only when the caller reads it. `dsk::` 663/663, catalog 68/68. Owed for Analyst: Leyline-of-the-Void witness, graveyard-card-left-before-resolution witness, two-Analysts, protocol schema regen / `public_api.py check` for `GameEvent::ManifestedDread`, `ManifestDread` fact in runtime_facts/history reads (not added; turn history returns false), observability witness.
- **Engine edits:** `managym/state/src/ability.rs` (`KeywordAction::ManifestDread`), `managym/src/flow/event.rs` (`GameEvent::ManifestedDread`, `EventKind::ManifestedDread`), `managym/src/flow/decision.rs` & `managym/src/flow/resolution.rs` (emit `ManifestedDread` after 0/1/2-card manifest dread with actual `ZoneType::Graveyard` arrivals while preserving `moved`), `managym/src/flow/triggers.rs` (`keyword_action_event`, `performed_action`, `member_remembered`), `managym/src/agent/{ability_description,effect_execution,observation,public_facts,record_vocabulary}.rs`, `managym/src/flow/{interchangeable,presentation_lines}.rs`, `managym/src/policy_input/execution.rs`, `managym/src/state/hash/frame.rs` (if new `ReturnAction` variant).
- **Card edit:** Add `dsk.paranormal_analyst` to `managym/cards/data/dsk.json`.
- **Tests:**
  - Card tests in `managym/cards/tests/cards/dsk.rs` (root `--test d_g`, filter `dsk::paranormal_analyst_`) covering Analyst Rulings #3, #4, #12 (normal return, 1-card & 0-card library still triggers, Leyline of the Void replacement, graveyard card removed before resolution, two Analysts), plus regression check on `dsk::dissection_tools_`.
- **Focused verification:**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test d_g dsk::paranormal_analyst_ dsk::manifest_dread dsk::dissection_tools_`
- **Deleted symbols:** None.

### `slice-5` — Rip, Spawn Hunter (`distinct_powers` on `SelectObjects`) + Final Handoff Checks
- **Engine edits:** `managym/state/src/ability.rs` (`SelectObjects.distinct_powers`), `managym/src/flow/decision.rs` (`Decision::SelectObjects.distinct_powers`, `available_selections` via `Game::object_pt(object).0`), `managym/src/flow/resolution.rs` (`available` distinct-power count via `object_pt`, `SelectionOrigin::Library` when `look.is_some()` on `CardsThisWay`), `managym/src/policy_input/{choices,words}.rs` (`AskTerm::DistinctPowers`), `managym/src/agent/{ability_description,record_vocabulary}.rs`, `managym/cards/tests/cards/observability.rs` (witness coverage for `distinct_powers`, `UntilNextEndStep`, `InheritedAbilitySource::Battlefield`, `KeywordAction::ManifestDread`, new `TurnCount`s).
- **Card edit:** Add `dsk.rip_spawn_hunter` to `managym/cards/data/dsk.json`.
- **Tests:**
  - Card tests in `managym/cards/tests/cards/dsk.rs` (root `--test d_g`, filter `dsk::rip_spawn_hunter_`) covering all 6 Rip Oracle rulings + Vehicle power + CDA power + decline puts all revealed cards on bottom in random order + `X <= 0`.
  - Policy-input & text-observation tests verifying both `card_frames=False` and `card_frames=True` for the new `AskTerm::DistinctPowers`, `TurnCount` facts, and `UntilNextEndStep`.
- **Metadata, fixtures, & ledgers:**
  - Format catalog: `MANAGYM_CARDS_FORMAT=write cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog`
  - Rebuild extension under locks: `uv run python scripts/build_managym_extension.py`
  - Refresh printings & Scryfall fixture using local snapshot:
    - `uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
    - `uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  - Record all 30 Oracle rulings in `managym/tests/fixtures/oracle_rulings/dsk.jsonl` and link Cranial Insertion `4298#q3` in `managym/tests/fixtures/judge_qa.jsonl`.
- **Card-batch handoff checks (all must pass at tested commit; run Rust commands under locks + `alarm 290`):**
  1. `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
  2. `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`
  3. `(cd managym && cargo test -p managym-cards --test d_g dsk::)`
  4. `(cd managym && cargo test -p managym --test conformance_tests)`
  5. `(cd managym && cargo test -p managym-cards --lib printings::)`
  6. `(cd managym && cargo test -p managym-cards --test catalog)`
  7. `(cd managym && cargo test -p managym-cards --test observability)`
  8. `(cd managym && cargo test -p managym-engine --lib record_vocabulary)` + `effect_execution`
  9. `(cd managym && cargo test -p managym --test rules_tests oracle_rulings)`
  10. `(cd managym && cargo test -p managym --test rules_tests mechanic_rulings -- --nocapture)`
  11. `(cd managym && cargo test -p managym --test rules_tests cr_citations)`
  12. `(cd managym && cargo test -p managym-engine --lib state_edit)`
  13. `uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
  14. `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
  15. `uv run --no-project python scripts/rulings_census.py --set dsk`
  16. `uv run --no-project python scripts/judge_qa_census.py check`
  17. `uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
  18. `uv run --extra dev pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`
  19. Changed-card semantic conformance coverage (`scripts/select_changed_cards.py` -> `semantic_conformance coverage --cards ... --seed 24301 --max-commands 128`).
- **Deleted symbols:** None.

---

## Authoritative rulings plan (30 Scryfall rulings + 1 Judge Q&A)

Every ruling fetched from Scryfall (`2024-09-20`, `wotc`). After refreshing printings, run `uv run --no-project python scripts/rulings_census.py --set dsk --dump-missing` to confirm exact hashes and join into `managym/tests/fixtures/oracle_rulings/dsk.jsonl`.

### Marvin, Murderous Mimic (3 rulings)
1. **Activated abilities only (not triggered/static; keyword activated abilities included)** -> new witness `cards::dsk::marvin_gains_only_activated_abilities_of_differently_named_controlled_creatures`
2. **Self-name references refer to Marvin (e.g. Floodpits Drowner shuffles Marvin)** -> new witness `cards::dsk::marvin_self_reference_acts_on_marvin_not_donor`
3. **Donor leaving after activation does not stop Marvin's stacked ability** -> new witness `cards::dsk::marvin_activation_resolves_after_donor_leaves_battlefield`

### Niko, Light of Hope (3 rulings)
1. **Illegal target on resolution: ability fizzles, Shards do not become copies** -> new witness `cards::dsk::niko_illegal_target_does_not_copy_onto_shards`
2. **Shards copy battlefield LKI copiable values only (not tapped, counters, Auras/Equipment, non-copy mods)** -> new witness `cards::dsk::niko_shards_copy_lki_copiable_values_without_counters_or_pump`
3. **Exiled creature was copying something else -> Shards copy those copiable values (X = 0)** -> new witness `cards::dsk::niko_exiling_clone_copies_clones_copiable_values_with_x_zero`

### Oblivious Bookworm (1 ruling)
1. **Once ability begins resolving, too late to put face-down permanent in or turn face up to avoid discard** -> new witness `cards::dsk::oblivious_bookworm_draw_and_discard_resolve_without_priority_window`

### Paranormal Analyst (17 rulings)
- **Rulings #1–2, #5–11, #13–17 (14 generic manifest-dread rulings):** Already classified on `dsk.manifest_dread` / `dsk.abhorrent_oculus` in `managym/tests/fixtures/oracle_rulings/dsk.jsonl` (10 `tested` reusing their existing verified witnesses, 3 `needs` for `forced-turn-face-up` / `disguise`+`morph` / `face-down-reveals`+`face-down-spells` — check current catalog before keeping any `needs` — and 1 `out-of-scope` for `table procedure` physical markers).
- **Ruling #3 (1 card in library -> manifest it with no option to graveyard; 0 cards -> do nothing)** -> verified witness `cards::dsk::paranormal_analyst_triggers_on_one_or_zero_library_cards_and_does_nothing` (also covers existing `dsk::manifest_dread_resolves_with_one_or_zero_library_cards`).
- **Ruling #4 ("Whenever you manifest dread" still triggers with <=1 card in library)** -> new witness `cards::dsk::paranormal_analyst_triggers_on_one_or_zero_library_cards_and_does_nothing`.
- **Ruling #12 (no card put into graveyard e.g. Leyline of the Void, or card left graveyard before resolution -> still triggers, returns nothing)** -> new witness `cards::dsk::paranormal_analyst_returns_nothing_when_replaced_or_card_leaves_graveyard`.

### Rip, Spawn Hunter (6 rulings)
1. **X is determined once as ability resolves** -> new witness `cards::dsk::rip_spawn_hunter_determines_x_once_on_resolution`
2. **Rip leaves battlefield while tapped before resolution -> uses last-known power on battlefield** -> new witness `cards::dsk::rip_spawn_hunter_departed_while_tapped_uses_lki_power`
3. **Survival triggers only on the second main phase, never 3rd/4th main phases** -> new witness `cards::dsk::rip_spawn_hunter_does_not_trigger_on_third_main_phase`
4. **Untapped when second main phase begins -> does not trigger** -> new witness `cards::dsk::rip_spawn_hunter_untapped_does_not_trigger_and_untapping_fizzles`
5. **Tapped at trigger time, untapped on resolution -> does nothing (CR 603.4)** -> new witness `cards::dsk::rip_spawn_hunter_untapped_does_not_trigger_and_untapping_fizzles`
6. **Leaves battlefield before resolution -> uses LKI tapped/untapped status** -> new witness `cards::dsk::rip_spawn_hunter_departed_while_tapped_uses_lki_power`

### Newly in-scope Cranial Insertion Judge Q&A
- **`4298#q3` (`2024-10-07`, `["Niko, Light of Hope", "Oblivious Bookworm"]`):** Shards that became copies of Oblivious Bookworm "until the next end step" stop being copies as the end step begins (CR 513.1a / 611.2a), before "at the beginning of your end step" triggers check, so none of the Shards trigger Oblivious Bookworm's ability. Witness: `cards::dsk::niko_exiling_oblivious_bookworm_does_not_trigger_shards_at_end_step` (register in `managym/tests/fixtures/judge_qa.jsonl`).

---

## Stress shapes (for `card-perf`)

1. **Marvin Layer-6 donor scan & dependency probe:**
   - **Cards:** `Marvin, Murderous Mimic` + `N` controlled creatures with activated abilities (e.g., Llanowar Elves / Floodpits Drowner / Equipment granting activated abilities), plus a variant with `M` differently-named Marvin copies (`Mirror Box` + clone) and `Unable to Scream`.
   - **Step:** Priority / Layer 6 board rebuild (`Game::layer_board` / `next_effects` dependency probe + legal action enumeration).
   - **Growth axis:** `N = 8, 32, 64` donor creatures and `M = 1, 4` Marvin-like hosts; watch `Instruction` / `ResolvedValue::InheritedFingerprint` work, `EffectiveActivation` vector allocations, and whether ordinary non-Marvin boards stay at 0 extra instructions.
2. **Niko Shard copy fan-out & end-step expiry:**
   - **Cards:** `Niko, Light of Hope` + `N` Shard tokens copying a creature with activated/triggered abilities.
   - **Step:** Resolving Niko's `{2}, {T}` activation (`Effect::BecomeCopy` installing `N` `Modification::Copy` continuous effects with `EffectDuration::UntilNextEndStep`), Layer 1 rebuilds during the turn, and bulk expiry at `StepKind::End`.
   - **Growth axis:** `N = 8, 32, 64` Shard tokens; watch `CopyEffect` cloning, `layer_board` rebuilds, and `end_next_end_step_effects` invalidation.
3. **Rip high-power distinct-power library selection:**
   - **Cards:** `Rip, Spawn Hunter` pumped to power `X` over a library full of creatures and Vehicles with varied powers (including duplicates and `*/*` CDAs).
   - **Step:** Resolving Rip's Survival trigger (`Effect::Reveal` + `Decision::SelectObjects { distinct_powers: true }` across up to `K` sequential picks).
   - **Growth axis:** `X = 10, 30, 50` revealed cards; watch `available_selections` calling `Game::object_pt` per candidate on each pick and `PolicyInput` encoding of `LibraryLook::Revealed` + `AskTerm::DistinctPowers`.
4. **Manifest dread trigger fan-out:**
   - **Cards:** `N` copies of `Paranormal Analyst` + repeated `Manifest Dread` spells/triggers.
   - **Step:** `Decision::ManifestDread` completion -> `GameEvent::ManifestedDread` -> trigger matching & `Remembered` capture -> resolution.
   - **Growth axis:** `N = 4, 16, 32` Paranormal Analysts; verify `graveyard_cards` clone/trigger-matching stays linear and zero-allocation on non-manifest-dread events.


## Slice-5 pass 1 (committed): distinct_powers field/decision/resolution/AskTerm/description + Rip card + 3 tests (offers/decline/untapped); dsk:: 666/666, catalog 68/68, observability 122/122.
Still owed: Rip rulings witnesses (LKI power on leave, pump before resolution, tapped-then-untapped, extra main), `record_vocabulary.rs` witness for distinct_powers, text_observation pytest, public_api.py check/protocol schema, printings refresh, rulings census, judge_qa census, clippy, plus Analyst/Bookworm owed witnesses and handoff checks.

## Slice-5 pass 2 (committed): Rip witnesses for pump-before-resolution (X=6) and LKI power when Rip leaves; d_g rip 5/5.
Pass 3 (committed): Analyst+Leyline witness. Still owed: Rip tapped-then-untapped response, `*/*` CDA library witness, record_vocabulary distinct_powers witness; Analyst left-graveyard/two-Analysts/observability witnesses; Bookworm no-priority-window; CR 701.40g negative; policy-input + differential tests; then handoff checks (extension rebuild, printings/fixture refresh, coverage report, rulings/judge_qa census, public_api, text_observation pytest, clippy).

Pass 4 (committed): Analyst left-graveyard + two-Analysts witnesses, Rip untapped-in-response, Tarmogoyf `*/*` CDA library witness; d_g analyst/rip 12/12. Still owed: Analyst observability, Bookworm no-priority-window, record_vocabulary distinct_powers witness, CR 701.40g negative, policy-input/differential tests, then handoff checks (none run). Note: the two-Analysts test only asserts the milled card ends in hand (settle resolves the stack, so no mid-stack count).
Pass 5 (committed): CR 701.40g Bookworm negative. Still owed: Bookworm no-priority, Analyst observability, record_vocabulary distinct_powers witness, policy-input/differential tests, handoff checks.
Pass 6 (committed): distinct_powers true witness (observability 122/122). Still owed: Bookworm no-priority, Analyst observability, policy-input/differential, handoff checks.
Pass 7 (in progress): policy_input is a private engine module and cards tests cannot reach it, so AskTerm::DistinctPowers needs an engine-side test in managym/src/policy_input/tests.rs (build a Decision::SelectObjects with distinct_powers via a resolution fixture) or a Python policy test that drives Rip through an attack to second main (heavy). Started extension rebuild, then refresh_printings/refresh_card_fixture (both need the extension).
Pass 7 (committed): extension rebuilt; printings (dsk only; cn2/eoe snapshot drift reverted) + Scryfall fixture refreshed; coverage.py report clean; 4 new witnesses (marvin self-ref, niko clone copy, niko LKI no counters, bookworm no-priority) 18/18 in d_g; oracle_rulings/dsk.jsonl +30 rows, census 0 missing; judge_qa 4298#q3 row removed (dsk not in census SETS) and check clean.
Still owed: AskTerm::DistinctPowers policy test (policy_input is private; needs engine-side test in managym/src/policy_input/tests.rs or Python test driving Rip to second main), Analyst observability witness, then remaining handoff checks: public_api.py check, text_observation pytest, tests/model pytest set, clippy, engine lib tests (record_vocabulary/effect_execution/state_edit), rules_tests (oracle_rulings, mechanic_rulings, cr_citations), catalog/printings/observability/conformance tests, infra pytest, changed-card semantic conformance.
Pass 8 (committed): AskTerm::DistinctPowers policy_input test added and passing. Still owed: Analyst observability witness; handoff checks (public_api.py check, clippy, text_observation + tests/model pytest, engine lib tests record_vocabulary/effect_execution/state_edit, rules_tests oracle_rulings/mechanic_rulings/cr_citations, catalog/printings/observability/conformance, infra pytest, changed-card semantic conformance).

Pass 9 (committed): Analyst catalog-token witness; Shard token text now "this enchantment" (conformance fix); managym/__init__.pyi declares face_down_permanents_entered/permanents_turned_face_up (public_api check clean). Green: observability 123, d_g niko, rules_tests oracle/mechanic/cr_citations (needs --features managym-test-support/fixtures), conformance_tests, printings, catalog, engine lib record_vocabulary/effect_execution/state_edit/policy_input 283, test_pinned_pilot. Deferred to CI: tests/semantic/test_text_observation.py (venv lacks fastapi), infra pytest, clippy (pre-existing style warnings).

---

## Review targets

Updated by `card-review` pass 3 at HEAD `3eac0afbd` (concept pass skipped — no new rules type, variant, flag, token kind, `Command`, or decision shape since pass 2; all cross-consumer checks re-verified green). All pass 2 targets are **met**:

1. **Met — Marvin inherited `AbilityKey` slot stability & `AttachedGrant` preservation (`managym/src/flow/layers.rs`):** `apply` restores per-donor `ability.slot = slot` under `key.donated_by(donor)` and preserves `attachment: ability.acquired.and_then(|grant| grant.attachment)` (lines 4325–4345); `inherited_fingerprint` uses `eval.controller(me)` (line 2544).
2. **Met — Directed Marvin tests (`managym/cards/tests/cards/dsk.rs`):** Added `marvin_inherited_ability_identity_survives_an_earlier_donor_dying`, `marvin_inherits_a_later_attached_fishing_pole_ability` (verifies `Grantor` tap + Bait counter + `capture_decision` `PolicyInput` projection), `marvin_inherits_crew_from_a_crewed_smugglers_copter`, `marvin_copy_of_marvin_and_nameless_creature_donate_nothing`, and `marvin_does_not_inherit_hand_only_cycling`; `marvin_two_identical_donors_grant_two_independent_abilities` asserts distinct `(acquired.key, slot)` identities.
3. **Met — Analyst left-graveyard test, Niko ruling `80c0abd3f8dd`, `UntilNextEndStep` text_observation assertion, and fresh-extension re-verification:**
   - `paranormal_analyst_returns_nothing_when_the_milled_card_left_the_graveyard` asserts `stack_objects.len() == 1` before exiling `milled_now` and resolving the trigger.
   - `managym/tests/fixtures/oracle_rulings/dsk.jsonl` ruling `80c0abd3f8dd` cites `cards::dsk::niko_exiling_a_clone_of_an_x_creature_copies_it_with_x_zero`.
   - `tests/semantic/test_text_observation.py::test_until_next_end_step_duration_is_phrased` verifies `"until the next end step: "`.
   - Verified at HEAD `3eac0afbd` (native extension rebuilt): `cargo fmt --check`, `d_g` DSK 6b tests (41/41), `managym-engine --lib` `layers::`/`policy_input::`/`record_vocabulary`/`effect_execution`/`state_edit` (296/296), `catalog` (68/68), `observability` (123/123), `rules_tests` `oracle_rulings`/`mechanic_rulings`/`cr_citations` (6/6), `conformance_tests` (6/6), `printings::` (4/4), `semantic_conformance coverage` on the 5 DSK 6b cards (5 cases / 1024 commands, 0 failures), `scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv` (5/5 Ready, 0 Problems), `scripts/rulings_census.py --set dsk` (1028 tested, 0 missing, 0 stale), `scripts/judge_qa_census.py check` (0 missing, 0 stale), `scripts/public_api.py check`, `tests/semantic/test_text_observation.py` (254/254), and `tests/infra/{test_check_scryfall,test_card_coverage_audit}.py` + `tests/model/{test_input_readings,test_admission,test_pinned_pilot}.py` (98/98). Deferred to CI: `cargo clippy --workspace --all-targets --all-features` and Academy UI vitest.

## Review-fix pass 1 (committed)
Target 1 done (Bookworm Human Wizard 2/3; mana cost stays canonical {U}{G}, the plan's {G}{U} is rejected by the authoring parser and check_scryfall does not flag it). Target 3 done (text_observation/inspect.ts/types.ts + choices.rs if_declined + policy_input test). Still owed: extension rebuild + test_check_scryfall rerun, target 2 (Marvin layers.rs InheritedFingerprint + slots + tests), target 4 (ruling witnesses d1eb069ca1dd/2341bf1c3af0/7ba80c11d6e6, Niko scenarios, semantic conformance).

## Deferred findings

For `ship-review` (non-blocking in this Task):
- **`SelectionOrigin::Milled` on Rip's revealed-library selection (`managym/src/flow/resolution.rs:5246`):** `ObjectSelector::CardsThisWay` sets `origin: SelectionOrigin::Milled` even when `look == Some(LibraryLook::Revealed)`. Benign today because `decision_context.rs:1410` matches `library_look()` before `origin` and `selection_present` checks only `OutsideGame`; deriving `SelectionOrigin::Library` when `look.is_some()` is cleaner if touched later.
- **Paranormal Analyst `"a card"` vs `Move { what: Remembered }` (`managym/cards/data/dsk.json:7093`):** Equivalent to `SelectCards(min: 1, max: 1)` under current CR 701.62a (at most 1 card enters graveyard per manifest dread); only diverges if a future card modifies manifest dread to mill 2+ cards.
- **`PlayerTurnHistory::performed_action` for `KeywordAction::ManifestDread` (`managym/src/flow/turn.rs:414`):** Returns `false` matching sibling actions `Connive`/`Investigate`/`Forage`/`GiveGift`; add a turn-history flag only if a card checks `"if you manifested dread this turn"`.
- **Heuristic temporary-duration check (`managym/src/agent/heuristic/{combat,knowledge}.rs`):** Treats `UntilNextEndStep` as lasting rather than ephemeral like `EndOfTurn | EndOfCombat`; minor heuristic polish, no rules impact.
- **Cranial Insertion `4298#q3` Judge Q&A ledger row:** Properly omitted from `managym/tests/fixtures/judge_qa.jsonl` while `dsk` is outside `judge_qa_census.py::SETS`; witness `cards::dsk::niko_exiling_oblivious_bookworm_does_not_trigger_shards_at_end_step` is already committed and green.
- **Test naming/comment on `marvin_copy_of_marvin_and_nameless_creature_donate_nothing` (`managym/cards/tests/cards/dsk.rs:16025`):** The doc comment says "neither a second Marvin (same name) nor a nameless face-down creature donates to Marvin" and the body only tests the Sakashima Marvin copy; the engine itself (`layers.rs:4322` / `layers.rs:2550`) implements CR 201.2a faithfully (`!view.name.is_empty() && view.name == name`), so a nameless face-down creature with a granted ability DOES donate to Marvin. Rename/tighten the test comment if touched in `ship-review`.

## Review-fix pass 2 (committed)
Extension rebuilt; check_scryfall + coverage_audit 88 pass. Target 2: layers.rs ResolvedValue::InheritedFingerprint (battlefield donors' layered activations, per affected) fixes CR 613.8a ordering; inherited slots now numbered across all donors (per-donor numbering collided). Witnesses: later Unable to Scream on donor, on Marvin, two identical donors. Target 4: ruling rows/witnesses repaired (d1eb069ca1dd, 2341bf1c3af0 Analyst row, 7ba80c11d6e6), 3 Niko scenarios added. Green: d_g marvin/niko/paranormal, engine lib layers 29, rules_tests 554, coverage.py, rulings_census, semantic_conformance coverage (0 failures).
Not done: Equipment-granted-later and hand-only (cycling) Marvin witnesses; Deferred to CI: text_observation pytest (no fastapi), clippy, infra pytest beyond scryfall/audit.

## Compression 2f5309fe0
Shared layer-6 donor traversal, reused manifest dread results and consolidated scenario setup. Replaced the misleading nameless-creature test name with marvin_does_not_inherit_from_a_same_named_copy. Fresh checks passed under both locks with one build job and sccache. d_g cohort plus manifest dread and Dissection Tools 47/47, conformance_tests 6/6, rules_tests oracle_rulings / mechanic_rulings / cr_citations 6/6, managym-engine --lib state_edit layers:: 41/41. Package-only rules_tests lacked Scenario snapshot/restore, rerun with -p managym -p managym-test-support --features managym-test-support/fixtures. Changed-file rustfmt and git diff --check passed. Retained 3eac0afbd handoff results for unchanged catalog, printing, observability, batch, censuses and Python surfaces. No extension rebuild for Rust-only cuts.

## Card-perf — optimize Marvin dependency probes

Compared fc923a8e8 (merge base, local archive) with 2f5309fe0 on mini-heart. Only benchmark recipes changed. Release workspace defaults, sccache, both locks in Work order, CARGO_BUILD_JOBS=1. Direct /usr/bin/time -l on uninstrumented binaries, no benchmark feature. Single paired sample, Linux paired timing remains with CI Engine Budget.

| Workload | Base | Branch | Retired instructions, base → branch |
| --- | ---: | ---: | --- |
| bench_steps | 39,316.6 steps/s | 41,045.4 steps/s | 26,258,352,387 → 26,370,217,209 (+0.43%) |
| bench_search | 37.324 s | 36.663 s | 286,771,273,887 → 286,474,776,064 (−0.10%) |

512 games, 119452 steps, zero caps, digest 143573614047661880. Search seeds 1–3 matched 315857608085864485, 4742163620004439216, 17561986124750677614 including full score digests, action counts and simulation counts. No consistent general regression established. Battlefield fingerprinting is gated by the inherited source. Added end-step expiry checks active effect records once, returning before mutation on misses. Check this scan if investigating the small steps delta. No evidence attributing it to history counter layout. Keep the two independent CR events and counts.

Ran cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- marvin-donors marvin-dependencies niko-shards rip-powers analyst-dread --sizes 4,8,16 --layers actions,step:choice,step:resolve,characteristics,observe,triggers and repeated with --allocations. All 284 work rows matched, digest c152c46de2fbc953c3dca5adae70927c23886f6f000824745e60fdaff1f66602. Additional planned sizes used the same binary. Median microseconds per operation follow.

| Operation | 4 / 8 / 16 | Larger sizes |
| --- | --- | --- |
| Marvin cold characteristics | 14.92 / 20.96 / 36.50 | 32 / 64 → 69.21 / 131.08 |
| Four differently named Marvins + Unable to Scream, cold characteristics | 1127 / 2044 / 3867 | 32 / 64 → 7518 / 15524 |
| Same four, priority actions | 15.17 / 19.58 / 22.88 | 32 / 64 → 35.67 / 54.96 |
| Niko resolution (2 boards) | 35.92 / 44.21 / 65.29 | 32 / 64 → 103.25 / 191.00 |
| Copied Shard characteristics | 1.38 / 1.92 / 3.46 | 32 / 64 → 5.54 / 11.38 |
| End-step expiry (1 board) | 24.71 / 27.92 / 37.58 | 32 / 64 → 52.88 / 92.88 |
| Rip first pick | 18.25 / 19.71 / 25.79 | 10 / 30 / 50 → 23.08 / 37.08 / 53.92 |
| Rip second pick | 16.96 / 20.29 / 25.12 | 10 / 30 / 50 → 21.79 / 36.54 / 52.79 |
| Analyst first and repeated manifest | 24.21 / 27.12 / 40.08 and 24.00 / 28.46 / 36.79 | 32 → 47.29 and 46.62 |
| Last Analyst resolution, first cast | 14.75 / 15.00 / 17.42 | 32 → 19.46 |

Fixed-host donor growth and other measured operations look roughly linear or flatter. Rip cycles eight cards through sequential picks with bounded distinct powers. This does not establish linear total cost for unbounded picks. Observe measured native projection only, no Python policy-viewers. SetName supplies three alternate Marvin names without Mirror Box. Large recipes correct skipped opening turns. Shard effect counts, Rip offers including aliases and both Analyst order counts are asserted. Workspace fmt and git diff --check passed.

Scope engine-measure to managym/src/flow/layers.rs LayerValueEnv::inherited_fingerprint and for_each_battlefield_donor. With four hosts, 36 comparisons at each size, one cold rebuild allocates 4705 / 8994 / 17556 / 34662 / 68856 times and 1776404 / 3191420 / 6021708 / 11682284 / 23003436 bytes for 4 / 8 / 16 / 32 / 64 donors. One host at 16 uses 240 allocations and 78797 bytes. These are whole-operation totals. Isolate the contribution of formatting each EffectiveActivation into an owned Debug string in the dependency probe. Measure a structural fingerprint or equivalent comparison preserving donor identity, slots, grants, attachments, mana and layered ability changes under CR 613.8a. Keep both Aura order witnesses and compare the same boards and controls. No CR concepts need merging. No engine edits in this step.

## Engine-measure at e8f41bfe8 — one slice

Reused the card-perf pair above against fc923a8e8. The only delta from 2f5309fe0 is the bench_states recipes. Rechecked retired instruction totals and matched all non-timing fields across base, candidate and fresh sampled release runs, including score digests. mini-heart, both Work locks, one job, sccache. Raw logs and sample reports live in .lf/scratch/perf. Sampled times are excluded from the comparison.

In 3 s sample windows at 1 ms, the largest self counts in uninstrumented bench_steps and bench_search were Observation::permanent_data (182 of 2216) and Game::priority_actions (77 of 2209, opening search window only). Neither profile identifies a general branch regression or a worthwhile absent-mechanic change. No evidence implicates end-step expiry. Leave general engine work out of this Task.

The fixed-host series above masks growth with the number of hosts. Temporary perf/hosts.patch varies differently named Marvins with 16 Elves, Unable to Scream and both Firebrands fixed. Run marvin-dependencies --sizes 1,2,3,4 --layers characteristics with and without --allocations. At priority, 20–23 views took 95 / 504 / 1533 / 4913 µs, 1 / 6 / 17 / 36 comparisons and 535 / 2688 / 7507 / 17556 allocations per cold build. Timing and allocation work digests match (4ee8253711ff8ca37347d5e23b9186834b255701f68c216429a076e7dc596d4e). Restored and rebuilt the original fixture, matching all 20 characteristics work rows across both Marvin recipes at 4–64 Elves.

On the original four-host marvin-dependencies recipe, sizes 48 through 64, characteristics only, sample recorded 985 of 1327 main-thread samples in format_inner, including 576 in one resolve_operation → format_inner stack. SipHasher write accounted for 223 self samples. This profile includes fixture setup and uses the benchmark feature. It isolates a cost on this board, without predicting general throughput.

### Engine-implement aeef207a4

Direct ordered donor equality and two-Sailor Aura witness. mini-heart, both locks, one job, sccache. Debug layers:: 12/12, d_g marvin 12/12, changed-file rustfmt and diff check passed. All 284 work rows and digests matched in timing and allocation runs, including separate larger controls (rerun with triggers omitted to match archived layers), both scaling series and the 48–64 profile. Four hosts at 4/8/16/32/64 donors took 50/82/130/251/513 µs in the card-perf runs and 647/1120/2050/3892/7558 allocations. At 16 donors, 1–4 hosts took 27/92/231/153 µs and 99/504/1073/2050 allocations. Noisy timings under contention, no asymptotic claim. Restored and rebuilt original fixture. First sample too short, eight repeats of sizes 48–64 gave 1278 main-thread samples without resolve_operation. Uninstrumented release steps 28,901.6/s and search 42.931 s were slower by wall clock, retired instructions 26,288,860,643 and 286,669,159,662 (−0.31% and +0.07% vs pre-change), identical non-timing fields. Logs in perf/new-*. No general speedup claim. Advance.

### Engine-performance-review pass 1 (at aeef207a4) — iterate

- **What held:**
  - **Behavior & digests:** Zero semantic regressions. All 284 `bench_states` rows and digest `c152c46de2fbc953c3dca5adae70927c23886f6f000824745e60fdaff1f66602`, hosts-varying digest `4ee8253711ff8ca37347d5e23b9186834b255701f68c216429a076e7dc596d4e`, `bench_steps` digest `143573614047661880` (512 games, 119,452 steps, 0 caps), and `bench_search` seeds 1–3 digests/score_digests/action_counts/simulations match base `fc923a8e8` and pre-opt `2f5309fe0`. Debug `layers::` (12/12) and `d_g marvin` (12/12) pass, plus new witness `marvin_keeps_only_the_unenchanted_sailors_activation`.
  - **Honest release numbers (same-machine uninstrumented retired instructions):**
    - `bench_steps`: base `26,258,352,387` → pre-opt `26,370,217,209` (+0.43%) → `aeef207a4` `26,288,860,643` (+0.12% vs base, −0.31% vs pre-opt).
    - `bench_search`: base `286,771,273,887` → pre-opt `286,474,776,064` (−0.10%) → `aeef207a4` `286,669,159,662` (−0.04% vs base, +0.07% vs pre-opt).
    - Slower wall-clock on `aeef207a4` (`bench_steps` 2,315 vs 59 involuntary context switches; `bench_search` 18,514 vs 2,017) reflects host contention, not added work.
  - **Marvin speedup & other DSK 6b recipes:** `marvin-dependencies` (4 hosts) cold `characteristics` dropped 22.5×–30× by time (1,127→50 µs at size 4; 3,867→130 µs at size 16; 15,524→485–513 µs at size 64) and 7.3×–9.1× by allocations (17,556→2,050 at size 16; 68,856→7,558 at size 64). `marvin-donors` (1 host) dropped 4.1×–6.1× (14.9→3.7 µs at size 4; 131.1→21.3 µs at size 64; 240→88 allocs at size 16). `niko-shards`, `rip-powers`, and `analyst-dread` stay flat/linear in µs with `comparisons=0`.
- **Remaining profiled headroom (`perf/new-repeat.txt`, 404 samples in `evaluate_board` + `compute_board`, plus allocation counts) — target for next `engine-implement` pass:**
  1. **Move `donor.mana()` by value + reserve `activated` in `Eval::apply_operation` (`managym/src/flow/layers.rs:4345-4360`):** Currently allocates `tap_for_mana` (`costs` Vec + `effects` Box slice), borrows `&donor.mana()`, deep-clones it again, and drops the original on every fixed-mana donor (~14–17% of `evaluate_board` samples across `tap_for_mana`/`EffectiveActivation::printed`/clone/drop/`grow_one`, and ~36% of all allocations even on 1-host `marvin-donors` at 16 Elves). Consume `donor.mana()` directly (`.chain(donor.mana())`) and pre-reserve `activated`.
  2. **Compare `Arc::ptr_eq(&self.view.details, &other.view.details)` in `BattlefieldDonor::eq` (`managym/src/flow/layers.rs:1224-1231`):** Currently `std::ptr::eq(self.view, other.view)` misses already-applied `owned_views` (`M0`/`M1`/`M2`) cloned into `probe_views` that still share `Arc<CharacteristicDetails>`, causing 19/404 (4.7%) samples in `BattlefieldDonor::eq → ActivatedAbilityDefinition::eq`. Also avoid constructing `mana()` when `activated_abilities` match and `mana_abilities` are equal.
  3. **Clear `probe_views.clear()` before returning from `Eval::next_effects` (`managym/src/flow/layers.rs:3231-3233`):** `pass.probe_views` currently retains `Arc<CharacteristicDetails>` refs until `ScratchGuard::drop`, holding `strong_count == 2` across subsequent `eval.apply` and `finish_object` calls and forcing `Arc::make_mut` (`clone_from_ref_in`) deep clones of all inherited `EffectiveActivation`s (19/404 = 4.7% of `evaluate_board` samples; also benefits any non-Marvin board entering `next_effects`).
  4. **Deduplicate `mana_parts()` scans in `compute_board` / `PaymentProfileBuilder` (`managym/src/flow/statics.rs:1292-1305`, `managym/src/flow/mana/profile.rs:176-188`, `managym/src/compiler/facts.rs:672`):** `has_dynamic_activations()` + `PaymentProfileBuilder::of()` (`mana_ability_reads` + `ability_reads_board`) currently invoke `mana_parts()` 3 times per activation on every modified permanent (65/404 = 16.1% of `evaluate_board` + `compute_board` samples on `marvin-dependencies`). Fold into a single `mana_parts()` inspection per activation.
- **Ruled out for this `card-perf` branch:**
  - Changing `EffectiveActivation::ability` to `Arc<ActivatedAbilityDefinition>` (cross-crate `managym-state` type churn; reassess only if substantial cost remains after the 4 local fixes).
  - Skipping/approximating `next_effects` CR 613.8a probes across multiple differently-named Marvins (genuine CR 613.8b dependency loop; 1-host + `Unable to Scream` already runs only 1 comparison with 0 Marvin probes).
  - Pre-existing global hotspots in `bench_steps`/`bench_search` (`Observation::permanent_data`, `Game::priority_actions`, `advance_event_batch`) — unrelated to DSK 6b; leave out of this Task.

### Engine-implement 8679f085c — advance
All four profiled changes built. mini-heart, both locks, one job, sccache, debug engine 26/26 (including 13 layers), d_g marvin 12/12, changed-file rustfmt and diff checks passed. New conditional mana test initially lacked a finite cost, corrected to tap. perf/pass2-* compared with new-* by pass2.py. Identical 284 work rows and digests in both modes, both scaling series match, original recipe restored and rebuilt. Cold priority characteristics at 4/8/16/32/64 donors in µs and allocations: single 2.79/3.08/4.50/7.33/13.21 and 27/36/53/86/151, four 42.88/63.92/100.75/175/318.42 and 478/782/1375/2560/4929. Four at eight used 390148 vs 373600 bytes (+4.4%, 782 vs 1120 allocations), all other priority series sizes used fewer bytes. At 16 donors varying hosts 1–4: 7.42/22.46/48.21/100.71 µs and 67/300/666/1375 allocations. Uninstrumented release steps 39132.8/s, 26269429480 instructions (−0.07% vs aeef207a4), search 54.968s, 286867929025 (+0.07%, 38282 involuntary switches), all work and digests identical. No general throughput claim. Linux paired Engine Budget remains with CI.

### Engine-performance-review pass 2 (at 8679f085c) — advance

- **What held:**
  - **Behavior, invariants & digests:** Code-reviewed `8679f085c` line-by-line across all 6 files (`facts.rs`, `layers.rs`, `mana.rs`, `mana/profile.rs`, `statics.rs`, `state/src/card.rs`). `PaymentProfileBuilder::has_dynamic_activations()` matches `Characteristics::has_dynamic_activations()` identically (`is_static_mana_output` + `activation_cost_is_dynamic`, verified by `debug_assert_eq!` and `keep_suppressed` not leaking the bit). `BattlefieldDonor::eq` preserves combined fixed-tap semantics (`donor_dependency_compares_the_combined_fixed_tap`). Re-verified via `perf/pass2.py` that all digests and non-timing work fields match `fc923a8e8` / `2f5309fe0` / `aeef207a4` identically: 284-row `bench_states` (`c152c46de2fbc953c3dca5adae70927c23886f6f000824745e60fdaff1f66602`), restored 4–64 series (`e7cc6f3bf95c62eb696e6521d83a526564c2795e5b6ec2c0c11c1dbe1f80ffcb`), hosts 1–4 series (`4ee8253711ff8ca37347d5e23b9186834b255701f68c216429a076e7dc596d4e`), `bench_steps` (`143573614047661880`), and `bench_search` seeds 1–3 digests/score digests/action counts/simulations. Debug suite (26/26 engine including 13 `layers::` + `mana::profile::`, 12/12 `d_g marvin`) passed.
  - **Honest release numbers (same-machine uninstrumented retired instructions):**
    - `bench_steps`: base `26,258,352,387` → pre-opt `26,370,217,209` (+0.43%) → pass 1 `26,288,860,643` (+0.12%) → pass 2 `26,269,429,480` (**+0.04% vs base**, −0.38% vs pre-opt, −0.07% vs pass 1; 39,132.8 steps/s, 128 inv switches).
    - `bench_search`: base `286,771,273,887` → pre-opt `286,474,776,064` (−0.10%) → pass 1 `286,669,159,662` (−0.04%) → pass 2 `286,867,929,025` (**+0.03% vs base**, +0.14% vs pre-opt, +0.07% vs pass 1; 54.968 s under 38,282 inv switches).
  - **Marvin speedups & scaling (total pre-opt → pass 2, and pass 1 → pass 2):**
    - `marvin-donors` (1 host, 4/8/16/32/64 donors): `14.5→2.79` (5.2×), `20.8→3.08` (6.7×), `36.3→4.50` (8.1×), `67.5→7.33` (9.2×), `132.4→13.21 µs` (**10.0× total**, 1.38×–2.19× in pass 2); allocations down −25% to −47% in pass 2 (`240→88→53` at 16, `284→151` at 64); bytes down −26% to −53% in pass 2.
    - `marvin-dependencies` (4 hosts + Unable to Scream, 4/8/16/32/64 donors): `1,130→42.9` (26.3×), `2,041→63.9` (31.9×), `3,871→100.8` (38.4×), `7,518→175.0` (43.0×), `14,831→318.4 µs` (**46.6× total**, 1.21×–1.52× vs uncontended pass 1); allocations down −26% to −35% in pass 2 (`17,556→2,050→1,375` at 16, `68,856→7,558→4,929` at 64, **12.8×–14.0× fewer total**). The +4.4% byte bump at 4 hosts × 8 donors (`373,600→390,148 B`, while allocations dropped `1,120→782`) is solely from reserving `self.live.len()` slots up front and disappears at all other sizes.
    - Hosts 1–4 at 16 donors: `95→7.42` (12.8×), `505→22.46` (22.5×), `1,533→48.21` (31.8×), `4,913→100.71 µs` (**48.8× total**); allocations `535→67`, `2,688→300`, `7,507→666`, `17,556→1,375` (**8.0×–12.8× fewer total**). Superlinear growth in host count `H` is intrinsic to CR 613.8b mutual dependency probes (`O(H²)`) and CR 613.8a chained inheritance across `H` differently-named Marvins (`O(2^H · D)` abilities).
    - `niko-shards`, `rip-powers`, and `analyst-dread` remain linear/sublinear with zero allocation regressions.
- **Fresh post-pass-2 CPU profile (`perf/pass2-repeat.txt`, 10× sizes 48–64 `marvin-dependencies`, 241 samples in `evaluate_board` + `compute_board`):**
  - All 4 pass-2 targets disappeared or shrank as expected: `BattlefieldDonor::eq → ActivatedAbilityDefinition::eq` gone (<4 samples), `finish_object → Arc::clone_from_ref_in` gone (<4 samples), `PaymentProfileBuilder::of` down from 65/404 (16.1%) to 25/241 (10.4%).
  - Remaining breakdown in the 241 rebuild samples: `ActivatedAbilityDefinition::clone` 41 (17.0%), `tap_for_mana` + `EffectiveActivation::printed` 32 (13.3%), `apply_operation` self/`memmove`/`grow_one` 55 (22.8%), `matches_in_layer` 28 (11.6%), `PaymentProfileBuilder::of` 25 (10.4%), `probe_views.clone_from` / `Arc::drop_slow` 17 (7.1%).
- **Ruled out (why `advance`):**
  - Eliminating `ActivatedAbilityDefinition::clone` / `tap_for_mana` allocations would require changing `EffectiveActivation::ability` to `Arc<ActivatedAbilityDefinition>` across `managym-state`, risking per-card allocation regressions on general non-Marvin workloads (`bench_steps`/`bench_search`).
  - Remaining single-digit costs (`grow_one` on chained Marvin #2/#3, `PaymentProfileBuilder::of` on ~975 inherited abilities taking ~30 µs, `matches_in_layer`) have no low-risk, high-leverage local win left; single-Marvin 64-donor rebuilds are already 13.2 µs and 4-Marvin mutual-dependency 64-donor rebuilds are 318 µs (46.6× faster than pre-opt).
  - Pre-existing global `bench_steps`/`bench_search` hotspots (`Observation::permanent_data`, `Game::priority_actions`) are unrelated to DSK 6b and stay outside this branch.
  - Linux paired CI `Engine Budget` remains deferred to CI.
