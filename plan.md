# Plan: Cube staples 14 — casting costs and payment (`5cbec2`)

Manifest: `.lf/scratch/batch.tsv` (8 assigned Oracle IDs from `.lf/wave/coverage/targets/cube-staples.tsv`, none blocked, none present on `origin/main` or open sibling cube branches `82f38b`/`ee01b2` as of `4d1c2a028`).

## Host, Build, and Verification Protocol (carry in every pass)

- Run on `mini-heart` with `sccache` and one shared native build slot.
- Wrap every native build, test, measurement, and extension rebuild in the foreground with both locks and single build job, releasing both between commands:
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 <cmd>
  ```
- macOS lacks GNU `timeout`. Bound every native test binary (and foreground seeded QA) to under 5 minutes by placing `perl -e 'alarm 290; exec @ARGV' --` **after** the two `lockf` commands and `env CARGO_BUILD_JOBS=1`, immediately before the test command. If compilation needs its own call, pre-build with `cargo test --no-run` under the same locks first. Combine focused filters that share a test binary into one bounded invocation and record matched checks.
- Use `uv run` for Python (`uv run --no-project` when avoiding an unlocked project sync; rebuild the checkout extension under both locks before running `coverage.py`, `refresh_printings.py`, `judge_qa_census.py`, or pytest against `managym`).
- For Scryfall lookups on `mini-heart`, use the verified snapshot `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"` (quoted); fetch live only if a required printing or ruling is absent.
- Check free disk and memory before heavy steps (checked at planning: 294 GiB free disk, 16 GiB RAM). Bounded fixtures only — no artificial load or full training.
- Preserve 0.4.x patch compatibility, both `card_frames` settings of the single graph policy input, exact legal offers, hidden information, replay, and unaffected digests.
- Before each push: run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` from repo root. Because `slice-1` and `slice-2` touch cross-crate Rust enums/structs (`PaymentCost::RemoveCountersX`, `WaitingEvent`), run the CI Clippy command (`cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`) under the locks before the first push.
- Before publishing: run `uv run --no-sync python scripts/judge_qa_census.py check` with the rebuilt extension and link directed tests if any Judge Q&A row enters scope (none currently match the 8 card names). Re-check `review.jsonl` only if a rules judgment changes; all 8 rows in `.lf/wave/coverage/review.jsonl` are already accurate.

---

## Shared mechanisms

### 1. Variable counter-payment cost (`PaymentCost::RemoveCountersX { from, kind }`) and source double-departure guard

- **CR rule & noun:** CR 107.1c (choosing a value for X in a non-mana cost, including 0), CR 107.14 (`{E}` energy counter symbol on a player; paying `{E}` removes that many energy counters from that player), CR 118.3 & CR 118.10 (each cost in a composite activation cost must be paid; one permanent cannot pay two mutually exclusive battlefield-departure costs), CR 601.2b/c/h & CR 602.2b (announce X -> choose targets constrained by X -> pay costs).
- **Engine precedent:**
  - **Phase:** `crates/engine/src/game/casting.rs` (L31610–31647 `find_non_self_battlefield_removal_cost` distinguishing `SelfRef` bounce from non-self removal; L36875–36910 non-mana X locking at `Announcement`; L37425–37499 issue `#1092` where `Chthonian Nightmare`'s `Composite[PayEnergy{X}, Sacrifice, ReturnToHand]` silently dropped the sacrifice leg after X-announcement when residual handling wasn't unified) and `crates/engine/src/game/payment_transaction.rs` (L2218–2721 energy payment rollback tests).
  - **Forge:** `forge-game/src/main/java/forge/game/cost/CostPayEnergy.java` (`getMaxAmountX` reads `payer.getCounters(CounterEnumType.ENERGY)`), `forge-gui/res/cardsfolder/c/chthonian_nightmare.txt` (`Cost$ PayEnergy<X> Sac<1/Creature> Return<1/CARDNAME>`, `ValidTgts$ Creature.YouCtrl+cmcEQX`, `SVar:X:Count$xPaid`).
  - **XMage:** `Mage/src/main/java/mage/abilities/costs/common/PayVariableEnergyCost.java` (`getMaxValue` reads controller energy; `getFixedCostsFromAnnouncedValue(x)` produces `PayEnergyCost(x)`), `Mage.Sets/src/mage/cards/c/ChthonianNightmare.java` (`PayVariableEnergyCost` + `SacrificeTargetCost` + `ReturnToHandFromBattlefieldSourceCost` + `XManaValueTargetAdjuster`).
