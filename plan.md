# Plan: MOM 4 — MOM Instants and Sorceries Part 2 of 2 (25 cards)

Task `c591e2` · Branch `jack-heart/c591e2-mom-4-mom` (reconciled on `d33d5eceae`, post-`3dc4f8fc0c`).
All 25 assigned Pioneer-on-Arena paper cards are currently unbuilt (`0/25` in `printings/*.tsv`, `0/25` in `managym/cards/data/`, `0/25` in `.lf/wave/coverage/review.jsonl`).
Assigned IDs are tracked in `.lf/scratch/batch.tsv` (note: *Sunder the Gateway*'s canonical Scryfall Oracle ID is `88d49309-e7d7-486d-8696-cd66bec2fe33`, correcting the brief's `e7d4` typo).

## Build, Lock & Environment Constraints

- Run on this MacBook using `uv run` and `sccache`.
- Local Scryfall snapshot: `/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz`.
- **Shared native build lock:** prefix every foreground native build, test, measurement, and extension rebuild with:
  ```sh
  /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 <cmd>
  ```
  Release the lock between commands. Keep every test execution bounded under 5 minutes (use `perl -e 'alarm 285; exec @ARGV' -- <cmd>` inside the locked command when needed). Never induce artificial load; use bounded fixtures only.
- Preserve `0.4.x` compatibility, both `card_frames` settings (`false` and `true`), exact legal offers, hidden information, replay digests, and Engine Budget / Stress States budgets.
- Rebuild this checkout's native extension (`uv run python scripts/build_managym_extension.py`) before refreshing printings/fixtures and running `coverage.py`, `rulings_census.py`, and `judge_qa_census.py check`.

## Shared mechanisms

**Zero new or reshaped engine/state/observation/policy-input mechanisms are required.** Every card in this 25-card cohort composes directly from existing `managym-state` and `managym-engine` primitives, with one new printed token (`token.elemental_1_1_ur` in `managym/cards/data/tokens.json`) and zero cross-engine refactors or deleted symbols.

Cross-engine verification of the key existing mechanisms exercised by this cohort:

- **Conditional modal cap (`Program::Modes.up_to` with `EffectValue`, CR 700.2a / 601.2b) — *See Double*:**
  - *Phase*: `crates/engine/src/game/casting.rs` models conditional modal eligibility via `ModalSelectionCondition` evaluated during announcement.
  - *Forge*: `cardsfolder/s/see_double.txt` uses `Charm | MinCharmNum$ 1 | CharmNum$ Count$Compare Y GE8.2.1` with `PlayerCountOpponents$HighestCardsInGraveyard`.
  - *XMage*: `Mage.Sets/src/mage/cards/s/SeeDouble.java` calls `getModes().setMoreCondition(2, CardsInOpponentGraveyardCondition.EIGHT)`.
  - *managym*: Existing `Modes { min: 1, up_to: Some(Add(1, Min(1, DivDown(Player(EachOpponent, CardsInGraveyard, Max), 8)))) }` evaluated once at announcement in `managym/src/flow/modes.rs` (same pattern as `ltr.flame_of_anor`, `dsk` Delirium modal, `lci` Descend 8 modal). Combined with `StaticAbility::CantBeCopied` (`managym/src/flow/retarget.rs:509`, matching `sos.json:1161`), `Effect::CopySpell { what: Target, targets: MayChooseNew }` (permanent spell copy -> token per CR 608.3f / 707.10f), and `Effect::CreateTokenCopy`. No observation/policy-input schema changes; both `card_frames` settings already project `ChooseMode`, `ChooseTargets`, `CopySpell`, and `CantBeCopied`.

- **Excess damage across creatures, planeswalkers, and battles (`EffectValue::ExcessDamage`, CR 120.4a / 120.10) — *Nahiri's Warcrafting*:**
  - *Phase*: no MOM battle-excess precedent verified in `casting.rs`.
  - *Forge*: `cardsfolder/n/nahiris_warcrafting.txt` chains `DealDamage | ExcessSVar$ X` -> `Dig | DigNum$ X | Optional$ True | DestinationZone$ Exile | RestRandomOrder$ True` -> temporary play effect.
  - *XMage*: `Mage.Sets/src/mage/cards/n/NahirisWarcrafting.java` uses a custom `NahirisWarcraftingEffect` computing excess damage and digging top X.
  - *managym*: `Game::excess_for_damage` (`managym/src/flow/damage.rs:121-148`) already handles creature toughness minus marked damage (including deathtouch and ignoring indestructible), planeswalker loyalty counters, and battle defense counters (taking max lethal for multi-typed permanents), computed post-replacement/prevention. Composes cleanly with `SelectCards { from: {LibraryTop: "ExcessDamage"}, max: 1 }` + `Move(Exile)` + `GrantPlay(ThisTurn, play_lands: true)` + `Move(Unselected, Library, BottomRandom)` in both `effects` and `if_declined`.

