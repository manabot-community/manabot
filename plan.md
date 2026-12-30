# Plan — OTJ 7 (`cccb11`): Outlaws of Thunder Junction creatures part 3 of 5 (28 cards)

- **Task:** `cccb11` (`cccb1158-3250-8aae-9b41-45396c667700`)
- **Base reconciled:** `2ca0226377` (`main`, reconciled from starting snapshot `3ff111fc39`)
- **Batch inventory:** `.lf/scratch/batch.tsv` — 28 assigned OTJ Oracle IDs, 0 already admitted, 0 blocked.
- **Set file & test root:** `managym/cards/data/otj.json`, `managym/cards/tests/cards/otj.rs` (mounted by `managym/cards/tests/n_r.rs` -> `--test n_r otj::`).
- **Tokens:** All referenced tokens already exist in `managym/cards/data/tokens.json`:
  - `token.treasure`, `token.clue`, `token.mercenary_1_1_r`, `token.zombie_rogue_2_2_ub`.
- **`.lf/wave/coverage/review.jsonl`:** Leave untouched (none of the 28 IDs have rows; card PRs leave `review.jsonl` untouched per `docs/development.md#card-batch-handoff-checks`).

## Host, lock, and verification contract (carry across every pass)

- **Mini-heart serialized native build slot:** Prefix EVERY native build, measurement, test, and extension rebuild with the two locks in exact order (never reverse; release between commands):
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 <cmd>
  ```
- **Bounded macOS test execution (<5 min):** Pre-build targeted binaries with `cargo test --no-run` under the locks, then run with `perl -e 'alarm 290; exec @ARGV' --` placed **after** the two `lockf` commands and `env CARGO_BUILD_JOBS=1`, immediately before the test binary / command. Combine multiple focused filters for the same test binary into one bounded command and record the matched checks.
- **Python & Scryfall:** Use `uv run` for Python (never raw `python`), `sccache`, and the verified local Default Cards snapshot quoted as:
  `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  Rebuild the checkout's native extension before running `refresh_printings.py`, `coverage.py`, `rulings_census.py`, and `judge_qa_census.py check`.
- **Formatting, cross-crate compile, compatibility, and sync safety:**
  - Run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` from repo root after the last Rust edit before each push.
  - Because Slices 3 & 4 add fields/variants to cross-crate Rust types (`managym-state` / `managym-engine`), run the CI clippy command (`cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets`) under locks before pushing.
  - Preserve `0.4.x` compatibility, both `card_frames` settings of the single graph policy input, exact legal offers and order, viewer privacy/hidden information, replay/fork identity, and unaffected digests.
  - Before `lf sync --continue`, inspect every conflict path for residual conflict markers and rerun affected tests after sync.
  - Free disk verified at planning: 243 GiB available on `/`.

## Shared mechanisms

### 1. Resolution-cast follow-up (`CastWindow.if_cast` / `CastOffer.if_cast`) — Kaervek, the Punisher

- **CR rule & noun:** CR 608.2g (casting a spell during resolution of another ability), CR 601.2i (spell becomes cast), CR 707.12 (copying a card in exile and casting the copy; uncast copy ceases to exist at SBA CR 704.5e; copy of permanent spell becomes a token CR 111.12 / 707.10f).
- **Precedents:**
  - **Phase:** No separate `if_cast` wrapper on a cast window; resolution casts execute inline in the effect sequence (`crates/engine/src/game/casting.rs`).
  - **Forge:** `forge-gui/res/cardsfolder/k/kaervek_the_punisher.txt` (`DB$ Play | CopyCard$ True | Optional$ True | RememberPlayed$ True | SubAbility$ DBLoseLife` checking `ConditionDefined$ Remembered`).
  - **XMage:** `Mage.Sets/src/mage/cards/k/KaervekThePunisher.java` (`if (CardUtil.castSingle(controller, source, game, copiedCard, false)) { controller.loseLife(2, game, source, false); }`); test `Mage.Tests/src/test/java/org/mage/test/cards/single/otj/KaervekThePunisherTest.java` (`test_CastAdventureSide_ConceitedWitch`: casting the Adventure half of a black Adventure card from exile loses 2 life, resolves, and the exiled copy ceases to exist).
- **Single owner & managym choice:**
  - Extend `CastWindow` (`managym/state/src/ability.rs`) with `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub if_cast: Vec<Effect>`, symmetric with existing `if_none_cast: Vec<Effect>`.
  - Extend `CastOffer` (`managym/src/flow/decision.rs`) with `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub if_cast: Vec<Effect>` and `#[serde(default, skip_serializing_if = "std::ops::Not::not")] pub cast_any: bool`.
  - In `CastOffer::record_play`, set `self.cast_any = true;` alongside `self.if_none_cast.clear();`. In `close_cast_window`, prepend `offer.if_cast` when `offer.cast_any` is true, else `offer.if_none_cast`. Because Kaervek's window has `remaining: Some(1)`, `resume_cast_caller` closes the window immediately after `commit_spell_payment`, so life loss occurs during Kaervek's still-resolving trigger before priority passes and before the cast copy resolves.
  - Update `Effect::find_child_effect` and `CastWindow` context/selector/value walks in `managym/state/src/ability.rs` so `if_cast` participates in compiler dependency analysis.
  - Hot-path & `0.4.x` cost: omitted when empty/false on wire, zero change to existing card tokens, hashes, or snapshots; no extra allocations when unused.