- **Single owner & unification:** `PaymentCost::RemoveCountersX` in `managym/state/src/ability.rs` already owns variable counter removal, and `PaymentCost::RemoveCounters { from, kind, count }` already unifies source counters (`from: This`) and player counters (`from: Players(You)`). Rather than adding a second `PayEnergyX` variant (splitting the vocabulary), unify `RemoveCountersX` to match `RemoveCounters`:
  - Add `from: ObjectSelector` to `PaymentCost::RemoveCountersX { from, kind }` with `#[serde(default = "ObjectSelector::this", skip_serializing_if = "ObjectSelector::is_this")]` (and `Authoring` default `This`) so existing `msh.the_astonishing_ant_man` JSON stays untouched.
  - Fold `PaymentCost::RemoveCountersX` into `ActivatedAbilityDefinition::has_counted_cost_x()` and `with_announced_x(x)` in `managym/state/src/card.rs`: `x == 0` drops the cost; `x > 0` rewrites it to `PaymentCost::RemoveCounters { from, kind: Some(kind), count: u16::try_from(x).unwrap_or(u16::MAX) }`.
  - Delete the duplicate `RemoveCountersX` special cases in `managym/src/flow/payment.rs` (`activation_cost_components`) and `managym/src/flow/mana.rs` (`payment_model`), since `with_announced_x` now feeds the single existing `RemoveCounters` -> `RemoveSourceCounters` / `RemovePlayerCounters` path!
  - In `managym/src/flow/play.rs` (`activation_x_bounds`), read `self.state.players[player.0].counters.get(kind)` when `from.is_you()`, else `source.counter_count(kind)`.
  - In `managym/src/flow/payment.rs` (`nonmana_parts_payable` and `cost_objects` / `PaymentProgress` candidates), when an activation owes a source departure (`CostComponent::Source(How::Sacrificed | How::Exiled | How::Returned)`), exclude `source` from chosen permanent-departure costs (`CostComponent::Sacrifice` / `CostComponent::ReturnToHand`) so an animated source (e.g. Chthonian Nightmare turned into a creature) cannot satisfy both "Sacrifice a creature" and "Return this enchantment to its owner's hand" with itself (CR 118.10, 601.2h).
- **Managym choice:** Zero added `GameState` size, fast exact forks, no new `CostComponent` variant. `legal_activation_announcements` bounds `x` in `0..=available_counters`, converts via `with_announced_x(x)`, checks `activation_payable`, and filters by `activation_targets_available` (evaluating `exact_mana_value: EffectValue::X` per candidate `x` so gaps in graveyard mana values are preserved and unpayable/targetless `x` values are never offered).
- **Consumer projection:**
  - `PolicyInput`: `PaymentCost::RemoveCountersX { from, kind }` walks via `Walk` into `cards::tokens`; after X is announced, `CostComponent::RemovePlayerCounters(Energy, x)` projects through the existing `policy_input/choices.rs` path (no node-column or schema bump; both `card_frames` settings preserved).
  - `Observation` / `text_observation` / `Academy`: update `managym/src/agent/ability_description.rs` so `RemoveCountersX { from, kind }` formats player energy as `"Pay X energy counters"` (and keeps `"Remove any number of <kind> counters from this"` for `This`). Pending payment uses the existing `CostComponent::RemovePlayerCounters` label (`"Pay N energy counters"`).
  - `known_decklist`: graveyard and battlefield are public zones; no hidden-info leakage.
