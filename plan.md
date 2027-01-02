# Task 5cab2c — MTGO Modern 4 (22 cards)

## Review targets

None — all 4 targets from `card-review` pass 1 are **met** at `e319dbecf` (`card-review` pass 2 verdict: `advance`):

1. **Met (`092688daf`):** `ObjectSelector::TappedThisWay` appended at end of `enum ObjectSelector` (`managym/state/src/ability.rs`); recording gated on `reads_tapped_this_way(frame)` (`managym/src/flow/decision.rs`, `resolution.rs`); `CanonicalFrame.tapped` hashed with `skip_serializing_if = "Vec::is_empty"` and `exact` (`state/hash/frame.rs`); projected via `field::TAPPED` (`agent/effect_execution.rs`) and `AnswerLabel::Tapped` (`policy_input/execution.rs`); rebound in `selection_sampling.rs`; verified by `execution_field_values_match_the_catalog` and `suppression_ray_tapped_this_way_reaches_every_projection_and_the_digest`.
2. **Met (`3bb1cf70b`):** `mh3.disciple_of_freyalise` changed from `Remember(Moved)` to `Remember(Departed)` (`mh3.json`); directed witnesses `disciple_of_freyalise_uses_last_known_power_of_pumped_and_token_creatures` and `disciple_of_freyalise_declined_sacrifice_does_nothing` added (`mh3.rs`); ruling `8b84b43cef26` relinked (`mh3.jsonl`).
3. **Met (`3bb1cf70b`):** `PlayScope::OutsideGame` sets `accesses_outside_game` (`compiler/deps.rs`) and is enforced in `outside_game_access_matches_the_catalog_programs` (`content_pack.rs`); verified by `input_wish_projects_the_sideboard_to_its_owner_only` (both `card_frames`, closed decklist, owner-only sideboard) and `two_wishes_grant_two_independent_outside_game_plays_that_expire` (two plays, expiry, cold restore, zero opponent leak).
4. **Met (`1aebcfe3e`, `e319dbecf`):** Tightened witnesses added and linked for `mom.wrenns_resolve`, `gtc.skullcrack` (life-gain replacement + damage-prevention override), `Orderly Plaza` / `Inundated Archive` real-cost mana payment, `zen.goblin_guide` top-card visibility, `nph.surgical_extraction` (hand reveal, departure fizzle, split-card matching), and `mh2.foundation_breaker` (evoke trigger ordering + optional decline; ruling `12049a8e23ba` keeps the ledger's shared summary string across all 6 MH2 evoke cards per validator invariant).

**Verified handoff checks at `e319dbecf` (Pass 9 + `card-review` pass 2):**
- Rust (under locks, `CARGO_BUILD_JOBS=1`): `cargo fmt --all -- --check` (clean), `cargo clippy --workspace --all-targets` (0 errors), `conformance_tests` (6/6), `managym-cards --lib printings::` (4/4), `managym-cards --test catalog`, `managym-cards --test observability`, `rules_tests` (`oracle_rulings`, `mechanic_rulings`, `cr_citations`), `managym-engine --lib state_edit` (29/29), targeted `managym-engine --lib` (`execution_field_values_match_the_catalog`, `outside_game_access_matches_the_catalog_programs`, `suppression_ray_tapped_this_way_reaches_every_projection_and_the_digest`, `input_wish_projects_the_sideboard_to_its_owner_only` — 4/4).
- Python / censuses (rebuilt extension): `scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv` (22/22 ready, 0 problems), `scripts/rulings_census.py` (0 missing, 0 stale; 19929 tested / 1 ignored / 353 needs / 1090 out-of-scope), `scripts/judge_qa_census.py check` (0 missing, 0 stale), `scripts/public_api.py check` (clean), `pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py tests/model/test_input_readings.py tests/model/test_pinned_pilot.py -q` (95 passed), `pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q` (20 passed).

## Deferred findings

Below-bar items recorded for `ship-review` (do not block this batch):

- **`choose_value_scope` result inheritance (`managym/src/flow/decision.rs:975`):** Currently copies only `results.tapped` into the child scope (and allocates `child.results_mut()` even when `results.tapped` is empty if `self.results.is_some()`), while `select_scope` copies `moved`/`moved_from`/`counters_put_on`. No current card reads another `FrameResults` field inside `ChooseValue`; unify result inheritance across child scopes when a second caller needs it (~20 lines).
- **`search_and_exile_named` `LibrarySearched` event (`managym/src/flow/resolution.rs:3279`):** Emits `GameEvent::LibrarySearched` only when `player == owner` (pre-existing behavior shared with `woe.the_end`). Changing it affects opponent-search triggers and differential conformance seat tracking; track separately rather than shifting `The End` silently here.
- **`ltr.boromir_warden_of_the_tower` Ring `needs` slugs (`7c71249348f8`, `cc0fe07a7b55`):** Matches existing catalog convention (`ltr.samwise_the_stouthearted`); separate mechanic follow-up.
- **Shared MH2 evoke ruling summary (`12049a8e23ba`):** Shared across Fury, Grief, Endurance, Solitude, Subtlety, and Foundation Breaker; validator requires one identical summary per hash (cosmetic multi-card wording polish if desired later).

Modern 95% MTGO-winning full-75 batch 4 of 5. Reconciled against `main` (`7abfaf37455f4fe933f12860ba15f53ea74c52c0`): **0 of 22** assigned Oracle IDs are currently in `managym/cards/data/` or `managym/cards/src/printings/`. None appear in `.lf/wave/coverage/review.jsonl`. All 22 are unblocked and require **zero cross-engine refactors**: **20 cards** compose purely over existing primitives (plus 1 new printed token `token.bird_2_2_u_flying`), **1 card** (`Suppression Ray // Orderly Plaza`) needs one local `ObjectSelector::TappedThisWay` primitive, and **1 card** (`Surgical Extraction`) needs a 3-line `PlayerSelector::TargetOwner` fix for off-battlefield card targets.

## Host, Build Lock, and Validation Constraints

Carry these rules on every implementation, review, QA, and handoff pass:

- **Host & cache:** `mini-heart`, `uv run` for all Python, `sccache`, local Scryfall snapshot `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"` (quote the path when passing to `scripts/cards/refresh_printings.py` / `scripts/refresh_card_fixture.py`; fetch live only if a required printing or ruling is missing).
- **Shared native build locks (exact order, never reversed):** prefix every native build, measurement, test, and extension rebuild with:
  ```bash
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1
  ```
  Acquire only those two lock paths in that exact order, and release both locks between commands.
- **Bounded macOS test execution (< 5 min):** `mini-heart` lacks GNU `timeout`; place `perl -e 'alarm 290; exec @ARGV' --` after the two `lockf` commands and `env CARGO_BUILD_JOBS=1`, immediately before the test command. Pre-build targeted binaries with `cargo test --no-run` under the same locks when compilation may take substantial time. Combine focused filters that share a test binary in one bounded invocation and record matched check counts.
- **Formatting & cross-crate Clippy:** run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` after the last Rust edit before each push. Because `slice-3` adds an `ObjectSelector` variant used outside `managym-state`, compile all targets via `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets` under the locks before pushing.
- **Extension & censuses:** rebuild this checkout's extension (`uv run python scripts/build_managym_extension.py` under the locks) before running `scripts/cards/refresh_printings.py`, `scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`, `scripts/rulings_census.py`, and `scripts/judge_qa_census.py check`.
- **Compatibility & scope:** preserve `0.4.x` compatibility, both `card_frames` settings of the single graph `PolicyInput`, exact legal offers and order, viewer privacy/hidden information, sampled worlds, forks, replay, and unaffected digests. No additional Tasks or workspaces.

## Assigned Cards (22)

| # | Slice | Key | Name | Oracle ID | First Printing (`scryfall_id`) | Test Root | Rulings |
|---:|---|---|---|---|---|---|---:|
| 1 | `slice-1` | `nph.whipflare` | Whipflare | `a6b599db-8d45-4a11-9765-ae7eb235b4b2` | `nph` #102 (`5a7e6c10-d066-4967-932f-5b6c8d74568b`) | `n_r` | 0 |
| 2 | `slice-1` | `m10.silence` | Silence | `8aed54cb-d1bb-45ad-adbe-38e55d84ff31` | `m10` #31 (`1559d660-8a9d-422b-95d3-710a046583dd`) | `m` | 3 |
| 3 | `slice-1` | `gtc.skullcrack` | Skullcrack | `a6fc0b0c-9ba2-47f2-ab92-26fd20d0f86d` | `gtc` #106 (`8068a146-f6fe-46f3-a42e-822fbc3502e6`) | `d_g` | 4 |
| 4 | `slice-1` | `mom.surge_of_salvation` | Surge of Salvation | `b9a62c6b-5848-44b1-932b-8d5de2560976` | `mom` #41 (`41d25ee5-0348-4206-bb6a-ccb0a599ac87`) | `m` | 1 |
| 5 | `slice-1` | `ths.swan_song` | Swan Song | `8ddfc283-c9b4-41a5-af88-cf0068e986cc` | `ths` #65 (`efd26041-059b-4a1e-9ce8-c3cfd69a3721`) | `s_z` | 1 |
| 6 | `slice-1` | `mom.wrenns_resolve` | Wrenn's Resolve | `a7d8c99c-cd44-4bad-82e6-7c7cff9bd89f` | `mom` #173 (`9a47999c-12d5-4e1a-a9c1-40a1757007f1`) | `m` | 2 |
| 7 | `slice-1` | `arb.violent_outburst` | Violent Outburst | `c0f69063-9079-4e7a-98dc-c29da8171d33` | `arb` #63 (`1b58856a-f88e-4625-8636-62b5c717b956`) | `a_c` | 9 |
| 8 | `slice-1` | `wwk.searing_blaze` | Searing Blaze | `74b08a70-b0bb-4340-98a0-b1d5b7c9d2cc` | `wwk` #90 (`301f13dd-39b8-4a93-9c05-3dc4fa1f1c75`) | `s_z` | 7 |
| 9 | `slice-1` | `zen.goblin_guide` | Goblin Guide | `51d9564b-44fc-4de1-9119-09d7b4089378` | `zen` #126 (`b2e2a777-0705-4a37-937d-c6e020ebc0f0`) | `s_z` | 2 |
| 10 | `slice-1` | `mh2.foundation_breaker` | Foundation Breaker | `8b7a3613-f1bd-4262-9b11-b631167c2c2d` | `mh2` #160 (`4f08381e-34f5-4d08-b737-8c37964719e0`) | `m` | 2 |
| 11 | `slice-2` | `mh3.razorgrass_ambush` | Razorgrass Ambush // Razorgrass Field | `5da954fa-9001-4557-825c-1462035d21ed` | `mh3` #238 (`57065dca-f90e-4184-bbc4-95d726a4160b`) | `m` | 6 |
| 12 | `slice-2` | `mh3.boggart_trawler` | Boggart Trawler // Boggart Bog | `727f3201-1cfc-4ab2-9dfe-be4f7251f42f` | `mh3` #243 (`d0d484a6-5610-4f1d-95ec-eda273c255e4`) | `m` | 6 |
| 13 | `slice-2` | `mh3.disciple_of_freyalise` | Disciple of Freyalise // Garden of Freyalise | `2699005b-a471-429f-a9d8-fbf2077ee2fd` | `mh3` #250 (`a8e9ea5a-5e10-4b77-baef-0352ff035483`) | `m` | 7 |
| 14 | `slice-2` | `mh3.waterlogged_teachings` | Waterlogged Teachings // Inundated Archive | `e6ad1be9-f13d-4590-b3db-e2d0fff46f03` | `mh3` #261 (`060f9675-4921-4cbb-bae2-54c85c679fd4`) | `m` | 6 |
| 15 | `slice-2` | `znr.sea_gate_restoration` | Sea Gate Restoration // Sea Gate, Reborn | `4a8d41fe-e04d-484b-a7d1-19be311e6ca7` | `znr` #333 (`a910d400-8053-4c90-82e7-bf3e22e81633`) | `s_z` | 10 |
| 16 | `slice-2` | `isd.past_in_flames` | Past in Flames | `37a18736-5fe2-4897-809b-013497bdd890` | `isd` #155 (`23af6033-4930-48e4-821d-14cbbe1754b4`) | `h_l` | 12 |
| 17 | `slice-2` | `afr.wish` | Wish | `2ccbf0ee-c856-4f67-8579-811fe8571a2e` | `afr` #166 (`3ed021d2-e2bc-44b3-8934-4bd02e0a42ec`) | `a_c` | 3 |
| 18 | `slice-2` | `ltr.boromir_warden_of_the_tower` | Boromir, Warden of the Tower | `d72b57e5-1c6e-4f02-968f-7e2dd24f0d3c` | `ltr` #302 (`e186ef93-f369-4b4d-a683-36f338b6ce3f`) | `h_l` | 9 |
| 19 | `slice-2` | `mh3.devourer_of_destiny` | Devourer of Destiny | `89215e6d-ebe7-4eb0-9999-11ee2e6eb1d2` | `mh3` #2 (`560debcd-feb4-4534-991e-a7aa1cca2409`) | `m` | 3 |
| 20 | `slice-2` | `mom.halo_forager` | Halo Forager | `210d1077-6e60-4f06-a8a4-10b842979ac5` | `mom` #227 (`edb5f0cc-c826-4e7b-882c-63f6e51fa932`) | `m` | 4 |
| 21 | `slice-3` | `mh3.suppression_ray` | Suppression Ray // Orderly Plaza | `b592568b-11b0-4081-90a7-30cfb9c1ba80` | `mh3` #260 (`0cccd328-457a-48ab-97fb-4bc319db2e60`) | `m` | 16 |
| 22 | `slice-4` | `nph.surgical_extraction` | Surgical Extraction | `3bfa088c-9a47-4123-aee5-4de44e355bef` | `nph` #74 (`dca7e072-edb5-4f7e-bdec-a3a393053c80`) | `n_r` | 6 |

- **New printed token (`slice-1`):** `token.bird_2_2_u_flying` (`tths` #4, `scryfall_id`: `ca72703f-d45b-4c80-98a8-55fad1fcf431`, 2/2 blue Bird creature token with flying, for `ths.swan_song`).
- **First-printing note for `nph.surgical_extraction`:** Scryfall's earliest release date is Buy-a-Box promo `pnph` #74★ (2011-05-12); use the main expansion printing `nph` #74 (`dca7e072-edb5-4f7e-bdec-a3a393053c80`, 2011-05-13) in `managym/cards/data/nph.json`.
- **All 14 set files, test files, Cargo test roots, and `oracle_rulings/` shards already exist.** No new Cargo test targets or set registrations are needed.

## Shared mechanisms

### 1. Permanents tapped by a resolving instruction (`ObjectSelector::TappedThisWay`)

- **CR rule & noun:** CR 701.26a ("To tap a permanent, turn it sideways from an upright position. Only untapped permanents can be tapped.") + CR 608.2c ("creatures tapped this way" refers only to permanents whose status actually changed from untapped to tapped during the preceding `Tap` instruction; already-tapped permanents are excluded).
- **External engine comparison:**
  - **Phase:** `crates/engine/src/game/effects/tap_untap.rs` (`resolve_all`, `process_one_tap`) checks `object_cant_tap` and routes through `replacement::replace_event` + `resolve_and_apply_object_edit(..., ResolvedObjectStatus::Tapped, true)`, which returns whether the tap actually happened, and uses `tracked_object_sets` (`crates/engine/src/game/effects/choose_objects_into_tracked_set.rs`) for chained object sets; no dedicated "tapped this way" selector yet (no `Suppression Ray` test precedent).
  - **Forge:** `forge-gui/res/cardsfolder/s/suppression_ray_orderly_plaza.txt` sets `RememberTapped$ True` on `SP$ TapAll` (`forge-game/src/main/java/forge/game/ability/effects/TapAllEffect.java`), then filters `Choices$ Creature.IsRemembered`. **Divergence trap in Forge:** `TapAllEffect.java:49-55` calls `card.addRemembered(c)` *before* `c.tap(sa, tapper)` returns `true`, which erroneously includes already-tapped creatures! Do not copy Forge's ordering.
  - **XMage:** `Mage.Sets/src/mage/cards/s/SuppressionRay.java` (`SuppressionRayTargetEffect`) explicitly checks `if (!creature.isTapped()) { creature.tap(source, game); if (creature.isTapped()) { tappedThisWay.add(new MageObjectReference(creature, game)); } }`, then prompts `controller.getAmount(0, maxEnergy, ...)`, pays `{E}`, and selects `0..=numberToPay` from `tappedThisWay`. Tested in `Mage.Tests/src/test/java/org/mage/test/cards/single/mh3/SuppressionRayTest.java` (`test_Simple`: pays 3 `{E}` out of 6, taps 4 opponent creatures, chooses 2 of 4 tapped creatures for stun counters, skips remaining picks, leaves own creature untapped and un-stunned).
- **Single owner & managym choice:**
  - `FrameResults.tapped: Vec<ObjectId>` in `managym/src/flow/decision.rs` (cold `Option<Box<FrameResults>>` on `Frame`, matching `damaged: Vec<ObjectId>` for `DamagedThisWay` and `counters_put_on: Vec<ObjectId>` for `CountersPutThisWay`, so zero hot-state size growth when unused and exact fork/clone semantics).
  - `ObjectSelector::TappedThisWay` appended to `managym/state/src/ability.rs` (preserving existing enum variant discriminants and `0.4.x` catalog/token stability; `Needs::FRAME`, `ContextMask::NONE`).
  - In `managym/src/flow/resolution.rs` (`Effect::Tap { what }`): collect into `let mut tapped = Vec::new()`, push `self.live_permanent(id).object` only when `self.tap_in_batch(id, false, Some(by))` returns `true` (so already-tapped permanents are never recorded), and assign `frame.results_mut().tapped = tapped;` (clearing stale results on a new `Tap` instruction even if 0 permanents became tapped).
  - Resolve `ObjectSelector::TappedThisWay` in `managym/src/flow/resolution.rs` alongside `DamagedThisWay` and `CountersPutThisWay` (filtering to live permanents still on battlefield).
- **Consumer projection:**
  - `managym/src/agent/ability_description.rs`: describe `ObjectSelector::TappedThisWay` (`"the permanents tapped this way"` / `"creatures tapped this way"` in selection prompts) so LLM `text_observation` and `Observation` continuous/ability descriptions render cleanly.
  - `managym/cards/tests/cards/observability.rs`: register `ObjectSelector::TappedThisWay` in the exhaustive `every_effect_variant_reaches_the_learning_tokens` witness (both `card_frames` layouts consume the shared definition token table, so no schema/column change is needed).
  - `Academy`: renders `SelectObjects` over `TappedThisWay` through the existing `LookAndSelect` / `Action::SelectCard` + `Action::Decline` path; `PlayerCountersToPay(Energy)` already projects through `Decision::ChooseEntryValue`.
- **Rust test scenarios to reproduce:**
  1. XMage `SuppressionRayTest::test_Simple`: player has 6 `{E}`, opponent controls 4 untapped creatures, caster controls 1 creature; pay 3 `{E}`, choose 2 of the 4 tapped creatures for stun counters (skip 3rd), verify 3 `{E}` remain, 2 creatures have 1 stun counter each, own creature stays untapped.
  2. CR 701.26a / Suppression Ray 2024-06-07 ruling (reproduces the Forge bug!): opponent controls 2 already-tapped creatures and 1 untapped creature; pay 2 `{E}`; verify ONLY the 1 previously-untapped creature is offered in `SelectCards` (cannot put stun counters on already-tapped creatures), and paying more `{E}` than creatures tapped is still legal.
  3. Zero `{E}` or choosing to pay 0 `{E}`: taps all target player's creatures, skips stun selection cleanly (no empty/redundant offer).
  4. Target player has hexproof / illegal target at resolution: spell fizzles, no creatures tapped, cannot pay `{E}` (2024-06-07 ruling).
  5. Stun counter prevents untap on target player's next untap step and removes 1 stun counter instead (CR 122.1d).
  6. Back face `Orderly Plaza`: enters tapped, produces `{W}` or `{U}` via single `ChooseOne` mana ability (verified by paying real `{W}` and `{U}` costs).

### 2. Target owner resolution for off-battlefield card targets (`PlayerSelector::TargetOwner`)

- **CR rule & noun:** CR 108.3 ("The owner of a card in the game is the player who started the game with it in their deck.") + CR 608.2b/h (reading the owner of a targeted card in a graveyard or exile).
- **External engine comparison:**
  - **Phase:** `crates/engine/src/game/targeting.rs` resolves owner directly from `GameObject::owner` regardless of zone.
  - **Forge:** `forge-gui/res/cardsfolder/s/surgical_extraction.txt` targets a graveyard card and resolves `TargetedController` (note: Forge uses owner/controller interchange for graveyard cards; `SurgicalExtraction` splits into three chained `ChangeZoneAll` subabilities for graveyard/hand/library).
  - **XMage:** `Mage.Sets/src/mage/cards/s/SurgicalExtraction.java` reads `card.getOwnerId()` directly from the targeted graveyard `Card` and delegates to `SearchTargetGraveyardHandLibraryForCardNameAndExileEffect(true, ...)` (`anyNumber = true`).
- **Single owner & managym choice:**
  - `PlayerSelector::TargetOwner` in `managym/src/flow/resolution.rs:3538-3551` currently matches only `Target::Permanent(id)` and `Target::StackSpell(object)`, silently returning `None` for `Target::GraveyardCard(object)` and `Target::ExiledCard(object)`.
  - Extend `PlayerSelector::TargetOwner` to delegate `Target::GraveyardCard(object) | Target::ExiledCard(object)` to the existing single authority `self.object_owner(object)` (line 3604, which already handles live objects, LKI, and provenance). No new enum variants, no serialization or digest changes.
  - Composes directly with existing `Effect::SearchAndExileNamed { player: TargetOwner, named: Target, any_number: true, draw_for_hand_exiled: false }` (already used by `woe.the_end`).
- **Consumer projection:** Unchanged — `PlayerSelector::TargetOwner` and `Effect::SearchAndExileNamed` already project across `Observation`, `PolicyInput` (both `card_frames`), `text_observation`, and `Academy` (including private hand reveal to searcher and library shuffle).
- **Rust test scenarios to reproduce:**
  1. Target nonbasic card in opponent's graveyard; pay 2 life for `{B/P}` (or `{B}`); exile matching copies across graveyard, hand, and library; verify opponent's hand is revealed to caster (and NOT leaked to other viewers), library is shuffled, opponent does NOT draw cards (`draw_for_hand_exiled: false`), and basic lands in graveyard are untargetable (while nonbasic lands like `Orderly Plaza` ARE legal targets).
  2. "Any number of cards" (2011-06-01 ruling): choose to exile 0 cards (leaving even the targeted card in graveyard), or exile only hand/library copies while leaving graveyard copy.
  3. Phyrexian mana `{B/P}` rulings: spell is black even when paid with 2 life, mana value is 1, cannot pay 2 life at 1 life or less (can still pay `{B}`), life-vs-mana payment choice occurs at announcement.
  4. Target card in your own graveyard: searches your own graveyard/hand/library and emits `LibrarySearched` for you (while searching opponent's library does not mark opponent as searching).
  5. Target leaves graveyard in response (e.g. `Boggart Trawler` exiles graveyard): Surgical Extraction fizzles — no hand reveal, no search, no shuffle.
  6. Split card / MDFC targeted in graveyard (`Wear // Tear`, `Razorgrass Ambush`): matches other copies by name cleanly.

### 3. Outside-the-game temporary play permission (`Wish` — existing shared mechanism verified)

- **CR rule & noun:** CR 400.11 / 400.11a (outside the game = sideboard in constructed) + CR 601.3 / 305.1 (permission to play a card this turn, following normal timing and costs) + CR 724.4 (a player controlled by another player cannot choose cards outside the game).
- **External engine comparison:**
  - **Phase:** `crates/engine/src/game/wish_scope.rs` isolates modern CR 400.11a sideboard-only reach from pre-M10 custom formats.
  - **Forge:** `forge-gui/res/cardsfolder/w/wish.txt` creates a turn-duration continuous `Effect` granting `MayPlay$ True | MayPlayLimit$ 1 | AffectedZone$ Sideboard`.
  - **XMage:** `Mage.Sets/src/mage/cards/w/Wish.java` adds `WishPlayFromSideboardEffect` (`Duration.EndOfTurn`) gated per resolving spell via `WishWatcher` keyed on `MageObjectReference(sourceObject)` so two Wishes grant two independent plays.
- **Single owner & managym choice:** Already owned cleanly by `ApplyContinuous { affected: Players(You), modification: GrantStatic(StaticAbility::PlayPermission { from: OutsideGame, who: You, limit: OnceEachTurn, terms: { play_lands: true } }), duration: EndOfTurn }`, combining `usg.yawgmoths_will`'s `granted_play_statics` (`managym/src/flow/statics.rs:1096-1103, 1268-1277`) with `trk.the_holodeck`'s `PlayScope::OutsideGame` + `PlayLimit::OnceEachTurn` (`managym/src/flow/play.rs:906-910, 1018, 1450-1457, 1918`, `action.rs:2070-2086`). Zero engine changes required.
- **Consumer projection & privacy:** `Observation` and `PolicyInput` (both `card_frames`) project the continuous effect on `Affected::Player(You)` publicly without revealing any sideboard card identities (`obs.agent_sideboard` and `PolicyInput::sideboard` remain strictly owner-only until a card enters the game). Note: `OnceEachTurn` spent-state projection (`spent_types` with `kind: None`) is shared with `trk.the_holodeck` and remains unchanged for `0.4.x` compatibility; verify in `afr.rs` that Wish's offers disappear once spent, two Wishes give two independent plays, lands consume the normal land play, opponent view leaks zero sideboard cards before play, and cold restore/fork keep unplayed sideboard cards outside the game.

---

## Slices

### `slice-1` — Composing Instants, Sorceries, Creatures, and Bird Token (10 cards + 1 token)

**Cards & files:**
- `managym/cards/data/tokens.json`: add `token.bird_2_2_u_flying` (`tths` #4, `ca72703f-d45b-4c80-98a8-55fad1fcf431`, 2/2 blue Bird with flying).
- `managym/cards/data/nph.json`: `nph.whipflare` — `DealDamage(2, Each { zones: [Battlefield], card_type: Creature, none_of: [{ card_type: Artifact }] })`.
- `managym/cards/data/m10.json`: `m10.silence` — `ApplyContinuous { affected: Players(EachOpponent), modification: CantCast({}), duration: EndOfTurn }`.
- `managym/cards/data/gtc.json`: `gtc.skullcrack` — wrap in `TargetClause { spec: { players: AnyPlayer, zones: [Battlefield], card_type: Planeswalker }, min: 1, max: 1 }` so all three effects fizzle if the single target becomes illegal (2024-01-12 ruling): `ApplyContinuous(Players(EachPlayer), CantGainLife, EndOfTurn)`, `ApplyContinuous(Players(You), DamageCantBePrevented(Any), EndOfTurn)`, `DealDamage(3, Target)`.
- `managym/cards/data/mom.json`:
  - `mom.surge_of_salvation` — `ApplyContinuous(Players(You), Hexproof, EndOfTurn)`, `ApplyContinuous(Each { zones: [Battlefield], whose: { controlled_by: You } }, AddKeywords([hexproof]), EndOfTurn)`, `ApplyContinuous(Players(You), Replacement(ModifyDamage { source: Matching { whose: Any, predicate: any_of([color: Black, color: Red]) }, recipient: Matching { whose: { controlled_by: You }, permanents: Creature }, transform: PreventAll }), EndOfTurn)`.
  - `mom.wrenns_resolve` — exact pattern of `vow.reckless_impulse`: `Move(LibraryTop(2), Exile)` + `GrantPlay(Moved, ThroughYourNextTurn, { play_lands: true })`.
- `managym/cards/data/ths.json`: `ths.swan_song` — `TargetClause { spec: { zones: [Stack], card_types_any: [Enchantment, Instant, Sorcery] }, min: 1, max: 1 }` -> `Counter(Target)` + `CreateToken { token: "token.bird_2_2_u_flying", count: 1, controller: TargetController }`.
- `managym/cards/data/arb.json`: `arb.violent_outburst` — `Triggered(YouCastThis -> MayCast(Cascade, WithoutPayingManaCost))` + `spell_effects: [ApplyContinuous(Each { zones: [Battlefield], whose: { controlled_by: You }, card_type: Creature }, ModifyPt(+1/+0), EndOfTurn)]`.
- `managym/cards/data/wwk.json`: `wwk.searing_blaze` — two top-level `TargetClause`s (like `dka.huntmaster_of_the_fells` back face): clause 0 = `Target(players: AnyPlayer, zones: [Battlefield], card_type: Planeswalker)` (`min: 1, max: 1`), clause 1 = `Target(zones: [Battlefield], card_type: Creature, relation: SameControllerAs(0))` (`min: 1, max: 1`), followed by `If { condition: Compare(PermanentsEnteredThisTurn { predicate: Land }, Ge, 1), then: [DealDamage(3, AllTargets)], otherwise: [DealDamage(1, AllTargets)] }`.
- `managym/cards/data/zen.json`: `zen.goblin_guide` — 2/2 Haste; `Attacks(This)` -> `ForPlayer(EachOpponent, [RevealLibraryTop, If(CardsThisWayMatch(Land), [Move(CardsThisWay, Hand)])])` (with 2-player CR 506.2 note matching `vow.distracting_geist`).
- `managym/cards/data/mh2.json`: `mh2.foundation_breaker` — 2/2; `alternative_costs: [Evoke("{1}{G}")]`, `TriggeredAbility::evoke()`, ETB `TargetClause { spec: { zones: [Battlefield], card_types_any: [Artifact, Enchantment] }, min: 1, max: 1, effects: [May([Destroy(Target)])] }`.

**Non-trivial XMage/Forge/CR scenarios & ruling witnesses (`slice-1`):**
- `nph.rs` (`Whipflare`): XMage `WhipflareTest::testDealDamage` — damages both players' nonartifact creatures for 2, leaves artifact creatures undamaged (including animated artifact creatures).
- `m10.rs` (`Silence`): XMage `SilenceTest::testSilence` — blocks opponent's spells after resolution; does NOT stop spells already on stack or cast in response before resolution; opponent can still play lands, activate abilities (incl. cycling), and resolve triggers; opponent CANNOT suspend a card while silenced (CR 702.62a, 2021-03-19 ruling); caster can still cast spells.
- `gtc.rs` (`Skullcrack`): prevents life gain (including replacement effects on life gain and setting life total higher, 2024-01-12 rulings) and overrides damage prevention (e.g. `Surge of Salvation` / protection); if target player/planeswalker becomes illegal (hexproof/leaves battlefield), whole spell fizzles and life gain/prevention still work.
- `mom.rs` (`Surge of Salvation`): 2023-04-14 ruling — hexproof locks to permanents controlled at resolution (later-entering creature lacks hexproof), whereas black/red damage prevention shield dynamically protects creatures entering later this turn (and does not prevent white/blue/green/colorless damage, nor damage to the player); player hexproof blocks opponent targeting player.
- `mom.rs` (`Wrenn's Resolve`): exiles top 2 cards face-up, playable until end of your next turn (lands & spells follow normal timing and costs), unplayed cards remain exiled afterward.
- `ths.rs` (`Swan Song`): counters instant/sorcery/enchantment and creates 2/2 flying Bird for spell's controller; cannot target creature/artifact spells; 2013-09-15 ruling — targeting an uncounterable spell still resolves and gives its controller the 2/2 Bird token.
- `arb.rs` (`Violent Outburst`): 9 WotC rulings — cascade triggers on cast and resolves before Violent Outburst (even if Outburst is countered); exiles face-up until cheaper nonland card, cast is optional (still must exile); 2021 MDFC/Adventure/split-card MV rule (can't cast a face with MV >= 3; split card MV is combined, can cast either half with MV < 3, not fused); X spell cast via cascade must choose X=0; can't pay alternative costs, must pay mandatory additional costs; resolves +1/+0 to creatures you control at resolution.
- `wwk.rs` (`Searing Blaze`): 7 WotC rulings — requires BOTH targets (can't cast if no player/planeswalker controls a creature); landfall checked at resolution (not cast), multiple lands don't stack, land leaving battlefield earlier in turn still counts, land entering after resolution doesn't retroactively boost; if one target becomes illegal at resolution, still deals damage to the other target; works targeting a planeswalker and a creature its controller controls.
- `zen.rs` (`Goblin Guide`): haste; attacking player OR planeswalker makes defending player reveal top card; land goes to defending player's hand, nonland stays on top revealed to both players (verify `Observation` / `PolicyInput` visibility!); empty library handles cleanly.
- `mh2.rs` (`Foundation Breaker`): cast normally (stays on battlefield) vs evoke `{1}{G}` (both ETB and evoke sacrifice trigger go on stack; controller orders them and can respond between them; MV remains 4 regardless of evoke cost); ETB "may" lets controller decline destruction even with a legal target.

**Deleted symbols:** None.

**Test roots & focused commands (`slice-1`):**
- Roots: `a_c` (`arb`), `d_g` (`gtc`), `m` (`m10`, `mh2`, `mom`), `n_r` (`nph`), `s_z` (`ths`, `wwk`, `zen`), plus `catalog`.
- Under the two locks + `CARGO_BUILD_JOBS=1`:
  - `MANAGYM_CARDS_FORMAT=write cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog`
  - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test a_c --test d_g --test m --test n_r --test s_z --no-run`
  - Bounded `perl -e 'alarm 290; exec @ARGV' -- cargo test --manifest-path managym/Cargo.toml -p managym-cards --test a_c arb::violent_outburst` (and similarly combined per binary: `d_g` `gtc::skullcrack`, `n_r` `nph::whipflare`, `m` `m10::silence` / `mh2::foundation_breaker` / `mom::surge_of_salvation` / `mom::wrenns_resolve`, `s_z` `ths::swan_song` / `wwk::searing_blaze` / `zen::goblin_guide`).

---

### `slice-2` — High-Interaction Composing MDFCs, Permissions, and Triggers (10 cards)

**Cards & files:**
- `managym/cards/data/mh3.json`:
  - `mh3.razorgrass_ambush` — Front: `{1}{W}` Instant, `DealDamage(3, Target(Battlefield, Creature, attacking_or_blocking))`. Back (`Razorgrass Field`): bolt land `{W}` (`EntersTappedUnless(Pay(Life(3)))`, `{T}: Add {W}`).
  - `mh3.boggart_trawler` — Front: `{2}{B}` 3/1 Goblin, ETB `Move(ZoneOf { player: Target(AnyPlayer), zone: Graveyard }, Exile)`. Back (`Boggart Bog`): bolt land `{B}`.
  - `mh3.disciple_of_freyalise` — Front: `{3}{G}{G}{G}` 3/3 Elf Druid, ETB `May([Sacrifice(Chosen(Battlefield, You, Creature, except: This))])` + `If(Moved, [GainLife(Property(Departed, Power)), DrawCards(Property(Departed, Power))])`. Back (`Garden of Freyalise`): bolt land `{G}`.
  - `mh3.waterlogged_teachings` — Front: `{3}{U/B}` Instant, `SelectCards(Zone(Library), any_of([card_type: Instant, keyword: flash]), min: 1, max: 1, may: true, effects: [Reveal(Selected), Move(Selected, Hand)])` + `ShuffleLibrary` (pattern of `tsp.mystical_teachings`). Back (`Inundated Archive`): `EntersTapped(This)`, single `ChooseOne` mana ability `{U}` or `{B}`.
  - `mh3.devourer_of_destiny` — `{5}{C}{C}` 6/6 Eldrazi. Static: `OpeningHandReveal { when: BeginningOf { step: Upkeep, whose: You }, program: [SelectCards { from: LibraryTop(4), min: 0, max: 1, effects: [Move(Selected, Library, library_end: Top), Move(Unselected, Exile)], if_declined: [Move(Unselected, Exile)] }] }`. Cast trigger: `YouCastThis` -> `Move(Target(Battlefield, colored), Exile)` (where `colored` is `any_of` the 5 colors / `none_of: [{ colorless: true }]` — match `CardPredicate` convention).
- `managym/cards/data/znr.json`:
  - `znr.sea_gate_restoration` — Front: `{4}{U}{U}{U}` Sorcery, `DrawCards(Arithmetic(Add, Player(You, HandSize), 1))`, `ApplyContinuous(Players(You), MaxHandSize(Unlimited), Indefinite)`. Back (`Sea Gate, Reborn`): bolt land `{U}`.
- `managym/cards/data/isd.json`:
  - `isd.past_in_flames` — `{3}{R}` Sorcery, static `PlayPermission` Flashback `{4}{R}` (`StaticAbility::flashback`), spell effect `GrantPlay { what: Each { zones: [Graveyard], whose: { owned_by: You }, card_types_any: [Instant, Sorcery] }, until: ThisTurn, terms: { face: FrontOnly, cost: OwnManaCost, leave_stack: Exile }, keyword: Flashback }`.
- `managym/cards/data/afr.json`:
  - `afr.wish` — `{2}{R}` Sorcery, `ApplyContinuous { affected: Players(You), modification: GrantStatic(PlayPermission { from: OutsideGame, who: You, limit: OnceEachTurn, terms: { play_lands: true } }), duration: EndOfTurn }`.
- `managym/cards/data/ltr.json`:
  - `ltr.boromir_warden_of_the_tower` — `{2}{W}` 3/3 Legendary Human Soldier, Vigilance. Trigger: `Casts { who: Opponent }` + `intervening_if: Compare(Property(Triggering, ManaSpent), Eq, 0)` -> `Counter(Triggering)`. Activated: `Sacrifice(This)` -> `ApplyContinuous(Each(Battlefield, You, Creature), AddKeywords([indestructible]), EndOfTurn)` + `RingTemptsYou`.
- `managym/cards/data/mom.json`:
  - `mom.halo_forager` — `{1}{U}{B}` 3/1 Faerie Rogue, Flying. ETB: `OptionalManaPaymentX { min: 0, if_paid: [WhenYouDo { program: [TargetClause { spec: { zones: [Graveyard], card_types_any: [Instant, Sorcery] }, exact_mana_value: X, min: 1, max: 1, effects: [MayCast { from: Objects(Target), cost: WithoutPayingManaCost, leave_stack: ExileInsteadOfGraveyard }] }] }] }`.

**Non-trivial XMage/Forge/CR scenarios & ruling witnesses (`slice-2`):**
- `mh3.rs` (4 MDFCs + `Devourer of Destiny`):
  - Shared MDFC rules across `Razorgrass Ambush`, `Boggart Trawler`, `Disciple of Freyalise`, `Waterlogged Teachings`: face-specific legality (e.g. Silence blocks front face, still allows playing back land), `play` vs `cast` permissions (`Wrenn's Resolve` allows land back face; `cast`-only denies it), put-onto-battlefield checks front face only, MV per zone, cannot transform, bolt land pay-3-life vs enters tapped, `Inundated Archive` real `{U}`/`{B}` payment.
  - `Disciple of Freyalise`: LKI power of sacrificed creature (incl. pumped creature, 0/negative power -> 0 life/cards, CR 107.1b); cannot sacrifice itself; optional decline does nothing.
  - `Waterlogged Teachings`: finds instant OR flash creature (e.g., `Snapcaster Mage`), reveals, puts in hand, shuffles; may fail to find.
  - `Devourer of Destiny`: opening-hand reveal creates delayed trigger firing on **your first upkeep** (NOT opponent's turn-1 upkeep when on the draw!), look at top 4 (private — put-back card stays hidden from opponent while exiled 3 become public!), optional put 0 back (exiles all 4), revealing 2 copies creates 2 triggers; cast trigger resolves before Devourer (even if Devourer is countered) and targets only colored permanents (cannot target colorless artifacts/lands/Eldrazi).
- `znr.rs` (`Sea Gate Restoration`): empty hand draws 1; N cards draws N+1; unlimited max hand size persists across turns (Indefinite, survives cleanup with >7 cards); bolt land back face; MDFC rulings (Commander color-identity and triangle-icon rulings marked `out-of-scope` with clear reasons).
- `isd.rs` (`Past in Flames`): XMage `PastInFlamesTest::testSpellsGainFlashback` + all 12 WotC rulings — CR 611.2c snapshot (cards put in graveyard *after* resolution do NOT gain flashback, including Past in Flames itself which keeps only its printed `{4}{R}` flashback); multiple flashback instances choose either cost; split card pays only chosen half; no-mana-cost card (e.g. Ancestral Vision / suspend-only) cannot be cast via granted flashback; X spell chooses X and pays; timing restrictions respected; leaves stack -> exile even when countered; respects cost increases/additional costs and blocks alternative costs.
- `afr.rs` (`Wish`): plays spell OR land from sideboard (uses normal land drop & normal timing/costs); card chosen at play time, not resolution; once-per-Wish limit (casting 2 Wishes allows playing 2 sideboard cards); expires at cleanup; closed-decklist / opponent `Observation` + `PolicyInput` (both `card_frames`) never leak unplayed sideboard cards; fork & cold restore keep unplayed sideboard cards outside the game.
- `ltr.rs` (`Boromir, Warden of the Tower`): counters opponent's 0-mana-spent spell (e.g. Cascade / Free cast / `Surgical Extraction` paid with 2 life!), does NOT trigger if opponent paid mana via flashback, kicker, or tax (2023-06-16 ruling), does NOT trigger on controller's own free spells; opponent may still cast spells knowing Boromir will counter them (cast triggers & storm count still increment); sacrifice grants indestructible until end of turn and tempts you with The Ring (emblem creation, level progression, mandatory bearer choice if you control a creature, still tempts with 0 creatures, re-choosing existing bearer still fires `RingTempted`).
- `mom.rs` (`Halo Forager`): ETB triggers without target; paying `{X}` (including `X = 0`!) creates reflexive `WhenYouDo` trigger targeting instant/sorcery with exact MV `X` from **either** graveyard; declining `{X}` skips reflexive trigger; optional cast during reflexive trigger resolution ignores timing restrictions, forces `X = 0` on `{X}` spells, blocks alternative costs while allowing/requiring additional costs, and exiles the spell if it would go to a graveyard (resolving or countered).

**Deleted symbols:** None.

**Test roots & focused commands (`slice-2`):**
- Roots: `a_c` (`afr`), `h_l` (`isd`, `ltr`), `m` (`mh3`, `mom`), `s_z` (`znr`), plus `catalog`.
- Build with `--no-run` under locks, then run bounded per-root filtered `cargo test` commands matching the new card tests.

---

### `slice-3` — Local Primitive `ObjectSelector::TappedThisWay` + `Suppression Ray // Orderly Plaza` (1 card)

**Engine & card changes:**
- `managym/state/src/ability.rs`: append `ObjectSelector::TappedThisWay` (`Needs::FRAME`, `ContextMask::NONE`, `Walk`, `Authoring`, `CatalogBin`, `Serialize`).
- `managym/src/flow/decision.rs`: add `pub tapped: Vec<ObjectId>` on `FrameResults`.
- `managym/src/flow/resolution.rs`: record actually-tapped permanents (`self.tap_in_batch(...) == true`) into `frame.results_mut().tapped` in `Effect::Tap`; resolve `ObjectSelector::TappedThisWay` alongside `DamagedThisWay` / `CountersPutThisWay` (filtering to live permanents).
- `managym/src/agent/ability_description.rs`: add `ObjectSelector::TappedThisWay` text rendering.
- `managym/cards/tests/cards/observability.rs`: add `ObjectSelector::TappedThisWay` to the exhaustive witness.
- `managym/cards/data/mh3.json`: `mh3.suppression_ray` — Front: `{3}{W/U}{W/U}` Sorcery, `TargetClause(AnyPlayer)` -> `Tap(Each { zones: [Battlefield], controller: Target, card_type: Creature })`, `ChooseValue { kind: PlayerCountersToPay("energy"), effects: [If { condition: Compare(ChosenNumber, Gt, 0), then: [SelectCards { from: TappedThisWay, min: 0, max: ChosenNumber, effects: [PutCounters(Selected, Stun, 1)] }] }] }`. Back (`Orderly Plaza`): `EntersTapped(This)`, single `ChooseOne` mana ability `{W}` or `{U}`.

**Tests & verification (`slice-3`):**
- `managym/cards/tests/cards/mh3.rs`: all 6 scenarios listed under Shared mechanism #1 (XMage `SuppressionRayTest::test_Simple`, already-tapped exclusion, 0 `{E}` / decline, illegal target fizzles before energy payment, stun counter untap replacement, Orderly Plaza mana).
- Policy input (both `card_frames` settings), fork, and replay checks for `Suppression Ray`.
- **Deleted symbols:** None.
- **Test roots & filters:** `m` (`mh3::suppression_ray`), `observability`, `catalog`, `rules_tests` (relevant selection/tap checks), plus `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets` under locks.

---

### `slice-4` — Local Fix `PlayerSelector::TargetOwner` + `Surgical Extraction` + Handoff Closure (1 card)

**Engine & card changes:**
- `managym/src/flow/resolution.rs`: extend `PlayerSelector::TargetOwner` to handle `Target::GraveyardCard(object) | Target::ExiledCard(object)` via `self.object_owner(object)` (CR 108.3).
- `managym/cards/data/nph.json`: `nph.surgical_extraction` — `{B/P}` Instant, `TargetClause { spec: { zones: [Graveyard], none_of: [{ all_of: [{ supertype: Basic }, { card_type: Land }] }] }, min: 1, max: 1, effects: [SearchAndExileNamed { player: TargetOwner, named: Target, any_number: true, draw_for_hand_exiled: false }] }`.

**Tests (`slice-4`):**
- `managym/cards/tests/cards/nph.rs`: all 6 scenarios listed under Shared mechanism #2 (basic land untargetable, nonbasic land targetable, `{B/P}` 2-life vs `{B}` & 1-life block & black color & MV 1, any-number incl. 0 / leaving targeted card, hand reveal privacy + library shuffle + no opponent draw, own graveyard search, target departure fizzle, split/MDFC matching).
- **Deleted symbols:** None.

**Final Card-Batch Handoff Checks (run on `slice-4`, all under locks for native commands):**
1. Format & cross-crate Clippy:
   ```bash
   cargo fmt --manifest-path managym/Cargo.toml --all -- --check
   /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 \
     cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets
   ```
2. Canonicalize catalog JSON & rebuild native extension:
   ```bash
   /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 \
     env MANAGYM_CARDS_FORMAT=write cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog
   /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 \
     uv run python scripts/build_managym_extension.py
   ```
3. Refresh printings & Scryfall card fixtures using the verified local snapshot:
   ```bash
   uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
   uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
   ```
4. Populate all 119 Oracle rulings across the 14 `managym/tests/fixtures/oracle_rulings/<set>.jsonl` shards (+ `nph.whipflare` in `nph.none.txt`), reusing shared summaries and linking real Rust witnesses for every in-scope ruling. Check `scripts/judge_qa_census.py check` and link any newly in-scope Cranial Insertion Q&A witnesses.
5. Rust handoff checks (pre-build `--no-run` if needed, then bounded `perl -e 'alarm 290; exec @ARGV' --` under locks):
   - `(cd managym && cargo test -p managym --test conformance_tests)`
   - `(cd managym && cargo test -p managym-cards --lib printings::)`
   - `(cd managym && cargo test -p managym-cards --test catalog)`
   - `(cd managym && cargo test -p managym-cards --test observability)`
   - `(cd managym && cargo test -p managym --test rules_tests oracle_rulings)`
   - `(cd managym && cargo test -p managym --test rules_tests mechanic_rulings -- --nocapture)`
   - `(cd managym && cargo test -p managym --test rules_tests cr_citations)`
   - `(cd managym && cargo test -p managym-engine --lib state_edit)`
   - Policy input both `card_frames` settings + fork/replay verification on affected cards (`policy_input`).
6. Python handoff checks (from repo root):
   ```bash
   uv run --extra dev pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q
   uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv
   uv run --no-project python scripts/rulings_census.py
   uv run --no-project python scripts/judge_qa_census.py check
   uv run --extra dev pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q
   uv run --extra dev pytest tests/model/test_input_readings.py -q
   ```

---

## Authoritative Oracle Rulings Plan (119 WotC rulings + 1 zero-ruling card)

Every in-scope ruling gets a real Rust `#[test]` witness (reusing a witness only when it verifies that exact ruling's behavior). Known `out-of-scope` candidates (re-check catalog applicability before marking):
- `znr.sea_gate_restoration`: 2020-09-25 Commander color-identity ruling (`out-of-scope`: Commander variant) and 2020-09-25 corner triangle-icon printing note (`out-of-scope`: physical print layout).
- `mh3.suppression_ray`: 2024-06-07 paper/dice tracking procedure note (`out-of-scope`: tabletop tracking procedure).
- `afr.wish`: 2021-07-23 casual collection / Limited infinite basic-land sideboard portion if split or otherwise test Constructed sideboard + sideboard viewing; verify exact precedent in `oracle_rulings/eld.jsonl` (`eld.fae_of_wishes`) / `oracle_rulings/trk.jsonl` (`trk.the_holodeck`) to match catalog disposition conventions.
- `nph.whipflare`: 0 WotC rulings -> append `nph.whipflare` to `managym/tests/fixtures/oracle_rulings/nph.none.txt`.
- All remaining ~115 rulings across the 21 cards (shared MH3/ZNR MDFC rules, Flashback, Cascade, Energy, The Ring, Phyrexian mana, Reflexive X, Landfall, Silence/Suspend, Skullcrack, Surge of Salvation, Swan Song, Goblin Guide, Devourer of Destiny, Foundation Breaker) are **in-scope** and planned with directed Rust witnesses in their slice's set test file.

---

## Stress shapes

Boards from this batch that can grow copies, offers, or resolution choices (for `card-perf`):

1. **Past in Flames graveyard flashback fanout** — `Past in Flames` + N distinct instant/sorcery cards (including split cards and cards with printed flashback) in controller's graveyard; **step:** post-resolution main-phase priority offer enumeration & `PolicyInput` projection; **growth axis:** N graveyard cards (grows `PlayGrant` count and per-card route deduplication in `play.rs` / `policy_input`).
2. **Wish sideboard priority scan** — 1–2 resolved `Wish` spells + N cards (mix of lands, spells, MDFCs) in sideboard; **step:** main-phase priority offer enumeration & closed-decklist `Observation`/`PolicyInput` projection; **growth axis:** N sideboard cards × K active Wish `OnceEachTurn` routes (`action.rs` `outside_game_candidates` + `play.rs` non-deduplicated limited routes).
3. **Suppression Ray mass tap + energy + stun selection** — `Suppression Ray` targeting opponent controlling N untapped + M already-tapped creatures while caster holds K `{E}`; **step:** spell resolution (`Effect::Tap` batch -> `ChooseValue(PlayerCountersToPay)` -> `SelectCards` over `TappedThisWay`); **growth axis:** N creatures × K energy (grows `ChooseEntryValue` options and `SelectObjects` multi-pick steps).
4. **Searing Blaze dependent dual-target enumeration** — `Searing Blaze` in hand with P planeswalkers and C creatures per player on battlefield; **step:** cast announcement target enumeration (`TargetRelation::SameControllerAs(0)`); **growth axis:** (2 + P) primary targets × C creatures (grows legal target-pair space).
5. **Halo Forager variable-X reflexive graveyard targeting** — `Halo Forager` ETB with M available mana and N instant/sorcery cards across both graveyards spanning MVs 0..M; **step:** `ChoosePaymentX` (0..=M) + reflexive `WhenYouDo` target enumeration (`exact_mana_value: X`); **growth axis:** M mana × N graveyard spells.
6. **Violent Outburst cascade library scan** — `Violent Outburst` cast with D cards of MV ≥ 3 (plus lands, MDFCs, split cards) on top of library above a cheaper nonland card and C creatures on battlefield; **step:** cascade trigger resolution (repeated exile + legality check + random bottoming) + board-wide `+1/+0`; **growth axis:** D library depth and C controlled creatures.
7. **Surgical Extraction multi-zone search** — `Surgical Extraction` resolving against opponent with H cards in hand, G in graveyard, L in library, and up to 4 matching copies across zones; **step:** `Decision::SearchNamed` selection & library shuffle + possible-world sampling with newly revealed hand; **growth axis:** H + G + L scanned objects and matching-subset choices.


## Pass log

- Pass 1 (slice-1 done, committed): 10 cards + `token.bird_2_2_u_flying` authored and tested (one test each; ruling witnesses, printings, fixtures, rulings shards deferred to slice-4 handoff). Findings: Scryfall snapshot corrects plan costs (Searing Blaze {R}{R}; Surge of Salvation {W}; Wrenn's Resolve {1}{R}; Violent Outburst {1}{R}{G}) — verify each slice-2+ cost against the snapshot, not this plan. Author JSON by appending with a script then run `MANAGYM_CARDS_FORMAT=write ... --test catalog` to canonicalize; `/tmp/t.sh <root> <filter>` wrapper (locks+bound) may need recreating. Catalog test requires each card name literal in its set test file. Next: slice-2 (10 cards), then slice-3/4.
- Pass 2 (slice-2 done, committed): 10 cards authored (Razorgrass Ambush, Boggart Trawler, Disciple of Freyalise, Waterlogged Teachings, Devourer of Destiny, Sea Gate Restoration, Past in Flames, Wish, Boromir, Halo Forager), one behavioral test each; catalog 69 pass. Schema findings: target-spec mana value is `requirement.exact_mana_value` (sibling of `spec`); colored-permanent predicate is `colors_any` of all five; Disciple LKI via `Remember Moved` + `Property Remembered Power`; tests pay with `pay_rest` (colored costs), `resolve_top` x2 to reach ETB choices. Tests are thin vs. plan witnesses (no ruling witnesses yet); Wish/Devourer opening-hand/Ring/Disciple-LKI witnesses deferred to slice-4 handoff. Next: slice-3 (TappedThisWay + Suppression Ray), slice-4.
- Pass 3 (slice-3 done): `ObjectSelector::TappedThisWay` (FrameResults.tapped, recorded only when `tap_in_batch` returns true; `choose_value_scope` inherits it) + `mh3.suppression_ray` with one test (`m`: only-tapped creatures stunned, energy paid). Catalog 69 + observability witness pass. Note: after the energy pay, `settle` auto-declines the LookAndSelect — call `choose(SelectCard)` before `settle`. Deferred to handoff: already-tapped exclusion multi-pick, 0-energy, Orderly Plaza mana, policy-input/fork/replay witnesses. Next: slice-4 (`PlayerSelector::TargetOwner` for Surgical Extraction), then handoff checks.
- slice-4 card committed (Surgical Extraction + TargetOwner fix); handoff checks remain: printings, fixture, rulings shards, censuses, clippy, ext rebuild
- Pass 5 (handoff part 1, committed 718b6c54b + printings/fixture commit): 2 extra Surgical Extraction witnesses (life payment + 0 picks; basic land untargetable/nonbasic ok); fixed Suppression Ray `scryfall_id` (was its oracle id; now printing 0cccd328…); ext rebuilt; refresh_printings + refresh_card_fixture done; `coverage.py report --batch` clean (22/22 ready). Remaining handoff: (a) rulings ledger: 119 missing rulings, stubs in `.lf/scratch/stubs.jsonl` (`rulings_census.py --dump-missing`; 68 prefilled `tested` with a test path to verify exists, 19 have `existing_tests` to pick from/verify, 32 need classification; out-of-scope: sea_gate commander+triangle, suppression_ray dice note, wish collection note); append `nph.whipflare` to `managym/tests/fixtures/oracle_rulings/nph.none.txt`; append shards to `oracle_rulings/<set>.jsonl`; then `rulings_census.py` clean + `judge_qa_census.py check`; (b) deferred slice-3 witnesses (multi-pick, 0 energy, Orderly Plaza mana) and Searing Blaze/Past in Flames ruling witnesses as needed; (c) `cargo clippy --workspace --all-targets` under locks; (d) policy-input/fork/replay checks (handoff-checks doc in docs/development.md#card-batch-handoff-checks); run `cargo test -p managym --test rules_tests oracle_rulings`.
- Pass 6 (committed witnesses + ledger rows): new witnesses Wish (afr), Past in Flames later cards, Silence ability/response, Searing Blaze no-creature, Sea Gate empty hand. 105 ledger rows written via `.lf/scratch/write_rows.py` (rerunning appends duplicates — do not rerun; hand-append remaining). `nph.whipflare` added to none.txt. Census: 14 rulings still missing; `rules_tests oracle_rulings` only fails on unaudited `ths.swan_song` (test names all valid). Still needed witnesses: skullcrack 8b32 (set life higher) + ec55 (planeswalker target fizzles; use `planeswalker_with_loyalty`, Jace exists), boromir 4f56 (alt-cost spell not countered) + 86b1 (known-counter spell still cast/triggers), devourer 959f (two opening reveals) + fb64 (trigger resolves before Devourer), swan_song 0acf (uncounterable spell still gives Bird), searing_blaze f04a/1d83/1df8/ad40/da73/fc5d (illegal target; landfall left battlefield; no extra benefit; checked on resolution; replaces normal effect), goblin_guide b246 (planeswalker attack). Then `judge_qa_census.py check`, clippy under locks, policy-input/fork/replay checks, rules_tests oracle_rulings green.

- Pass 7 (commit: 14 witnesses + ledger rows): skullcrack (life-set, planeswalker fizzle), boromir (free spell/flashback), devourer (two reveals, trigger-before-spell), swan_song uncounterable, searing_blaze (3 tests), goblin_guide planeswalker. `rulings_census.py`: 0 missing/0 stale; `rules_tests oracle_rulings` green. Remaining: judge_qa_census check result, Suppression Ray multi-pick/0-energy/Orderly Plaza mana witnesses, clippy under both locks, policy-input/fork/replay handoff checks, tighten loose reused witnesses (Wrenn's Resolve, Halo Forager, Goblin Guide).
- Pass 8 (commits: Suppression Ray witnesses, text-box fix): multi-pick/0-energy/Orderly Plaza witnesses pass; conformance text fix; clippy no errors (warnings pre-existing); coverage/rulings/judge_qa census clean; oracle_rulings/mechanic_rulings/cr_citations, observability, catalog, conformance green; ext rebuilt; pytest test_world/policy_input_rejection/pinned_pilot 13 pass. Not done: tightening Wrenn's Resolve/Halo Forager/Goblin Guide reused witnesses; fork/replay-specific checks left to CI.

## Compress handoff at 7da96e925

Only Rust card tests changed. The installed extension, printings and snapshot from e319dbecf still match the catalog and engine. Both shared native locks in the order above, sccache, one build job, two test threads. All checks passed on the committed tree.

- 25 focused card tests across a_c (2), m (12), n_r (6), s_z (5). The first Wish check tracked a different interchangeable copy in hand. Using cast_owned returns the actual cast object and the graveyard check now passes.
- Rust handoff: conformance_tests 6, printings:: 4, catalog 69, observability 124, rules_tests oracle_rulings / mechanic_rulings / cr_citations 6, state_edit 29.
- Python: test_check_scryfall, test_card_coverage_audit and test_input_readings 93 passed, text observation label or every_observed_field 20 passed. Batch report 22/22, no problems. Catalog rulings snapshot 2027-01-02T10:00:33.590+00:00, 19929 tested, 1 ignored, 353 needs, 1090 out of scope. Rulings and judge QA censuses both zero missing and zero stale.

## card-perf at d324ea54d — optimize

Only bench_states recipes changed since 7da96e925. mini-heart arm64, sccache, both shared locks in the order above, CARGO_BUILD_JOBS=1 per host and Work, RAYON_NUM_THREADS=2. Uninstrumented release examples with identical package selection, /usr/bin/time -l on binaries. Discarded first base run (shared target reused HEAD binary, identical checksum). Rebuilt git archive 0d8c52757 in isolated target and verified different executables and layouts. Use perf/isolated-*.log versus perf/head-*.log. CI Engine Budget owns paired Linux timing.

| workload | base instructions | branch instructions | change | base / branch seconds |
| --- | ---: | ---: | ---: | ---: |
| bench_steps | 27,307,935,844 | 27,326,497,111 | +0.068% | 3.134 / 3.035 |
| bench_search | 307,905,164,957 | 307,510,084,263 | −0.128% | 41.902 / 38.388 |

Steps matched 512 games, 119452 steps, 0 capped, digest 143573614047661880. Search matched action counts, simulations, cap hits and score hashes across 40 decisions per seed, digests 315857608085864485 / 4742163620004439216 / 17561986124750677614. Small opposing deltas alone don't establish a broad regression.

Ran cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- --sizes 4,8,16 --layers actions,step:cast,step:resolve,step:choice,observe,hypothesize flames-grants wish-routes ray-stun blaze-pairs forager-x outburst-depth extraction-zones. Timed runs and --allocations matched. Raw logs in .lf/scratch/perf. Median µs per operation.

| board | checkpoint | layer | 4 | 8 | 16 |
| --- | --- | --- | ---: | ---: | ---: |
| flames-grants | granted | actions | 7.71 | 9.67 | 16.38 |
| flames-grants | granted | step:cast | 17.08 | 15.83 | 16.62 |
| flames-grants | granted | observe | 13.67 | 19.04 | 31.67 |
| wish-routes | granted | actions | 6.42 | 12.83 | 25.75 |
| wish-routes | granted | step:cast | 28.29 | 29.88 | 39.21 |
| wish-routes | granted | observe | 8.83 | 11.42 | 17.96 |
| ray-stun | resolve-batch | step:resolve | 77.04 | 128.25 | 279.12 |
| ray-stun | resolution | step:resolve | 17.67 | 19.29 | 22.63 |
| ray-stun | energy | step:choice | 15.25 | 16.50 | 20.08 |
| ray-stun | first | step:choice | 12.08 | 13.63 | 16.92 |
| ray-stun | last | step:choice | 16.42 | 18.25 | 23.96 |
| blaze-pairs | priority | actions | 5.38 | 7.96 | 23.67 |
| blaze-pairs | priority | step:cast | 21.12 | 30.75 | 61.96 |
| blaze-pairs | priority | observe | 17.83 | 30.75 | 63.38 |
| blaze-pairs | primary | step:choice | 13.38 | 18.25 | 34.08 |
| blaze-pairs | dependent | step:choice | 21.88 | 27.00 | 48.79 |
| forager-x | payment | step:choice | 19.46 | 18.12 | 20.00 |
| forager-x | targets | step:choice | 17.33 | 17.17 | 18.12 |
| outburst-depth | resolution-trigger | step:resolve | 24.04 | 27.58 | 36.83 |
| outburst-depth | bottom | step:choice | 20.08 | 27.38 | 47.75 |
| outburst-depth | resolution-anthem | step:resolve | 17.37 | 19.38 | 24.29 |
| extraction-zones | resolution | step:resolve | 25.21 | 24.96 | 29.46 |
| extraction-zones | pick | step:choice | 23.33 | 23.96 | 28.92 |
| extraction-zones | pick | hypothesize | 997.50 | 1235.46 | 1736.08 |
| extraction-zones | finish | step:choice | 12.17 | 12.46 | 13.54 |

Digest c50c0f45ac086c42fdbbbd1e20f9fa72769ceaa9cbb49d43ac589cb6838bac9a

### engine-measure scope

- ray-stun --sizes 4,8,16,32,64 --layers step:resolve,step:choice with and without --allocations matched b445591c2c928a5d9a6e72cd3ebffc05d259e064046134f623859086e89c7009. Full sequence 6/10/18/34/67 steps (65 amounts require a grouped choice), 73.58/123.54/268.25/727.62/2393.04 µs, 135274/293558/793254/2494334/8862968 bytes, 441/866/2019/5386/16355 allocations. Tap alone 16.83/18.50/22.12/30.00/46.21 µs. Full sequence is superlinear. The legal shrinking choices total N(N+1)/2 candidates. Preserve them all. Isolate redundant copying of tapped appearances in parent, child and suspended frames, including projection and forks. Compare same pick count with a shared selection control. General available_selections rescans and chosen sets belong to engine-performance if confirmed independently. Blaze priority also bends (repeat 5.42/7.88/23.29 µs) with increasing distinct loyalty abilities. Compare identical board without Blaze before attributing that to dependent targeting.
- Unrelated spells pay real overhead. flow/decision.rs choose_value_scope allocates child.results_mut() whenever parent results exist even if tapped is empty. Reproduce with Thanos, the Mad Titan power-up (PutCounters then ChooseValue parity). Avoid this empty allocation. flow/resolution.rs Effect::Tap walks remaining effects via reads_tapped_this_way even for Freeze in Place (PutCounters then Scry). Measure an absent-reader fast path. Release size_of on both builds gives Frame 720 unchanged, boxed FrameResults 304 → 328 bytes per materialization. The distinct CR 701.26a Vec<ObjectId> costs 24 bytes. Compare immutable Arc<[ObjectId]> (16 bytes, shares clones, construction and reference-count cost) or optional boxed Vec (8 bytes, extra allocation when used). Keep tapped separate from damaged, moved and selected. Preserve exact identities, empty omission, both viewer layouts, sampling, digest and replay. No additional Work per brief.

### Blocking Wish projection finding

Supplementary benchmark,python --layers policy-viewers exercises both viewers and both card_frames layouts. Linked the local CPython 3.13 library explicitly after macOS extension-module linking left unresolved Python symbols (perf/policy.sh and link-python). Six boards passed at all three sizes including Past in Flames 100.75/141.71/232.21 µs. Wish fails independently with bench_states --sizes 4 --layers policy-viewers wish-routes (perf/wish.log). src/policy_input/mod.rs:1389 reports "offer names a card outside the viewer's board". No valid Wish policy timing. objects.rs sideboard adds live objects for Learn and selection but priority CastSpell/PlayLand offers need visible objects too. Resolve before handoff. Verify both layouts for acting and waiting seats with two Wishes, playable land, spell and MDFC, distinct limited routes, closed roster privacy, no duplicate counts and spending one grant. This step deliberately left engine code unchanged.

Initial setup misses were corrected by removing a free cast from Flames and paying both Wishes in red with explicit second hand identity. Ray follows grouped payment choices at 64. cargo fmt --all -- --check and git diff --check clean.


## engine-measure at d324ea54d

This disposition supersedes the speculative optimization list above. Wish remains a separate correctness blocker. No changes to engine or tracked fixtures in this step.

Reused and rechecked the isolated 0d8c52757 baseline and candidate above with `cd .lf/scratch/perf && uv run --no-project --offline python compare.py`. The comparison strips only timing and checks all remaining JSON, including the three search digests. Sampled the uninstrumented candidate examples separately with `sample PID 12 1` under both locks, one build job as required on mini-heart. Both profiled executions reproduced the same non-timing output. Do not use profiled wall time for comparisons.

- In perf/steps.sample the largest engine leaf was Observation::permanent_data (193 samples), alongside memmove (191), priority_actions (40) and evaluate_board (32).
- In perf/search.sample the first 12 seconds showed memmove (481), priority_actions (325), evaluate_board (192), advance_event_batch (182) and perform_state_based_batch (145). Counts are leaf samples, not independent estimates of whole-game cost.
- No separately visible queue reader or choose_value_scope hotspot. Inlining limits attribution. The +0.068% steps and −0.128% search instruction differences do not justify changing all FrameResults, adding an Arc, caching reader flags or rewriting layers. Do not plan these on size alone.

### Matched pick counts

Ran `cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- --sizes 4,8,16,32,64 --layers step:resolve,step:choice,observe otj-carnage ray-stun` and repeated with `--allocations`. perf/control-{timed,alloc}.jsonl match digest 851cd789454283dfaf7632205aa011a0bfdfe588b7d5153bfbdd8b1b415ffd8a. Pitiless Carnage also makes N picks, with different final effects and no energy payment. Its 5/9/17/33/65-step batch took 67/115/256/779/2257 µs vs Ray 79/132/297/837/2744 µs. Both grow faster than linearly, including allocated bytes (2.03 → 7.10 MB vs 2.49 → 8.86 MB from 32 to 64). The difference is not a measurement of tapped vector clones.

### Slice 1 — Eliminate repeated slot scans in large tapped frames

**Evidence.** perf/probe.sh builds a temporary copy of the release benchmark, repeats the timed resolve-batch operation 900 times on identical forks so setup and digest sampling have little weight, and removes its source. Each Env::step still returns a complete observation. At 64 picks, perf/ray-stun.sample places 165/2068 main-thread samples (8.0%) in Projection::reference_slot, including 130 beneath project_frame → objects → reference. The same leaf takes 23/1267 (1.8%) in perf/otj-carnage.sample. The stock Ray profile (perf/ray.sample, 160 repetitions of size 64 including setup) agrees at 130/1798. These are sampled shares, not predicted speedups.

**Hypothesis and deletion.** In managym/src/agent/effect_execution.rs:576,2625 the new TAPPED list sends N visible references through a growing Vec::position on every projected frame across N picks. Even one list of 64 distinct references costs 2,016 prior-entry comparisons per projection. Remove those repeated prefix searches on large lists. Try a lazy per-Projection lookup keyed by the full VisibleReference, seeded in first-seen order when a large list arrives. Keep the ordered Vec as the output and short-list path, preserve one-based slots and exact equality including concealed, definition-only and player references. Never iterate a map to emit fields. No cross-view cache, changes to retained facts, or card-name branches. Reject the change if indexing costs erase the gain.

**Focused check.** Exercise repeated and distinct references before and after the transition, including equal concealed views, distinct live appearances with the same definition, parent and child frames. Compare exact ordered tokens, slots, text and both policy layouts for actor and waiting seat, sampled forks and replay. Repeat the matched benchmark and allocations above, the original seven-board digest and uninstrumented steps/search. Require repeatable improvement in Ray at 32/64 with lower slot attribution, no small-board penalty or new allocation on short lists, unchanged digests, complete offers, observations, skip_trivial and debug assertions. Keep the 65-amount grouped choice.

### engine-performance follow-ups outside this batch

Record here under the no-additional-Work brief. Reproduce shared permanent projection and selection costs with the matched Carnage control above (permanent_data 282 Ray and 195 Carnage leaf samples). Any future reduction must retain all ordered picks, observations and the control digest. No evidence to target frame clones here. For priority, perf/probe.sh took 101 samples per size on the same 4/8/16 creature and planeswalker recipe, removing only Searing Blaze from hand in the control. Medians with Blaze 4.50/7.13/22.58 µs, without 3.29/5.88/21.63 µs (perf/blaze.out and without.out). The bend persists without the spell. Profile the loyalty board independently before proposing a shared change and preserve every activation and dependent target. No Blaze slice.

## engine-implement at dc9cbd5f0 — advance

- Wish blocker resolved in dc9cbd5f0. Live policy nodes for offered outside-game casts and lands precede aggregate counts. Final debug managym-engine --lib filters input_wish_projects and suppression_ray_tapped_this_way passed (2/2), both viewers/layouts, two permissions for Opt, Forest and both Boggart Trawler faces, one remaining after Forest. cargo fmt -p managym-engine -- --check and git diff --check clean. Release benchmark,python bench_states --sizes 4,8,16 --layers policy-viewers wish-routes now passes (51.42/74.54/135.54 µs, perf/wish-fixed.jsonl, c0352725c10e029899f17bc6d7cc4862f6e7de85c1b3be6af4078082a47b3287).
- Slice 1 rejected and reverted. On mini-heart under both locks, d324ea54d vs lazy FastHashMap<VisibleReference, usize> seeded at list length 32, alternating three runs per binary (perf/test-index.sh, measure-index.py, before/index.times and .alloc). Matched non-timing outputs and 851cd789454283dfaf7632205aa011a0bfdfe588b7d5153bfbdd8b1b415ffd8a. Ray resolve-batch medians 32 picks 744→749 µs, 64 picks 2482→2371 µs with third pair 2395→2448. Allocated bytes unchanged through 16, 2494334→2668046 at 32 and 8862968→9664608 at 64. Failed repeatable improvement criterion. No optimized build retained for steps/search or seven-board confirmation. Shared follow-ups above stand. No further planned implementation.
