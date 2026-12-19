# Plan: Cube staples 14 — casting costs and payment (`5cbec2`)

Manifest: `.lf/scratch/batch.tsv` (7 assigned (Chthonian Nightmare moved out) Oracle IDs from `.lf/wave/coverage/targets/cube-staples.tsv`, none blocked, none present on `origin/main` or open sibling cube branches `82f38b`/`ee01b2` as of `4d1c2a028`).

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
- Before each push: run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` from repo root. Because `slice-2` touches a cross-crate Rust enum (`WaitingEvent`), run the CI Clippy command (`cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets`, no `--all-features`) under the locks before the first push.
- Before publishing: run `uv run --no-sync python scripts/judge_qa_census.py check` with the rebuilt extension and link directed tests if any Judge Q&A row enters scope (none currently match the 8 card names). Re-check `review.jsonl` only if a rules judgment changes; all 8 rows in `.lf/wave/coverage/review.jsonl` are already accurate.

---

## Shared mechanisms

### 1. (moved) Chthonian Nightmare / `RemoveCountersX { from }`

Transferred to code Work 8c718d. Unverified (never compiled) Nightmare-only edits are preserved at `~/Library/Application Support/Manabot/coverage-inputs/5cbec2-chthonian-nightmare-remove-counters-x.patch` (base `4d1c2a028`, sha256 in `.meta` beside it); coverage checkout reversed to clean. Do not author or publish Nightmare here.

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

### `slice-1` — moved to code Work 8c718d (Chthonian Nightmare). Skip; start at slice-2.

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
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test m -- mh1::goblin_engineer`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test d_g -- exo::survival_of_the_fittest fem::high_tide dis::utopia_sprawl`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test h_l -- lea::basalt_monolith ice::fyndhorn_elves`

### Final card-batch handoff checks (run on `slice-3` after all 8 cards are authored)

1. Format card JSON & Rust:
   - `MANAGYM_CARDS_FORMAT=write cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog` (under locks + alarm 290)
   - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
   - `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets` (under locks)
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

## Review targets

None — all Pass 2 review targets are met and verified at `2c5a9261b`:

- **Target 1 (`High Tide` opponent seat, Phase `#11910` & two-viewer observability):** Met (`fem.rs` `high_tide_adds_blue_when_an_opponent_taps_an_island`, `high_tide_funds_prophetic_prism_for_an_off_color_spell_under_auto_payment`, `high_tide_funds_prophetic_prism_for_an_off_color_spell_under_manual_payment`; `observability.rs` `a_waiting_high_tide_is_observed_by_both_viewers_until_cleanup`; `test_text_observation.py::test_waiting_any_player_mana_trigger_reaches_text`).
- **Target 2 (`Utopia Sprawl` opponent Forest & CR 704.5m SBA):** Met (`dis.rs` `utopia_sprawl_on_an_opponents_forest_adds_mana_for_that_player`, `utopia_sprawl_is_put_into_the_graveyard_when_its_land_stops_being_a_forest`).
- **Target 3 (`Survival of the Fittest` reveal privacy, `{G}` gate & chaining):** Met (`exo.rs` `survival_of_the_fittest_needs_green_reveals_its_find_and_chains`).
- **Target 4 (`Basalt Monolith` repeated untaps, untap while untapped & `Auto` payment):** Met (`lea.rs` `basalt_monolith_untaps_repeatedly_and_pays_automatically`).
- **Target 5 (Handoff checks & fresh extension):** Met at `2c5a9261b` (extension rebuilt at 03:31 post-merge `dd75ff4f0`; `cargo fmt --check`, 31 targeted `managym-cards` tests, 62 `catalog`, 4 `printings::`, 6 `rules_tests`, 6 `conformance_tests`, `coverage.py report --batch` 7/7 Ready, `rulings_census.py` 0 missing/stale, `judge_qa_census.py check` 0 missing/stale, `public_api.py check`, 94 infra/model pytest tests, and 21 text-observation tests all green).

## Deferred findings

