# Plan: OTJ 4 — Outlaws of Thunder Junction instants and sorceries part 2 of 2 (24 cards)

Base commit: `ddb05199d9911b17d533b4a0cdfd92b712af0ec7` (75 OTJ cards already in `managym/cards/data/otj.json`; 0 of the 24 assigned Oracle IDs are admitted yet).
Batch manifest: `.lf/scratch/batch.tsv` (24 assigned Oracle IDs across 3 slices, 0 blocked, 0 cross-engine refactors).
Limited closure: does not apply (OTJ still has remaining unbuilt cards in other Tasks).
`review.jsonl`: untouched (cards are being admitted in this Task; per `docs/development.md#card-batch-handoff-checks`, card PRs leave `.lf/wave/coverage/review.jsonl` untouched).

## Host & build rules (carry in every pass)

- Run on `mini-heart` with `sccache` and **one shared native build slot**.
- Prefix every native build, measurement, test, and extension rebuild with the two locks in this exact order (reversing deadlocks concurrent checkouts; release between commands):
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock \
    /usr/bin/lockf -k /tmp/manabot-native-build.lock \
    env CARGO_BUILD_JOBS=1 ...
  ```
- Bound native test binaries and seeded QA (macOS lacks GNU `timeout`) by placing `perl -e 'alarm 290; exec @ARGV' --` immediately before the test binary / runner, **after** acquiring both locks and `env CARGO_BUILD_JOBS=1`. If compilation needs a separate call, run `cargo test --no-run` under the same locks first.
- When one test binary serves multiple focused filters, run them together in one bounded command and record matched checks.
- Run all Python commands via `uv run` (or `uv run --no-project` for standalone scripts).
- Local Scryfall snapshot (quote the path): `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`. Rebuild the checkout extension before refreshing printings.
- Preserve 0.4.x compatibility, both `card_frames` settings of the single graph policy input, exact legal offers, hidden information, replay, and unaffected digests.
- Run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` after the last Rust edit before each push, and `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets` whenever a cross-crate struct/enum changes.

## Shared mechanisms

### 1. Constrained Entry Attachment for Aura & Equipment (`EventBinding::Moved` + `enter_attached_choice`)