- **Consumer projection:** `managym/src/agent/ability_description.rs` renders `"If you do, ..."` for non-empty `if_cast`; `managym/cards/tests/cards/observability.rs` and `managym/src/agent/record_vocabulary.rs` exercise the new field so `PolicyInput` catalog/runtime tokens cover it. No new Observation columns or Experience fields needed.
- **Rust fixture scenarios (`otj.rs`):**
  - Crime triggers Kaervek -> exile target black instant/sorcery from graveyard, copy & cast paying normal mana cost -> lose 2 life immediately (before copy resolves, even if copy is later countered).
  - Target black `{X}` spell -> can choose X > 0 normally paying `{X}`.
  - Target black creature spell -> cast copy resolves and becomes a token (CR 111.12).
  - Target black Adventure card -> cast Adventure side from exile, lose 2 life, exiled copy ceases to exist (XMage scenario).
  - Decline to cast copy -> lose 0 life; uncast copy ceases to exist at SBA.
  - Choose 0 targets ("up to one") -> nothing exiled, no cast offer, lose 0 life.
  - Aven Interrupter on opponent's battlefield -> `{2}` exile cast tax applies to the copy cast from exile (ruling #4).
  - Casting window is resolution-only: declining leaves no persistent play grant for later in the turn (ruling #1).

### 2. Resolved-spell exile-and-plot replacement (`ReplacementEffect::ExileOnResolve.plotted`) — Lilah, Undefeated Slickshot

- **CR rule & noun:** CR 608.2n (resolving instant/sorcery moves to owner's graveyard), CR 614.1a (one-shot replacement effect), CR 616.1 (affected player chooses order of competing replacements), CR 702.170d (plotted card in exile).
- **Precedents:**
  - **Phase:** `crates/engine/src/game/replacement.rs` (issues `#12857`/`#12871` highlight that spell-resolution exile riders MUST go through proposed graveyard move so CR 616.1 replacement choices with Rest in Peace / other replacements stay intact).
  - **Forge:** `forge-gui/res/cardsfolder/l/lilah_undefeated_slickshot.txt` (creates a remembered `Event$ Moved | Origin$ Stack | Destination$ Graveyard | Fizzle$ False` replacement calling `ChangeZone(Exile)` + `AlterAttribute(Plotted)`).
  - **XMage:** `Mage.Sets/src/mage/cards/l/LilahUndefeatedSlickshot.java` (`LilahUndefeatedSlickshotEffect extends ReplacementEffectImpl`, comment *"Quite inspired by Feather the Redeemed"*, intercepts `STACK -> GRAVEYARD` for exact `MageObjectReference`, ignoring copies/fizzles, calling `PlotAbility.doExileAndPlotCard`).
- **Single owner & managym choice:**
  - Reuse existing `ReplacementEffect::ExileOnResolve` (`managym/state/src/card.rs`, already owned by Feather, the Redeemed) by appending `#[author(default = false)] #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub plotted: bool`.
  - Add `#[serde(skip_serializing_if = "std::ops::Not::not")] pub exile_plotted: bool` to `ZoneEntry` (`managym/src/flow/proposed_event.rs`), preserved in `ZoneEntry::for_zone(ZoneType::Exile)`.
  - In `proposed_event.rs` (`ExileOnResolve` rewrite arm), set `entry.exile_plotted = *plotted;`. In `managym/src/flow/zones.rs` right beside `entry.exile_return`, when `entry.exile_plotted && to_zone == ZoneType::Exile && self.state[object_id].is_card()`, call `self.become_plotted(object_id)`.
  - Because `ExileOnResolve` only offers when `graveyard && entry.resolved_spell`, countered spells, fizzled spells, spells whose own text exiles them, and spells already redirected to exile by Rest in Peace (chosen first under CR 616.1) will NOT become plotted! And `become_plotted` automatically grants `PlayKeyword::Plot` (sorcery-only, future turns only, free) and fires `GameEvent::CardPlotted`.
  - Hot-path & `0.4.x` cost: 1 omitted-when-false bool on `ExileOnResolve` and `ZoneEntry`; zero change to Feather's tokens/digests or non-replacement paths.
- **Consumer projection:** `ReplacementCandidate::description` (`"Exile and plot instead"`), `ability_description.rs`, `observability.rs`, `record_vocabulary.rs`. The exiled plotted card's runtime state is already projected by `PlayKeyword::Plot` across `Observation`, `PolicyInput`, `text_observation`, and `Academy`.
- **Rust fixture scenarios (`otj.rs`):**
  - Cast multicolored instant from hand -> resolves, exiled and plotted (not in graveyard); cannot be cast same turn; on next turn cast free at sorcery timing only (NOT as an instant — 2024-06-07 ruling!).
  - Cast multicolored sorcery from hand -> resolves, exiled and plotted; fires `BecomesPlotted` (e.g., Longhorn Sharpshooter!).
  - Countered or fizzled multicolored spell -> goes to graveyard, NOT exiled or plotted.
  - Multicolored spell whose own effect exiles itself -> exiled by its own text, NOT plotted.
  - Monocolored instant/sorcery or multicolored spell cast from exile (including casting the plotted copy next turn!) -> Lilah does NOT trigger (still gets prowess!).
  - Competing replacement (e.g. Rest in Peace / Feather) -> CR 616.1 offers choice; if Rest in Peace applies first, spell is exiled without becoming plotted.

### 3. Unified LIFO additional phases (`TurnState.additional_phases` + `Effect::AdditionalBeginningPhase`) — Obeka, Splitter of Seconds

> **Cross-cutting flag:** Touches turn scheduling (`managym/src/flow/turn.rs`, `tick.rs`), state hashing (`hash.rs`), experience/observation/public API (`experience.rs`, `observation.rs`, `observation_json.rs`, `protocol/experience-v1.schema.json`, `managym/experience.py`, `managym/experience_projection.py`, `managym/__init__.pyi`, `tests/public_api.json`), `PolicyInput` (`runtime_facts.rs`, `words.rs`, `coverage.rs`, `tests.rs`), `text_observation.py`, and `academy/ui/src/lib/types.ts`. Placed in **Slice 4** (final slice) after all 27 independent cards are implemented and green, following the exact pattern of Paradox Haze (`467175948`) and Archangel of Tithes (`933554dea`).

- **CR rule & noun:** CR 500.8 (additional phases inserted directly after a specified phase in LIFO order: most recently created happens first), CR 500.9 (additional upkeep steps outside the beginning phase create additional beginning phases containing only an upkeep step, skipping untap and draw).
- **Precedents:**
  - **Phase:** `crates/engine/src/types/game_state.rs` (`ExtraPhase { anchor: Phase, segment: TurnSegment, attacker_restriction, ... }`, `InsertedPhaseResume`) and `crates/engine/src/game/turns.rs` (`take_scheduled_successor`, `in_added_unit`): single LIFO queue of anchored extra phases with resume stack.
  - **Forge:** `forge-gui/res/cardsfolder/o/obeka_splitter_of_seconds.txt` (`DB$ AddPhase | NumPhases$ TriggerCount$DamageAmount | ExtraPhase$ Upkeep | AfterPhase$ EndCombat`) handled in `forge-game/src/main/java/forge/game/ability/effects/AddPhaseEffect.java` (`PhaseHandler`).
  - **XMage:** `Mage.Sets/src/mage/cards/o/ObekaSplitterOfSeconds.java` (`TurnMod(controller).withExtraStepInExtraPhase(PhaseStep.UPKEEP, TurnPhase.BEGINNING)`); `ObekaSplitterOfSecondsTest.java` tests (a) 2 extra upkeeps after `EndOfCombat` before `PostcombatMain` with no extra untap and no draw, and (b) `test_ExtraUpkeep_TapAbility` (regression for XMage's bug where extra upkeeps wrongly cleared summoning sickness!).
- **Single owner & managym choice:**
  - **AST (`managym/state/src/ability.rs`):** Add `Effect::AdditionalBeginningPhase { count: EffectValue, #[serde(default, skip_serializing_if = "std::ops::Not::not")] upkeep_only: bool }` (CR 500.8/500.9 — handles Obeka with `upkeep_only: true, count: TriggeringAmount` and future Sphinx of the Second Sun with `upkeep_only: false, count: 1` without overloading `AdditionalStep` which is CR 500.9 intra-phase steps).
  - **Turn scheduler (`managym/src/flow/turn.rs`):** Replace split `additional_combats: EcoVec<AdditionalCombat>` with unified LIFO `pub additional_phases: EcoVec<AdditionalPhase>` where:
    ```rust
    pub enum AdditionalPhase {
        Combat(AdditionalCombat),
        Beginning { upkeep_only: bool, after_main: bool },
    }
    ```
    Plus `pub in_upkeep_only_beginning: bool` (omitted when false) and `pub extra_phase_resume: Option<(u8, u8)>` (replacing `extra_main_resume`, omitted when `None`).
    - Keep an `additional_combats()` helper iterator on `TurnState` for existing callers/projections.
    - When `EndOfCombat` finishes (or when an `in_upkeep_only_beginning` `Upkeep` finishes after draining any intra-step `additional_upkeep_steps`):
      - Check the top of `additional_phases` (ignoring main-anchored entries if `combat_followed_by_main` still owes its main phase):
        - If `AdditionalPhase::Combat(c)`: pop and enter `(PhaseKind::Combat, 0)` (clearing `in_upkeep_only_beginning = false`, `in_additional_upkeep = false`).
        - If `AdditionalPhase::Beginning { upkeep_only: true, .. }`: pop and enter `(PhaseKind::Beginning, 1 /* Upkeep */)`, setting `in_additional_upkeep = true`, `in_upkeep_only_beginning = true`, saving `extra_phase_resume` (preserving any existing `extra_main_resume` so a `combat_followed_by_main` extra main still runs after Obeka's upkeeps!). Note: `started == StepKind::Upkeep != StepKind::Untap`, so turn number, lands played, summoning sickness, and turn-scoped history do NOT reset!
        - If none remain while `in_upkeep_only_beginning`: clear `in_upkeep_only_beginning = false`, `in_additional_upkeep = false`, and advance to the saved resume position (`PostcombatMain` or the owed extra main).
    - `start_cleanup()` (`EndTheTurn`) clears `additional_phases`, `in_upkeep_only_beginning`, `extra_phase_resume`, `additional_upkeep_steps`, `additional_end_steps`.
    - `Skipped::Step(TurnStep::Upkeep)` skips each upkeep-only beginning phase's upkeep step cleanly via the existing skip loop in `tick.rs`.
  - **Compactness & hash invariance:** `EcoVec<AdditionalPhase>` stays 1 pointer (8 bytes, 0 allocations when empty); `hash.rs` preserves identical `additional_combats` serialization and omits `additional_upkeep_phases` / interleaved phase entries when no `Beginning` phases are queued, keeping every existing state digest unchanged.
- **Consumer projection (all active consumers, `0.4.x` additive / omit-empty):**
  - `managym/src/experience.rs`, `protocol/experience-v1.schema.json`, `managym/experience.py`, `managym/experience_projection.py`: keep `additional_combats` and `additional_upkeep_steps` intact; add omit-empty `additional_upkeep_phases: u32` and/or ordered `additional_phases` on `ScheduleView` when `Beginning` phases are pending (so opposite LIFO orders between an extra combat and Obeka's upkeeps are distinguishable!).
  - `managym/src/agent/observation.rs`, `observation_json.rs`, `managym/__init__.pyi`, `tests/public_api.json`: add `additional_upkeep_phases: u32` on `PlayerObservation` (0 when none; update `tests/public_api.json` via `scripts/public_api.py record` if additive).
  - `managym/src/policy_input/` (`runtime_facts.rs`, `words.rs`, `coverage.rs`, `tests.rs`): emit `TextTerm::AdditionalUpkeepPhase` (and preserve exact LIFO interleaving order between `AdditionalCombat` and `AdditionalUpkeepPhase` facts across both `card_frames` layouts!).
  - `manabot/semantic/text_observation.py` + `tests/semantic/test_text_observation.py`: render pending additional upkeep phases (and phase order when mixed with combats).
  - `academy/ui/src/lib/types.ts`: add optional `additional_upkeep_phases?: number` (and `additional_phases?` on `ScheduleView`).
- **Rust fixture scenarios (`otj.rs` + `turn.rs` unit tests + `policy_input/tests.rs`):**
  - Obeka deals 2 combat damage -> 2 upkeep-only beginning phases occur AFTER `EndOfCombat` and BEFORE `PostcombatMain`; upkeep triggers fire twice more; no extra untap (Obeka stays tapped), no extra draw (hand count unchanged); Suspend removes time counters on each additional upkeep; `first_of_turn(Upkeep)` is false (Paradox Haze doesn't re-trigger).
  - Summoning sickness NOT cleared by Obeka's extra upkeeps (XMage `test_ExtraUpkeep_TapAbility` regression).
  - LIFO ordering both ways (Obeka ruling #5):
    - Obeka deals 2 damage in Combat Damage, then extra combat added in End of Combat -> extra combat runs FIRST, then 2 upkeep-only beginning phases, then Postcombat Main.
    - Extra combat added first, then Obeka deals 2 damage -> 2 upkeep-only beginning phases run FIRST, then extra combat, then Postcombat Main.
  - Double strike on Obeka -> first strike adds N, regular combat damage adds M -> N+M additional upkeeps.
  - Obeka deals damage during an after-main `followed_by_main` extra combat -> Obeka's upkeeps run before the extra main phase.
  - `EndTheTurn` during End of Combat -> clears pending Obeka upkeep phases.
  - `Observation` / `ScheduleView` / `PolicyInput` (both `card_frames` settings) / `text_observation` distinguish `[Combat, Upkeep]` vs `[Upkeep, Combat]` and preserve fork/replay digests.

## Slices

### `slice-1` — Composing OTJ creatures: combat, triggers, plot, crimes, outlaws, saddle (21 cards)

All 21 cards compose strictly from existing `managym-state` and `managym-engine` primitives. No engine edits expected.

| Card | Oracle ID | Key composition & non-trivial test scenarios |
|---|---|---|
| Irascible Wolverine | `445cd4bd-ba7c-42a2-a794-42aed823d0d3` | ETB `Move(LibraryTop(1), Exile)` + `GrantPlay(Moved, ThisTurn, play_lands: true)`; `Plot {2}{R}`. Test normal timing/costs (exiled land playable only at sorcery speed on your main phase) + plot rulings. |
| Iron-Fist Pulverizer | `e5cea282-9e61-47da-8c5d-f5fca6a508a4` | `Reach`; `Casts { who: You, nth: Some(2) }` -> 2 damage to target opponent + `Scry(1)`. Test spells cast before entering (including itself as 1st spell) count toward 2nd spell. |
| Jem Lightfoote, Sky Explorer | `5802aa98-a9b7-4b0d-9d7c-c3938701870d` | `Flying`, `Vigilance`; `BeginningOf(End, You)` with `intervening_if: TurnHistory(You, SpellsCastFromHand) == 0` -> draw 1. Test: (a) cast from exile/plot still triggers & draws, (b) cast from hand prevents trigger, (c) instant cast from hand in response to trigger makes intervening-if fail at resolution (ruling!). |
| Jolene, Plundering Pugilist | `fb8efd6e-b8f8-4da8-ac65-5b745c02d2bb` | `Attacks { subject: Matching(You, power >= 4), per: Batch }` -> `token.treasure`; `{1}{R}, Sacrifice(Treasure)` -> 1 damage any target. Test batching (2 creatures with power >= 4 make 1 Treasure) + non-Treasure artifact ineligible. |
| Kraum, Violent Cacophony | `1d764f70-985e-4cf0-9482-f30f73b9baf1` | `Flying`; `Casts { who: You, nth: Some(2) }` -> +1/+1 counter on `This` + draw 1. Test Kraum cast as 1st spell -> next spell is 2nd. |
| Loan Shark | `15030c1d-7c0a-4273-a022-eb98d6c7a1ce` | ETB with `intervening_if: SpellsCastThisTurn(You) >= 2` -> draw 1; `Plot {3}{U}`. Test Loan Shark itself counts as 2nd spell, countered 1st spell still counts, plotted Loan Shark cast free counts! |
| Longhorn Sharpshooter | `6a0a7b02-10e6-4dbf-8356-659095519480` | `Reach`; `BecomesPlotted` -> 2 damage any target; `Plot {3}{R}`. Test plot special action fires trigger from exile targeting creature/player; cast later free at sorcery speed. |
| Magebane Lizard | `0c38f159-367b-4e4b-94cd-bf1b0721c3a8` | `Casts { who: AnyPlayer, predicate: Noncreature }` -> `DealDamage(TriggeringPlayer, SpellsCastThisTurn(TriggeringPlayer, Noncreature))`. Test: counts noncreature spells cast before entering; resolves before and even if triggering spell is countered; damages controller too on own noncreature spell; creatures don't trigger. |
| Malcolm, the Eyes | `7932ab35-39dc-4500-aa44-2ad7228f0d2a` | `Flying`, `Haste`; `Casts { who: You, nth: Some(2) }` -> `Investigate` (`token.clue`). Test Malcolm cast as 1st spell -> next spell investigates. |
| Marauding Sphinx | `70bea459-f6e9-411a-bd33-339bf95ea47a` | `Flying`, `Vigilance`, `Ward {2}`; `OnceEachTurn(CommitsCrime(You))` -> `Surveil(2)`. Test once-per-turn cap + crime rulings. |
| Marchesa, Dealer of Death | `37449c93-4d32-4f1a-982f-8f3416214368` | `CommitsCrime(You)` -> `OptionalPayment({1})` -> `LookAt(LibraryTop(2))` + `SelectCards(from: LibraryTop(2), min: 1, max: 1, effects: [Move(Selected, Hand), Move(Unselected, Graveyard)])`. Test: pay `{1}` with 2 cards (1 hand, 1 GY, opponent doesn't see hand card); 1 card left in library -> goes to hand (ruling!); decline `{1}` -> library untouched; triggers multiple times per turn. |
| Mine Raider | `5d575b78-3d7b-4860-abc3-e99e429279a1` | `Trample`; ETB with `intervening_if` control another outlaw (`subtypes_any: [Assassin, Mercenary, Pirate, Rogue, Warlock]`, `another: true`) -> `token.treasure`. Test alone (no trigger) vs another outlaw on battlefield (Treasure) vs outlaw removed in response (intervening-if fails). |
| Miriam, Herd Whisperer | `1d88014b-8189-4a88-bee3-c2310d36f6e8` | Static `Continuous(YourTurn)` Mounts & Vehicles you control have `Hexproof`; `Attacks(Matching(You, subtypes_any: [Mount, Vehicle]), per: Object)` -> +1/+1 counter on `Triggering`. Test hexproof active only on your turn (incl. uncrewed Vehicle!), not on opponent's turn; both attacking Mount and crewed Vehicle get counters. |
| Nezumi Linkbreaker | `5d24fb6b-7176-407c-b917-6c88a6da40df` | `Dies(This)` -> `CreateToken(token.mercenary_1_1_r, 1)`. Test death creates 1/1 red Mercenary with sorcery-speed `{T}: +1/+0` ability. |
| Nimble Brigand | `8b153452-b4f2-4310-99e2-c729f28be6b9` | Static `CantBeBlocked` with condition `CrimesCommitted(You) >= 1`; `DealsCombatDamage(This, AnyPlayer)` -> draw 1. Test: blockable without crime; unblockable after crime; committing a crime AFTER blockers declared does NOT make it unblocked (ruling!). |
| Oasis Gardener | `210a130c-d5d3-43bf-8a80-d796c37242e8` | ETB gain 2 life; `{T}` `ChooseOne` add `{W}/{U}/{B}/{R}/{G}`. Test ETB life gain + paying colored mana cost with `{T}` ability. |
| Omenport Vigilante | `852e3d89-64a0-4b32-be2b-b1d6cd7c2f64` | Static `Continuous(CrimesCommitted(You) >= 1)` `This` gains `DoubleStrike`. Test no double strike before crime, gains double strike after committing a crime (even if targeting spell countered), resets next turn. |
| Ornery Tumblewagg | `f8d7bcbd-9a1d-4fc6-abdd-88a7e01b9411` | `BeginningOf(BeginningOfCombat, You)` -> +1/+1 counter on target creature; `While(Saddled, Attacks(This))` -> `PutCountersFrom(from: Target, on: Target, kind: PlusOnePlusOne)`; `Saddle 2`. Test doubling 3 -> 6 counters (interacts with counter doublers/replacements per ruling!), unsaddled attack doesn't trigger, saddle rulings. |
| Outcaster Greenblade | `855a2579-8f78-46ce-a3a8-eddc808bd7b4` | ETB search library for basic land or Desert (`any_of: [{supertype: Basic, card_type: Land}, {subtype: Desert}]`), reveal, to hand, shuffle; static `+1/+1` per Desert you control. Test finding nonbasic Desert, finding basic land, declining search, dynamic P/T scaling with Desert count. |
| Outlaw Medic | `637be5f7-ab39-4e3a-a5eb-c6e48fca00a9` | `Lifelink`; `Dies(This)` -> draw 1. Test lifelink combat damage + draw on death. |
| Outlaw Stitcher | `9fda1239-97ca-41f0-8bfa-040484769396` | ETB `CreateToken(token.zombie_rogue_2_2_ub, 1)` then `PutCounters(CreatedThisWay, PlusOnePlusOne, 2 * (SpellsCastThisTurn(You) - 1))`; `Plot {4}{U}`. Test: 1st spell -> 0 counters (2/2); 2nd spell (incl. countered 1st spell or spell on stack) -> 2 counters (4/4); 3rd spell -> 4 counters (6/6); put onto battlefield without casting (0 spells cast) -> 0 counters (clamped from -2). |

- **Files:** `managym/cards/data/otj.json`, `managym/cards/tests/cards/otj.rs`
- **Focused checks (under locks):**
  - `cargo check -p managym-cards`
  - `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog`
  - `cargo test -p managym-cards --test n_r --no-run` then bounded `cargo test -p managym-cards --test n_r otj::` (filtered to slice-1 tests)

### `slice-2` — Complex composing legendary creatures (4 cards)

All 4 compose from existing primitives (`EntersTheBattlefield(Per::Batch)` + `CreateTokenCopy(Remembered)`, `Casts(cast_outside_hand)` + `MayCast(Below(mv+1), if_none_cast)`, `Whose(controlled_by: You, owned_by: Opponent)` + `LibraryTopOf` + `ManaSpending::AnyType`, `SelectCards(Each(Graveyard))` + `BecomeCopy(Moved, EndOfTurn)`), with rich interaction witnesses.

| Card | Oracle ID | Key composition & XMage/Forge interaction scenarios |
|---|---|---|
| Kambal, Profiteering Mayor | `619e0686-e88c-4238-8364-75395e733533` | `OnceEachTurn(EntersTheBattlefield(Matching(controlled_by: Opponent, Token), per: Batch))` -> `CreateTokenCopy(of: Remembered, tapped: true)`; `EntersTheBattlefield(Matching(controlled_by: You, Token), per: Batch)` -> `DrainLife(1)`. Verify `ContextMask::REMEMBERED` binds all tokens in batch. **XMage tests (`KambalProfiteeringMayorTest`):** (1) opponent creates 2+ distinct tokens simultaneously (`Bestial Menace`-style / multi-token batch) -> Kambal creates tapped copy of EACH, triggers own drain once (opponent -1, you +1); (2) token-creation replacement (`Chatterfang`/doubler) adds extra tokens to same batch -> Kambal copies all of them; (3) second opponent token batch same turn does NOT trigger first ability; (4) opponent token is a copy of a creature -> Kambal copies the copied creature (ruling #3), NOT counters/auras/tapped state/non-copy buffs (ruling #1), X=0 (ruling #2), ETB & enters-with abilities work (ruling #4); (5) opponent token dies before Kambal resolves -> LKI still copied. |
| Kellan, the Kid | `afacc200-16ff-40f3-9d43-268438131d24` | `Flying`, `Lifelink`; `Casts(You, cast_outside_hand: true)` -> `MayCast(from: Hand, predicate: permanent, mana_value: Below(Property(Triggering, ManaValue) + 1), cost: WithoutPayingManaCost, if_none_cast: [SelectCards(Zone(Hand), Land, max: 1, may: true, Move(Selected, Battlefield))])`. **Scenarios:** (1) cast plotted/exiled spell MV 3 -> free cast MV<=3 permanent from hand; (2) split card (`Cease // Desist` in `mkm.json`) cast from exile -> only cast half MV counts (Cease = 2, ruling #1); (3) `{X}` spell cast from exile with X=3 -> triggering spell MV includes X (ruling #2); (4) countered triggering spell still uses stack LKI MV; (5) free-cast `{X}` permanent forces X=0 and blocks alternative costs while allowing additional costs (rulings #4–5); (6) decline cast (or no legal permanent) -> may put land from hand onto battlefield even after playing a land this turn (ruling #6); (7) cast from hand does NOT trigger. |
| Laughing Jasper Flint | `bd7c5a8b-cf62-41e1-a664-b16e3e5d142b` | Static `Continuous(Matching(whose: {controlled_by: You, owned_by: Opponent}, card_type: Creature))` -> `AddSubtypes([Mercenary])`; `BeginningOf(Upkeep, You)` -> `TargetClause(Opponent)` -> `Move(LibraryTopOf(Target, count: outlaws you control), Exile)` + `GrantPlay(Moved, ThisTurn, terms: {spending: AnyType, play_lands: false})`. **Scenarios:** (1) stolen/opponent-owned non-outlaw creature enters under your control -> enters AS a Mercenary/outlaw, triggering outlaw-entry checks (ruling #1); (2) X evaluated at resolution (removing/adding an outlaw in response changes X, ruling #2); (3) can cast exiled opponent spells using mana of any type including `{C}` for colored pips and colored mana for `{C}`, following normal timing rules (sorcery/creature in main phase only, ruling #3), and CANNOT play exiled opponent lands; (4) grant expires at EOT. |
| Lazav, Familiar Stranger | `ca60623a-1a98-4153-a0ee-2f34981de5cb` | `OnceEachTurn(CommitsCrime(You))` -> `PutCounters(This, PlusOnePlusOne, 1)` + `SelectCards(from: Each(zones: [Graveyard]), max: 1, may: true, effects: [Move(Selected, Exile), If(Objects(Matching(Moved, Creature)) >= 1, May([BecomeCopy(This, Moved, duration: EndOfTurn)]))])`. **Scenarios:** (1) crime puts +1/+1 counter, untargeted choice from EITHER graveyard (does not commit another crime!), exile creature card -> may become copy until EOT; (2) counters & prior buffs retained on Lazav (ruling #2), no ETB/LTB triggers fire (ruling #3), copies printed card only not pre-graveyard copy/buffs (ruling #1); (3) reverts at cleanup; (4) exile noncreature card -> no copy offer; (5) decline exile -> still gets +1/+1 counter; (6) decline copy -> exiled card stays exiled, Lazav stays 1/4 + counter; (7) once-per-turn cap. |

- **Files:** `managym/cards/data/otj.json`, `managym/cards/tests/cards/otj.rs` (plus any small bugfix if Kambal/Lazav/Jasper exposes an edge case)
- **Focused checks (under locks):** `cargo check -p managym-cards`, `MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog`, bounded `cargo test -p managym-cards --test n_r otj::` (filtered to slice-2 tests).

### `slice-3` — Local engine primitives: `CastWindow.if_cast` & `ReplacementEffect::ExileOnResolve.plotted` (2 cards)

Implements Shared Mechanisms #1 and #2, plus **Kaervek, the Punisher** and **Lilah, Undefeated Slickshot**.

- **Cards:**
  - `Kaervek, the Punisher` (`fa9a6083-75ab-41ae-b607-39d21d9a3d3a`)
  - `Lilah, Undefeated Slickshot` (`0757c5a7-e51b-4c39-bb4d-b32657c10cb4`)
- **Engine files:**
  - `managym/state/src/ability.rs` (`CastWindow.if_cast`, walks/context_reads)
  - `managym/state/src/card.rs` (`ReplacementEffect::ExileOnResolve.plotted`)
  - `managym/src/flow/decision.rs` (`CastOffer.if_cast`, `cast_any`, `record_play`, `close_cast_window`)
  - `managym/src/flow/resolution.rs` (`open_cast_window` passes `if_cast`)
  - `managym/src/flow/proposed_event.rs` (`ZoneEntry.exile_plotted`, `ReplacementCandidate::description`, `ExileOnResolve` rewrite)
  - `managym/src/flow/zones.rs` (`entry.exile_plotted` -> `self.become_plotted(object_id)`)
  - `managym/src/agent/ability_description.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/cards/tests/cards/observability.rs`
  - `managym/cards/data/otj.json`, `managym/cards/tests/cards/otj.rs`
- **Focused checks (under locks):**
  - Pre-build & run `cargo test -p managym-cards --test n_r otj::` (Kaervek & Lilah filters) + `cargo test -p managym-cards --test observability` + `cargo test -p managym-engine --lib record_vocabulary` + `cargo test -p managym --test conformance_tests` (verify Feather / unaffected digests do not move!).

### `slice-4` — Turn scheduling unification (`TurnState` LIFO `AdditionalPhase`) + Obeka + full handoff checks (1 card)

Implements Shared Mechanism #3, adds **Obeka, Splitter of Seconds**, refreshes printings/Scryfall/Oracle rulings, and runs all card-batch handoff checks.

- **Cards:**
  - `Obeka, Splitter of Seconds` (`1d15a06f-5471-48f2-8c4a-9b0886bef5af`)
- **Deleted/reshaped symbols:** `TurnState.additional_combats` and `TurnState.extra_main_resume` unified into `TurnState.additional_phases: EcoVec<AdditionalPhase>` and `TurnState.extra_phase_resume: Option<(u8, u8)>` (with `additional_combats()` accessor preserving all existing external/serialized contracts).
- **Engine & consumer files:**
  - `managym/state/src/ability.rs` (`Effect::AdditionalBeginningPhase`)
  - `managym/src/flow/turn.rs`, `managym/src/flow/tick.rs`, `managym/src/flow/resolution.rs`, `managym/src/flow/game.rs`, `managym/src/flow/interchangeable.rs`
  - `managym/src/state/hash.rs`
  - `managym/src/experience.rs`, `protocol/experience-v1.schema.json`, `managym/experience.py`, `managym/experience_projection.py`
  - `managym/src/agent/observation.rs`, `managym/src/agent/observation_json.rs`, `managym/src/agent/ability_description.rs`, `managym/src/agent/record_vocabulary.rs`, `managym/src/python/bindings.rs`, `managym/__init__.pyi`, `tests/public_api.json`
  - `managym/src/policy_input/{runtime_facts.rs, words.rs, coverage.rs, tests.rs}`
  - `manabot/semantic/text_observation.py`, `tests/semantic/test_text_observation.py`
  - `academy/ui/src/lib/types.ts`
  - `managym/cards/data/otj.json`, `managym/cards/tests/cards/otj.rs`, `managym/cards/tests/cards/observability.rs`
  - Printings, Scryfall fixture, Oracle rulings ledger: `managym/cards/src/printings/otj.tsv`, `managym/tests/fixtures/scryfall_cards/otj.jsonl`, `managym/tests/fixtures/oracle_rulings/otj.jsonl`, `managym/tests/fixtures/oracle_rulings/otj.none.txt`
- **Card-batch handoff checks (final slice, all under locks for native commands):**
  1. Format & cross-crate compile:
     - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
     - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets`
  2. Rebuild native extension atomically (under locks):
     - `uv run python scripts/build_managym_extension.py`
  3. Refresh printings & Scryfall snapshot (quoting local bulk path):
     - `uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
     - `uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
     - `uv run --no-project python scripts/rulings_census.py --set otj --dump-missing` -> populate all 107 ruling rows (22 cards in `otj.jsonl`, 6 zero-ruling cards in `otj.none.txt`)
  4. Rust handoff checks (pre-build `--no-run`, then bounded `perl -e 'alarm 290; exec @ARGV' --` under locks):
     - `cargo test -p managym-cards --test n_r otj::`
     - `cargo test -p managym-cards --lib printings::`
     - `cargo test -p managym-cards --test catalog`
     - `cargo test -p managym-cards --test observability`
     - `cargo test -p managym --test conformance_tests`
     - `cargo test -p managym --test rules_tests oracle_rulings`
     - `cargo test -p managym --test rules_tests mechanic_rulings -- --nocapture`
     - `cargo test -p managym --test rules_tests cr_citations`
     - `cargo test -p managym-engine --lib state_edit`
     - `cargo test -p managym-engine --lib turn::`
     - `cargo test -p managym --features python --lib policy_input::` (or `cargo check -p managym --features python` + Python `test_input_readings.py`)
  5. Python & protocol handoff checks:
     - `uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
     - `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
     - `uv run --no-project python scripts/rulings_census.py --set otj`
     - `uv run --no-project python scripts/judge_qa_census.py check`
     - `uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
     - `uv run --extra dev pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`
     - `uv run python scripts/public_api.py check` and `uv run --extra dev pytest tests/test_public_api_contract.py -q` (after `scripts/public_api.py record` if `PlayerObservation` gains an additive `0.4.x` field)
     - `uv run --no-project python scripts/card_tests.py`

## Authoritative Oracle rulings plan

All 107 WotC rulings from Scryfall across the 28 assigned cards are in-scope (0 `out-of-scope`, 0 `needs`).

- **Zero-ruling cards (`managym/tests/fixtures/oracle_rulings/otj.none.txt`, 6 cards):**
  - `otj.jolene_plundering_pugilist`
  - `otj.miriam_herd_whisperer`
  - `otj.nezumi_linkbreaker`
  - `otj.oasis_gardener`
  - `otj.outcaster_greenblade`
  - `otj.outlaw_medic`
- **Shared OTJ rulings already in `otj.jsonl` (73 rows):**
  - Plot (5 rulings × Irascible Wolverine, Lilah, Loan Shark, Longhorn Sharpshooter, Outlaw Stitcher; plus 2024-06-07 instant-plotted timing on Lilah), Crime (5 rulings × Kaervek, Lazav, Marauding Sphinx, Marchesa, Nimble Brigand, Omenport Vigilante), Outlaw (3 rulings × Laughing Jasper Flint, Mine Raider), Saddle (6 rulings × Ornery Tumblewagg), Double +1/+1 counters (1 × Ornery Tumblewagg), Token-copy X/copy-of-copy/ETB (3 × Kambal), Free-cast alt/add costs (1 × Kellan). Reuse exact `summary` strings from `otj.jsonl` and link each card's own witness test (or verified shared witness when identical).
- **Novel rulings to witness in `managym/cards/tests/cards/otj.rs` (34 rows):**
  1. `otj.irascible_wolverine` (`194c79dcbdf3`): pay costs & follow normal timing for exiled card (land only in main phase, empty stack).
  2. `otj.iron_fist_pulverizer` (`391ccf8fe183`): prior spells this turn (incl. Pulverizer itself) count toward 2nd spell.
  3. `otj.jem_lightfoote_sky_explorer` (`714496cdddbd`): intervening-if checks both at end step start and on resolution (instant cast from hand in response stops draw).
  4. `otj.kaervek_the_punisher` (`eec4cee2f7d5`, `12b30d901a21`, `762365f27413`, `aa0357b92f32`): cast during resolution only; `{X}` chosen normally when paying cost; declining lets copy cease to exist at SBA; created in and cast from exile so Aven Interrupter's `{2}` tax applies.
  5. `otj.kambal_profiteering_mayor` (`d53635b3aa73`): copies original token characteristics only (not tapped state, counters, attachments, or non-copy buffs).
  6. `otj.kellan_the_kid` (`d2016bf9f3c6`, `95291244de9b`, `94476d9912f3`, `f8fa010d2fa9`, `137de722c94b`): split card (`Cease // Desist`) ignores uncast half for MV; `{X}` spell uses announced X for MV; permanent spell = artifact/battle/creature/enchantment/planeswalker; free cast forces X=0; putting land doesn't count as land play.
  7. `otj.kraum_violent_cacophony` (`cdfac963d474`): prior spells this turn (incl. Kraum itself) count toward 2nd spell.
  8. `otj.laughing_jasper_flint` (`7034546a4cbe`, `b8b7ed28102e`, `b28a2c999b21`): Mercenary static applies as opponent-owned creature enters under your control; X determined at resolution; exiled spells follow normal costs & timing (creature in main phase only).
  9. `otj.lazav_familiar_stranger` (`8139a9363944`, `deb7437a1fa7`, `58f942362970`): copies printed card only; keeps prior counters & continuous effects; becoming a copy triggers neither ETB nor LTB.
  10. `otj.lilah_undefeated_slickshot` (`f0a82d66c79b`, `0abef3c02bdb`): spell has normal effects first and self-exiling spell is NOT plotted; countered/fizzled spell is NOT exiled/plotted.
  11. `otj.loan_shark` (`4f774beae5c0`): counts all spells cast this turn incl. itself, countered spells, and spells still on stack.
  12. `otj.magebane_lizard` (`2d1e7d9c7d2c`, `5f5ab139a89a`): counts noncreature spells cast before entering; resolves before triggering spell even if countered.
  13. `otj.malcolm_the_eyes` (`0fee1f3c9428`): prior spells this turn (incl. Malcolm itself) count toward 2nd spell.
  14. `otj.marchesa_dealer_of_death` (`d49d599764bc`): with only 1 card in library, puts it into hand.
  15. `otj.nimble_brigand` (`14e8f4a14cb9`): committing a crime after already blocked doesn't make it unblocked.
  16. `otj.obeka_splitter_of_seconds` (`8f2e04820980`, `d0264c7e28f1`, `14e51d2e3162`, `0d69d0643b8f`, `6c32913345d4`): additional beginning phases with untap & draw skipped; occur after `EndOfCombat`; upkeep triggers fire on each; normal next phase (`PostcombatMain`) follows; LIFO ordering with an additional combat phase added later in End of Combat.
  17. `otj.outlaw_stitcher` (`f4fc2c4286f7`): counts all spells cast this turn except the first, incl. itself, countered spells, and spells on stack.

## Stress shapes (for `card-perf`)

1. **`otj-kambal-batch`** — **Kambal, Profiteering Mayor**, step: `resolve-batch` (simultaneous opponent token creation). Growth axis: `N` opponent tokens entering at once (e.g. `Dread Summons` / token maker creating `N` tokens) -> Kambal remembers all `N`, reads `N` copiable values, creates `N` tapped token copies in one simultaneous batch, triggers its own second ability, and rebuilds layers.
2. **`otj-jasper-exile`** — **Laughing Jasper Flint**, step: `priority-actions` (main phase priority after upkeep trigger). Growth axis: `N` outlaws -> `N` opponent spells exiled with `PlayGrant` (`ManaSpending::AnyType`) -> priority offer enumeration and mana-payment solving over `N` castable any-type-mana spells from exile.
3. **`otj-kellan-hand`** — **Kellan, the Kid**, step: `resolve-trigger` / `CastDuringResolution`. Growth axis: `N` permanent cards (with varying MVs and X/split faces) in hand when casting a spell from exile -> candidate filtering and offer construction inside `CastDuringResolution`.
4. **`otj-lazav-graveyards`** — **Lazav, Familiar Stranger**, step: `resolve-trigger` / `SelectCards`. Growth axis: `N` total cards across both graveyards -> untargeted `SelectCards` candidate enumeration over `Each { zones: [Graveyard] }`.
5. **`otj-obeka-phases`** — **Obeka, Splitter of Seconds**, step: `observe` / `advance-step`. Growth axis: `N` pending additional upkeep-only beginning phases (and interleaved extra combats) in `TurnState.additional_phases` -> `ScheduleView`, `PolicyInput` runtime facts, and `Observation` projection cost per decision.

## Review targets

_(Pass 2 at `d181edfe7`: all four Pass 1 review targets are met — no blocking targets remain.)_

- **Met (Target 1):** `CastWindow.if_cast` renamed to `after_cast` (absent from `token_renames.rs`), projected via `Decision::instructions()` branch 1 (`Accepted`) and `policy_input/choices.rs` (`TextTerm::AfterCast` on cast offers only), witnessed in `observability.rs`, and verified under both `card_frames` settings by `policy_input::tests::cast_window_after_cast_projects_onto_the_cast_offer_only`.
- **Met (Target 2):** `EffectValue::SpellsCastThisTurn.who` widened to `PlayerSelector` (matching `DamageSourcesThisTurn`) and `otj.magebane_lizard` collapsed to one `Casts { who: AnyPlayer }` trigger.
- **Met (Target 3):** Added Lilah plotted sorcery-only timing + CR 616.1 `Rest in Peace` ordering, Kambal counters-not-copied + `Lingering Souls` batch/single drain, Kaervek XMage Adventure-from-exile + CR 111.12 token copy + zero-target decline, Laughing Jasper Flint off-color colorless cast entering as Mercenary + exiled land unplayable, Lazav EOT revert / once-each-turn / noncreature no-copy (debug `println!`s removed), and Kellan cast-from-hand negative.
- **Met (Target 4):** `cargo fmt --check` clean, accidental `colossal_rattlewurm_fetches_a_desert_from_the_graveyard` edit reverted, extension rebuilt under locks, and all card-batch handoff checks recorded at `d181edfe7` and cross-verified (including 365 + 10 Python infra/text_observation/model/pinned-pilot tests).

## Deferred findings

- `ReplacementEffect::ExileOnResolve` carries three optional modifiers (`counter`, `returns`, `plotted`), and `ability_description.rs:6836` lets `plotted` shadow `returns` if both were set simultaneously. If another resolve-exile outcome is added later, fold `returns`/`plotted` into an optional outcome enum.
- `managym/tests/fixtures/oracle_rulings/otj.jsonl` row `d53635b3aa73` still links `kambal_copy_is_tapped_without_copying_the_original_untapped_state` while the new counters witness `kambal_copy_ignores_counters_on_the_original_token` sits alongside it in `otj.rs`; repointing or merging them is a minor cleanup.
- Minor witness polish items (below review-target bar): add a second-batch same-turn check to `kambal_copies_a_batch_of_opponent_tokens_and_drains_once` (`OnceEachTurn` is already exercised on Marauding Sphinx and Lazav), actually cast the plotted spell from exile in `lilah_plotted_spell_is_castable_later_at_sorcery_timing_only` (confirming `cast_from: Hand` does not re-trigger Lilah), and align `kellan_ignores_spells_cast_from_hand`'s doc comment with its body (or add an explicit decline-eligible-permanent land check).
- New tests in `managym/cards/tests/cards/otj.rs` are appended at the end of the file rather than interleaved in alphabetical card order; keep as-is unless convenient during cleanup.
- The last 7 rows of `managym/tests/fixtures/oracle_rulings/otj.jsonl` use spaced JSON separators (`": "`, `", "`) rather than compact JSON like earlier rows; normalize if touched.
- `Obeka, Splitter of Seconds` remains `blocked_on=turn-scheduling:TurnState.additional_phases` (cross-engine turn scheduling, state hashing, experience schema, Observation, PolicyInput, text_observation, and Academy types) for separate code routing.

## Handoff results

Tested at d181edfe7 (extension rebuilt under both locks, fmt --check clean):
- catalog 68/68 (fixed otj.json canonical formatting, commit "Canonicalize otj.json formatting"); printings:: 4; observability 123 (includes record_vocabulary); otj:: 511; conformance_tests 6.
- rules_tests: oracle_rulings 1, mechanic_rulings 2, cr_citations 3 (fixed `CR 700.13a` -> `CR 700.13` at otj.rs:10971).
- state_edit 29; clippy --workspace --all-targets: finished, 0 errors (warnings only, pre-existing).
- coverage.py report --batch: 27 admitted, 1 blocked (Obeka), Problems None; rulings_census --set otj: 0 missing, 0 stale (1 `needs` is Annie Joins Up, not this batch); judge_qa_census check: 0 missing/stale; public_api check: matches.
- Python: infra scryfall+coverage audit+public_api contract 111; text_observation label/every_observed_field 20; model input_readings/admission/pinned_pilot/catalog 17 (TextTerm::AfterCast breaks nothing). tests/model/test_effect_vocabulary.py no longer exists.
- Deferred to CI: scripts/card_tests.py (no cargo-nextest on mini-heart). Obeka stays blocked_on turn scheduling.

## Pass log
- Pass 1 (commit on branch): slice-1 cards authored+tested: Kraum, Malcolm, Iron-Fist Pulverizer, Outlaw Medic, Nezumi Linkbreaker, Oasis Gardener, Marauding Sphinx, Omenport Vigilante, Mine Raider, Nimble Brigand, Loan Shark (11). Authoring helper `.lf/scratch/tools/add_cards.py` (appends then run catalog with MANAGYM_CARDS_FORMAT=write). Findings: "another X" in Objects uses `"except":"This"` on the selector; conditional can't-be-blocked is `static: Restriction` with `unless`. Tests appended at end of otj.rs; ruling-depth tests (Loan Shark plot, Brigand blockers-declared, Mine Raider removal) still owed at final pass. Remaining slice-1: Irascible Wolverine, Jem, Jolene, Longhorn, Magebane Lizard, Marchesa, Miriam, Ornery Tumblewagg, Outcaster Greenblade, Outlaw Stitcher; then slices 2-4; then printings/rulings/coverage handoff.

- Pass 2 (commit on branch): authored+tested Irascible Wolverine, Jem, Jolene, Longhorn, Marchesa, Miriam, Ornery Tumblewagg, Outcaster Greenblade, Outlaw Stitcher (9; total 20/28). Catalog 68/68. FINDING: Magebane Lizard needs a new `TurnCount` (noncreature spells cast this turn, readable for TriggeringPlayer) — touches ability.rs, history_reads, turn.rs, observation/policy_input/record_vocabulary/ability_description; move to engine slice with Kaervek/Lilah/Obeka. Test helpers: Marchesa/Greenblade searches need a manual drive loop (settle_answering_may declines LookAndSelect); sacrifice-cost with choice shows a LookAndSelect. Scryfall ids for Marchesa (724309cd.. vs ee29b59c..) and Tumblewagg (0020c31b.. vs 3a1729d3..) have two printings — verify in refresh_printings. Remaining: slice 2 (Kambal, Kellan, Laughing Jasper Flint, Lazav), Magebane Lizard, slices 3-4 (Kaervek, Lilah, Obeka), then printings/rulings/coverage handoff + owed ruling witnesses.
- Pass 3 (commit on branch): slice 2 authored+tested: Kambal, Kellan, Laughing Jasper Flint (x2 tests), Lazav (total 24/28). Catalog 68/68. Notes: mana cost canonical order is {W}{U}{G} not Scryfall's {G}{W}{U}; no `permanent` predicate (used card_types_any); Kellan tested via Lingering Souls flashback (MV3 -> Bear Cub). Scryfall ids for Kambal/Kellan/Jasper each have two otj printings (first listed used): Kambal 8cfd5a0f/d53a775d, Kellan 04dfbc4c/789659f6, Jasper 5df7fadd/af0b3a41 — pick in refresh_printings. Fixed pre-existing break: colossal_rattlewurm test assumed 2 resolve_top (regressed by earlier passes; ability now resolves to the search in one). Remaining: Magebane Lizard (new TurnCount), Kaervek, Lilah, Obeka (slices 3-4), owed ruling witnesses, printings/rulings/coverage handoff.
- Pass 4 (commit on branch): slice 3 done: `CastWindow.if_cast`/`CastOffer.if_cast+cast_any`, `ExileOnResolve.plotted`/`ZoneEntry.exile_plotted`; Kaervek (2 tests), Lilah (1 test). 26/28. Catalog 68, observability 123, record_vocabulary 5 pass. FIXES to plan: Kaervek's real text is "exile up to one target black card ... copy it. You may cast the copy" (not instant/sorcery, not optional exile); Lilah has prowess as an explicit triggered ability (no keyword). Scryfall ids: use main-collector printings (Lilah e21f90ea #217, Kaervek 7f3affc1 #92, Obeka 03415c42 #222) — earlier "first listed" picks for Kambal/Kellan/Jasper/Marchesa/Tumblewagg may be showcase variants; refresh_printings decides. Remaining: Magebane Lizard (new TurnCount), Obeka (additional_phases), ruling witnesses, handoff.
- Pass 5 (no commit): Obeka marked `blocked_on=turn-scheduling:TurnState.additional_phases` in batch.tsv (cross-engine turn scheduling; route to `code`). Missing path: unified `TurnState.additional_phases` touching turn.rs, tick.rs, hash.rs, experience.rs + protocol schema, observation, PolicyInput, text_observation.py, public_api.json, academy/ui/types.ts. Oracle ID 1d15a06f-5471-48f2-8c4a-9b0886bef5af; no edits started. Next: Magebane Lizard (`TurnCount::NoncreatureSpellsCast`, per triggering player), then final handoff checks.
- Pass 6 (commit on branch): Magebane Lizard authored+tested (27/28) as two triggers (who You / who Opponent) each dealing SpellsCastThisTurn(same actor, noncreature) to TriggeringPlayer — no new TurnCount needed; scryfall id 62e12566-375f-4f31-aa91-1b13a96d9ece. Only Obeka remains (blocked_on turn scheduling). Final handoff still owed: ruling witnesses (Loan Shark plot, Brigand post-blockers, Mine Raider removal, Marchesa 1-card library), Jasper any-mana half, refresh_printings/refresh_card_fixture, coverage report, judge_qa_census, rulings census, clippy, full otj:: suite.
- Pass 7 (commit on branch): extension rebuilt (locks); refresh_printings + refresh_card_fixture done (otj.tsv +27, scryfall otj.jsonl +27; reverted unrelated cn2/eoe drift); coverage report --batch: 26 ready, Obeka blocked, no problems. Rulings census: 102 missing rows for otj (dump at .lf/scratch/otj_missing_rulings.jsonl; many prefilled `status/test` stubs, rest need classification/witnesses) + 6 zero-ruling cards to add to otj.none.txt; judge_qa_census check passes. Remaining: populate otj.jsonl/otj.none.txt, owed witnesses (Loan Shark plot, Brigand post-blockers, Mine Raider removal, Marchesa 1-card library, Jasper any-mana), clippy, full otj:: suite.

- **Pass 8:** Added 7 witnesses (Lizard x3, Marchesa 1-card, Brigand after block, second-spell-before-entering) and appended 86 ledger rows + 6 zero-ruling cards to `otj.jsonl`/`otj.none.txt`. `rulings_census.py --set otj` now shows 16 missing: Wolverine 194c79dcbdf3 (timing), Jem 714496cdddbd, Kaervek aa0357b92f32 (Aven tax on the copy), Kambal d53635b3aa73, Kellan x5 (137de722c94b, 94476d9912f3, 95291244de9b, d2016bf9f3c6, f8fa010d2fa9), Jasper b28a2c999b21/b8b7ed28102e (any-mana cast, X at resolution), Lazav x3, Lilah x2 (0abef3c02bdb countered, f0a82d66c79b self-exile). Each needs a real witness (or fix) before a row; dump in `.lf/scratch/otj_missing_rulings.jsonl`. Then clippy, full `n_r otj::`, handoff checks.
- **Pass 9:** `jem_lightfoote_rechecks_when_the_trigger_resolves` and `lilah_does_not_plot_a_countered_spell` pass, with 2 ledger rows. 14 rulings still missing: Wolverine 194c79dcbdf3, Kaervek aa0357b92f32, Kambal d53635b3aa73, Kellan x5, Jasper x2, Lazav x3, Lilah f0a82d66c79b. Still owed: Loan Shark cast from plot, Mine Raider outlaw removed in response, then clippy, full `n_r otj::`, `coverage.py --batch`, `judge_qa_census.py check`, and the native build pass. Obeka remains blocked_on turn scheduling.
- **Pass 10:** Added `irascible_wolverine_exiled_land_follows_normal_timing`, and reused the Lazav counter witness. Two ledger rows appended (194c79dcbdf3, deb7437a1fa7). 12 rulings still missing: Kaervek aa0357b92f32, Kambal d53635b3aa73, Kellan x5, Jasper x2, Lazav 58f942362970/8139a9363944, Lilah f0a82d66c79b. Still owed: Loan Shark plot, Mine Raider removal, then clippy, full `n_r otj::`, `coverage.py --batch`, `judge_qa_census.py check`, native pass.

## Pass 11 (3bea4009a)
Kellan x3 + Jasper x2 witnesses and ledger rows (7 tests pass). Missing 7: Kaervek aa0357b92f32 (cast from exile), Kambal d53635b3aa73 (copy ignores counters/tapped state), Kellan 95291244de9b (trigger spell with X) and d2016bf9f3c6 (split-card trigger spell MV), Lazav 58f942362970 (copy fires no ETB/LTB) and 8139a9363944 (printed card only), Lilah f0a82d66c79b (self-exiling spell not plotted). Still to do: Loan Shark cast-from-plot, Mine Raider outlaw-removed test, final checks (clippy, coverage --batch, judge_qa_census), native passes. Obeka blocked.

## Pass 12
All 7 remaining rulings witnessed (rulings census: 0 missing); otj:: 499 pass; coverage --batch no problems (Obeka blocked on turn scheduling); judge_qa_census check clean; clippy only a pre-existing cmp_owned warning at otj.rs:7907. Loan Shark cast-from-plot test not written (not census-required). Lilah self-exile non-plot assertion is `!castable` later turn (weak control).

## Pass 13 (review fixes, part 1)
Done: target 1 (after_cast rename + Decision::instructions branch 1 + PolicyInput AfterCast term on cast offer + engine test `cast_window_after_cast_projects_onto_the_cast_offer_only` both card_frames + observability CastWindow witness); target 2 (SpellsCastThisTurn.who PlayerSelector, spells_cast takes seats, Magebane Lizard one AnyPlayer trigger; `n_r otj::` 499 pass); target 4 partial (fmt, reverted dead `if` in rattlewurm test, debug println removed); target 3 Lazav (EOT revert, once-each-turn, noncreature exile).
Still owed: target 3 witnesses for Lilah (plotted-and-castable-later-sorcery-only + Rest in Peace CR 616.1), Kambal (real counters on opponent token for d53635b3aa73; XMage Lingering Souls batch/single drain/once each turn), Kaervek (Adventure from exile, token copy CR 111.12, 0 targets), Jasper (Mercenary on entry 7034546a4cbe; actually cast exiled spell with off-color mana; exiled land not playable), Kellan (cast-from-hand negative; decline permanent -> put land). Then target 4 handoff checks (conformance_tests, rules_tests oracle_rulings/mechanic_rulings/cr_citations, state_edit, clippy, otj::, coverage --batch, rulings_census, judge_qa_census, public_api, Python model/infra) under ## Handoff results; extension rebuild. Note: TextTerm::AfterCast added (policy_input/words.rs) — check record_vocabulary/public_api/pinned-model tests in handoff.

## Pass 14
Done: Lilah plotted-later sorcery-only witness (`lilah_plotted_spell_is_castable_later_at_sorcery_timing_only`, passes). Still owed: Lilah Rest in Peace CR 616.1; Kambal counters + Lingering Souls; Kaervek (Adventure from exile, token copy, 0 targets); Jasper (3 witnesses); Kellan (2); then handoff checks + extension rebuild under ## Handoff results.

## Pass 15
Done: Lilah Rest in Peace CR 616.1 witness (`lilah_and_rest_in_peace_are_ordered_by_the_spells_controller`, passes, c4a253749). Still owed: Kambal (counters on opp token d53635b3aa73 + Lingering Souls), Kaervek (Adventure from exile, token copy, 0 targets), Jasper (3), Kellan (2); then handoff checks + extension rebuild under ## Handoff results. Pattern for ordered-replacement tests: `pass_until(Modal)` then `choose_mode`.

## Pass 16
Done: Kambal counters witness `kambal_copy_ignores_counters_on_the_original_token` (passes). Still owed: Kambal Lingering Souls batch; Kaervek (Adventure from exile, token copy, 0 targets); Jasper (3); Kellan (2); then handoff checks + extension rebuild under ## Handoff results. Tip: Outlaw Stitcher needs two resolve_top (spell, ETB) before the Kambal trigger is on the stack.

## Pass 17
Done: Kambal Lingering Souls batch witness (`kambal_copies_a_batch_of_opponent_tokens_and_drains_once`, 4 kambal tests pass). Still owed: Kaervek (Adventure from exile, token copy CR 111.12, 0 targets); Jasper (Mercenary 7034546a4cbe, off-color exile cast, exiled land unplayable); Kellan (cast-from-hand negative, decline permanent -> land); then handoff checks + extension rebuild under ## Handoff results.

## Pass 18
Done: Kaervek witnesses (Adventure half from exile, creature copy becomes token CR 111.12, zero targets via Decline; 6 kaervek tests pass). Still owed: Jasper (Mercenary 7034546a4cbe, off-color exile cast, exiled land unplayable); Kellan (cast-from-hand negative, decline permanent -> land); then handoff checks + extension rebuild under ## Handoff results. Tip: Adventure/profile offers appear as `CastSpell{profile}` in the Kaervek action space; use `s.step_action(i)`; two resolve_top (trigger, then spell).

## Pass 19
Done: Jasper (off-color mana cast + enters as Mercenary, exiled land unplayable) and Kellan cast-from-hand negative; 6+6 tests pass. All owed card witnesses done. Remaining: handoff checks + extension rebuild under ## Handoff results (conformance_tests, rules_tests, state_edit, printings::, catalog, observability, otj::, clippy, coverage --batch, rulings_census, judge_qa_census, public_api, Python model tests; verify TextTerm::AfterCast). Obeka blocked_on turn scheduling.

### Compression at 754f0b77d
Replaces the cast_any flag with a one-time move into the suspended caller and counts spells per selected seat without a temporary vector. Merged five redundant OTJ tests, linked Kambal d53635b3aa73 to the combined witness and added a second token batch. Marchesa initially failed at mana selection, fixed with spend_colorless before card selection.
Under both locks in the order above with CARGO_BUILD_JOBS=1, sccache and 285-second test bounds, the final binaries passed OTJ 506, engine 32 (state_edit 29, both card frames for cast follow-ups, unidentified casts, spell count rendering), rules 6 (Oracle 1, mechanics 2, CR citations 3), catalog 68, observability 123, conformance 6 and printings 4.
Rebuilt extension. Python infra 88, text labels and fields 20, input readings 5 passed. API matches. Batch 27 admitted, Obeka blocked on turn scheduling, no problems. OTJ census 2026-12-30T10:00:34.672+00:00 reports 894 tested, 0 ignored, 1 needs outside batch, 49 out of scope, 0 stale or missing. Judge QA 0 stale or missing. Changed-file rustfmt and git diff --check clean. Logs in .lf/scratch/compress-*.log.

## Card-perf at 754f0b77d plus benchmark recipes

Compared the actual branch merge base 1eec2727e (also the Workspace base) to 754f0b77d on mini-heart, Darwin arm64, 16 GiB. Used the two locks above in order for each native command, one Cargo build job per host contract, sccache, workspace defaults, uninstrumented cargo build --release --example bench_steps --example bench_search. Measured the binaries separately with /usr/bin/time -l. The base archive needed content/semantic/current/setups.json, restored from the same commit before measurement. Raw output in .lf/scratch/perf/{base,head}-{steps,search}.{jsonl,time}.

| Workload | Base instructions | Branch instructions | Change | Base / branch elapsed s |
| --- | ---: | ---: | ---: | ---: |
| bench_steps | 26,390,586,894 | 26,408,402,403 | +0.068% | 3.045 / 2.879 |
| bench_search | 286,544,339,306 | 286,435,890,800 | −0.038% | 37.032 / 37.085 |

Compared all non-timing JSON fields exactly, including full score hashes and action counts. Steps matched 512 games, 119452 steps, digest 143573614047661880. Search matched 40 decisions each for seeds 1–3, digests 315857608085864485, 4742163620004439216, 17561986124750677614. No caps. Paired Linux timing belongs to CI Engine Budget.

No evidence of a new broad scan or layer rebuild on unrelated boards. SpellsCastThisTurn resolves its selector only for that value. Empty after_cast vectors don't allocate and prepend_effects edits the frame only for yielded effects. Zone entry tests exile_plotted before looking up the destination card. The small instruction deltas disagree in sign across workloads and give no basis to compact these distinct rules.

Recipes committed as 193894910. Ran cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- otj-kambal-batch otj-jasper-exile otj-kellan-hand otj-lazav-graveyards otj-summons --sizes 4,8,16,32 --layers step:resolve,actions,observe and repeated with --allocations. All 140 work rows match across perf/final.jsonl and perf/final-alloc.jsonl. Values below follow size order.

| Board | Checkpoint | Median µs | Allocations | Board builds |
| --- | --- | --- | --- | --- |
| otj-kambal-batch | resolution-entry | 40.92 / 47.75 / 70.00 / 107.75 | 224 / 306 / 448 / 677 | 1 / 1 / 1 / 1 |
| otj-kambal-batch | resolve-batch | 95.42 / 117.29 / 166.33 / 256.21 | 577 / 784 / 1179 / 1852 | 2 / 2 / 2 / 2 |
| otj-kambal-batch | resolution-trigger | 25.54 / 32.21 / 46.42 / 73.38 | 160 / 234 / 368 / 626 | 1 / 1 / 1 / 1 |
| otj-jasper-exile | granted | 2.92 / 4.75 / 8.46 / 17.29 | 3 / 4 / 5 / 7 | 0 / 0 / 0 / 0 |
| otj-kellan-hand | resolution-trigger | 23.83 / 25.75 / 34.46 / 53.71 | 164 / 196 / 251 / 355 | 0 / 0 / 0 / 0 |
| otj-lazav-graveyards | resolution-trigger | 23.33 / 23.67 / 26.83 / 34.62 | 178 / 200 / 243 / 333 | 1 / 1 / 1 / 1 |
| otj-summons | resolution-entry | 28.88 / 37.58 / 57.62 / 93.38 | 154 / 229 / 360 / 577 | 1 / 1 / 1 / 1 |
| otj-summons | resolve-batch | 26.54 / 36.04 / 56.12 / 90.79 | 154 / 229 / 360 / 577 | 1 / 1 / 1 / 1 |

Both stress runs digest 9d8e332e3613fa95aba570f1414f9d9aa8f115270aec6709a48d11c5c440e893. Kambal adds one board build to the Summons control at every size. Jasper's granted actions grow by N with off-color sources, and PriorityWindow::grants_on indexes multiple grants once per window. The 16 to 32 timing slightly over doubles while allocation count goes from five to seven and per-spell time stays near 0.53 µs. Kellan's original duplicate hand collapsed choices, so the final exile-cast fixture checks 3/6/12/24 distinct offers including X and Adventure faces. Lazav uses distinct creatures across both graveyards after the vanilla-only pool ran out at 27. No growing rebuild count, superlinear trend or avoidable branch work identified. Route clean for the 27 delivered cards. otj-obeka-phases remains unmeasurable until the blocked scheduling change exists. No engine edits. Changed-file rustfmt and git diff --check passed.