- **Divided counter targeting with `min: 0` (`TargetRequirement.division` + `EffectValue::TargetDivision`, CR 601.2d / 608.2b) — *Storm the Seedcore*:**
  - *Phase*: `crates/engine/src/game/casting.rs` models divided targeting via `DistributionUnit`.
  - *Forge*: `cardsfolder/s/storm_the_seedcore.txt` sets `TargetMin$ 0 | TargetMax$ 4 | CounterNum$ 4 | DividedAsYouChoose$ 4`.
  - *XMage*: `Mage.Sets/src/mage/cards/s/StormTheSeedcore.java` uses `TargetCreaturePermanentAmount(4, FILTER_CONTROLLED_CREATURES)`, whose constructor (`TargetCreaturePermanentAmount.java`) defaults `minNumberOfTargets = 0` for `amount > 3`.
  - *managym*: `managym/src/flow/targeting.rs:858` skips division when `count == 0` (`min: 0`) and requires `>= 1` per target summing to 4 when `count > 0` (same pattern as `fdn` Chandra `-4` and `rna.biogenic_upgrade`).

- **Multi-clause `DistinctFromEarlier` targeting + simultaneous multi-source damage (`TargetRelation::DistinctFromEarlier`, `Effect::DealDamage.by`, CR 115.1 / 608.2b / 120.3) — *Tandem Takedown*:**
  - *Forge*: `cardsfolder/t/tandem_takedown.txt` chains `Pump (TargetMin$ 0 | TargetMax$ 2)` -> `DealDamage` with distinct second target.
  - *XMage*: `Mage.Sets/src/mage/cards/t/TandemTakedown.java` uses `AnotherTargetPredicate(3)` + `TargetsDamageTargetsEffect(false)`.
  - *managym*: `targeting.rs:1332-1340` already runs lookahead for later `min > 0` `DistinctFromEarlier` clauses (blocking self-exhausting picks in Clause 0 when only 1 permanent exists while allowing 0 targets in Clause 0), and `resolution.rs:6531-6537` iterates `by: ClauseTarget(0)` binding `Affected` per source to build one simultaneous damage batch.

- **Dynamic damage-prevention shield alongside static-set hexproof (`Modification::Replacement(ModifyDamage)`, CR 611.2c / 615.1) — *Surge of Salvation*:**
  - *Forge*: `cardsfolder/s/surge_of_salvation.txt` grants hexproof to `You & Valid Permanent.YouCtrl` (locked at resolution) and creates an `Effect` with `DMPrevent` (`ValidSource$ Card.Red,Card.Black | ValidTarget$ Creature.YouCtrl`).
  - *XMage*: `Mage.Sets/src/mage/cards/s/SurgeOfSalvation.java` pairs `GainAbilityControllerEffect` + `GainAbilityControlledEffect` with a turn-long `PreventionEffectImpl`.
  - *managym*: `ApplyContinuous(Players: You, Hexproof)` + `ApplyContinuous(Each You Permanent, AddKeywords([hexproof]))` (matching `blb.dawns_truce`, locking permanents at resolution) + `ApplyContinuous(Players: You, Replacement(ModifyDamage { source: Matching(AnyOf([Black, Red])), recipient: Matching(You, Creature), transform: PreventAll }))`. Verified in `managym/src/flow/proposed_event.rs:6482-6500` and `damage.rs:588-618`: `player_effects(affected_controller)` finds the shield dynamically for creatures entering or coming under your control later in the turn, and `damage_source_in_scope` matches spells on the stack, battlefield permanents, multicolored B/R sources, and departed LKI sources.

- **Sequential resolution picks from spell targets (`Effect::SelectCards { from: "Targets" }`) — *Wicked Slumber*:**
  - *Forge*: `cardsfolder/w/wicked_slumber.txt` chains two `PutCounter | Choices$ Card.targetedBy` subabilities.
  - *XMage*: `Mage.Sets/src/mage/cards/w/WickedSlumber.java` runs a custom `OneShotEffect` twice with `PermanentReferenceInCollectionPredicate` and `withNotTarget(true)`.
  - *managym*: `Effect::SelectCards { from: "Targets", min: 1, max: 1, effects: [PutCounters(Selected, stun, 1)] }` repeated twice (reusing the `from: "Targets"` pattern from `dsk.trial_of_agony` and `woe.back_for_seconds`). Naturally filters to remaining legal targets at resolution, auto-assigns both counters when 1 legal target remains, and offers full choice (2-0, 0-2, 1-1) when 2 legal targets remain.