- **CR rule & noun:** CR 303.4f–g (Aura entering the battlefield without being cast / remaining in its prior zone if it can't legally enchant anything), CR 301.5c & CR 701.3b (Equipment attaching to a creature / entering unattached if no legal creature exists), CR 614.1c (entry choice evaluated inside replacement/entry processing), CR 702.16c (protection prevents attachment), CR 702.151a (Reconfigure creature-Equipment may attach to a creature).
- **Precedents across engines:**
  - **Phase:** `crates/engine/src/game/effects/change_zone.rs` (`forward_result_search_attach_host`, `ReturnAttachHost`, `resolving_continuation_attach_host`) and `crates/engine/src/game/effects/attach.rs` (`prompt_resolution_attachment_choice`, `resolve_bound_attachment_operation`) separate announced attachment targets from resolution-time attachment hosts and check legality per attachment kind.
  - **Forge:** `forge-gui/res/cardsfolder/o/one_last_job.txt` (`AttachedTo$ Creature.YouCtrl`) + `forge-game/src/main/java/forge/game/ability/effects/ChangeZoneEffect.java` L661–683 filters valid battlefield permanents with `CardPredicates.canBeAttached(gameCard, sa)`, prompts `chooseSingleEntityForEffect` when non-empty, skips the move (`continue`) when empty for an Aura, and lets Equipment fall through unattached.
  - **XMage:** `Mage.Sets/src/mage/cards/o/OneLastJob.java` (`OneLastJobEffect`) filters controlled creatures with `CanBeEnchantedByPredicate`, sets `target.withNotTarget(true)`, returns without moving for Aura when no legal creature exists, and returns unattached for Equipment. (Note: XMage reuses `CanBeEnchantedByPredicate` for Equipment and picks before zone-move replacements; managym should check Equipment legality directly and run inside `EventBatch`.)
- **Single owner & managym choice:** Keep attachment-on-entry owned in one place: `Game::enter_attached_choice` in `managym/src/flow/proposed_event.rs`, reusing `Decision::AttachOnEntry` and existing authoring `Effect::Move { to: Battlefield, attach_to: Some(AttachHost::Permanent(ObjectSelector::Chosen { clause, except })) }` (zero new `Effect` or `Decision` variants, zero catalog/policy schema churn).
  - Exclude `Effect::Move.attach_to`'s `Chosen` selector from pre-batch `Effect::chosen()` interception in `managym/state/src/ability.rs` (only `what` is a pre-batch `ChooseObject`; `attach_to: Chosen` is an entry-time choice).
  - Carry `attach_clause: Option<Box<AttachEntryClause>>` (boxed to keep `EventBinding` compact on the hot path; stores `clause: ObjectClause`, `excluded: Vec<PermanentId>`, `controller: PlayerId`) on `EventBinding::Moved`.
  - In `enter_attached_choice` (`proposed_event.rs`), when `attach_clause` is `None`, preserve exact existing Aura-only behavior. When `Some(constraint)` and `entry.attached_to.is_none()`:
    - Filter battlefield permanents matching `constraint.clause` (excluding `constraint.excluded`).
    - If `face.has_subtype("Aura")`: intersect with `enchant.is_some_and(|spec| can_enchant(id, spec))` (checks `Enchant` clause, non-creature Aura, protection; ignores shroud/hexproof). Empty -> `pending.suppressed = true` (CR 303.4g, stays in graveyard); non-empty -> `Decision::AttachOnEntry`.
    - Else if `face.has_subtype("Equipment")`: require `!face.types.is_creature() || face.has_reconfigure()` (CR 301.5c / 702.151a), `self.layer_view(id).is_creature()`, and `!self.protected_from(id, &equip_source)` (CR 702.16c; ignores shroud/hexproof). Empty -> return `None` without suppressing (Equipment enters unattached, CR 301.5c); non-empty -> `Decision::AttachOnEntry`.
  - `zones.rs:L1852–1888` already attaches both Auras and Equipment on entry and emits `PermanentAttached`.
- **Consumer projection:** `Decision::AttachOnEntry` already projects cleanly to `Observation`, `Experience` (`effect_execution.rs` — keep `field::ENTERING_AURA` and `field::LEGAL_ATTACHMENT` unchanged for 0.4.x vocabulary/checkpoint stability), `PolicyInput` (`policy_input/choices.rs` via `replacement_object` + `AskTerm::AttachedTo`), `action.rs` (`"Attach {} to {}"`), and `Academy`. Update `decision_context.rs:L1157` prompt text only to reflect Equipment as well as Aura (e.g., check `self.state.entry_object(*aura)` or use `"Choose what the Aura enters attached to."` for Aura and `"Choose what the Equipment enters attached to."` for Equipment so existing Aura text snapshots stay identical).
- **Rust test scenarios:**
  1. One Last Job Mode 3 returning an Aura with two controlled creatures (offers both; shroud/hexproof creature is legal because not targeted; creature with protection from white is excluded).
  2. One Last Job Mode 3 returning an Aura when you control no creatures or only an illegal host (e.g. "Enchant land" with only nonland creatures, or protection from white): Aura remains in graveyard (CR 303.4g).
  3. One Last Job Mode 3 returning an Equipment with 0 creatures controlled (or only a creature with protection from artifacts): Equipment returns to battlefield unattached (CR 301.5c).
  4. One Last Job Mode 3 returning an Equipment with 2 controlled creatures: must choose one, enters attached and emits `PermanentAttached`; cannot decline.
  5. One Last Job Mode 1 + Mode 2 + Mode 3 together: creature from Mode 1 IS legal for Mode 3, uncrewed Vehicle from Mode 2 is NOT legal for Mode 3 (no priority between modes to crew it).
  6. One Last Job Mode 3 with a Reconfigure creature-Equipment (CR 702.151a) and with a replacement effect preventing graveyard-to-battlefield entry (Grafdigger's Cage / Rest in Peace).
  7. Both `PolicyInput` (`card_frames` layouts), `Observation`, `text_observation`, fork/replay identity, and waiting-seat visibility while `AttachOnEntry` is suspended.

### 2. Unified Off-Battlefield Face-Down Predicate (`statics.rs::off_battlefield_matcher`)

- **CR rule & noun:** CR 406.3 (exiled cards are face up by default; face-down exiled cards have no characteristics and cannot be matched as face-up exiled cards) and CR 708.2 (face-down objects).
- **Precedents across engines:**
  - **Phase:** `crates/engine/src/game/filter.rs` (`is_exiled_face_down` L10733, `FilterProp::FaceDown => obj.face_down` L14696, tests `face_down_exile_has_no_characteristics_for_type_filters` L19358 and `face_down_exile_has_no_keywords_for_keyword_filters` L19421).
  - **Forge:** `forge-gui/res/cardsfolder/b/binding_negotiation.txt` (`ChangeType$ Card.faceUp+TargetedPlayerOwn`) + `forge-game/src/main/java/forge/game/card/CardProperty.java` L1039–1044 (`faceDown`/`faceUp` checks `card.isFaceDown()` across zones).
  - **XMage:** `Mage.Sets/src/mage/cards/b/BindingNegotiation.java` (`Predicates.not(FaceDownPredicate.instance)` + `OwnerIdPredicate` on `TargetCardInExile`).
- **Single owner & managym choice:** `Game::off_battlefield_matcher` in `managym/src/flow/statics.rs:L2482` is the single predicate-matching site for off-battlefield objects. Currently it sets `face_down: object.is_face_down()`, which checks only `object.form.mask` (battlefield Morph/Disguise/Cloak/Manifest) and misses `self.is_face_down_in_exile(id)` (Foretell, Bomat Courier, Hideaway, `Effect::Move { to: Exile, face_down: true }`). Change L2482 to:
  `face_down: object.is_face_down() || self.is_face_down_in_exile(id)`
  (matching `identity.rs:L294` and `pitfight/slots.rs:L107`). Zero schema/AST/state-size changes; fast path already inline.
- **Consumer projection & viewer privacy:** When `Binding Negotiation`'s `otherwise` branch runs `SelectCards` over `ZoneOf { player: Target, zone: Exile }` with `predicate: { none_of: [{ face_down: true }] }`, face-down exiled cards are excluded from `candidates`, never offered in `ActionSpace`, and never leaked to `Observation`, `PolicyInput`, `text_observation`, `known_decklist`, or `Academy` (test both viewers + sampled worlds!). Verify `SelectObjects` does not leak excluded `pool` members into viewer-visible `Observation` or `PolicyInput`!
- **Rust test scenarios:**
  1. Binding Negotiation: opponent has nonland cards in hand -> reveals hand, controller picks nonland -> opponent discards it (exile branch does NOT run).
  2. Binding Negotiation: opponent has nonland card in hand, controller declines to choose it -> `otherwise` branch runs and may put a face-up exiled card (e.g., plotted card or exiled creature) into opponent's graveyard (or decline).
  3. Binding Negotiation: opponent has only lands / empty hand -> hand revealed, `otherwise` branch runs; face-down exiled card (Foretell / `Move { face_down: true }`) is NOT selectable and remains hidden from the caster's viewer observation, `PolicyInput`, and sampled worlds; face-up exiled card IS selectable.
  4. Unit test in `managym/src/flow/` confirming `object_matches_predicate` distinguishes `face_down: true` vs `none_of: [{ face_down: true }]` for both face-up and face-down exiled cards.

---

## Slices

All 24 cards are authored in `managym/cards/data/otj.json` (sorted by `key`).
Card test root: **`--test n_r`** (`managym/cards/tests/n_r.rs` mounts `managym/cards/tests/cards/otj.rs`).
Focused filter: `otj::`.
Deleted symbols: none.

### Slice 1: `slice-1-composing-sorceries` (11 cards + 2 new tokens)

**New tokens (`managym/cards/data/tokens.json`):**
- `token.elemental_x_g` (`scryfall_id: 008695e6-6d6f-4c16-bf05-377e8cc5f5ff`, `totj #12`, Green, `0/0` with creator-set `*/*` entry in `managym/tests/fixtures/scryfall_exceptions.json`, `Elemental`).
- `token.varmint_2_1_g` (`scryfall_id: dcefb329-b93d-41a1-88d3-8058afebeca8`, `totj #14`, Green, `2/1`, `Varmint`).

**Cards (11):**
1. **Another Round** (`otj.another_round`, `8095ca78-db19-4724-a6ff-eacc85fa2274`): `{X}{X}{2}{W}`. `Effect::Repeat { count: X + 1, then: SelectCards(from: Each(Battlefield, You, Creature), min: 0, max: i32::MAX, effects: [Move(Selected, Exile), Move(Moved, Battlefield, under: Owner)]) }`.
   - *External scenarios (Forge/XMage) & WotC rulings (6, 5 new):* X=0 performs once; choosing different subsets across passes; exiled creatures return as new objects (counters lost, Auras go to GY via SBA after resolution, Equipment detaches and stays); tokens exiled cease to exist and don't return (CR 111.7); opponent-owned creature returns under owner's control and cannot be chosen on subsequent passes; ETB/LTB triggers accumulate during all passes and go on stack in APNAP order chosen by each player only after Another Round finishes resolving (targets chosen then).
2. **Badlands Revival** (`otj.badlands_revival`, `a61267d2-2cc7-4208-a365-581d56b92e1c`): `{3}{B}{G}`. Two separate `TargetClause`s (`min: 0, max: 1` creature in your GY -> BF; `min: 0, max: 1` permanent in your GY -> Hand).
   - *Scenarios (0 WotC rulings):* Both targets distinct; either or both omitted (0 targets still resolves); targeting the **same** creature card with both clauses (CR 115.3) — first clause returns it to BF, second clause does nothing because it's a new object; one target exiled in response leaves the other resolving.
3. **Eriette's Lullaby** (`otj.eriettes_lullaby`, `b134a9e6-b004-4833-b298-10529f5a85b8`): `{1}{W}`. Destroy target tapped creature, gain 2 life.
   - *WotC ruling (1 new):* Untapped creature cannot be targeted; target untapped/removed before resolution fizzles the spell and you gain 0 life.
4. **Form a Posse** (`otj.form_a_posse`, `8923462f-0540-41e8-931e-97b5f1dadd51`): `{X}{R}{W}`. Create X `token.mercenary_1_1_r`.
   - *Scenarios (0 WotC rulings):* X=0 creates 0; X=3 creates 3 Mercenaries whose sorcery-only `{T}: +1/+0` activated abilities work.
5. **Full Steam Ahead** (`otj.full_steam_ahead`, `65e64c50-4757-4e8e-8043-bc61a5f21750`): `{3}{G}{G}`. `ApplyContinuous` (EndOfTurn) on each creature you control: `ModifyPt(+2/+2)`, `AddKeywords([trample])`, `GrantStatic(Restriction(This, CantBeBlockedByMoreThanOne))`.
   - *WotC rulings (2, 1 new):* Affects only creatures controlled at resolution (creatures entering or becoming creatures later in turn unaffected); creature with menace + "can't be blocked by more than one creature" cannot be blocked at all; `LoseAllAbilities` with later timestamp strips the granted block restriction (Layer 6).
6. **Hell to Pay** (`otj.hell_to_pay`, `7dc7d90d-5979-4c4a-9183-392e0e0b878a`): `{X}{R}`. `DealDamage(X, target creature)`, `CreateToken("token.treasure", count: ExcessDamage, tapped: true)`.
   - *WotC rulings (2, 1 new):* Excess damage accounts for prior marked damage and toughness (creates tapped Treasures); deathtouch source (`mkm.judith_carnage_connoisseur` granting deathtouch to `Hell to Pay`) treats 1 damage as lethal so X=4 on a 5/5 creates 3 tapped Treasures; X <= remaining toughness without deathtouch creates 0 Treasures; illegal target fizzles.
7. **Map the Frontier** (`otj.map_the_frontier`, `11a46cb6-ab01-4630-9541-782db2ef3b91`): `{3}{G}`. Search library for up to two basic land and/or Desert cards, BF tapped, shuffle.
   - *Scenarios (0 WotC rulings):* Find 1 basic + 1 nonbasic Desert, 2 Deserts, or fail to find (still shuffles); enters tapped.
8. **Mourner's Surprise** (`otj.mourners_surprise`, `567fa6e0-fc7b-4502-9c51-f2538c411003`): `{1}{B}`. `TargetClause(min: 0, max: 1, creature in your GY)` -> `Move(Target, Hand)`, then `CreateToken("token.mercenary_1_1_r", 1)`.
   - *WotC ruling (1 new):* Casting with 0 targets still creates the Mercenary; choosing a target that becomes illegal before resolution fizzles the spell and creates no Mercenary.
9. **Seize the Secrets** (`otj.seize_the_secrets`, `db070312-9a27-435f-8b23-e538441103ec`): `{2}{U}`. `CostModification` reducing generic cost by 1 when `TurnHistory::CrimesCommitted >= 1`, `DrawCards(2)`.
   - *WotC rulings (5 shared crime rulings):* Costs `{2}{U}` before crime, `{1}{U}` after committing a crime (even if the crime spell is still on stack or countered); multiple crimes still reduce by only `{1}`.
10. **Take for a Ride** (`otj.take_for_a_ride`, `4f815ca4-0197-48c7-bfa2-5eb937c615e6`): `{2}{R}`. `StaticAbility::FlashIf(TurnHistory::CrimesCommitted >= 1)`, `GainControl(You, Target, EndOfTurn)`, `Untap(Target)`, `ApplyContinuous(Target, AddKeywords([haste]), EndOfTurn)`.
    - *WotC rulings (7, 1 new):* Sorcery timing before crime, instant timing after committing a crime (even with crime spell on stack or countered); can target own or untapped creature; gaining control does not transfer control of attached Auras/Equipment.
11. **Throw from the Saddle** (`otj.throw_from_the_saddle`, `d6780d29-0dd7-4f04-95b8-4ca6a55308f2`): `{1}{G}`. Two mandatory `TargetClause`s (clause 0: creature you control; clause 1: creature you don't control). `If(ClauseTarget(0) has subtype Mount, PutCounters(+1/+1, 1), ApplyContinuous(+1/+1, EndOfTurn))`, then `DealDamage(by: ClauseTarget(0), amount: Property(ClauseTarget(0), Power), what: ClauseTarget(1))`.
    - *WotC ruling (1 new):* Cannot cast without both targets; Mount gets permanent +1/+1 counter and deals boosted power; non-Mount gets +1/+1 until EOT and deals boosted power; if opponent's creature becomes illegal, your creature still gets the buff/counter; if your creature becomes illegal, opponent's creature takes 0 damage.

**Slice 1 test command (under ordered locks):**
```sh
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
  env CARGO_BUILD_JOBS=1 cargo test --manifest-path managym/Cargo.toml --no-run -p managym-cards --test n_r --test catalog
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
  env CARGO_BUILD_JOBS=1 perl -e 'alarm 290; exec @ARGV' -- \
  cargo test --manifest-path managym/Cargo.toml -p managym-cards --test n_r otj:: -- --test-threads 2
```

---

### Slice 2: `slice-2-plot-and-spree-composing` (11 cards)

**Plot sorceries (6):**
12. **Make Your Own Luck** (`otj.make_your_own_luck`, `41246140-4b44-40c4-b92b-501e49c50bf7`): `{3}{G}{U}`. `SelectCards(from: LibraryTop(3), predicate: nonland, max: 1, effects: [Move(Selected, Exile), BecomePlotted(Moved), Move(Unselected, Hand, unrevealed: true)], if_declined: [Move(Unselected, Hand, unrevealed: true)])`.
    - *WotC rulings (7, 1 new):* Fewer than 3 cards in library (e.g., 2 cards -> exile/plot 1 nonland, put rest in hand); instant or flash card plotted this way still can only be cast as a sorcery on a later turn; declining puts all 3 into hand unrevealed; library privacy preserved for opponent.
13. **Pitiless Carnage** (`otj.pitiless_carnage`, `186bfdac-ce9c-476f-89b6-ef467487fca5`): `{3}{B}`, `Plot {1}{B}{B}`. `SelectCards(from: Each(Battlefield, You), max: i32::MAX, effects: [Sacrifice(Selected), DrawCards(Objects(Moved))])`.
    - *WotC rulings (8, 3 new):* Sacrifice happens at resolution (countering sacrifices nothing); sacrificing 0 permanents is legal (draws 0); dies/sacrifice triggers wait until after all cards are drawn; Plot casts free as sorcery on a later turn.
14. **Plan the Heist** (`otj.plan_the_heist`, `a9471b33-b5b0-408a-9900-6964e5fe42da`): `{2}{U}{U}`, `Plot {3}{U}`. `If(CardsInHand == 0, then: [Surveil(3)])`, `DrawCards(3)`.
    - *WotC rulings (6, 1 new):* Surveils 3 only when hand is empty at resolution (e.g. cast as last card in hand or from Plot with empty hand), still draws 3 when hand is non-empty; Plot timing & cost rules.
15. **Rise of the Varmints** (`otj.rise_of_the_varmints`, `d981977d-acfa-432a-b1d7-1808a89a5998`): `{3}{G}`, `Plot {2}{G}`. `CreateToken("token.varmint_2_1_g", count: Objects(Each(Graveyard, OwnedBy(You), Creature)))`.
    - *WotC rulings (6, 1 new):* X determined once at resolution (graveyard changes before resolution affect count; noncreature cards don't count); Plot timing.
16. **Step Between Worlds** (`otj.step_between_worlds`, `48b43d53-9a8a-47a2-8610-a54d276d7be7`): `{3}{U}{U}`, `Plot {4}{U}{U}`. `EachPlayerMay([ForPlayer(Accepting, [ShuffleIntoLibrary(You, Union(Zone(Hand), Each(Graveyard, OwnedBy(You))))]), DrawCards(Accepting, 7)])`, `Move(This, Exile)`.
    - *WotC rulings (7, 2 new):* AP decides first, NAP decides knowing AP's choice, then accepting players shuffle hand+GY into library and draw 7; player with empty hand and/or empty GY can still accept and draw 7; self-exiles on resolution (instead of going to graveyard); Plot timing.
17. **Tumbleweed Rising** (`otj.tumbleweed_rising`, `ef574346-1d98-447d-acb6-4d8d53c5f651`): `{1}{G}`, `Plot {2}{G}`. `CreateToken("token.elemental_x_g", count: 1, base_pt: [MaxPower, MaxPower])`.
    - *WotC rulings (6, 1 new):* X determined once at resolution (later power changes don't update token); controlling no creatures creates a 0/0 Elemental that dies to SBA unless a static toughness boost keeps it alive (e.g., anthem); Plot timing.

**Spree sorceries (5):**
18. **Dance of the Tumbleweeds** (`otj.dance_of_the_tumbleweeds`, `7c57d4aa-d221-4b36-a544-9fa89d63ffbe`): `{1}{G}`, `Program::Modes(min: 1, up_to: 2, costs: ["{1}", "{3}"])`. Mode 1: search basic land or Desert to BF, shuffle. Mode 2: create X/X `token.elemental_x_g` where X = lands you control.
    - *WotC rulings (13, 1 new):* Choosing both modes puts the searched land onto the battlefield BEFORE counting lands for the Elemental; token's P/T is fixed at resolution and does not change if lands later leave/enter; Spree casting rules (at least 1 mode, mana value remains 2, Plot/free cast still pays mode costs).
19. **Insatiable Avarice** (`otj.insatiable_avarice`, `ad3e705f-da57-4eff-84d7-2072522de988`): `{B}`, `Program::Modes(min: 1, up_to: 2, costs: ["{2}", "{B}{B}"])`. Mode 1: `SelectCards(Library, max: 1, effects: [ShuffleAndPlace(Selected, Top)], if_declined: [ShuffleLibrary])`. Mode 2: target player draws 3 and loses 3 life.
    - *WotC rulings (12 shared Spree rulings):* Choosing both modes targeting yourself puts the tutored card on top and immediately draws it + 2 more and loses 3 life; Mode 2 alone can target opponent; mana value stays 1.
20. **Jailbreak Scheme** (`otj.jailbreak_scheme`, `bc7f39e1-97bf-4725-a84a-2a04121530c6`): `{U}`, `Program::Modes(min: 1, up_to: 2, costs: ["{3}", "{2}"])`. Mode 1: +1/+1 counter on target creature + `ApplyContinuous(Target, Restriction(CantBeBlocked), EndOfTurn)`. Mode 2: `OwnerPutsIntoLibrary(artifact or creature, top: true)`.
    - *WotC rulings (14, 1 new + melded permanent ruling):* Mode 1 makes creature unblockable this turn; Mode 2 lets the permanent's **owner** (not controller/caster) choose top or bottom of their library; melded permanent places both cards on top or bottom in owner's chosen order; choosing both modes executes Mode 1 then Mode 2 in order.
21. **Rush of Dread** (`otj.rush_of_dread`, `0dfe6ec6-a0df-41c8-90dd-1ddf0417700a`): `{1}{B}{B}`, `Program::Modes(min: 1, up_to: 3, costs: ["{1}", "{2}", "{2}"])`. Mode 1: `TargetClause(Opponent)` -> `ForPlayer(Target, [SelectCards(Each(Battlefield, You, Creature), min: 99, max: DivUp(count, 2), effects: [Sacrifice(Selected)])])`. Mode 2: `TargetClause(Opponent)` -> `Discard(who: Target, count: DivUp(CardsInHand(Target), 2))`. Mode 3: `TargetClause(Opponent)` -> `LoseLife(player: Target, amount: DivUp(LifeTotal(Target), 2))`.
    - *WotC rulings (13, 1 new):* Odd counts round up (3 creatures -> 2, 5 cards -> 3, 19 life -> 10); modes resolve in printed order (sacrifice completes before discard choice); negative life loses 0 (CR 107.1b); `OpponentEffectsCantCauseSacrifice` / un-sacrificeable permanents respected.
22. **Shifting Grift** (`otj.shifting_grift`, `763d60ea-a0ad-4f13-b8a7-aa1515283266`): `{U}{U}`, `Program::Modes(min: 1, up_to: 3, costs: ["{2}", "{1}", "{1}"])`. Each mode uses its own `TargetClause(min: 2, max: 2, Creature / Artifact / Enchantment)` + `ExchangeControl { what: "Targets" }`.
    - *WotC rulings (17, 4 new):* Multi-mode exchanges stay isolated per mode; don't need to control either target; same controller controlling both targets does nothing; one target becoming illegal cancels only that mode's exchange; control change lasts indefinitely (survives cleanup and loss of permanent type); attached Auras/Equipment stay controlled by their previous controller.

**Slice 2 test command (under ordered locks):**
```sh
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
  env CARGO_BUILD_JOBS=1 cargo test --manifest-path managym/Cargo.toml --no-run -p managym-cards --test n_r --test catalog
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock \
  env CARGO_BUILD_JOBS=1 perl -e 'alarm 290; exec @ARGV' -- \
  cargo test --manifest-path managym/Cargo.toml -p managym-cards --test n_r otj:: -- --test-threads 2
```

---

### Slice 3: `slice-3-entry-attach-and-exile-face-down` (2 local primitives + 2 cards + handoff checks)

**Engine changes:**
1. `managym/state/src/ability.rs`: keep `Effect::Move.attach_to` `Chosen` out of `Effect::chosen()` pre-batch interception.
2. `managym/src/flow/proposed_event.rs`, `managym/src/flow/resolution.rs`, `managym/src/decision_context.rs`: add boxed `Option<Box<AttachEntryClause>>` to `EventBinding::Moved` and extend `enter_attached_choice` for constrained Aura & Equipment entry attachment (CR 303.4f–g, CR 301.5c, CR 701.3b, CR 702.16c, CR 702.151a).
3. `managym/src/flow/statics.rs:L2482`: `face_down: object.is_face_down() || self.is_face_down_in_exile(id)` (CR 406.3).

**Cards (2):**
23. **Binding Negotiation** (`otj.binding_negotiation`, `86dc3a41-4fb9-4b1f-8279-2b5edbc7e170`): `{1}{B}`. `TargetClause(Opponent)` -> `RevealHandDiscardChosen(Target, nonland, optional: true)` -> `If(Not(Moved), then: [SelectCards(from: ZoneOf(Target, Exile), predicate: { none_of: [{ face_down: true }] }, max: 1, effects: [Move(Selected, Graveyard)])])`.
    - *Scenarios (0 WotC rulings):* Nonland discarded (skips exile branch); nonland declined or no nonland in hand -> moves face-up exiled card (Plot / Swords) to GY or declines; face-down exiled card (Foretell / `face_down: true`) excluded and hidden from caster's `Observation`, `PolicyInput`, and sampled worlds.
24. **One Last Job** (`otj.one_last_job`, `55cba59c-932c-4295-87dc-9179fbdfbd53`): `{2}{W}`, `Program::Modes(min: 1, up_to: 3, costs: ["{2}", "{1}", "{1}"])`. Mode 1: return target creature from your GY to BF. Mode 2: return target Mount or Vehicle from your GY to BF. Mode 3: return target Aura or Equipment from your GY to BF with `attach_to: { Permanent: Chosen(creature you control) }`.
    - *WotC rulings (14, 2 new):* Mode 3 host is chosen at resolution (not targeted -> ignores shroud/hexproof, respects protection); Mode 1 creature IS legal host, Mode 2 uncrewed Vehicle is NOT; Aura with no legal controlled creature stays in GY (CR 303.4g); Equipment with no legal controlled creature enters BF unattached (CR 301.5c); Aura with incompatible Enchant clause stays in GY; Reconfigure Equipment attaches legally.

**Oracle rulings ledger (`managym/tests/fixtures/oracle_rulings/otj.jsonl` & `otj.none.txt`):**
- Add the 4 zero-ruling cards (`otj.badlands_revival`, `otj.binding_negotiation`, `otj.form_a_posse`, `otj.map_the_frontier`) to `otj.none.txt`.
- Add ledger entries in `otj.jsonl` for all 168 rulings across the remaining 20 cards (139 shared Spree/Plot/Crime/excess/meld hashes reusing verified witnesses where behavior matches + 29 new card-specific rulings, each backed by a directed Rust witness in `managym/cards/tests/cards/otj.rs`!).
- Note on Rush of Dread `[afd2f93f7031]`: witness mode 1 completing before mode 2's discard choice (first sentence is in-scope in 2-player).

**Final Slice Handoff Checks (all native steps under the two ordered locks + `CARGO_BUILD_JOBS=1`):**
1. `MANAGYM_CARDS_FORMAT=write cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog`
2. Rebuild native extension: `uv run python scripts/build_managym_extension.py`
3. Refresh printings & Scryfall fixture (quoted local bulk path):
   - `uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
   - `uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
4. Format & cross-crate clippy:
   - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
   - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets`
5. Rust handoff tests (pre-build `--no-run`, then run bounded with `perl -e 'alarm 290; exec @ARGV' --`):
   - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test n_r otj:: -- --test-threads 2`
   - `cargo test --manifest-path managym/Cargo.toml -p managym --test conformance_tests -- --test-threads 2`
   - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --lib printings:: -- --test-threads 2`
   - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog --test observability -- --test-threads 2`
   - `cargo test --manifest-path managym/Cargo.toml -p managym --test rules_tests oracle_rulings -- --test-threads 2`
   - `cargo test --manifest-path managym/Cargo.toml -p managym --test rules_tests mechanic_rulings -- --nocapture --test-threads 2`
   - `cargo test --manifest-path managym/Cargo.toml -p managym --test rules_tests cr_citations -- --test-threads 2`
   - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib state_edit -- --test-threads 2`
   - Engine unit tests covering `enter_attached_choice` (Aura/Equipment), `off_battlefield_matcher` (`face_down_in_exile`), `AttachOnEntry` policy input / visibility / replay.
6. Python handoff checks (from repo root):
   - `uv run --extra dev python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
   - `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
   - `uv run --no-project python scripts/rulings_census.py --set otj`
   - `uv run --no-project python scripts/judge_qa_census.py check`
   - `uv run --extra dev python -m pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
   - `uv run --extra dev python -m pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`
   - `uv run --no-project python scripts/card_tests.py` (or record if nextest unavailable)

---

## Stress shapes (for `card-perf`)

1. **Another Round repeated subset-flicker explosion:**
   - *Cards:* `Another Round` (high `X`, e.g., `X = 4` with `{X}{X}{2}{W}`) + wide board of creatures with ETB/LTB triggers (`Elvish Visionary`, token makers like `Form a Posse` / `Rise of the Varmints`).
   - *Step:* Spell resolution (`Effect::Repeat` + `SelectObjects` subset choice over all controlled creatures on each of `X + 1` iterations, followed by trigger ordering at resolution end).
   - *Growth axis:* Number of controlled creatures `N` × repetitions `X + 1` (each pass offers up to `N` incremental picks and re-runs `EventBatch` exile/return + layer recomputation + trigger accumulation; post-resolution trigger queue grows as `O(N * (X + 1))`).
2. **Pitiless Carnage / Rush of Dread wide-board selection:**
   - *Cards:* `Pitiless Carnage` (wide token board from `Rise of the Varmints` / `Form a Posse`) or `Rush of Dread` Mode 1 against a wide creature board.
   - *Step:* Resolution `Decision::SelectObjects` (`selection_refused` + `can_be_sacrificed` scan per pick).
   - *Growth axis:* Number of controlled permanents/creatures `N` (up to `N` sequential picks, each re-checking offer candidates and `interchangeable` pruning).
3. **One Last Job Mode 3 constrained attachment scan on crowded boards:**
   - *Cards:* `One Last Job` Mode 3 returning an Aura or Equipment onto a board with many controlled creatures (some with protection / varied subtypes / static abilities).
   - *Step:* `EventBatch` entry choice (`enter_attached_choice` evaluating `clause_permanents` + `can_enchant` / `protected_from` across all controlled creatures).
   - *Growth axis:* Number of controlled creatures `N` (linear layer/protection check per creature during `EventBatch` preflight; confirm zero overhead on ordinary non-constrained moves when `attach_clause` is `None`).
4. **Spree multi-mode announcement (`Rush of Dread`, `Shifting Grift`, `One Last Job`):**
   - *Cards:* 3-mode Spree spells on crowded boards (e.g., `Shifting Grift` with many creatures, artifacts, and enchantments).
   - *Step:* Cast announcement (`Program::Modes` legal-mode check + multi-clause target enumeration, 2 targets per chosen mode).
   - *Growth axis:* Number of legal targets `N` per permanent type (up to 6 target picks across 3 modes, checking `ModeSelection` legality before paying mana).

## Progress
- Pass 1 (commit HEAD): authored + tested 6 slice-1 cards (Eriette's Lullaby, Form a Posse, Map the Frontier, Mourner's Surprise, Badlands Revival, Hell to Pay). Scryfall ids come from the local bulk (plan's ids were Oracle IDs); mana costs must be WUBRG-ordered (`{X}{W}{R}`). Cards use `five_color_setup`; X via `choose_mode`; searches via `pass_until(LookAndSelect)`+`select_card`. Hell to Pay deathtouch (Judith) and 4 ruling witnesses still outstanding. Remaining slice 1: Another Round, Full Steam Ahead, Seize the Secrets, Take for a Ride, Throw from the Saddle + 2 tokens (elemental_x_g, varmint_2_1_g); then slices 2-3.
- Pass 2 (commit HEAD): slice 1 cards all admitted (11/11) + tokens `token.elemental_x_g`, `token.varmint_2_1_g` and the `*/*` exception; `n_r otj::` 221/221 and `catalog` 68/68 pass. Author JSON via `/tmp/add_cards.py` pattern then run `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog` to reformat (never commit the indent=1 dump). Syntax learned: counters kind `plus_one_plus_one`; If uses `otherwise`; tests: `castable_with_pool` for cost, crime via Disenchant on opposing Sol Ring. Ruling witnesses still owed for slice 1 (Another Round multi-pass/token/opponent-owned, Hell to Pay deathtouch, Full Steam menace, Take for a Ride flash-after-crime, Throw Mount counter). Next: slice 2 (11 plot/spree cards), then slice 3 (Move.attach_to, AttachEntryClause, off_battlefield_matcher), then printings refresh, coverage report, rulings census.
- Pass 3 (commit a8cf204b5): slice 2 all 11 cards admitted with one directed test each (22 of 24 total). Syntax: JSON key is `token` (not `token_name`); `SelectCards.min` is an int (Rush of Dread uses 99 + max=DivUp half); players spec `{"players":"Opponent"}`; Spree modes via `Modes`; Plot via `statics: [{"Plot": cost}]`. Test helper: `/tmp/t.sh <filters>` pattern = lockf + `cargo test -p managym-cards --test n_r -- <filter>`. Ruling witnesses still owed for slices 1-2 (multi-mode order, Plot timing for each plot card, Step Between Worlds NAP choice/empty hand, Shifting Grift per-mode isolation, Jailbreak owner chooses top/bottom, Rush of Dread printed-order). Next: slice 3 (Binding Negotiation, One Last Job engine work), then witnesses, printings, coverage report, rulings census.

- Pass 4 (commit after a8cf204b5): slice 3 done, 24/24 cards admitted. `ZoneEntry.attach_choice` (Arc<ObjectClause>) carries Move.attach_to Chosen; `constrained_attach_choice` in proposed_event.rs; `Effect::chosen()` ignores attach_to; statics.rs face_down includes face-down exile. `n_r otj::` 234/234, catalog 68/68. Owed next (pass 5): ruling witnesses (slices 1-3), otj.none.txt/otj.jsonl ledger, then handoff checks (printings, coverage report, rulings census, clippy/fmt, SelectObjects/PolicyInput privacy check for BN, Hell to Pay deathtouch).

## Review targets

None open — built review pass 3 on `3946625b8` (merged with `origin/main` `6424518b9` at `e99d4b0a7`): all three pass-2 targets are **met**, no new concepts or rules types were added since pass 2 (concept-review page skipped per skill rule), and all cross-consumer checks pass:

1. **`test_every_native_continuation_stage_is_admitted` (`managym/src/decision_context.rs:1157-1164`) — Met:** split `Decision::AttachOnEntry` into two guarded literal match arms (`Aura` / `Equipment`); unfiltered `pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py tests/semantic/test_text_observation.py tests/model/test_input_readings.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q` passes **352/352**.
2. **Single `PermanentAttached` event on Reconfigure Equipment entry (`managym/src/flow/zones.rs:1858-1864`, `managym/src/flow/resolution.rs:9232-9262`) — Met:** extracted shared `apply_reconfigured_noncreature` helper; entry sets `permanent.attached_to` and emits `PermanentAttached` once without renewing the entry timestamp; `one_last_job_attaches_a_reconfigure_equipment_as_a_non_creature` verifies a single `BecomesAttached` trigger (`s.assert_life(0, 21)`).
3. **Final polish, rebuild & cross-consumer handoff checks on `3946625b8` — Met:**
   - `otj.shifting_grift` `b6645fda9972` summary updated in `managym/tests/fixtures/oracle_rulings/otj.jsonl`; `jailbreak_scheme_top_choice_puts_the_card_on_top` asserts `library_top(&s, 1)` is `"Craw Wurm"`.
   - `coverage.py report --batch .lf/scratch/batch.tsv` (24/24 Ready, 0 Blocked, Problems: None), `rulings_census.py --set otj` (137 cards, 580 tested / 0 ignored / 1 pre-existing needs / 47 out-of-scope / 0 missing / 0 stale), `judge_qa_census.py check` (0 missing / 0 stale), `public_api.py check` (matches `tests/public_api.json`), `cargo fmt --check`, and `cargo clippy --workspace --all-targets` all exit 0.
   - Rust tests pass: `n_r otj::` (309/309), `catalog` (68/68), `observability` (123/123), `printings::` (4/4), `conformance_tests` (6/6), `rules_tests` (`oracle_rulings` 1/1, `mechanic_rulings` 2/2, `cr_citations` 3/3), `managym-engine --lib` (`binding_negotiation` 1/1, `one_last_job` 1/1, `state_edit` 29/29).
   - Deferred to CI: `scripts/card_tests.py` (requires `cargo-nextest`, unavailable locally); `tests/model/test_effect_vocabulary.py` (not present in repo).

## Deferred findings

- **Catalog lint for `SelectCards { from: Zone(Battlefield) }` (separate outcome):** `Zone(Battlefield)` is owner-indexed and card-only in `SelectCards`; adding a catalog validation guard rejecting `Zone(Battlefield)` inside `SelectCards` would prevent future card batches from repeating this trap.
- **Spell controller vs. entry controller on `ZoneEntry.attach_choice` (note):** `constrained_attach_choice` evaluates `clause` relative to `entry_controller`, which matches `One Last Job` (returns from your graveyard under your control). If a future card puts an Aura/Equipment onto the battlefield under an opponent's control attached to a creature *you* control, carry `controller: PlayerId` on `AttachEntryClause`.
- **`Binding Negotiation` vs. `OpponentEffectsCantCauseDiscard` (note):** Under `Tamiyo, Collector of Tales`, `RevealHandDiscardChosen` currently returns without offering a choice, causing `If(Moved, otherwise: ...)` to run the exile branch even if the caster would have chosen a card and failed to discard it.
- **`Tumbleweed Rising` with only negative-power creatures (note):** Verify `CreateToken` clamps negative `base_pt` to 0 per CR 107.1b if a future test/card exercises negative-power maxima.

- Pass 6 (code fixes, uncommitted tests): targets 1 (observation.rs face-down filter), 2 (Each(ObjectClause) on Another Round/Pitiless Carnage/Rush of Dread), 3 (ShuffleIntoLibrary actor rebinding), 4 (Badlands Revival filter, Jailbreak `top`, Avarice `min: 1`) implemented; `cargo check -p managym` passes. Still owed: all witnesses/tests for targets 1-4, then targets 5 and 6 (AttachOnEntry prompt/except/can_enchant unify + witnesses; ledger rows, missing card witnesses, revert cn2/eoe tsv churn, full handoff checks). Run `catalog` with MANAGYM_CARDS_FORMAT=write if otj.json formatting complains.
- Pass 7 (commit 3d7c43c29): witnesses for targets 2-4 landed (Step Between Worlds single acceptor, Jailbreak top, Avarice no-decline, Pitiless Carnage token + stolen via Take for a Ride; token via `create_token("token.cat_1_1_w")`). `n_r otj::` 248/248, catalog 68/68. Still owed: target 1 privacy witnesses (Binding Negotiation across Observation/PolicyInput/text_observation/sampled worlds), Another Round token/stolen, Rush of Dread tokens, Badlands Revival filter, Pitiless trigger ordering (67336bb17b27); then targets 5 and 6.
- Pass 8 (commits after 3d7c43c29): reverted cn2/eoe tsv churn; AttachOnEntry prompt names Equipment; shared `can_enchant_permanent`; `Chosen{except:Some}` no longer dropped (leaves host unresolved); One Last Job Enchant-land witness (Utopia Sprawl). Still owed: target 1 privacy witnesses; Another Round token/stolen; Rush of Dread tokens; Pitiless trigger ordering (67336bb17b27); Badlands Revival filter tests; One Last Job protection (CR 702.16c)/Reconfigure/privacy-while-suspended witnesses; target 6 ledger rows in otj.jsonl, missing card witnesses (Take for a Ride flash, Throw Mount, Full Steam, Plan the Heist, Dance/Tumbleweed P/T), handoff checks.
- Pass 9: Binding Negotiation Observation privacy witness (foretold card hidden from caster, face_down for owner) added in n_r otj; passes. Still owed: PolicyInput/text_observation/sampled-world privacy for it; items 2-6 as in pass 8.
- Pass 10: Binding Negotiation PolicyInput (both layouts) + sampled-world privacy witness in `src/policy_input/tests.rs` (`binding_negotiation_keeps_a_face_down_exile_private_to_its_owner`, `-p managym-engine --lib`) passes. text_observation is Python-side over Observation JSON (covered by Observation witness). Still owed: items 2-6 as in pass 8 (Another Round token/stolen; Rush of Dread tokens; Pitiless trigger ordering 67336bb17b27; Badlands Revival filter; One Last Job protection/Reconfigure/suspended visibility; ledger rows + missing card witnesses; handoff checks).
- Pass 11: Another Round token+stolen witness committed (n_r otj::another_round 3/3). Still owed: Rush of Dread tokens; Pitiless trigger ordering (67336bb17b27); Badlands Revival filter; One Last Job protection/Reconfigure/suspended visibility; ledger rows + missing card witnesses; handoff checks.
- Pass 12: Rush of Dread token witness committed (n_r rush_of_dread 2/2). Still owed: Pitiless trigger ordering (67336bb17b27); Badlands Revival filter; One Last Job protection/Reconfigure/suspended visibility; ledger rows + missing card witnesses; handoff checks.
- Pass 13: Pitiless Carnage trigger-ordering witness + ledger repoint committed (pitiless_carnage 4/4 pass). Next: item (2) Badlands Revival, then (3),(4 rest: Shifting Grift b6645fda9972 still out-of-scope — needs witness check),(5).
- Pass 14: Badlands Revival filter/same-target/zero-target witnesses committed (3/3). Next: (3) One Last Job protection/Reconfigure/suspended visibility; (4) ledger rows + card witnesses; (5) handoff.
- Pass 15: One Last Job protection-from-white witness committed (one_last_job 3/3). Still owed: Reconfigure creature-Equipment + AttachOnEntry-suspended visibility witnesses; (4) ledger rows (Shifting Grift b6645fda9972) + card witnesses (Take for a Ride FlashIf, Throw Mount, Full Steam Ahead block limit, Plan the Heist, Tumbleweed P/T stability) — some exist at otj.rs ~5284-5440, strengthen/verify; (5) handoff checks.
- Pass 16: Shifting Grift ledger row flipped to tested; Tumbleweed/Dance P/T stability strengthened (pass). Still owed: Reconfigure + suspended AttachOnEntry visibility witnesses; handoff checks.
- Pass 17: Reconfigure/Full Steam/Take for a Ride/Throw witnesses + AttachOnEntry visibility witness committed; fixed Reconfigure Equipment entering attached (zones.rs). Handoff checks all pass; deferred: scripts/card_tests.py (no nextest), tests/model/test_effect_vocabulary.py (file absent). Annie Joins Up 'needs' ledger row is pre-existing, not in batch.

## Compress handoff

Shared entry host selection and suppression in enter_attached_choice. Combined the Jailbreak Scheme and Insatiable Avarice tests with their existing scenarios. The tests verify both library ends by identity, mandatory search and token size after a real increase in maximum power. Preserved ruling witness names.

Current source checks recorded in compress.log and compress.sh under both ordered locks and one build job. Passed 46 engine tests including state_edit, aura, attach and both policy cases, 307 OTJ, 6 conformance, 6 rules (Oracle, mechanic and CR), 68 catalog, 123 observability and 4 printing tests. Rebuilt the extension. Passed 88 Scryfall and coverage checks, 20 text checks and 5 input readings. Batch 24/24 printed, eligible and ready. OTJ snapshot 2026-12-29T10:00:32.606+00:00 has 580 tested, 0 ignored, 47 out of scope and 1 pre-existing needs (Annie Joins Up). No missing or stale rulings or judge rows. git diff --check passed.

## Card performance — optimize

Measured ed22dd1fc plus benchmark recipes on mini-heart against synced merge base 6424518b9 (git archive, isolated Cargo target). Discarded an earlier shared-target comparison because Cargo reused engine artifacts. Used sccache, both ordered locks per command, one job per Work brief and a 285s measurement bound. No engine edits. cargo fmt --all -- --check and git diff --check passed.

Uninstrumented workspace release defaults, /usr/bin/time -l on standalone examples. CI Engine Budget owns paired Linux timing.

| Workload | Base instructions | Branch instructions | Change | Base / branch seconds |
|---|---:|---:|---:|---:|
| bench_steps | 26,333,991,076 | 26,336,066,514 | +0.0079% | 3.040 / 3.128 |
| bench_search | 286,071,902,756 | 286,113,673,891 | +0.0146% | 37.023 / 36.684 |

All non-timing fields matched, including 512 games / 119452 steps / digest 143573614047661880, Search-64 seeds 1–3 digests 315857608085864485, 4742163620004439216, 17561986124750677614 and all three score digests. No material unrelated cost identified. Ordinary non-Aura entry without attach_choice returns before host enumeration in enter_attached_choice. The face-down lookup checks exile before scanning. No CR encoding trade indicated.

Run under locks with cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- otj-round otj-round-plain otj-carnage otj-grift otj-job --sizes 4,8,16. Repeat with --allocations --layers step. Raw final.jsonl and finalalloc.jsonl in scratch. Median microseconds and separately measured allocation bytes. Grift sums cast, three modes and six target checkpoint medians. Job auto-selects the only legal mode and graveyard target, excluding Tourach from N hosts.

| Operation | N=4 µs | N=8 µs | N=16 µs | Bytes 4 / 8 / 16 |
|---|---:|---:|---:|---|
| otj-round X=4, all picks and trigger ordering | 488.38 | 1207.25 | 3604.46 | 1279778 / 3925514 / 13428058 |
| otj-round-plain X=4, no triggers | 278.96 | 555.71 | 1321.42 | 511859 / 1213239 / 3312711 |
| otj-carnage sacrifice all Ox tokens | 58.08 | 106.83 | 235.54 | 100992 / 236516 / 645844 |
| otj-job resolve to Pacifism hosts | 15.42 | 17.00 | 21.25 | 24634 / 31146 / 45738 |
| otj-job choose host | 17.33 | 17.83 | 20.00 | 20107 / 26255 / 38551 |
| otj-grift announcement | 234.75 | 263.71 | 323.87 | 425810 / 565640 / 852932 |

Another Round grows 7.38× in time and 10.49× in bytes for 4× width and 40 / 80 / 160 steps. Gray Ogre control grows 4.74× in time. Difference includes ETB collection and ordering. Carnage time tracks width but bytes rise 6.4×. Job and Grift show no comparable growth.

Scope engine-measure to Another Round repeated picks and moves, separating the five flickers from trigger placement with the plain control. Compare full-batch allocations against Carnage. Preserve every selection and trigger order including the 5N initial offers. Check avoidable copying across repeated moves. Route confirmed global hotspots to engine-performance (brief disallows additional Work). Existing flow/triggers.rs rebuilds remaining offers per pick, inherently quadratic in total visible choices. No general trigger redesign or reduced choice set justified by this comparison.

## Engine measure — a6d38deaf — one slice

Reused the isolated card-perf base above. Only bench_states recipes changed since the paired runs. On mini-heart (16 GiB, both locks, one build job), reran the uninstrumented release examples separately from sample. Scratch compare.py verified all non-timing fields including the work and score digests against isolated and head. check.steps retired 26,327,332,792 instructions (−0.0253%, 2.956 s), check.search 286,271,045,626 (+0.0696%, 38.239 s). No evidence of a branch regression on ordinary boards.

sample at 1 ms on separate executions (steps.sample, search.sample, first six seconds or exit) found 974/2545 main-thread samples under project_full_board in steps, with permanent_data the largest leaf at 189. Search spent 1315/4448 samples under priority_actions, including 790 under priority_play_routes. These are inclusive counts. Neither profile singled out the new attachment or exile logic.

Extended the release benchmark-feature bench_states command above with otj-round otj-round-plain otj-carnage otj-job --sizes 4,8,16,32,64 --layers step (batches.jsonl digest 59d9601823403225f76a6e4aeef028259e536236082dd29d3757a9077ebdfd72). Median resolve-batch time in ms follows.

| Board | 4 | 8 | 16 | 32 | 64 |
|---|---:|---:|---:|---:|---:|
| Another Round, Glutton | 0.512 | 1.254 | 3.790 | 12.864 | 48.399 |
| Another Round, Ogre | 0.286 | 0.573 | 1.370 | 3.711 | 11.826 |
| Pitiless Carnage | 0.061 | 0.110 | 0.246 | 0.657 | 2.042 |

Both flicker boards computed five boards at every width. At 64 the Glutton run found 320 triggers in 640 steps vs 321 steps without triggers. Job resolved to 63 legal hosts in 45 µs and selected one in 34 µs. Separate initial run width.jsonl stopped at otj-grift 64 with unexpected PlayerId(1) priority offers in msh.rs:189. Grift completed through 32 (six targets), no 64 result claimed. Reproduce separately with otj-grift --sizes 64 --layers step. Diagnose fixture setup before extending it, retaining all modes and six target decisions.

Slice 1 complete in 8ee2732cc. PermanentLkiLog::retained_form skips empty form history. Debug departed_copy 2/2 and another_round 3/3 passed including mixed/released forms, both views, trigger descriptions and ordered actions after forked command replay. Formatting and diff checks passed. Scratch paired.sh on mini-heart under both locks compared a6d38deaf and this change for 16×64 Gluttons per run (before/after/after/before). Median resolve ms 46.25/42.62/42.83/49.02, instructions 40.024/38.383/38.272/40.060 billion, 320 choices and identical work/digests. Profile source_face → PermanentLkiLog::get samples 201/2516 to 0/2213. Four-fixture sweep matched all 121 records excluding time, with a noisy single 64 result of 55.91 vs 48.40 ms. Ordinary release steps/search matched isolated work and digests at −0.053%/+0.021% instructions. No further implementation slices.

### engine-performance follow-up (recorded here per no additional Work)

General permanent projection and search priority costs predate these cards. Reproduce with the two release examples above. Require a paired instruction reduction at equal digests and unchanged observations, legal offers and order before considering broad changes. No global optimization slice in this batch.

## Engine performance review — pass 1 (commit `8ee2732cc`)

### What held
- **Semantic soundness of Slice 1 (`PermanentLkiLog::retained_form`):** `by_object` and `indexes` are private to `PermanentLkiLog`; `insert` indexes every `copiable.is_some()` departure into `indexes.forms`, `retain_forms` removes entries only when clearing `copiable = None`, and no deserialization path bypasses `insert`. `source_face` preserves live copy checks, live face checks, departed retained forms, and base-definition fallback.
- **Honest same-machine numbers (`mini-heart`, verified via `compare-form.py` and `compare-batches.py`):**
  - Uninstrumented release `bench_steps` vs isolated base `6424518b9`: `26,333,991,076 -> 26,319,966,928` instructions retired (`-0.053%`), exact work & digest `143573614047661880`.
  - Uninstrumented release `bench_search` vs isolated base `6424518b9`: `286,071,902,756 -> 286,132,171,862` instructions retired (`+0.021%`), exact work, seed 1–3 digests (`315857608085864485`, `4742163620004439216`, `17561986124750677614`), and all three `score_digest_blake3` hashes.
  - Paired ABBA `otj-round` (`16×64` Gluttons, `a6d38deaf` vs `8ee2732cc`): retired instructions `40.024B / 40.060B -> 38.383B / 38.272B` (`-4.14%` / `-4.42%`), median resolve `46.25 / 49.02 ms -> 42.62 / 42.83 ms`, all 113 non-timing fields identical. CPU profile `source_face -> PermanentLkiLog::get` dropped from `201/2516` (`8.0%`) to `0/2213`.

Slice 2 complete in ce332c421. View::live_reference bypasses discarded LKI while preserving full reference and uncatalogued stack fallback. Debug visibility 3/3 and another_round 3/3 including forked replay passed, fmt and diff clean. mini-heart under both ordered locks with sccache and one job, live-paired.sh vs 8ee2732cc ABBA 16×64 Gluttons 38.335/36.777/36.789/38.357B instructions (−4.06%/−4.09%), medians 42.87/39.52/38.70/42.56 ms, all 113 non-time records identical. PermanentLkiLog::get 237/2213 → 13/2120 samples. live-ordinary.sh release steps 26,349,411,326 (+0.059%), search 286,161,145,958 (+0.031%) vs isolated 6424518b9, work and all digests identical. Kept for measured trigger savings, no ordinary speedup claimed. CI Engine Budget pending. No further planned slices.

## Engine performance review — pass 2 (commit `ce332c421`)

### What held
- **Semantic soundness of Slice 2 (`View::live_reference`):**
  - `View::live_reference` returns `Some(VisibleReference::default())` for hidden live objects (so `View::reference`'s `unwrap_or_else(|| object_lki ...)` never fires for hidden live objects), `Some(...)` for visible outside-game cards (tested for both owner and opponent in `outside_game_reference_is_private_before_reveal`), and `None` only for departed/invisible non-live objects.
  - `View::reference` delegates directly to `live_reference` + `object_lki` fallback (exact equivalence).
  - `View::focus_id` and `Observation::routed_focus` only read `.object`, which is always `None` on the `object_lki` fallback.
  - `View::trigger_program` immediately overwrites `program.source.definition` from `pending_trigger_definition`, and `View::stack_program` only uses `live_reference` when `object.source_definition_id().and_then(|id| id.catalog_id()).is_some()` (otherwise keeping `self.reference(source)` for uncatalogued/face-down sources).
  - Targeted debug tests (`live-tests.log`) pass: `departed_sources_and_stack_targets_never_follow_new_incarnations`, `face_down_spell_reference_uses_stack_alias_for_both_viewers`, `outside_game_reference_is_private_before_reveal`, and `otj::another_round_*` (3/3).
- **Honest same-machine numbers (`mini-heart`, verified via `compare-ordinary.py` and `compare-live.py`):**
  - Uninstrumented release `bench_steps` vs isolated base `6424518b9`: `26,333,991,076 -> 26,349,411,326` instructions retired (`+0.059%`, `3.175 s` vs `3.040 s`), exact work (`512` games / `119452` steps) & digest `143573614047661880`.
  - Uninstrumented release `bench_search` vs isolated base `6424518b9`: `286,071,902,756 -> 286,161,145,958` instructions retired (`+0.031%`, `37.125 s` vs `37.023 s`), exact work, seed 1–3 digests (`315857608085864485`, `4742163620004439216`, `17561986124750677614`), and all three `score_digest_blake3` hashes.
  - Paired ABBA `otj-round` (`16×64` Gluttons, `8ee2732cc` vs `ce332c421`): retired instructions `38.335B / 38.357B -> 36.777B / 36.789B` (`-4.06%` / `-4.09%`), median resolve `42.87 / 42.56 ms -> 39.52 / 38.70 ms`, all 113 non-timing records identical.
  - **Cumulative Slices 1 + 2 (`a6d38deaf -> ce332c421`) on `otj-round` N=64:** `~40.04B -> ~36.78B` retired instructions (`~-8.1%`), median resolve `~47.6 ms -> ~39.1 ms`, and `PermanentLkiLog::get` dropped from `~438` samples (`201` via `source_face` + `237` via `View::reference`) to `13/2120` (`0.6%`).
- **Deferred to CI:** paired Linux timing under CI `Engine Budget`.

### Ruled out / global `engine-performance` follow-ups (out of scope for this card batch; no additional Work per brief)
- `Observation::project_permanents` / `Observation::permanent_data` (`347/2120` = `16.4%` in `live-round.sample`, incl. `ManaCost::clone` `60/2120`; `189/2545` leaf in `bench_steps`) and `priority_actions` / `priority_play_routes` in `bench_search` — pre-existing global costs.
- `ContinuationFrame` by-value construction, moves, and drops (`try_build_continuation_frames` `556/2120` = `26.2%`, incl. `_platform_memmove` `279/2120` total, `program_frame` `116/2120`, `drop_in_place<ContinuationFrame>` `36/2120`, `DecisionProgram::clone` `26/2120`) — `ContinuationFrame` is a public `#[pyclass(get_all, frozen)]` surface; layout/boxing changes belong to a separate global `engine-performance` follow-up.
- `project_effect_execution` serde token serialization (`117/2120` = `5.5%` in `live-round.sample`) — pre-existing global continuation-frame serialization on resolving effects.
- Quadratic `OrderTriggers` full-observation projection (`Observation::populate_stack_objects` `171/2120` = `8.1%`, `Observation::action_option` / `action_description_with_trigger` `182/2120` = `8.6%`, `View::pending_programs` `136/2120` = `6.4%`, `View::trigger_program` `109/2120` = `5.1%`) — inherent to preserving complete `5N` trigger choices, stack projections, and action descriptions without narrowing choices or observations.
- `otj-grift` N=64 fixture panic (`msh.rs:189`, unexpected `PlayerId(1)` priority offers with 32 `Bonesplitter`s) — benchmark harness setup quirk, not a card/engine regression.

### Decision
- **`advance`:** both departed-source LKI bottlenecks exposed by `Another Round` are eliminated with verified `-8.1%` cumulative retired instructions on `otj-round` N=64, zero semantic regressions, and flat ordinary `bench_steps`/`bench_search` instructions at exact matching digests. No further scoped, credible headroom remains in this card batch.
