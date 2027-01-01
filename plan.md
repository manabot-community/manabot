# MOM 3 — MOM Instants and Sorceries Part 1 of 2 (26 cards)

Task `6ea167` — 26 Pioneer-on-Arena paper cards from March of the Machine (`mom`).

## Scope & Reconciliation

- Reconciled on `main` (`8421d39bdc`): **0 of 26** assigned Oracle IDs are currently in `managym/cards/src/printings/*.tsv`; all **26** are missing and assigned across 5 slices in `.lf/scratch/batch.tsv`.
- **First-printing set split:**
  - **25 cards** have first paper printing in `mom` → `managym/cards/data/mom.json`, `managym/cards/tests/cards/mom.rs` (Cargo test root `--test m`), `managym/tests/fixtures/oracle_rulings/mom.jsonl` / `mom.none.txt`.
  - **1 card** (**Inspired Charge**, `d465a3d6-5830-456c-8e7a-908b464db846`) has first paper printing in `m11` (`m11 #19`, 2010-07-16, Scryfall ID `98151986-90de-4f76-9abd-507039e7c9ad`) → `managym/cards/data/m11.json`, `managym/cards/tests/cards/m11.rs` (Cargo test root `--test m`), `managym/tests/fixtures/oracle_rulings/m11.jsonl`.
  - **1 new token:** `token.warrior_3_2_rw` (`tmom #15`, Scryfall ID `a2661ea2-7ff6-4188-9d40-f18bb625ed52`, 3/2 red and white Warrior creature token) in `managym/cards/data/tokens.json` (used by `Invasion of Kylem // Valor's Reach Tag Team`).
- **Cross-engine refactors:** None. All 26 cards either compose directly from existing primitives (23 cards) or need local engine primitives / one AST unification (3 cards).
- **Limited closure:** Not applicable (partial MOM cohort; MOM has no checked-in collation yet).
- **Review ledger:** None of the 26 IDs appear in `.lf/wave/coverage/review.jsonl`; leave `review.jsonl` untouched per `managym/cards/tests/cards/README.md`.

## Build, Lock, and Safety Rules

- Host: local MacBook, `uv run`, `sccache`, local Scryfall snapshot:
  `/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz`
- Wrap every foreground native build, test, measurement, and extension rebuild with the shared local native lock (releasing between commands):
  ```sh
  /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 <cmd>
  ```
- Keep every test execution under 5 minutes (`perl -e 'alarm 285; exec @ARGV' -- <cmd>` after `lockf`), bounded fixtures only, never induce artificial load.
- Preserve `0.4.x` compatibility, both `card_frames` settings, exact legal offers, hidden information, replay digests, and Engine Budget / Stress States budgets.
- Rebuild this checkout's extension (`scripts/build_managym_extension.py`) before running `refresh_printings.py`, `refresh_card_fixture.py`, `judge_qa_census.py check`, `rulings_census.py`, and `coverage.py`.

---

## Shared mechanisms

### 1. Permanent activation history (`PermanentHistoryFlag::ActivatedThisTurn`)

- **Unlocked card:** `mom.cut_short` ("Destroy target planeswalker that was activated this turn or tapped creature.")
- **CR rule & noun:** CR 602.2 (activating an activated ability of a permanent) and CR 605.3 (activating a mana ability of a permanent) — distinct from CR 606.3 (`loyalty_activated_this_turn`, the once-per-turn loyalty-ability rule). Per Cut Short's rulings (`ef8c20cb2da0`, `d9f54dbbb7db`, `ec3361be2a39`), a planeswalker was "activated" this turn if *any* of its activated abilities (loyalty or non-loyalty, including mana abilities, even if countered/removed or if the planeswalker later loses that ability) was activated this turn; activating an emblem does not count.
- **External precedent:**
  - **Phase:** `crates/engine/src/game/ledger.rs` (`record_ability_activation` / `ResolvedLedgerEdit::AbilityActivated` updating `activated_abilities_this_turn` keyed by `AbilityUsageKey`, recording both stack-placed abilities and mana abilities with `record: None`).
  - **Forge:** `forge-game/src/main/java/forge/game/card/Card.java:7877-7888` (`activatedThisTurn()` reads `!numberTurnActivations.isEmpty()`, populated by `addAbilityActivated` for all abilities separately from `addPlaneswalkerAbilityActivated()`); `CardProperty.java:1023` (`Planeswalker.activated`); `cardsfolder/c/cut_short.txt`.
  - **XMage:** `Mage.Sets/src/mage/cards/c/CutShort.java` (`CutShortWatcher` watches `EventType.ACTIVATED_ABILITY`, stores `MageObjectReference` in a per-turn `Set` reset at turn end). No dedicated `CutShortTest.java` in XMage.
- **Single owner & compact encoding:**
  - `PermanentHistoryFlag::ActivatedThisTurn = 32` inside `PermanentHistory(u8)` (`managym/state/src/permanent.rs:646`), included in `PermanentHistory::THIS_TURN` so `clear_turn_history()` clears it automatically at turn end. **0 bytes added** to `size_of::<Permanent>()`.
  - **Do NOT reuse `loyalty_activated_this_turn`** (CR 606.3) for CR 602.2.
  - Gated by `HistoryMask::ACTIVATED_THIS_TURN` (`managym/src/flow/history_reads.rs`, included in `HistoryMask::closed()` and `reads_permanent`). Recorded only when the match's `history_reads` reads `ACTIVATED_THIS_TURN`, preserving zero digest/allocation/runtime overhead on unrelated games.
  - **Write sites:** `Permanent::record_activation` (covers all non-mana activated abilities via `play.rs:6757` and manual/upfront mana abilities via `mana.rs:8416`) **and** `Game::produce_tap` (`mana.rs:9680`, covering fixed-tap and automatic-choice-tap mana abilities on permanents, e.g., a planeswalker granted `{T}: Add {G}` via Relic of Legends / Cryptolith Rite / animated land).
  - **Predicate:** `CardPredicate::activated_this_turn` (`FastLeafMask` bit in `managym/state/src/predicate.rs`, serialized via `WirePredicate` with `skip_serializing_if = "Not::not"`).