- `afr.rs`: unused `let _ = put_onto_battlefield;` in `oswald_fiddlebender_activation_gates` (minor cleanup).
- `ice.fyndhorn_elves`: adding an explicit `Auto`-mode cast payment check is optional (standard 1-line mana dork matching `m14.elvish_mystic`).
- `fem.rs` / `exo.rs` / `lea.jsonl` (optional polish): `high_tide_funds_prophetic_prism_for_an_off_color_spell_under_auto_payment` checks `castable` (full execution is witnessed in the Manual twin); `survival_of_the_fittest_needs_green_reveals_its_find_and_chains` checks `CardRevealed` + hidden library without additionally asserting `view.opponent.known_hand` contains the revealed card; `lea.jsonl` ruling `afa27f50c040` points at `basalt_monolith_stays_tapped_through_untap_but_untaps_for_three` while the multi-cycle witness is `basalt_monolith_untaps_repeatedly_and_pays_automatically`.
- `WaitingEvent::watching`: `Actor::Opponent` delayed mana triggers map to `WaitingEvent::Condition` (code 8) and `delayed_trigger_frame` omits `who` from `frame.program`; no catalog card has an opponent-only delayed mana trigger yet, so defer until one exists.
- `plan.md` housekeeping: remove stale "8 cards" / `--set mh3` / Chthonian Nightmare references from `Final card-batch handoff checks` and `Stress shapes` when updating the plan.
- `scripts/card_tests.py`: requires `cargo-nextest` (not installed locally); defer to CI.

## Pass log
- slice-2 (High Tide, Utopia Sprawl): committed 0fff02bee.
- slice-3 (5 cards + search_select driver): e731d8f22; catalog/observability green after code-11 table fix.
- Next pass: clippy under locks; ext rebuild + python high_tide test; refresh printings/fixture; rulings rows (afr 3, mh1 2, exo 1, lea 1, fem 2; none-lists for dis.utopia_sprawl, ice.fyndhorn_elves) from Scryfall rulings file if findable; coverage.py report --batch; rulings_census; rust handoff checks (conformance, printings, rules_tests).
- pass 6: fixed Goblin Engineer graveyard test (target -> sacrifice -> resolve) and mh1 ruling summary. Remaining review targets: 1 (rulings witnesses/exo summary), 2 (ETB/cost gates), 3 High Tide, 4 Utopia Sprawl, 5 Oswald/Survival/Basalt, 6 re-run handoff.
- pass 7: targets 1+2 done (Oswald copy/token/X witnesses, Goblin Engineer X-graveyard + own-sacrifice + gates + ETB tests; 4 ledger rows closed; census 0 needs). NOTE: ledger summaries must be identical per ruling_hash across cards, so exo `f7b88c8075da` 'Forest' and the mh1 'Midnight Scavengers'' summaries are correct — leave them. Remaining: 3 High Tide, 4 Utopia Sprawl, 5 Survival/Basalt (Oswald+gates done), 6 handoff re-run.
- pass 8: target 3 partial (two stacked High Tides test), target 4 partial (Breeding Pool Auto funding). Remaining: High Tide opponent-seat/observability two-viewer, Sprawl opponent Forest + 704.5m SBA, target 5 Survival privacy/{G} + Basalt, target 6 handoff.
- pass 9: High Tide non-Island (Otawara) witness committed; fmt, rules_tests oracle_rulings/cr_citations, coverage report batch exit 0 verified. Remaining: Sprawl opponent Forest + 704.5m SBA, Survival privacy/{G}, Basalt, High Tide opponent-seat + two-viewer observability (needs seat-1 harness).
- pass 10: all review targets done; ext rebuilt; handoff checks green; Manual Prism case was a fixture bug, fixed and passing. Verified at b1a88e3f9.
- pass 3 review (card-review): no concept/engine changes since pass 2 (`b478a0994..2c5a9261b` is test-only); skipped rewriting `concept-review.page.html`; verified all 5 pass-2 review targets and full Rust + Python cross-consumer handoff checks at `2c5a9261b`. Decision: `advance`.
- Compress e5dc8de1e (test-only). Rechecked 24 focused a_c/d_g/m tests, 29 state_edit, 117 observability, 22 text label/field and waiting mana cases, coverage report 7/7 and census 0 missing or stale (4 needs outside batch on Fork and Badlands). Logs compress-0.log through compress-4.log. High Tide Prism Auto and Manual now share high_tide_funds_prophetic_prism_under_auto_and_manual_payment and both resolve Lightning Strike. Text cases share test_waiting_mana_trigger_reaches_text. No catalog or extension changes.