- **Removing up to N mixed counters (`Effect::RemoveCounters { optional: true }`) — *Render Inert*:**
  - *Forge*: `cardsfolder/r/render_inert.txt` uses `RemoveCounter | CounterType$ Any | CounterNum$ 5 | UpTo$ True`.
  - *XMage*: `Mage.Sets/src/mage/cards/r/RenderInert.java` uses `RemoveUpToAmountCountersEffect(5)`.
  - *managym*: `Effect::RemoveCounters { from: Target, count: 5, optional: true }` (`resolution.rs:5046-5110`, matching `one.json:498`) offers every present counter kind plus Stop at each step, handles 0-counter permanents without spurious choices, and lets players remove any mix (including all 5 defense counters on a Siege battle).

## Slices

### `slice-1` — Convoke, Incubate, Direct Removal, Token & Impulse (13 cards + 1 token)

**Files touched:**
- `managym/cards/data/tokens.json` — add `token.elemental_1_1_ur` (`tmom #9`, Scryfall `28a7a9b0-d823-4b34-829f-ade81fc141e0`, 1/1 Blue/Red Elemental creature token).
- `managym/cards/data/mom.json` — add 12 MOM cards (sorted by `key`).
- `managym/cards/data/xln.json` — add `xln.vanquish_the_weak` (sorted by `key`).
- `managym/cards/tests/cards/mom.rs` — directed behavior, interaction, negative, and ruling-witness tests for the 12 MOM cards.
- `managym/cards/tests/cards/xln.rs` — directed behavior and negative tests for `xln.vanquish_the_weak`.
- `managym/tests/fixtures/oracle_rulings/{mom.jsonl,mom.none.txt,xln.none.txt}` — add ruling witnesses & zero-ruling keys for Slice 1 (or complete in Slice 2 handoff after printings refresh).