- **Rust fixture scenarios:**
  1. Chthonian Nightmare ETB grants 3 `{E}`; activation offers only X values with a legal creature card of mana value X in controller's graveyard and `X <= energy` (including X=0 for a 0-MV or `{X}`-cost creature in graveyard, and gaps like MV 1 & MV 3 without MV 2).
  2. Insufficient energy (e.g. 2 `{E}` with only a MV 3 creature in graveyard) or empty graveyard offers no activation — cannot activate just to bounce Chthonian Nightmare (ruling #1).
  3. Targets are chosen BEFORE sacrifice/bounce (CR 601.2c -> 601.2h): cannot target the creature being sacrificed; after paying X `{E}`, sacrificing the creature, and returning Chthonian Nightmare to its owner's hand, the stack ability still resolves and returns the targeted creature.
  4. Animated Chthonian Nightmare (made into a creature): cannot sacrifice itself to also pay its own return-to-hand cost (rejected when it is the only creature you control; excluded from sacrifice choices when another creature exists).
  5. Cancellation / rollback during activation target/cost choices restores energy, board, and hand identically; `msh.the_astonishing_ant_man` regression stays green.

### 2. Any-player delayed triggered mana ability projection (`WaitingEvent::AnyPlayerTapForMana`)

- **CR rule & noun:** CR 605.1b (triggered mana ability), CR 605.4a (resolves immediately off the stack without priority), CR 603.7 (delayed triggered ability), CR 106.12a (tapping a permanent for mana).
- **Engine precedent:**
  - **Phase:** `crates/engine/src/game/triggers.rs` (`resolve_tap_mana_triggers_inline` L6752+ resolves `TapsForMana` mana triggers inline during payment and marks events `FromTapTriggersResolved` so normal stack triggers don't double-fire), `trigger_index.rs` (L1849–2076 `tapped_for_mana` candidate filtering), plus Phase issue `#11910` (ensuring High Tide's bonus mana is visible to the auto-pay planner when funding a costed mana ability like Celestial Prism / filter artifacts).
  - **Forge:** `forge-gui/res/cardsfolder/h/high_tide.txt` (`SP$ Effect` with `Triggers$ IslandTrigger`, `Mode$ TapsForMana`, `ValidCard$ Island`, `Static$ True`, `Defined$ TriggeredActivator`) and `forge-game/src/main/java/forge/game/trigger/TriggerTapsForMana.java`.
  - **XMage:** `Mage.Sets/src/mage/cards/h/HighTide.java` (`HighTideTriggeredAbility extends DelayedTriggeredManaAbility`, `usesStack = false`, `permanent.hasSubtype(SubType.ISLAND, game)`, `FixedTarget(permanent.getControllerId())`).
- **Single owner:** Rules execution ALREADY owns any-player delayed triggered mana abilities cleanly via `Effect::CreateDelayedTrigger` + `TriggerCondition::TappedForMana` -> `TriggerCondition::mana_tap()` (`managym/state/src/ability.rs:1474`) -> `Game::mana_triggers` / `tap_bonuses` / `production_bonuses` / `resolve_mana_bonuses` (`managym/src/flow/mana.rs:9154–9370`), which already adds `{U}` to `producer` (the tapping player) and skips stack triggers (`managym/src/flow/triggers.rs:3299`).
  However, **consumer projection** currently conflates `Actor::You` ("whenever you tap") and `Actor::AnyPlayer` ("whenever a player taps"):
  - `managym/src/decision_view.rs`: `WaitingEvent::watching` collapses all `mana_tap()` into `WaitingEvent::TapForMana` (code 9, described as `"its controller to tap a matching permanent for mana"`).
  - `managym/src/agent/continuation.rs:816–830`: `delayed_trigger_frame` drops `who` (`let Some((_, predicate))`) and hardcodes `"Whenever you tap {permanent} for mana, {description}"`.
  - `manabot/semantic/text_observation.py:339`: `_DELAYED_EVENTS[9]` says `"its controller to tap a matching permanent for mana"`.
- **Managym choice:** Append `WaitingEvent::AnyPlayerTapForMana` -> code `11` (`MAX_DELAYED_EVENT_CODE = 11`, keeping code `9` for `Actor::You` / `Molten Tide` unchanged for 0.4.x backward compatibility and existing tests). Update `delayed_trigger_frame` in `continuation.rs` to inspect `who` (`Actor::You` -> `"Whenever you tap..."`, `Actor::Opponent` -> `"Whenever an opponent taps..."`, `Actor::AnyPlayer` -> `"Whenever a player taps..."`) and include `who` in `frame.program` when `who != Actor::You`. Append `"a player to tap a matching permanent for mana"` to `_DELAYED_EVENTS` in `manabot/semantic/text_observation.py` and update `managym/cards/tests/cards/observability.rs`.
- **Consumer projection:**
  - `PolicyInput`: `managym/src/policy_input/delayed.rs` already encodes the full `DelayedEvent` (`program(&printed)`), so `High Tide` and `Molten Tide` are already distinct in the graph `EffectNode`.
  - `Observation` / `text_observation` / `Academy`: `ContinuationFrame` code `11` + `"Whenever a player taps an Island land for mana, Add {U}."` accurately reflect `High Tide` while preserving `Molten Tide`'s code `9` and wording.
  - `known_decklist`: delayed trigger is public state; no hidden-info impact.
- **Rust & Python fixture scenarios:**
  1. Both caster AND opponent tapping an Island for mana after High Tide resolves give `{U}{U}` to the **tapping player** (not to High Tide's caster when the opponent taps).
  2. Non-basic lands with the `Island` subtype (e.g. dual/shockland like `Breeding Pool` / `Steam Vents` or land given subtype `Island`) trigger High Tide (ruling #1); non-Island lands producing `{U}` do not.
  3. An Island entering the battlefield **after** High Tide resolves still triggers High Tide (ruling #2).
  4. Multiple High Tides resolved in the same turn stack additively (`+2 {U}` per Island tap), expire at cleanup, and fund both direct spell casting and a costed mana ability (e.g. `Signet` / `Prismite` / `Basalt Monolith` untap — Phase `#11910` scenario) in both `Manual` and `Auto` payment modes.
  5. `text_observation` test verifies `"waits for a player to tap a matching permanent for mana"` and `"Whenever a player taps an Island land for mana, Add {U}."` without breaking `Molten Tide`.

---

## Slices

### `slice-1` — Variable player-counter X cost unification, source double-departure guard, and `Chthonian Nightmare`

- **Cards (from `.lf/scratch/batch.tsv`):** `slice-1` (1 card: `mh3.chthonian_nightmare`).
- **Engine & card changes:**
  - `managym/state/src/ability.rs`: add `from: ObjectSelector` (default `This`, `skip_serializing_if = "ObjectSelector::is_this"`) to `PaymentCost::RemoveCountersX`, update `reads()` to delegate `from.reads(read)`.
  - `managym/state/src/card.rs`: fold `RemoveCountersX` into `has_counted_cost_x()` and `with_announced_x(x)` (dropping at `x == 0`, converting to `RemoveCounters { from, kind: Some(kind), count: x }` at `x > 0`); update `remove_counters_x()` to return `Option<(&ObjectSelector, CounterKind)>` (used by `play.rs` `activation_x_bounds`).
  - `managym/src/flow/play.rs`: update `activation_x_bounds` to read player counter balance when `from.is_you()`, else source permanent counter balance.
  - `managym/src/flow/payment.rs` & `managym/src/flow/mana.rs`: **delete** the duplicate `if let Some(kind) = ability.remove_counters_x()` branches (in `payment.rs:3311` and `mana.rs:5626`) now handled uniformly by `with_announced_x` -> `RemoveCounters`; in `payment.rs` (`nonmana_parts_payable` and `cost_objects`/candidates), exclude `source` from chosen permanent-departure costs (`Sacrifice`, `ReturnToHand`) whenever the activation also owes a source departure (`CostComponent::Source(How::Sacrificed | How::Exiled | How::Returned)`).
  - `managym/src/agent/ability_description.rs` & `managym/src/agent/record_vocabulary.rs`: describe `RemoveCountersX` with `from.is_you()` cleanly and include `from` in vocabulary fixture.
  - `managym/cards/data/mh3.json`: author `mh3.chthonian_nightmare`.
  - `managym/cards/tests/cards/mh3.rs`: add directed tests covering all scenarios above + rulings.
- **Deleted symbols:** duplicate `RemoveCountersX` handling blocks in `managym/src/flow/payment.rs` (`activation_cost_components`) and `managym/src/flow/mana.rs` (`payment_model`).
- **Rulings plan (`mh3.chthonian_nightmare`, 11 rulings):**
  - Must have a target to activate (cannot activate solely to return to hand) -> `tested` (new witness in `cards::mh3`).
  - `{X}` in graveyard card's mana cost is 0 -> `tested` (new witness in `cards::mh3` with an `{X}`-cost creature in graveyard and X=0).
  - 5 general informational MH3 energy notes (`{E}` symbol, player counters, paper/dice tracking, counter rules, not mana / persists) -> `out-of-scope` (matching existing `mh3.amped_raptor` / `mh3.guide_of_souls` summaries & reasons in `oracle_rulings/mh3.jsonl`).
  - 4 general MH3 energy triggered-ability/fizzle rulings ("may pay" once, "When you do" reflexive trigger, illegal target prevents paying energy, illegal target gives no energy) -> `tested` (reuse existing verified `cards::mh3::guide_of_souls_payment_precedes_reflexive_target_and_angel_persists` and `cards::mh3::galvanic_discharge_gains_no_energy_when_its_target_is_gone` witnesses exactly as `mh3.amped_raptor` does).
- **Test roots & focused filters (under both `lockf`s + `CARGO_BUILD_JOBS=1` + `perl -e 'alarm 290; exec @ARGV' --`):**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test m -- chthonian_nightmare the_astonishing_ant_man`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test observability --test catalog`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib -- activation_x_offer_requires_enough_removable_counters player_counter_payment`

### `slice-2` — Any-player delayed mana trigger projection, `High Tide`, and `Utopia Sprawl`

- **Cards (from `.lf/scratch/batch.tsv`):** `slice-2` (2 cards: `fem.high_tide`, `dis.utopia_sprawl`).
- **Engine & card changes:**
  - `managym/src/decision_view.rs`: add `WaitingEvent::AnyPlayerTapForMana`; return `TapForMana` for `Actor::You` and `AnyPlayerTapForMana` for `Actor::AnyPlayer` (and `Actor::Opponent` -> `Condition`).
  - `managym/src/agent/continuation.rs`: bump `MAX_DELAYED_EVENT_CODE` from `10` to `11`, map `AnyPlayerTapForMana => 11`, update `delayed_trigger_frame` to format `"Whenever a player taps ..."` / `"Whenever an opponent taps ..."` / `"Whenever you tap ..."` and include `who` in `frame.program` when `who != Actor::You`.
  - `manabot/semantic/text_observation.py`: append `"a player to tap a matching permanent for mana"` to `_DELAYED_EVENTS`.
  - `managym/cards/tests/cards/observability.rs`: include code `11` (`AnyPlayerTapForMana`) in the delayed-event code witness.
  - `managym/cards/data/fem.json`: author `fem.high_tide` (`CreateDelayedTrigger` `TappedForMana` `Matching { predicate: Land + Island }` `EachMatch` `ThisTurn` `AddMana {U}`).
  - `managym/cards/data/dis.json`: author `dis.utopia_sprawl` (`Attach` `Land + Forest`, `AsEntersChoose(Color)`, `TriggeredManaAbility { enchanted: true, predicate: Forest, output: ChosenColor }`).
  - `managym/cards/tests/cards/fem.rs` & `managym/cards/tests/cards/dis.rs`: directed tests covering:
    - **High Tide** (Forge/XMage/Phase `#11910` + 2 rulings): caster & opponent tapping Islands both credit the tapping player; nonbasic Island (e.g. shockland/dual) triggers while non-Island `{U}` land does not (ruling #1); Island entering after High Tide resolves still triggers (ruling #2); two High Tides stack to `+2 {U}` and expire at cleanup; High Tide bonus funds a costed mana ability in both `Manual` and `Auto` modes.
    - **Utopia Sprawl** (Forge/XMage, 0 rulings): enters choosing a color via real chooser; enchanted Forest (basic and nonbasic Forest) adds extra mana of chosen color in `Manual` and `Auto` modes; unenchanted Forest is unaffected; enchanting an **opponent's** Forest gives the extra chosen-color mana to the Forest's controller (opponent), not Utopia Sprawl's controller; non-Forest land cannot be targeted; if enchanted Forest loses subtype `Forest`, SBA puts Utopia Sprawl into its owner's graveyard (CR 704.5m).
  - `tests/semantic/test_text_observation.py`: add High Tide delayed-trigger text check alongside Molten Tide.
- **Rulings plan:**
  - `fem.high_tide` (2 rulings): nonbasic Island subtype -> `tested` (`cards::fem`); Island entering after resolution -> `tested` (`cards::fem`).
  - `dis.utopia_sprawl` (0 rulings): add `dis.utopia_sprawl` to `oracle_rulings/dis.none.txt`.
- **Test roots & focused filters (under locks + alarm 290):**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test d_g -- high_tide utopia_sprawl`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test observability --test catalog`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib -- borrowed_delayed_predicates`

### `slice-3` — Composing payment/tutor cards (`Oswald Fiddlebender`, `Goblin Engineer`, `Survival of the Fittest`, `Basalt Monolith`, `Fyndhorn Elves`) + handoff checks

- **Cards (from `.lf/scratch/batch.tsv`):** `slice-3` (5 cards: `afr.oswald_fiddlebender`, `mh1.goblin_engineer`, `exo.survival_of_the_fittest`, `lea.basalt_monolith`, `ice.fyndhorn_elves`).
- **Card changes (all pure composition on existing primitives):**
  - `managym/cards/data/afr.json`: `afr.oswald_fiddlebender` (`{W}`, `{T}`, `Sacrifice(Artifact)`, `sorcery_timing: true`, `SelectCards` from `Library` `Artifact` `exact_mana_value: Add(Property(Paid(Sacrificed), ManaValue), 1)` -> `Battlefield` + `ShuffleLibrary`, `if_declined: [ShuffleLibrary]`). Note `another: false` so an animated artifact Oswald can legally sacrifice himself.
  - `managym/cards/data/mh1.json`: `mh1.goblin_engineer` (ETB `May` -> `SelectCards` from `Library` `Artifact` `max: 1` -> `Graveyard` + `ShuffleLibrary`, `if_declined: [ShuffleLibrary]`; activated `{R}`, `{T}`, `Sacrifice(Artifact)` -> `TargetClause` `Graveyard` `owned_by: You` `Artifact` `max_mana_value: 3` -> `Move` to `Battlefield`).
  - `managym/cards/data/exo.json`: `exo.survival_of_the_fittest` (`{G}`, `DiscardMatching(Creature)` -> `SelectCards` from `Library` `Creature` `max: 1` -> `Move` to `Hand` (revealed by default, matching `pls.eladamri_s_call`) + `ShuffleLibrary`, `if_declined: [ShuffleLibrary]`).
  - `managym/cards/data/lea.json`: `lea.basalt_monolith` (`statics: [Restriction(This, DoesntUntap)]`, `activated_abilities`: `{T}: Add {C}{C}{C}` and `{3}: Untap This`, matching `ulg.grim_monolith`).
  - `managym/cards/data/ice.json`: `ice.fyndhorn_elves` (`mana_abilities: [{mana: "{G}"}]`, matching `m14.elvish_mystic`).
- **Non-trivial Forge/XMage & ruling scenarios to test:**
  - `afr.rs` (**Oswald Fiddlebender**, 3 rulings): MV `n -> n+1` exact filter (rejects `n` and `n+2`); token (MV 0 -> 1), `{X}`-cost artifact (X=0 -> 1), animated artifact land (MV 0 -> 1), and artifact cast with alternative/additional cost still reads printed MV (rulings #1, #2); sacrificed copy of a 4-MV artifact reads copied MV 4 and searches for MV 5 (ruling #3, CR 707.2); fail-to-find shuffles; sorcery timing & summoning sickness enforced; insufficient `{W}` or no artifact prevents activation.
  - `mh1.rs` (**Goblin Engineer**, 2 rulings): ETB may search artifact -> graveyard + shuffle, or decline `May` without shuffling; target chosen before sacrifice cost — cannot activate with empty graveyard and cannot target the artifact being sacrificed (ruling #1); `{X}`-cost artifact in graveyard has MV 0 <= 3 and is a legal target (ruling #2); MV 4 artifact in graveyard is illegal; summoning sickness / insufficient `{R}` / no artifact prevents activation.
  - `exo.rs` (**Survival of the Fittest**, 1 ruling): requires both `{G}` and a creature card in hand (noncreature cannot pay); found creature is revealed to opponent (check opponent `Observation` / viewer knowledge sees the revealed card, while unfound library stays hidden); fail-to-find (decline selection while creatures remain in library) still shuffles (ruling #1); chained activation discarding the tutored creature works.
  - `lea.rs` (**Basalt Monolith**, 1 ruling): does not untap during controller's untap step; `{T}: Add {C}{C}{C}` works in `Manual` and `Auto` payment; `{3}: Untap` uses the stack, untaps as often as `{3}` is paid in a single turn (including self-funding cycle and net-positive mana loop with a mana multiplier / cost reducer, ruling #1); `{2}` is insufficient; untap activation is also legal while already untapped.
  - `ice.rs` (**Fyndhorn Elves**, 0 rulings): summoning sickness blocks `{T}` on entry turn; produces exactly `{G}` once ready in `Manual` and `Auto` payment.
- **Rulings plan:**
  - `afr.oswald_fiddlebender` (3 rulings) -> 3 `tested` rows in `oracle_rulings/afr.jsonl`.
  - `mh1.goblin_engineer` (2 rulings) -> 2 `tested` rows in `oracle_rulings/mh1.jsonl`.
  - `exo.survival_of_the_fittest` (1 ruling) -> 1 `tested` row in `oracle_rulings/exo.jsonl`.
  - `lea.basalt_monolith` (1 ruling) -> 1 `tested` row in `oracle_rulings/lea.jsonl`.
  - `ice.fyndhorn_elves` (0 rulings) -> add `ice.fyndhorn_elves` to `oracle_rulings/ice.none.txt`.
- **Test roots & focused filters (under locks + alarm 290):**
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test a_c -- afr::oswald_fiddlebender`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test m -- mh1::goblin_engineer mh3::chthonian_nightmare`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test d_g -- exo::survival_of_the_fittest fem::high_tide dis::utopia_sprawl`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test h_l -- lea::basalt_monolith ice::fyndhorn_elves`

### Final card-batch handoff checks (run on `slice-3` after all 8 cards are authored)

1. Format card JSON & Rust:
   - `MANAGYM_CARDS_FORMAT=write cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog` (under locks + alarm 290)
   - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
   - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features` (under locks)
2. Rebuild extension & refresh printings / Scryfall snapshot (under locks for extension build):
   - `uv run python scripts/build_managym_extension.py`
   - `uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
   - `uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
3. Rust handoff checks (each under locks + `CARGO_BUILD_JOBS=1` + `perl -e 'alarm 290; exec @ARGV' --`, combining same-binary filters):
   - `(cd managym && cargo test --test conformance_tests)`
   - `(cd managym && cargo test -p managym-cards --lib printings::)`
   - `(cd managym && cargo test -p managym-cards --test catalog --test observability)`
   - `(cd managym && cargo test --test rules_tests -- oracle_rulings mechanic_rulings cr_citations)`
   - `(cd managym && cargo test -p managym-engine --lib state_edit)`
4. Python handoff checks (from repo root, with rebuilt checkout extension):
   - `uv run --no-project python scripts/card_tests.py`
   - `uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
   - `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
   - `uv run --no-project python scripts/rulings_census.py --set afr --set dis --set exo --set fem --set ice --set lea --set mh1 --set mh3`
   - `uv run --no-sync python scripts/judge_qa_census.py check`
   - `uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field or molten_tide or high_tide" -q`
   - `uv run --extra dev pytest tests/model/test_input_readings.py -q`

---

## Stress shapes

Boards from this cohort that can grow copies, triggers, or choices (for `card-perf` benchmarking):

1. **Stacked `High Tide` + many Islands + mana-costed filter sources**
   - **Cards:** `High Tide` (multiple resolved in one turn), `Island` / `Breeding Pool` (nonbasic Islands), plus mana-costed filter artifacts (e.g. `Arcane Signet` / `Prismite`).
   - **Step:** Mana payment / legal-cast affordability planning (`mana_triggers`, `tap_bonuses`, `PaymentModel`) and inline mana production (`tapped_for_mana`, `production_bonuses`).
   - **Growth axis:** `N` resolved `High Tide` delayed triggers × `M` untapped Islands (checks that `tapped_for_mana` predicate dedup and `tap_bonuses` stay linear and don't blow up coupled payment search).
2. **`Basalt Monolith` + mana multiplier (`Nyxbloom Ancient`) / untap cycles**
   - **Cards:** `Basalt Monolith`, `Nyxbloom Ancient` (or multiple `Basalt Monolith`s).
   - **Step:** Priority action enumeration and mana payment (`activation_payable` for `{3}: Untap` + `{T}: Add {C}{C}{C}` float/pay offers).
   - **Growth axis:** Repeated tap/untap stack activations and growing mana pool size (verifies `{3}: Untap` stays off the mana-solver recursion and doesn't explode priority/payment branches).
3. **`Chthonian Nightmare` with large energy pool + diverse graveyard creature mana values**
   - **Cards:** `Chthonian Nightmare`, high player `{E}` counters, many creature cards in graveyard spanning distinct mana values `0..K`, multiple creatures on battlefield.
   - **Step:** Priority legal-action enumeration (`legal_activation_x_values` -> `activation_payable` + `activation_targets_available`) and `ChooseX` offer generation.
   - **Growth axis:** Energy balance `E` × graveyard size `G` (verifies `legal_activation_announcements` stays fast when `E` is large and only stops at `next()` for priority existence check).
4. **Multiple `Utopia Sprawl` Auras on dual/shock Forests**
   - **Cards:** Multiple `Utopia Sprawl` copies (distinct chosen colors) enchanting multi-color Forest lands (`Breeding Pool`, `Stomping Ground`, `Forest`).
   - **Step:** Mana payment solver (`fixed_tap_payment`, `production_alternatives`, coupled board search).
   - **Growth axis:** `A` Auras × `L` multi-output Forests (checks `production_alternatives` doesn't branch unnecessarily for deterministic `ChosenColor` bonuses).
5. **`Survival of the Fittest` / `Oswald Fiddlebender` repeated library searches**
   - **Cards:** `Survival of the Fittest` with large creature-heavy library; `Oswald Fiddlebender` with artifact-heavy library.
   - **Step:** Resolution `SelectCards` candidate enumeration + viewer knowledge/reveal projection (`known_decklist`, `Observation`).
   - **Growth axis:** Library size `L` × matching cards `M` (verifies search offers and opponent reveal updates stay linear without redundant deck scans).