- **Consumer projection:**
  - `Observation` (`PermanentData.activated_this_turn`, `#[serde(default, skip_serializing_if = "Not::not")]`)
  - `ObservationJson`, `Experience` (`export_experience_protocol`), Python `PermanentView.activated_this_turn` + state-edit getter/setter
  - `PolicyInput` (`TextTerm::ActivatedThisTurn` in `words.rs`, `coverage.rs`, emitted in `runtime_facts.rs` via `reads_permanent(PermanentHistoryFlag::ActivatedThisTurn)`)
  - `manabot/semantic/text_observation.py` (renders `"activated this turn"` when set)
  - `academy/ui/src/lib/types.ts` + `academy/ui/src/lib/board/badges.ts` (`p.activated_this_turn && 'activated this turn'`, plus unit tests in `badges.test.ts`)
  - `known_decklist`: closed-decklist matches include `HistoryMask::ACTIVATED_THIS_TURN` in `HistoryMask::closed()` so hidden-roster games always record activation history without leaking decklists.
- **Rust test scenarios:**
  1. Planeswalker with loyalty ability activated this turn (while ability is still on stack, after resolution, and after being countered) is a legal target; unactivated planeswalker is not.
  2. Planeswalker that activates a *non-loyalty* activated ability (e.g., granted `{T}` or mana ability) is a legal target (`ef8c20cb2da0`).
  3. Planeswalker that activates an ability then loses all abilities (e.g., Humility/ability-loss effect) remains a legal target (`d9f54dbbb7db`).
  4. Activating an emblem's ability does not mark the planeswalker that created it (`ec3361be2a39`).
  5. Status resets on the next turn (`clear_turn_history`) and does not persist across zone bounce/flicker (CR 400.7).
  6. Projection witness checking `Observation`, `PolicyInput` (both `card_frames` settings), `text_observation`, and replay/fork parity.

### 2. Co-attacker predicate on `TriggerCondition::Attacks` (`with_another`)