**Cards & authoring blueprints:**
1. `mom.meeting_of_minds` (`mom #66`, `508b8650-c283-4e54-abdc-32ec2fb1ee34`, `{3}{U}`, Instant): `mana_assists: ["Convoke"]`, `DrawCards(2)`.
   - *Tests*: convoke with summoning-sick creature, attacking/blocking creature stays in combat, multicolored creature pays either color or `{1}`, mana-ability tap/sac ordering (can't reuse for convoke), convoke + cost increase/reduction/alternative cost, mana value unchanged.
2. `mom.merciless_repurposing` (`mom #117`, `70edec35-1770-47f0-9ad2-32e597ee0327`, `{4}{B}{B}`, Instant): `Move(Target(Creature), Exile)` + `Incubate(3, "token.incubator")`.
   - *Tests*: exiles creature and creates Incubator with 3 +1/+1 counters transformable for `{2}` into 3/3 Phyrexian; illegal target at resolution fizzles spell (no Incubate — Ruling #1).
3. `mom.mirrodin_avenged` (`mom #118`, `750b2090-7fd4-4048-a148-9a5fc7b6f265`, `{B}`, Instant): `Destroy(Target(Creature, dealt_damage_this_turn: true))` + `DrawCards(1)`.
   - *Tests*: destroys creature dealt combat or noncombat damage this turn and draws 1; cannot target undamaged creature; illegal target fizzles draw.
4. `mom.rals_reinforcements` (`mom #158`, `74d0bb76-075c-49d7-9afb-e5bcf5b654f7`, `{1}{R}`, Sorcery): `CreateToken("token.elemental_1_1_ur", count: 2)`.
   - *Tests*: creates two 1/1 blue and red Elemental creature tokens (checks colors, subtypes, P/T, sorcery timing).
5. `mom.searing_barb` (`mom #163`, `69f156b6-68c2-4787-b3f0-6d1079bb576f`, `{2}{R}`, Sorcery): `TargetClause` any target (`players: AnyPlayer`, `zones: [Battlefield]`, `card_types_any: [Creature, Planeswalker, Battle]`) -> `DealDamage(2, Target)`, `ApplyContinuous(Matching(Target, Creature), Restriction(CantBlock), EndOfTurn)`, `Incubate(1, "token.incubator")`.
   - *Tests*: creature target takes 2 dmg, can't block this turn (even if damage prevented!), incubates 1; player/battle target takes 2 dmg and incubates 1 without crashing; illegal target fizzles incubate.
6. `mom.shatter_the_source` (`mom #164`, `032720a1-410b-4638-9294-35fd8e27375f`, `{5}{R}`, Instant): `mana_assists: ["Convoke"]`, `Modes`: Mode 0 `DealDamage(6, Target(Creature|PW|Battle))`; Mode 1 `Destroy(Target(Artifact))`.
   - *Tests*: convoke both modes (creature, planeswalker, battle, artifact), cannot target player, illegal target fizzles.
7. `mom.sunder_the_gateway` (`mom #39`, `194ad785-21bb-4ce6-8776-31c67259fb99`, `{1}{W}`, Sorcery): `Modes`:
   - Mode 0: `TargetClause(Battlefield, Opponent, Artifact|Enchantment, none_of: [{token: true}])` -> `Destroy(Target)` + `Incubate(2)`.
   - Mode 1: `Incubate(2)` + `Transform(Chosen { zones: [Battlefield], whose: You, token: true, subtype: "Incubator" })`.
   - *Tests (Forge/XMage scenarios + rulings)*: Mode 0 destroys opponent's nontoken artifact/enchantment and incubates 2; cannot target own permanents or artifact/enchantment tokens; illegal target fizzles incubate (Ruling #1). Mode 1 incubates 2 and transforms either the newly created Incubator or a pre-existing Incubator token with different counter count (real choice offered, Ruling #2); already-transformed Phyrexian token is not eligible.
8. `mom.transcendent_message` (`mom #83`, `3261c7e6-45be-44d1-8855-026359ba0ae7`, `{X}{U}{U}{U}{U}`, Instant): `mana_assists: ["Convoke"]`, `DrawCards(X)`.
   - *Tests*: X=0 and X>0 paid with mix of lands and blue/non-blue/multicolored convoke creatures; verifies exact X drawn and convoke payment legality.
9. `mom.traumatic_revelation` (`mom #127`, `59d40511-c9ff-466c-8eb9-cc7afc5c2eab`, `{1}{B}`, Sorcery): `TargetClause(Opponent)` -> `RevealHandDiscardChosen(player: Target, predicate: any_of([Creature, Battle]), optional: true)` + `If(Moved, otherwise: [Incubate(3)])`.
   - *Tests (Forge/XMage scenarios)*: reveals opponent's hand (check viewer privacy/knowledge update); choosing creature or battle discards it and does NOT incubate; declining even when a creature/battle is in hand incubates 3; opponent hand with only non-creature/non-battle cards auto-incubates 3; verify discard-replacement case (e.g., *Rest in Peace* — choosing card still does NOT incubate!).
10. `xln.vanquish_the_weak` (`xln #127`, `e599ed0b-4b3b-4341-b6ac-7fdfdc6799a3`, `{2}{B}`, Instant): `Destroy(Target(Creature, max_power: 3))`.
    - *Tests*: destroys power 3 creature; rejects power 4 creature; fizzles if pumped to 4 before resolution (CR 608.2b).
11. `mom.volcanic_spite` (`mom #170`, `69490262-afc2-4692-8fac-b771a972c8f8`, `{1}{R}`, Instant): `DealDamage(3, Target(Creature|PW|Battle))` + `SelectCards(from: Hand, max: 1, effects: [Move(Selected, Library, Bottom), If(Moved, then: [DrawCards(1)])])`.
    - *Tests*: deals 3 to creature/PW/battle, optional bottom-from-hand draws 1; declining bottom draws 0; empty hand draws 0; illegal target fizzles rummage (Ruling #1).
12. `mom.wicked_slumber` (`mom #84`, `140cd8bd-74d4-4cb1-b78f-8de3cbd878ff`, `{3}{U}`, Instant): `mana_assists: ["Convoke"]`, `TargetClause(min: 0, max: 2, Creature)` -> `Tap(Targets)`, `SelectCards(from: Targets, min: 1, max: 1, effects: [PutCounters(Selected, stun, 1)])`, `SelectCards(from: Targets, min: 1, max: 1, effects: [PutCounters(Selected, stun, 1)])`.
    - *Tests (Forge/XMage scenarios + rulings)*: convoke + 2 targets putting 1+1 stun counters OR 2+0 on one target (Ruling #7); 1 of 2 targets illegal before resolution puts both stun counters on remaining legal target, both illegal fizzles (Ruling #8); targeting already-tapped creatures still puts stun counters (Ruling #9); 0 targets legal and resolves cleanly; stun counter prevents untap.
13. `mom.wrenns_resolve` (`mom #173`, `9a47999c-12d5-4e1a-a9c1-40a1757007f1`, `{1}{R}`, Sorcery): `Move(LibraryTop(2), Exile)` + `GrantPlay(Moved, ThroughYourNextTurn, terms: {play_lands: true})`.
    - *Tests*: exiles top 2; playable this turn and through end of your next turn (not opponent's turn for sorcery/land, normal timing & mana costs apply — Ruling #1); unplayed cards remain exiled after your next turn ends (Ruling #2).

**Slice 1 test roots & focused commands (run under `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3`):**
- Canonical format: `(cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog)`
- Card tests (`--test m` for `mom`, `--test s_z` for `xln`):
  `(cd managym && cargo test -p managym-cards --test m mom:: -- --test-threads 2)`
  `(cd managym && cargo test -p managym-cards --test s_z xln::vanquish_the_weak -- --test-threads 2)`

**Deleted symbols:** None.

---

### `slice-2` — Library Partition, Excess Damage, Counters, Flicker, Conditional Modal Copy, Divided Counters, Dynamic Prevention, Multi-Source Bite, Animation & Handoff (12 cards)

**Files touched:**
- `managym/cards/data/mom.json` — add remaining 12 MOM cards (sorted by `key`).
- `managym/cards/tests/cards/mom.rs` — directed behavior, negative, interaction, visibility, fork/replay, and ruling-witness tests for the 12 MOM cards.
- `managym/cards/src/printings/{mom.tsv,xln.tsv}` — refreshed via `refresh_printings.py`.
- `managym/tests/fixtures/scryfall_cards/{mom.jsonl,tmom.jsonl,xln.jsonl}` — refreshed via `refresh_card_fixture.py`.
- `managym/tests/fixtures/oracle_rulings/{mom.jsonl,mom.none.txt,xln.none.txt}` — complete ruling dispositions for all 25 cards (69 rulings + 7 zero-ruling keys).
- `managym/tests/fixtures/judge_qa.jsonl` — link any Cranial Insertion Q&A newly brought in-scope by these 25 cards (per `judge_qa_census.py check`).

**Cards & authoring blueprints:**
14. `mom.moment_of_truth` (`mom #67`, `0e758594-a48c-4508-b400-9028aec07f63`, `{1}{U}`, Instant): nested `SelectCards(LibraryTop(3), min: 1, max: 1)` -> `Move(Selected, Hand, unrevealed: true)` + `SelectCards(Unselected, min: 1, max: 1)` -> `Move(Selected, Graveyard)` + `Move(Unselected, Library, Bottom)` (matching `stx.expressive_iteration`).
    - *Tests (Forge/XMage + ruling)*: 3+ card library puts 1 unrevealed to hand, 1 to GY, 1 to bottom (verify opponent does not see hand/bottom identities); 2-card library puts 1 to hand and 1 to GY (Ruling #1); 1-card library puts 1 to hand; 0-card library resolves cleanly.
15. `mom.nahiris_warcrafting` (`mom #155`, `a0453fea-3c88-4eb1-818a-9efa01986852`, `{1}{R}{R}`, Sorcery): `DealDamage(5, Target(Creature|PW|Battle))` + `SelectCards(from: {LibraryTop: "ExcessDamage"}, max: 1, effects: [Move(Selected, Exile), GrantPlay(Moved, ThisTurn, terms: {play_lands: true}), Move(Unselected, Library, BottomRandom)], if_declined: [Move(Unselected, Library, BottomRandom)])`.
    - *Tests (Forge/XMage + all 5 rulings)*: 5 dmg to 2/2 -> 3 excess (looks at 3, exiles 1 playable this turn, puts 2 on bottom random); 5 dmg to 5/5 with 2 marked damage -> 2 excess (Ruling #1); 5 dmg to 3/3 indestructible -> 2 excess; 5 dmg to 3-loyalty planeswalker -> 2 excess, and to 3-defense Siege battle -> 2 excess (Ruling #2); 5 dmg to 6/6 -> 0 excess (no look/exile); declining exile puts all X on bottom; normal timing/cost for exiled spell (Ruling #3); land-drop limit respected (Ruling #4); unplayed card stays exiled after EOT (Ruling #5).
16. `mom.render_inert` (`mom #123`, `b3b66ef5-9b93-4042-a618-c1ade83d0004`, `{2}{B}`, Sorcery): `TargetClause(Battlefield)` -> `RemoveCounters(from: Target, count: 5, optional: true)` + `DrawCards(1)`.
    - *Tests (Forge/XMage + both rulings)*: removes chosen mix of different counter kinds (e.g. +1/+1 + stun) up to 5 from opponent's permanent and draws 1 (Ruling #1); can stop early (0..4 removed); removes all 5 defense counters from a Siege battle, defeating it (defeat trigger fires after draw); targets 0-counter permanent and still draws 1 (Ruling #2); illegal target fizzles draw.
17. `mom.scrollshift` (`mom #34`, `6fc278d1-2ea4-4fbc-95cd-a9cd48c3c630`, `{2}{W}`, Instant): `TargetClause(min: 0, max: 1, Battlefield, You, Artifact|Creature|Enchantment)` -> `Move(Targets, Exile)` + `Move(Moved, Battlefield, under: Owner)`, then `DrawCards(1)`.
    - *Tests (ruling + flicker edge cases)*: flickers artifact/creature/enchantment you control (retriggers ETB, drops counters/damage) and draws 1; stolen opponent permanent returns under its **owner's** control; token exiled stays gone (doesn't return) and still draws 1; 0 targets legal and draws 1; 1 target becoming illegal fizzles spell and does NOT draw (Ruling #1).
18. `mom.see_double` (`mom #77`, `41634103-7b58-4feb-84b7-90a07a7b474f`, `{2}{U}{U}`, Instant): `statics: ["CantBeCopied"]`, `Modes { min: 1, up_to: Add(1, Min(1, DivDown(Player(EachOpponent, CardsInGraveyard, Max), 8))) }`:
    - Mode 0: `TargetClause(Stack)` -> `CopySpell(Target, MayChooseNew)`.
    - Mode 1: `TargetClause(Battlefield, Creature)` -> `CreateTokenCopy(Target)`.
    - *Tests (Forge/XMage + all 14 rulings)*: `CantBeCopied` blocks copying See Double itself (e.g., *Chandra, Hope's Beacon* / another *See Double*); `<8` cards in opponent GY allows only 1 mode, `>=8` allows choosing both (Ruling #1); shrinking opponent GY below 8 after casting does not undo both modes (Ruling #2); copied spell is not cast (no cast triggers, Ruling #3), controlled by copier and resolves first (Ruling #4), may choose new targets or keep / stays unchanged if none legal (Ruling #5), copies modal spell's chosen mode (Ruling #6), copies X (Ruling #7), copies divided damage/counters (Ruling #8), copies paid additional/kicker costs without paying again (Ruling #9), copying permanent spell creates token (CR 608.3f); Mode 1 token copies printed/copiable values only (no counters/pumps/tapped state, Ruling #10), X=0 on creature copy (Ruling #11), copies token characteristics (Ruling #12), copies copy-of-copy (Ruling #13), triggers ETB / "enters with" (Ruling #14).
19. `mom.seed_of_hope` (`mom #204`, `084a8b94-0c5d-41e0-88e4-fe91ab92c09d`, `{G}`, Instant): `MillCards(2)` + `SelectCards(from: CardsThisWay, predicate: any_of([Artifact, Battle, Creature, Enchantment, Land, Planeswalker]), max: 1, effects: [Move(Selected, Hand)])` + `GainLife(2)`.
    - *Tests*: mills 2, may return permanent card (incl. Land/Battle/Creature) from milled cards to hand, gains 2 life; cannot pick instants/sorceries or cards already in GY before milling; declining or missing permanent still gains 2 life.
20. `mom.storm_the_seedcore` (`mom #206`, `bf989a4d-3209-4071-b6e9-d2b99372ec10`, `{2}{G}{G}`, Sorcery): `TargetClause(min: 0, max: 4, division: 4, Battlefield, You, Creature)` -> `PutCounters(Targets, plus_one_plus_one, TargetDivision)` + `ApplyContinuous(Each(Battlefield, You, Creature), AddKeywords([vigilance, trample]), EndOfTurn)`.
    - *Tests (Forge/XMage + all 3 rulings)*: distributes 4 counters across 1..4 targets (>=1 each, e.g. 2/2 or 2/1/1, Ruling #1) and grants all creatures you control vigilance & trample UEOT; 1 of 2 targets becomes illegal -> only surviving target gets its announced share, illegal share lost (Ruling #2); all chosen targets illegal -> fizzles vigilance & trample (Ruling #3); 0 targets allowed and grants vigilance & trample.
21. `mom.surge_of_salvation` (`mom #41`, `41d25ee5-0348-4206-bb6a-ccb0a599ac87`, `{W}`, Instant): `ApplyContinuous(Players: You, Hexproof, EndOfTurn)` + `ApplyContinuous(Each(Battlefield, You), AddKeywords([hexproof]), EndOfTurn)` + `ApplyContinuous(Players: You, Replacement(ModifyDamage { source: Matching(AnyOf([Black, Red])), recipient: Matching(whose: You, permanents: Creature), transform: PreventAll }), EndOfTurn)`.
    - *Tests (Forge/XMage + ruling)*: you and existing permanents gain hexproof UEOT; permanent entering later this turn does NOT have hexproof, **but** creature entering later this turn DOES have black/red damage prevented (Ruling #1); prevents combat & noncombat damage from black, red, and multicolored (e.g., B/G, R/W) spells and creatures; does NOT prevent green/white/blue/colorless damage or damage to you (the player); expires at EOT.
22. `mom.tandem_takedown` (`mom #208`, `0eb51be0-6a2e-464a-86d1-aa36179c8c18`, `{1}{G}{G}`, Instant):
    - Clause 0: `TargetClause(min: 0, max: 2, Battlefield, You, Creature)`
    - Clause 1: `TargetClause(min: 1, max: 1, relation: DistinctFromEarlier, Battlefield, Creature|PW|Battle)`
    - `ApplyContinuous(ClauseTarget(0), PowerToughness(1, 0), EndOfTurn)`
    - `DealDamage(amount: Property(Affected, Power), what: ClauseTarget(1), by: ClauseTarget(0))`
    - *Tests (Forge/XMage + both rulings)*: 2 friendly creatures each get +1/+0 and deal boosted power simultaneously to creature/PW/battle; cannot target same creature in both clauses (and when only 1 creature exists on board, lookahead forbids picking it in Clause 0 while allowing 0 targets in Clause 0 + that creature in Clause 1); 1 of 2 friendly targets illegal -> survivor still gets +1/+0 and deals damage (Ruling #1); last target illegal -> friendly targets still get +1/+0, no damage dealt (Ruling #2); both friendly targets illegal -> no damage dealt (Ruling #2).
23. `mom.unseal_the_necropolis` (`mom #128`, `9f9825ac-c186-4a10-b9e3-e73b10f75ed9`, `{2}{B}`, Instant): `MillCards(EachPlayer, 3)` + `SelectCards(from: Graveyard, predicate: Creature, max: 2, effects: [Move(Selected, Hand)])`.
    - *Tests*: both players mill 3; can return 0, 1, or 2 creature cards from your graveyard (including ones just milled — untargeted); cannot return noncreature cards or opponent's graveyard cards.
24. `mom.vengeant_earth` (`mom #212`, `16e20076-5d24-4c59-b707-6d20e121032f`, `{1}{G}`, Instant): `TargetClause(Battlefield, You, Creature|Land)` -> `ApplyContinuous` UEOT: `BecomeCreature`, `AddSubtypes(["Elemental"])`, `SetBasePt(4, 4)`, `AddKeywords(["haste"])`, `Restriction(MustBeBlocked)`.
    - *Tests (all 4 rulings)*: animates untapped/summoning-sick land into 4/4 Elemental creature land with haste (retains mana ability, Ruling #2); overwrites earlier base-P/T setters while preserving +/- pumps and +1/+1 counters (Ruling #1); defending player MUST block it if able (Ruling #3); targeting a 0/0 land creature with three +1/+1 counters yields a 7/7 (Ruling #4); wears off at EOT.
25. `mom.zhalfirin_shapecraft` (`mom #87`, `e446a380-0316-46f7-8ac9-22bce773b35f`, `{1}{U}`, Instant): `ApplyContinuous(Target(Creature), SetBasePt(4, 3), EndOfTurn)` + `DrawCards(1)`.
    - *Tests (all 3 rulings)*: sets base P/T to 4/3 UEOT and draws 1; overwrites earlier P/T setters and is overwritten by later ones (Ruling #1); +/- pumps, +1/+1 counters, and P/T switches still apply in proper sublayers (Ruling #2); preserves types and abilities (Ruling #3); illegal target fizzles draw.

**Slice 2 test roots, focused filters, and Card-batch handoff checks:**
Run every native build/test command serialized through `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3` (releasing between commands, each bounded < 5 min):

1. Canonical format & directed card tests (`--test m`, `--test s_z`, `--test catalog`, `--test observability`):
   ```sh
   (cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog)
   (cd managym && cargo test -p managym-cards --test m mom:: -- --test-threads 2)
   (cd managym && cargo test -p managym-cards --test s_z xln::vanquish_the_weak -- --test-threads 2)
   (cd managym && cargo test -p managym-cards --test observability -- --test-threads 2)
   ```
2. Rebuild native extension atomically, then refresh printings and Scryfall fixture using local bulk snapshot:
   ```sh
   uv run python scripts/build_managym_extension.py
   uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
   uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
   ```
3. Audit & complete Oracle rulings + Judge Q&A:
   ```sh
   uv run --no-project python scripts/rulings_census.py --set mom --set xln --dump-missing
   uv run --no-project python scripts/judge_qa_census.py check
   ```
4. Full Card-batch handoff checks (Rust):
   ```sh
   (cd managym && cargo test -p managym --test conformance_tests -- --test-threads 2)
   (cd managym && cargo test -p managym-cards --lib printings:: -- --test-threads 2)
   (cd managym && cargo test -p managym-cards --test catalog -- --test-threads 2)
   (cd managym && cargo test -p managym-cards --test observability -- --test-threads 2)
   (cd managym && cargo test -p managym --test rules_tests oracle_rulings -- --test-threads 2)
   (cd managym && cargo test -p managym --test rules_tests mechanic_rulings -- --nocapture --test-threads 2)
   (cd managym && cargo test -p managym --test rules_tests cr_citations -- --test-threads 2)
   (cd managym && cargo test -p managym-engine --lib state_edit -- --test-threads 2)
   (cd managym && cargo fmt --all -- --check)
   ```
5. Full Card-batch handoff checks (Python + both `card_frames` settings + batch completeness):
   ```sh
   uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q
   uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
   uv run --no-project python scripts/rulings_census.py --set mom --set xln
   uv run --no-project python scripts/judge_qa_census.py check
   uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q
   uv run --extra dev pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q
   ```

**Deleted symbols:** None.

## Stress shapes

Boards from this cohort that can grow copies, offers, or choices (for `card-perf` / Stress States):

- **Convoke + `{X}` payment enumeration (`Transcendent Message`, `Wicked Slumber`, `Meeting of Minds`, `Shatter the Source`):**
  - *Step:* Spell casting payment (`PaymentProblem` / convoke tap choice + `{X}` announcement).
  - *Growth axis:* Number of untapped multicolored/dual-color creatures (and mana-producing creatures) you control × announced `X` on `Transcendent Message` (`{X}{U}{U}{U}{U}`). Verify payment menu stays compact and bounded under interchangeable tokens.
- **Divided counter targeting (`Storm the Seedcore`):**
  - *Step:* Spell target announcement (`ChooseTargets`) followed by sequential `DivideAmount` (total 4 across 1..4 targets).
  - *Growth axis:* Number of distinct creatures you control (`N` -> up to 4 targets, plus `3` splits for 2 targets and `3` splits for 3 targets). Verify legal-offer enumeration and `interchangeable` pruning stay fast.
- **Two-clause `DistinctFromEarlier` targeting + simultaneous multi-source damage (`Tandem Takedown`):**
  - *Step:* Clause 0 target lookahead (`min: 0, max: 2`) against Clause 1 (`DistinctFromEarlier`) + simultaneous multi-source `DealDamage` batch on resolution.
  - *Growth axis:* Total creatures, planeswalkers, and battles on the battlefield (`N`), checking quadratic lookahead doesn't regress on wide boards.
- **Stack copy + creature token copy (`See Double`):**
  - *Step:* Modal announcement (`Modes.up_to` reading opponent graveyard size) -> targeting a deep stack + wide creature board -> `CopySpell` retargeting (`MayChooseNew`) + `CreateTokenCopy`.
  - *Growth axis:* Stack depth (including modal/divided/multi-target spells) × battlefield creature count; verify `CantBeCopied` prevents infinite self-copy loops with copy-triggers (*Chandra, Hope's Beacon*).
- **Multi-kind counter removal (`Render Inert`):**
  - *Step:* Sequential `ChooseOption` loop in `Effect::RemoveCounters` (up to 5 choices).
  - *Growth axis:* Number of distinct counter kinds on one permanent (`K` kinds × up to 5 steps).
- **Dynamic damage-prevention shield (`Surge of Salvation`):**
  - *Step:* Replacement-effect candidate matching during large simultaneous combat or multi-target red/black damage batches.
  - *Growth axis:* Number of attacking/blocking creatures and stacked `Surge of Salvation` shields (verifies `kept_shield` / `DuplicateFoldKey::PreventAll` short-circuit in `proposed_event.rs`).

## Oracle rulings plan

All 69 Wizards Oracle rulings across 18 cards are in-scope (0 `out-of-scope`, 0 `needs`) and will be recorded with Rust witnesses in `managym/tests/fixtures/oracle_rulings/mom.jsonl`; the 7 zero-ruling cards will be appended to `mom.none.txt` (6 cards) and `xln.none.txt` (1 card: `xln.vanquish_the_weak`):

- **6 shared Convoke rulings × 4 cards (24 rows):** `mom.meeting_of_minds`, `mom.shatter_the_source`, `mom.transcendent_message`, `mom.wicked_slumber` — witness tests covering summoning sickness, attacking/blocking, total-cost order, mana-ability tap/sac ordering, alternative-cost compatibility, multicolored convoke.
- **45 card-specific rulings (14 cards):** `mom.merciless_repurposing` (1), `mom.moment_of_truth` (1), `mom.nahiris_warcrafting` (5), `mom.render_inert` (2), `mom.scrollshift` (1), `mom.see_double` (14), `mom.storm_the_seedcore` (3), `mom.sunder_the_gateway` (2), `mom.surge_of_salvation` (1), `mom.tandem_takedown` (2), `mom.vengeant_earth` (4), `mom.volcanic_spite` (1), `mom.wicked_slumber` (3 non-convoke), `mom.wrenns_resolve` (2), `mom.zhalfirin_shapecraft` (3).
- **7 zero-ruling cards:** `mom.mirrodin_avenged`, `mom.rals_reinforcements`, `mom.searing_barb`, `mom.seed_of_hope`, `mom.traumatic_revelation`, `mom.unseal_the_necropolis` (`mom.none.txt`); `xln.vanquish_the_weak` (`xln.none.txt`).