## Sync handoff from card-perf

At normal Graph sync before final QA/ship, preserve both Fyndhorn Elves and Zuran Orb in canonical order across printings/ice.tsv, cards/tests/cards/ice.rs, oracle_rulings/ice.none.txt and scryfall_cards/ice.jsonl (main 08baaed1c). Verify both definitions and the seven Oracle IDs on the combined tree. Keep this performance pair on its original base.

## Card-perf — optimize stacked High Tide

On mini-heart, merge base ef746e0c5 (archived managym and content) vs e5dc8de1e with example-only changes. Both locks, two Cargo jobs per card-perf, two Rayon threads. The first stress attempt reused a stale catalog. Rebuilt after refreshing input timestamps and verified High Tide in both head binaries and neither base binary. Release bench_steps and bench_search had no benchmark feature. Raw results under .lf/scratch/perf.

| Default matchup | Base retired instructions | Head retired instructions | Timed seconds base → head |
| --- | ---: | ---: | --- |
| bench_steps | 25,116,377,497 | 25,121,734,004 (+0.021%) | 2.749441 → 2.758046 |
| bench_search | 294,128,747,282 | 294,137,440,078 (+0.003%) | 35.456 → 35.997 |

All behavior fields matched including 119452 steps, digest 143573614047661880, search action counts, simulations, full score hashes and digests 315857608085864485 / 4742163620004439216 / 17561986124750677614. No evidence of a new per-board scan on unaffected games. Only the delayed watcher projection changed in engine code. Preserve event 11 and controller-only code 9. No representation tradeoff indicated. Leave paired Linux timing to Engine Budget.

Ran release bench_states with benchmark feature, --layers actions,step,observe --sizes 4,8,16. The five recipes below produced 81 rows twice with digest b37b3544f2892a78107fb73f4bd7475aa36f415096d055344447eba3d1c4ed51. Median microseconds by size, excluding setup. Nightmare moved to 8c718d and is absent from the seven-card scope.

| State | Main step | Secondary |
| --- | --- | --- |
| tide-filter | cast 163/326/1039 | manual choice 27/38/72, actions 7/8/15 |
| sprawl-forests | cast 89/105/147 | payment activation 23/28/41 |
| basalt-untap | untap activation 14/13/13 | float 8/8/8 after N cycles with 6N mana |
| survival-search | resolve 23/23/26 | search observation 15/16/18, choice 17/15/16 |
| oswald-search | resolve 22/23/26 | search observation 15/17/17, choice 15/14/14 |

For engine-measure run `cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- tide-filter tide-filter-single --sizes 4,8,16,32 --layers actions,step,observe` under the host locks. Priority step:cast for Gray Ogre through Prophetic Prism took 162/326/1029/4757 µs with N Tides vs 147/270/692/2397 with one. Payment calls 187/359/847/2399 vs 196/368/856/2408, zero coupled forks. The extra cost increases sharply even with nine fewer calls at every size. Isolate this delta, especially repeated matching and copying of identical fixed bonuses per source in flow/mana.rs tap_bonuses and fixed_tap_payment. Verify attribution before editing. Preserve individual delayed triggers, timing, provenance, actual tap production, manual offers and viewer frames. General residual filter planning also grows with just one Tide. Filed separately under engine as bd5bf4 for engine-performance (local, pending Linear sync). No second Run.

cargo fmt --manifest-path managym/Cargo.toml --all -- --check and git diff --check passed.