- **Unlocked card:** `mom.invasion_of_kylem` (`Valor's Reach Tag Team` → `token.warrior_3_2_rw`: `"Whenever this token and at least one other creature token attack, put a +1/+1 counter on this token."`)
- **CR rule & noun:** CR 508.1 / CR 508.3a ("declare attackers" co-attacker condition) + CR 201.5 / CR 700.7 ("this token" refers to the ability's source permanent even if a nontoken permanent gains or copies the ability). Per rulings `922127be5491` and `86cd357cdf49`, the co-attacker need not attack the same defender, and a nontoken creature copying the token triggers when attacking alongside a creature token.
- **External precedent:**
  - **Phase:** `crates/engine/src/game/triggers.rs` (`CoAttackerScope::Any` vs `CoAttackerScope::SameAttackTarget` around lines 26691–26720, evaluated over `state.combat` attackers excluding source).
  - **Forge:** `forge-gui/res/tokenscripts/rw_3_2_warrior_symbiotic_attack.txt` (`T:Mode$ Attacks | ValidCard$ Card.Self | IsPresent$ Creature.attacking+token+Other | NoResolvingCheck$ True`).
  - **XMage:** `Mage/src/main/java/mage/game/permanent/token/ValorsReachTagTeamToken.java` (`checkTrigger` checks `attackers.contains(sourceId)` and `attackers.stream().filter(!sourceId).anyMatch(p -> p.isToken())`). No dedicated `InvasionOfKylemTest.java` in XMage.
- **Single owner & compact encoding:**
  - Optional field `#[serde(default, skip_serializing_if = "Option::is_none")] with_another: Option<Box<CardPredicate>>` on `TriggerCondition::Attacks` (`managym/state/src/ability.rs:892`).
  - Keeps `AttackSize: Copy`, avoids colliding with retired token `AttackSize::WithAnother` (`token_renames.rs:920`), and omits the field on all existing `Attacks` triggers so zero existing catalog bytes/tokens change.
  - **Hot-path scaling (`managym/src/flow/triggers.rs:2610`):** When `with_another: Some(pred)` is evaluated for a declare-attackers event, find at most two attackers matching `pred` (`first_match`, `has_two_matches`) once for the batch instead of scanning all attackers per candidate: candidate `id` satisfies `with_another` iff `has_two_matches || (first_match.is_some() && first_match != Some(id))`. That guarantees `O(T)` instead of `O(T^2)` when `T` Warrior tokens attack together!
  - Register `with_another` in `Walk`, `ability_description.rs`, compiler `deps.rs`, `observability.rs`, and `record_vocabulary.rs`.
- **Consumer projection:** Pure definition-level trigger condition; projects through catalog learning tokens (`with_another` field), `ability_description.rs` prose, `PolicyInput` card programs, and `text_observation`. No new runtime state field needed.
- **Rust test scenarios:**
  1. Two Warrior tokens attacking together → both trigger and each gets a +1/+1 counter.
  2. One Warrior token attacking alone or alongside only a *nontoken* creature → does not trigger.
  3. One Warrior token attacking player and another creature token attacking a battle or planeswalker → triggers (`922127be5491`).
  4. A *nontoken* creature copying the Warrior token attacks alongside a creature token → triggers (`86cd357cdf49`); attacking alongside only a nontoken creature → does not trigger.

### 3. Multi-hit `ExileUntil` (`Effect::ExileUntil.count`)

- **Unlocked card:** `mom.invasion_of_alara` ("exile cards from the top of your library until you exile two nonland cards with mana value 4 or less. You may cast one of those two cards without paying its mana cost. Put one of them into your hand. Then put the other cards exiled this way on the bottom of your library in a random order.")
- **CR rule & noun:** CR 701.13 / CR 608.2c (sequential top-of-library exile until `N` matching cards are found). Mirrors `Effect::RevealUntil { predicate, count, effects }` (`ability.rs`, `decision.rs:7804`), which already accepts a `count`. Per ruling `e51215c48ca9`, when two hits are exiled and neither is cast, putting one into hand leaves the second hit in exile (only non-matching exiled cards go to the bottom of the library in a random order).
- **External precedent:**
  - **Phase:** No direct `ExileUntil` multi-hit precedent in `crates/engine/src/game/{casting,triggers,ledger,replacement}.rs` (cards use sequential reveal/exile loops with a hit counter).
  - **Forge:** `forge-game/src/main/java/forge/game/ability/effects/DigUntilEffect.java:48-52,191` (`Amount$ 2`, stops when `found.size() == untilAmount`, keeps hits in `ImprintFound` and non-matching cards separately in `RememberRevealed` — matches ruling `e51215c48ca9`!). Script: `cardsfolder/i/invasion_of_alara_awaken_the_maelstrom.txt`.
  - **XMage:** `Mage.Sets/src/mage/cards/i/InvasionOfAlara.java` (`InvasionOfAlaraEffect` loops until `count >= 2`; **note XMage bug**: XMage adds hits to `cards` too, so declining to cast puts the unchosen hit on bottom contrary to ruling `e51215c48ca9`!). Test scenario source: `Mage.Tests/.../single/mom/InvasionOfAlaraTest.java` (`testSiegeAndSorcery` — hexmage cast, high-MV wurm skipped, divination to hand, then Awaken the Maelstrom draws artifact, puts it on battlefield, copies permanent, distributes 3 +1/+1 counters including onto shroud creature, destroys opponent permanent).
- **Single owner & compact encoding:**
  - Add `#[author(default = EffectValue::Fixed(1))] #[serde(default = "default_one", skip_serializing_if = "is_fixed_one")] pub count: EffectValue` to `Effect::ExileUntil` (`managym/state/src/ability.rs:6366`). Omitted when `Fixed(1)` so all existing `ExileUntil` cards keep identical serialization/tokens.
  - Generalize `Game::exile_until` (`managym/src/flow/resolution.rs:8541`) to take `target_hits: usize` and return `(Vec<ObjectId>, Vec<ObjectId>)` = `(hits, passed)` (skipping lingering tokens per CR 111.6–111.8 as it already does), binding `found` to `Selected` and `passed` to `Unselected`.
  - Verify `ExileUntil` + `MayCast(Objects(Selected), WithoutPayingManaCost)` + `SelectCards(Selected, min: 1, max: 1 -> Move(Selected, Hand))` + `Move(Unselected, Library, BottomRandom)`:
    - Casting 1 hit moves it Exile → Stack (new `ObjectId`), so `ObjectSelector::Selected` (`self.state.live`) yields only the remaining 1 hit in Exile → moved to Hand automatically; `Unselected` goes to bottom random.
    - Declining to cast leaves 2 live hits in `Selected` → `SelectCards` offers choice of 1 to Hand → the other hit stays in Exile (ruling `e51215c48ca9`) → only `Unselected` goes to bottom random.
    - Only 1 matching card in library → offered to cast; if declined, moved to Hand (ruling `949affad9258`).
    - 0 matching cards in library → all exiled cards are `Unselected` → returned to bottom in random order.
- **Consumer projection:** Pure definition-level field on `Effect::ExileUntil` (catalog tokens, `ability_description.rs`, `Walk`, `deps.rs`). Exiled cards are public knowledge in Exile (`ZoneType::Exile` face-up) and bottomed in random order via existing `Move(BottomRandom)`, preserving viewer privacy and possible-world sampling.
- **Rust test scenarios:**
  1. 2 hits found separated by lands and MV≥5 cards: cast 1 free (with X=0 / mandatory additional cost / no alt cost checks, `1abd98e24db7`, `6c3c36d17c26`), other automatically goes to hand, non-matches go to bottom in random order (reproducing XMage `InvasionOfAlaraTest` front half).
  2. 2 hits found, player declines to cast either: player chooses which of the 2 goes to hand, the unchosen hit **remains in exile**, and only non-matching cards go to bottom (`e51215c48ca9`).
  3. Only 1 matching card in library: optional cast; if declined, goes to hand (`949affad9258`).
  4. 0 matching cards in library: all cards exiled then returned to bottom in random order.

### 4. Unified untargeted resolution counter distribution (`Effect::DistributeCounters`)

- **Unlocked card:** `mom.invasion_of_alara` back face (`Awaken the Maelstrom`: `"Distribute three +1/+1 counters among one, two, or three creatures you control."`) + unifies `tla.crashing_wave` (`"distribute three stun counters among any number of tapped creatures your opponents control"`).
- **CR rule & noun:** CR 122.1 / CR 608.2d (untargeted resolution-time counter distribution among permanents matching a clause — distinct from CR 601.2d cast-time target division `TargetRequirement.division`). Distributing 3 counters among 1, 2, or 3 creatures you control (minimum 1 per chosen creature) is mathematically identical to distributing 3 counters across any subset of eligible creatures you control (3=3, 2+1, 1+1+1), with 0 placed if you control 0 creatures.
- **External precedent:**
  - **Phase:** `crates/engine/src/game/triggers.rs:104-107` (`DistributionUnit` for cast/trigger-time CR 601.2d/603.3d division); no separate untargeted one-card variant.
  - **Forge:** `cardsfolder/i/invasion_of_alara_awaken_the_maelstrom.txt` (`DB$ PutCounter | Choices$ Creature.YouCtrl | CounterType$ P1P1 | CounterNum$ 3 | ChoiceAmount$ 3 | MinChoiceAmount$ 1 | DividedAsYouChoose$ 3` — generic `Choices$` filter on `PutCounter`).
  - **XMage:** `InvasionOfAlara.java` (`AwakenTheMaelstromEffect.distributeCounters` uses `TargetCreaturePermanentAmount(3, FILTER_CONTROLLED_CREATURE).withNotTarget(true)`). Test: `InvasionOfAlaraTest.java` puts 1 counter on the newly-put artifact creature, 1 on Baloth Pup, and 1 on a shroud creature (Kalonian Behemoth) — proving untargeted resolution-time selection.
- **Single owner & deleted symbol:**
  - **Delete** the single-card fused variant `Effect::DistributeCountersToTappedOpponentCreatures { kind, count }` (`managym/state/src/ability.rs:6628`).
  - **Replace with** `Effect::DistributeCounters { kind: CounterKind, count: usize, among: Box<ObjectClause> }`, reusing `ObjectClause` (per `managym/cards/AGENTS.md`) and the existing `Decision::DistributeCounters { player, kind, remaining, recipients, allocations }`.
  - Migrate `tla.crashing_wave` (`managym/cards/data/tla.json:2108`) to `Effect::DistributeCounters` with `among: { zones: ["Battlefield"], whose: { controlled_by: "Opponent" }, tapped: true, card_type: "Creature" }`.
  - Add token-rename compatibility entries in `managym/src/cards/token_renames.rs`:
    `(Variant, "Effect::DistributeCountersToTappedOpponentCreatures", Some("Effect::DistributeCounters"))` and `(Structure, "/Effect::DistributeCountersToTappedOpponentCreatures", Some("/Effect::DistributeCounters"))`.
  - **Fix heuristic prompt (`managym/src/agent/heuristic/prompt.rs:109`, `mod.rs:251`, `choices.rs`):** Replace `Prompt::Stun(&suspended.pending_counters)` with `Prompt::DistributeCounters` inspecting `suspended.pending_counters` / counter kind so beneficial counters (`PlusOnePlusOne`, keyword counters) buff your own creatures while detrimental counters (`Stun`, `MinusOneMinusOne`) target opponents' creatures!
- **Consumer projection:** `Decision::DistributeCounters` is already projected across `Observation`, `DecisionContext`, `DecisionView`, `Continuation`, `PolicyInput`, `text_observation`, `effect_execution.rs`, and `Academy` (already verified by `tests/model/test_policy_counter_distribution.py` and `crashing_wave_replays_pending_counters_in_input_context_and_heuristic`). Update `ability_description.rs`, `observability.rs`, `definitions.rs`, and add `Awaken the Maelstrom` distribution replay/policy-input coverage.
- **Rust test scenarios:**
  1. `Awaken the Maelstrom` resolves in printed order: draws 2 (including an artifact), puts that just-drawn artifact onto battlefield, creates a token copy of that artifact (or a creature with shroud — untargeted!), distributes 3 `+1/+1` counters across 1, 2, or 3 creatures (including the newly-created token or a shroud creature — ruling `0742c87af926` & XMage `InvasionOfAlaraTest`), then destroys target opponent permanent.
  2. Counter distribution combinations: all 3 on 1 creature, 2+1 across 2 creatures, 1+1+1 across 3 creatures, and 0 creatures controlled (skips cleanly without error).
  3. Both targets of `Awaken the Maelstrom` (target player + target opponent permanent) must be legal to cast; if one becomes illegal on resolution the rest still resolves; if both become illegal the spell fizzles (CR 608.2b).
  4. `tla.crashing_wave` existing tests (`cards::tla::crashing_wave_*`, `target_authority_tests::crashing_wave_*`, `tests/model/test_policy_counter_distribution.py`) continue passing unchanged.

---

## Slices

### `slice-1` — Composing combat tricks, removal, and damage spells (13 cards)

**Cards (13):**
- `mom.aerial_boost` (`d7fa5c42-7cd5-42e7-a42e-724c1a3df96a`) — Convoke; target creature +2/+2 and flying until EOT.
- `mom.angelic_intervention` (`3d036f68-5f3a-4182-88f0-cdd685817dd0`) — Target creature or planeswalker you control gains protection from colorless or chosen color until EOT (`ChooseValue(ColorOrColorless)` + `GrantStatic(Protection(ChosenColor))`); if it's a creature, put a +1/+1 counter on it.
- `mom.arachnoid_adaptation` (`042cc9d9-ad13-401f-b2f5-c2f1558d7e44`) — Target creature +2/+2 and reach until EOT, untap it.
- `mom.atraxas_fall` (`22677153-bd87-4ff8-af92-ced4da2aac6c`) — Destroy target artifact, battle, enchantment, or creature with flying.
- `mom.burning_suns_fury` (`9c0073d7-a12a-45ba-8ac3-9e2230e2fb06`) — Convoke; up to two target creatures each get +2/+0 and haste until EOT.
- `mom.collective_nightmare` (`fa7b7db2-c830-405c-a5e6-e5431d573ed3`) — Convoke; target creature gets -3/-3 until EOT.
- `mom.coming_in_hot` (`9666729d-3a06-43f9-a957-d5cc4d25b974`) — Target creature +1/+0 and first strike until EOT; Scry 1.
- `mom.cosmic_hunger` (`fe84ce0b-cd25-41ee-82c1-8ab03df5791b`) — Target creature you control deals damage equal to its power to another target creature, planeswalker, or battle.
- `mom.deadly_derision` (`4b74d2d9-d75b-496e-bbb4-2b95b3d3ba55`) — Destroy target creature or planeswalker; create a Treasure token.
- `mom.final_flourish` (`63a85361-56bc-4209-aea8-b49319bc7b92`) — Kicker—Sacrifice an artifact or creature; target creature gets -2/-2 (or -6/-6 if kicked) until EOT.
- `mom.glistening_deluge` (`706833f7-af50-45bf-8f1d-d3a5a31cf2c8`) — All creatures get -1/-1 until EOT; green and/or white creatures get an additional -2/-2 until EOT.
- `m11.inspired_charge` (`d465a3d6-5830-456c-8e7a-908b464db846`) — **First printing in `m11.json` / `m11.rs`!** Creatures you control get +2/+1 until EOT.
- `mom.lithomantic_barrage` (`5e414dc2-d0ff-43e5-9aa2-cd9d96de6d89`) — Can't be countered; 1 damage to target creature or planeswalker, or 5 instead if white and/or blue.

**Non-trivial scenarios & rulings to test:**
- `Angelic Intervention` (Forge `angelic_intervention.txt`, XMage `AngelicIntervention.java`): targeting a planeswalker grants protection from colorless or chosen color (prevents damage/targeting from matching source) and does **not** put a +1/+1 counter on it; targeting a creature grants protection **and** puts a +1/+1 counter on it; choosing colorless protects against colorless artifact/Eldrazi sources while colored sources still affect it.
- `Cosmic Hunger` (`36dd9969b127`): if either the controlled creature or the second target becomes illegal before resolution, no damage is dealt; cannot target the same creature for both slots; can target a planeswalker or battle.
- `Deadly Derision` (`306b2cdcaecf`): illegal target fizzles the spell so no Treasure token is created.
- `Final Flourish` (`b1cd002c4a68`, `b44a1a964282`, `4d1e2ee049b0`, `38de6db38f34`, `6727223542e2`, `2e80da410020`): unkicked gives -2/-2, kicked (sacrificing artifact or creature) gives -6/-6; copying kicked spell keeps -6/-6; mana value stays 2.
- `Glistening Deluge` (`60e6e6521ac6`): locks both sets on resolution (later-entering creatures get nothing; a creature becoming green/white later keeps only -1/-1; a green/white creature losing color keeps -3/-3; a multicolor GW creature gets -3/-3 total, not -5/-5).
- `Inspired Charge` (`a79a64c0c085`): locks affected creatures on resolution; creatures entering later or animated later get no bonus.
- `Lithomantic Barrage` (`488f32d7615e`, `c93e69a4bf42`): ward triggers on a ward creature/planeswalker, declining to pay ward does not counter Barrage; counterspell can still target Barrage and perform its additional effects (e.g., Artistic Refusal draws/discards or Assimilate Essence); deals 5 to white, blue, or W/U permanent and 1 to non-W/U permanent.
- Convoke rulings (`7ac32ca0de6c`, `9f4d824c4378`, `82f7375440f1`, `918640b23789`, `38e89535a02b`, `06cdd5a6c4c1`): link to existing `fra`/`rav`/`eoe` witnesses plus direct convoke cast tests for Aerial Boost, Burning Sun's Fury (0/1/2 targets), and Collective Nightmare.

**Files & checks:**
- Data: `managym/cards/data/mom.json`, `managym/cards/data/m11.json`
- Tests: `managym/cards/tests/cards/mom.rs`, `managym/cards/tests/cards/m11.rs` (root: `--test m`)
- Focused cargo command (under `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3`):
  ```sh
  (cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-cards --test m -E 'test(mom::) | test(m11::inspired_charge)')
  ```

### `slice-2` — Composing counters, modal, incubate, delayed copy/flash, steal, and ramp spells (10 cards)

**Cards (10):**
- `mom.artistic_refusal` (`ff192482-3808-4291-a31e-3dfaeb49cda2`) — Convoke; choose one or both: counter target spell; draw 2 then discard 1.
- `mom.assimilate_essence` (`a24d3d60-2bd7-40cb-8002-b092943f61fe`) — `CounterUnlessPays` target creature or battle spell unless `{4}`; `if_paid`: `Incubate 2`.
- `mom.change_the_equation` (`aba7e9e2-8df8-454e-a332-9abae1d95b6f`) — Choose one: counter target spell with MV ≤ 2; or counter target red or green spell with MV ≤ 6.
- `mom.complete_the_circuit` (`402506fa-6bd5-4814-8353-90c148dd576c`) — Convoke; `ApplyContinuous` player `CastSpellsAsThoughFlash(Sorcery)` `EndOfTurn` + `CreateDelayedTrigger` (`Whenever(Casts You Instant/Sorcery)`, `Once`, `ThisTurn`, `[CopySpell(Triggering, MayChooseNew), CopySpell(Triggering, MayChooseNew)]`).
- `mom.epharas_dispersal` (`1e0bb57a-f5c7-45e9-b5b9-5bb3ec930108`) — Costs `{2}` less if targeting an attacking creature; bounce target creature; Surveil 2.
- `mom.eyes_of_gitaxias` (`7ef6ca6e-a8b8-4ea6-b13d-a08eb847c12d`) — Incubate 3; draw a card.
- `mom.fertilids_favor` (`e2da8c3e-6ffc-41dd-a68a-62e64f7e9c60`) — Target player searches library for basic land onto battlefield tapped, shuffles; put two +1/+1 counters on up to one target artifact or creature.
- `mom.furnace_reins` (`b623e61a-cdb9-46b0-a443-547be05db877`) — Threaten target creature until EOT, untap, haste, and granted trigger `"Whenever this creature deals combat damage to a player or battle, create a Treasure token."`
- `mom.glistening_dawn` (`13ee85c3-a16a-41ac-bbaa-c7549c700a03`) — Incubate X twice, where X is lands you control.
- `mom.into_the_fire` (`e7f735ce-e53b-40c0-b449-1f28fdfb2484`) — Choose one: 2 damage to each creature, planeswalker, and battle; or put any number of cards from hand on bottom of library, draw that many plus one.

**Non-trivial scenarios & rulings to test:**
- `Artistic Refusal` (`39c70dd16d0c` + 6 Convoke): choosing both modes when the spell target becomes illegal before resolution fizzles the entire spell (no draw or discard).
- `Assimilate Essence` (Forge `assimilate_essence.txt`): opponent pays `{4}` → spell resolves AND controller incubates 2; opponent declines → spell is countered and NO incubator token is created; can target battle spells as well as creature spells, cannot target instants/sorceries.
- `Change the Equation` (`8a06ce87e868`): `{X}` spell on the stack uses chosen X for mana value (e.g., MV=1+X with X=2 has MV 3 → illegal for mode 1, legal for mode 2 if red/green).
- `Complete the Circuit` (`4c80ab000226`, `eda297b6fda8` + 6 Convoke + 7 copy rulings; Forge `complete_the_circuit.txt`, XMage `CompleteTheCircuit.java`): allows casting a sorcery on opponent's turn / in response, does NOT lift sorcery-timing restriction on activated abilities (`4c80ab000226`); next instant/sorcery creates two independent copies whose targets can be changed to different legal targets (`eda297b6fda8`), only triggers once (second spell cast that turn is not copied).
- `Ephara's Dispersal` (`0ac1cb515769` + 2 Surveil): costs `{U}` targeting an attacking creature and `{2}{U}` targeting a non-attacking creature; mana value on stack remains 3 (checked via Change the Equation mode 1!).
- `Fertilid's Favor`: targeting an opponent lets that opponent search their library and put the basic land onto the battlefield under *their* control tapped; up to one artifact/creature gets two +1/+1 counters (0 targets legal, artifact noncreature legal).
- `Furnace Reins`: stolen creature deals combat damage to a player OR a battle → creates Treasure for its current controller; at end of turn, control and granted trigger wear off.
- `Glistening Dawn` (`ee56f775593c`): counts lands you control on resolution (land destroyed in response reduces X for both incubators; 0 lands incubates 0 twice).
- `Into the Fire` (`a2fa028d17e7`; Forge `into_the_fire.txt`, XMage `IntoTheFire.java`): mode 1 hits creatures, planeswalkers, and battles; mode 2 allows putting 0 cards on bottom and drawing 1, or putting K cards on bottom (with CR 401.4 ordering when K ≥ 2) and drawing K+1.

**Files & checks:**
- Data: `managym/cards/data/mom.json`
- Tests: `managym/cards/tests/cards/mom.rs` (root: `--test m`)
- Focused cargo command (under `lockf` + `CARGO_BUILD_JOBS=3`):
  ```sh
  (cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-cards --test m -E 'test(mom::)')
  ```

### `slice-3` — Permanent activation history (`PermanentHistoryFlag::ActivatedThisTurn`) + Cut Short (1 card)

**Cards (1):**
- `mom.cut_short` (`428d131c-b0fa-4e96-9c02-e2e6714357b9`) — Convoke; destroy target planeswalker that was activated this turn or tapped creature.

**Engine & consumer work:**
- `managym/state/src/permanent.rs`: add `PermanentHistoryFlag::ActivatedThisTurn = 32` in `PermanentHistory(u8)` (included in `THIS_TURN`), `activated_this_turn()`, `record_activated()`, serialize when set (`"activated_this_turn"`).
- `managym/state/src/predicate.rs` & `predicate/wire.rs`: add `activated_this_turn: bool` leaf (`FastLeafMask` bit, omitted when false).
- `managym/src/flow/history_reads.rs`: add `HistoryMask::ACTIVATED_THIS_TURN`, map `PermanentHistoryFlag::ActivatedThisTurn`, include in `HistoryMask::closed()` and predicate history-read analysis.
- `managym/src/flow/game.rs`, `play.rs`, `mana.rs`: set `PermanentHistoryFlag::ActivatedThisTurn` when `history_reads.reads(HistoryMask::ACTIVATED_THIS_TURN)` in `record_activation` (all non-mana and upfront mana activations) and `produce_tap` (fixed-tap and automatic-choice-tap mana abilities).
- `managym/src/agent/observation/permanent.rs`, `observation.rs`, `observation_json.rs`, `experience.rs`, `python/bindings.rs`, `state_edit`: project `activated_this_turn` (omit-false for `0.4.x` compatibility).
- `managym/src/policy_input/{words,coverage,runtime_facts,tests}.rs`: add `TextTerm::ActivatedThisTurn`, gate emission via `reads_permanent`.
- `manabot/semantic/text_observation.py` + `academy/ui/src/lib/types.ts` + `academy/ui/src/lib/board/badges.ts` + `badges.test.ts`: render `"activated this turn"`.
- `managym/cards/data/mom.json` + `managym/cards/tests/cards/mom.rs`: define `mom.cut_short` and directed tests covering all 9 rulings (`d9f54dbbb7db`, `ec3361be2a39`, `ef8c20cb2da0`, plus 6 Convoke) + non-loyalty mana ability + turn reset + flicker reset + policy/text/fork/replay witnesses.

**Focused checks (under `lockf` + `CARGO_BUILD_JOBS=3`):**
```sh
(cd managym && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-engine --lib -E 'test(state_edit) | test(policy_input) | test(record_vocabulary)' && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-cards --test m --test observability -E 'test(mom::cut_short) | test(observability::every_effect_variant_reaches_the_learning_tokens)')
```

### `slice-4` — Co-attacker predicate (`TriggerCondition::Attacks.with_another`) + Invasion of Kylem // Valor's Reach Tag Team (1 card + 1 token)

**Cards (1) + Tokens (1):**
- `mom.invasion_of_kylem` (`fee0aa18-5103-4814-94e3-87ad3eaf5a6f`) — Battle — Siege (def 5) // `Valor's Reach Tag Team` (Sorcery, R/W color indicator).
- `token.warrior_3_2_rw` (`tmom #15`, `a2661ea2-7ff6-4188-9d40-f18bb625ed52`) in `managym/cards/data/tokens.json`.

**Engine & catalog work:**
- `managym/state/src/ability.rs`: add `#[serde(default, skip_serializing_if = "Option::is_none")] with_another: Option<Box<CardPredicate>>` to `TriggerCondition::Attacks`; update `Walk`, `CatalogBin`, `Authoring`, `ContextMask`, `deps.rs`, `ability_description.rs`, `observability.rs`, `record_vocabulary.rs`.
- `managym/src/flow/triggers.rs`: evaluate `with_another` in `O(T)` per batch by computing `(first_match, has_two_matches)` over declared attackers once, checking `has_two_matches || (first_match.is_some() && first_match != Some(id))` for each candidate.
- `managym/cards/data/tokens.json` & `managym/cards/data/mom.json`: add `token.warrior_3_2_rw` and `mom.invasion_of_kylem`.
- `managym/cards/tests/cards/mom.rs`: directed tests for front ETB (0/1/2 targets, +2/+0, vigilance, haste), Siege defeat → free cast of `Valor's Reach Tag Team`, Warrior tokens triggering together, different defenders (`922127be5491`), nontoken copy of Warrior attacking with a creature token (`86cd357cdf49`), negative case (attacking alone or with only a nontoken creature), and Siege rulings reuse.

**Focused checks (under `lockf` + `CARGO_BUILD_JOBS=3`):**
```sh
(cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-cards --test m --test observability -E 'test(mom::invasion_of_kylem) | test(observability::every_effect_variant_reaches_the_learning_tokens)')
```

### `slice-5` — Multi-hit `ExileUntil.count`, unified `Effect::DistributeCounters`, Invasion of Alara // Awaken the Maelstrom + Handoff Checks (1 card + 1 unification)

**Cards (1) + Unification:**
- `mom.invasion_of_alara` (`8faa4330-07bb-4b65-810a-bbce29d3cd42`) — Battle — Siege (def 7) // `Awaken the Maelstrom` (Sorcery, `color_override: ["White", "Blue", "Black", "Red", "Green"]`).
- Migrate `tla.crashing_wave` (`managym/cards/data/tla.json`) from deleted `DistributeCountersToTappedOpponentCreatures` to `DistributeCounters`.

**Deleted / renamed symbols:**
- **Deleted:** `Effect::DistributeCountersToTappedOpponentCreatures` (`managym/state/src/ability.rs` — replaced by `Effect::DistributeCounters { kind, count, among: Box<ObjectClause> }`, with `token_renames.rs` compatibility entries).
- **Reshaped:** `Prompt::Stun` → `Prompt::DistributeCounters` (`managym/src/agent/heuristic/{prompt,mod,choices}.rs`) to score beneficial vs detrimental counter kinds properly.

**Engine & catalog work:**
- `managym/state/src/ability.rs`:
  - Add `count: EffectValue` (default `Fixed(1)`, omitted when 1) to `Effect::ExileUntil`.
  - Replace `Effect::DistributeCountersToTappedOpponentCreatures` with `Effect::DistributeCounters { kind: CounterKind, count: usize, among: Box<ObjectClause> }`.
  - Update `Walk`, `deps.rs`, `ability_description.rs`, `observability.rs`, `definitions.rs`, `record_vocabulary.rs`, `token_renames.rs`.
- `managym/src/flow/resolution.rs`:
  - Generalize `Game::exile_until` to collect up to `target_hits` matches into `found` (`Selected`) and non-matches into `passed` (`Unselected`).
  - Evaluate `Effect::DistributeCounters` using `self.select(&ObjectSelector::Each { clause: among, .. }, frame)` (collecting matching battlefield permanent objects into `Decision::DistributeCounters.recipients`).
- `managym/src/agent/heuristic/{prompt,mod,choices}.rs`: handle both beneficial (`PlusOnePlusOne`) and detrimental (`Stun`) counter distributions in `Decision::DistributeCounters`.
- `managym/cards/data/tla.json` & `managym/cards/data/mom.json`: migrate `tla.crashing_wave` and define `mom.invasion_of_alara`.
- `managym/cards/tests/cards/mom.rs`: full directed tests for `Invasion of Alara` (2 hits cast 1 / 1 to hand / rest bottom random; 2 hits decline cast → pick 1 to hand, **other stays in exile** [`e51215c48ca9`]; 1 hit only [`949affad9258`]; 0 hits; free cast X=0 and additional costs [`1abd98e24db7`, `6c3c36d17c26`]) and `Awaken the Maelstrom` (all 5 colors, cast-time dual target requirement [`0742c87af926`], resolution order drawing artifact → putting onto battlefield → untargeted copy of artifact/shroud creature [`699e75bca790`, `619943ba8a99`, `2489cb942c89`, `286a6f53e163`, `a8d06ae722fc`] → untargeted distribution of 3 `+1/+1` counters across 1/2/3 creatures including shroud/new token → destroy opponent permanent; partial target illegality; replay/fork/policy-input parity across both `card_frames` settings).
- Add bounded `bench_states` boards (as appropriate for `card-perf` stress shapes below).

**Final slice handoff checks (all must pass on committed HEAD, native commands wrapped with `/usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3` and 5-minute alarm):**
1. Canonical JSON format + Rust fmt/clippy:
   ```sh
   (cd managym && MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog)
   (cd managym && cargo fmt --all -- --check)
   (cd managym && cargo clippy --workspace --all-targets --all-features)
   ```
2. Rebuild native extension, refresh printings & Scryfall fixture (using local snapshot):
   ```sh
   /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=3 uv run python scripts/build_managym_extension.py
   uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
   uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
   ```
3. Author Oracle rulings rows (`managym/tests/fixtures/oracle_rulings/mom.jsonl`, `mom.none.txt`, `m11.jsonl`) using `uv run --no-project python scripts/rulings_census.py --set mom --set m11 --dump-missing`.
4. Rust card-batch handoff checks (under `lockf` + `CARGO_BUILD_JOBS=3`):
   ```sh
   (cd managym && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-cards --test m --test tla --test catalog --test observability)
   (cd managym && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym --test conformance_tests)
   (cd managym && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-cards --lib -E 'test(printings::)')
   (cd managym && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym --test rules_tests -E 'test(oracle_rulings) | test(mechanic_rulings) | test(cr_citations)')
   (cd managym && cargo nextest run --profile ci --ignore-default-filter --test-threads 2 -p managym-engine --lib -E 'test(state_edit) | test(record_vocabulary) | test(effect_execution) | test(crashing_wave)')
   ```
5. Python & Academy handoff checks (from repo root):
   ```sh
   uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q
   uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv
   uv run --no-project python scripts/rulings_census.py --set mom --set m11
   uv run --no-project python scripts/judge_qa_census.py check
   uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q
   uv run --extra dev pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py tests/model/test_policy_counter_distribution.py -q
   uv run --extra dev pytest tests/env/test_game_state_edits.py -q
   npm --prefix academy/ui run test -- --run badges.test.ts
   ```
   (Plus `export_experience_protocol` regeneration/check if `Experience` schema changed in `slice-3`.)

---

## Authoritative Oracle Rulings Plan

Fetched from Scryfall (`source == "wotc"`) across all 26 cards: **114 total ruling rows across 18 cards** + **8 zero-ruling cards** (`mom.angelic_intervention`, `mom.arachnoid_adaptation`, `mom.assimilate_essence`, `mom.atraxas_fall`, `mom.coming_in_hot`, `mom.eyes_of_gitaxias`, `mom.fertilids_favor`, `mom.furnace_reins`).

| Card | Rulings | Disposition plan |
| --- | ---: | --- |
| `mom.aerial_boost` | 6 | 6 shared Convoke witnesses (`cards::fra::winter_*`, `cards::rav::guardian_of_vitu_ghazi_*`) |
| `mom.angelic_intervention` | 0 | `mom.none.txt` |
| `mom.arachnoid_adaptation` | 0 | `mom.none.txt` |
| `mom.artistic_refusal` | 7 | 6 shared Convoke + new `cards::mom::artistic_refusal_fizzles_both_modes_when_target_illegal` (`39c70dd16d0c`) |
| `mom.assimilate_essence` | 0 | `mom.none.txt` |
| `mom.atraxas_fall` | 0 | `mom.none.txt` |
| `mom.burning_suns_fury` | 6 | 6 shared Convoke witnesses |
| `mom.change_the_equation` | 1 | New `cards::mom::change_the_equation_uses_chosen_x_for_stack_mana_value` (`8a06ce87e868`) |
| `mom.collective_nightmare` | 6 | 6 shared Convoke witnesses |
| `mom.coming_in_hot` | 0 | `mom.none.txt` |
| `mom.complete_the_circuit` | 15 | 6 shared Convoke + 7 shared spell-copy witnesses (`chandra_hopes_beacon` / `cryomancer` / `narsets_reversal` / `gf_cerberus` / `kitsa_otterball_elite`) + new `cards::mom::complete_the_circuit_grants_flash_to_sorceries_not_sorcery_abilities` (`4c80ab000226`) + new `cards::mom::complete_the_circuit_copies_twice_with_independent_targets` (`eda297b6fda8`) |
| `mom.cosmic_hunger` | 1 | New `cards::mom::cosmic_hunger_deals_no_damage_when_either_target_is_illegal` (`36dd9969b127`) |
| `mom.cut_short` | 9 | 6 shared Convoke + new `cards::mom::cut_short_destroys_planeswalker_activated_by_loyalty_or_other_ability` (`ef8c20cb2da0`) + new `cards::mom::cut_short_still_targets_planeswalker_that_lost_its_abilities` (`d9f54dbbb7db`) + new `cards::mom::cut_short_ignores_emblem_activations` (`ec3361be2a39`) |
| `mom.deadly_derision` | 1 | New `cards::mom::deadly_derision_makes_no_treasure_when_target_is_illegal` (`306b2cdcaecf`) |
| `mom.epharas_dispersal` | 3 | 2 shared Surveil witnesses (`mid::consider_*`, `mom::pile_on::surveil_two_*`) + new `cards::mom::epharas_dispersal_cost_reduction_keeps_mana_value_three` (`0ac1cb515769`) |
| `mom.eyes_of_gitaxias` | 0 | `mom.none.txt` |
| `mom.fertilids_favor` | 0 | `mom.none.txt` |
| `mom.final_flourish` | 6 | Reuse existing Kicker witnesses where exact, plus new `cards::mom::final_flourish_kicked_gives_minus_six_and_copy_stays_kicked` covering `b1cd002c4a68`, `b44a1a964282`, `4d1e2ee049b0`, `38de6db38f34`, `6727223542e2`, `2e80da410020` |
| `mom.furnace_reins` | 0 | `mom.none.txt` |
| `mom.glistening_dawn` | 1 | New `cards::mom::glistening_dawn_reads_land_count_on_resolution` (`ee56f775593c`) |
| `mom.glistening_deluge` | 1 | New `cards::mom::glistening_deluge_locks_affected_and_color_sets_on_resolution` (`60e6e6521ac6`) |
| `m11.inspired_charge` | 1 | New `cards::m11::inspired_charge_locks_affected_creatures_on_resolution` (`a79a64c0c085`) |
| `mom.into_the_fire` | 1 | New `cards::mom::into_the_fire_mode_two_allows_putting_zero_cards_and_drawing_one` (`a2fa028d17e7`) |
| `mom.invasion_of_alara` | 26 | 16 shared Siege/Battle rulings (14 `tested` + 2 `out-of-scope` multiplayer/two-seat protector, matching `mom.invasion_of_gobakhan`) + 2 free-cast (`6c3c36d17c26`, `1abd98e24db7`) + 5 token-copy (`699e75bca790`, `619943ba8a99`, `2489cb942c89`, `286a6f53e163`, `a8d06ae722fc`) + new `cards::mom::invasion_of_alara_unchosen_second_hit_stays_exiled` (`e51215c48ca9`) + new `cards::mom::invasion_of_alara_single_hit_declined_goes_to_hand` (`949affad9258`) + new `cards::mom::awaken_the_maelstrom_targets_at_cast_and_chooses_artifact_copy_and_counters_on_resolution` (`0742c87af926`) |
| `mom.invasion_of_kylem` | 18 | 16 shared Siege/Battle rulings + new `cards::mom::invasion_of_kylem_warriors_trigger_across_different_defenders` (`922127be5491`) + new `cards::mom::invasion_of_kylem_nontoken_copy_triggers_with_creature_token` (`86cd357cdf49`) |
| `mom.lithomantic_barrage` | 2 | New `cards::mom::lithomantic_barrage_ignores_ward_counter` (`488f32d7615e`) + new `cards::mom::lithomantic_barrage_counterspell_still_resolves_extra_effects` (`c93e69a4bf42`) |

---

## Stress shapes

For `card-perf` / `bench_states` measurement once slices land:

1. **Wide-board convoke payment** — `Aerial Boost`, `Artistic Refusal`, `Burning Sun's Fury`, `Collective Nightmare`, `Complete the Circuit`, `Cut Short`
   - **Step:** Cast announcement / `PaymentModel` + convoke offer enumeration.
   - **Growth axis:** `N` untapped creatures (including multicolored creatures) on the battlefield alongside lands.
2. **Stacked spell-copy retargeting** — `Complete the Circuit`
   - **Step:** Delayed trigger resolution (`CopySpell` × 2, or × 4 with two resolved Complete the Circuits) entering `ChooseCopyTargets`.
   - **Growth axis:** `K` stacked delayed copy triggers × `N` legal battlefield targets per copy.
3. **Large-hand tuck & bottom ordering** — `Into the Fire` (Mode 2)
   - **Step:** `SelectObjects` (any subset of `H` cards in hand) followed by `OrderLibrary` (CR 401.4 bottom ordering of `K` chosen cards).
   - **Growth axis:** Hand size `H` (offer count & sequential bottom-ordering depth).
4. **Wide-board untargeted copy + counter distribution** — `Invasion of Alara // Awaken the Maelstrom`
   - **Step:** Front `exile_until` over a deep library of `L` cards with few MV≤4 nonlands; back `Awaken the Maelstrom` untargeted copy pick (`N` permanents) + `Decision::DistributeCounters` (3 sequential picks over `C` creatures) + destroy target (`O` opponent permanents).
   - **Growth axis:** Library depth `L`, controlled permanent/creature counts `N`/`C`, opponent permanent count `O`.
5. **Wide token swarm co-attacker triggers** — `Invasion of Kylem // Valor's Reach Tag Team` (`token.warrior_3_2_rw`)
   - **Step:** `DeclareAttackers` trigger matching (`TriggerCondition::Attacks` with `with_another: Some(Creature + Token)`).
   - **Growth axis:** `T` attacking creature tokens (must stay `O(T)` via batch `first_match`/`has_two_matches`, not `O(T^2)`).
6. **Wide-board dual continuous sweep** — `Glistening Deluge`, `Inspired Charge`
   - **Step:** Resolution `ApplyContinuous` locking `N` affected permanents and subsequent layer-7c evaluation.
   - **Growth axis:** `N` creatures (mixed GW / non-GW) on the battlefield.
7. **Wide-board activated-planeswalker target scan** — `Cut Short`
   - **Step:** Target enumeration scanning `N` permanents (planeswalkers + creatures) with `HistoryMask::ACTIVATED_THIS_TURN` active.
   - **Growth axis:** `N` battlefield permanents (O(1) bit check per permanent; verify zero overhead when `HistoryMask::ACTIVATED_THIS_TURN` is absent).
